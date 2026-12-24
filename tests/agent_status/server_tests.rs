use super::*;
use std::sync::mpsc;

#[test]
fn server_receives_query_and_json_and_releases_port_on_stop() {
    let (tx, rx) = mpsc::channel();
    let mut server = AgentServer::start(0, move |event| {
        let _ = tx.send(event);
    })
    .expect("loopback server binds ephemeral port");
    let port = server.port();

    // 1. Query-only POST (Claude Code HTTP hook format)
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect for query POST");
    stream
        .write_all(
            b"POST /agent/event?source=claude&state=waiting&managed_by=winnotch HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n",
        )
        .expect("write query POST");
    let mut resp = String::new();
    stream.read_to_string(&mut resp).expect("read response");
    assert!(resp.starts_with("HTTP/1.1 200 OK"));

    let first = rx
        .recv_timeout(Duration::from_secs(1))
        .expect("first event received");
    assert_eq!(first.agent(), AgentKind::ClaudeCode);
    assert_eq!(first.state(), AgentState::Waiting);
    assert_eq!(first.session_id(), "default");

    // 2. JSON body POST (CLI hook format)
    let body = r#"{"agent":"codex","state":"done","session_id":"s-42","summary":"Tests passed"}"#;
    let req = format!(
        "POST /agent/event HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect for JSON POST");
    stream.write_all(req.as_bytes()).expect("write JSON POST");
    let mut resp2 = String::new();
    stream.read_to_string(&mut resp2).expect("read response");
    assert!(resp2.starts_with("HTTP/1.1 200 OK"));

    let second = rx
        .recv_timeout(Duration::from_secs(1))
        .expect("second event received");
    assert_eq!(second.agent(), AgentKind::Codex);
    assert_eq!(second.state(), AgentState::Done);
    assert_eq!(second.session_id(), "s-42");
    assert_eq!(second.summary(), Some("Tests passed"));

    // 3. Stopping truly releases the bound port
    server.stop();
    let rebound = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).expect("port released after stop");
    drop(rebound);
}

#[test]
fn parse_agent_event_merges_query_and_json_body() {
    let ev = parse_agent_event(
        Some("source=claude&state=working&summary=hello+world"),
        br#"{"session_id":"abc-123"}"#,
    )
    .expect("event parses");
    assert_eq!(ev.agent(), AgentKind::ClaudeCode);
    assert_eq!(ev.state(), AgentState::Working);
    assert_eq!(ev.session_id(), "abc-123");
    assert_eq!(ev.summary(), Some("hello world"));

    assert!(parse_agent_event(Some("source=unknown&state=working"), b"").is_none());

    for (raw, expected) in [
        ("opencode", AgentKind::OpenCode),
        ("pi", AgentKind::Pi),
        ("omp", AgentKind::OhMyPi),
        ("oh-my-pi", AgentKind::OhMyPi),
        ("hermes", AgentKind::Hermes),
    ] {
        let body = format!(r#"{{"agent":"{raw}","state":"working"}}"#);
        let ev = parse_agent_event(Some("managed_by=winnotch"), body.as_bytes())
            .expect("new agent parses");
        assert_eq!(ev.agent(), expected);
    }
}
