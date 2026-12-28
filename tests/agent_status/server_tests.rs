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

#[test]
fn server_handles_expect_100_chunked_413_and_slowloris_stop() {
    let (tx, rx) = mpsc::channel();
    let mut server = AgentServer::start(0, move |event| {
        let _ = tx.send(event);
    })
    .expect("bind ephemeral port");
    let port = server.port();

    // 1. Oversized Content-Length returns 413 Payload Too Large immediately.
    {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect 413");
        let req = format!(
            "POST /agent/event HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY_BYTES + 1
        );
        stream.write_all(req.as_bytes()).expect("write 413 req");
        let mut resp = String::new();
        stream.read_to_string(&mut resp).expect("read 413 resp");
        assert!(resp.starts_with("HTTP/1.1 413 Payload Too Large"), "{resp}");
    }

    // 2. Expect: 100-continue receives 100 Continue then accepts JSON body.
    {
        let body = r#"{"agent":"claude","state":"working","session_id":"exp-1"}"#;
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect 100-continue");
        let head = format!(
            "POST /agent/event HTTP/1.1\r\nHost: 127.0.0.1\r\nExpect: 100-continue\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes()).expect("write head");
        stream.flush().expect("flush head");
        let mut interim = [0u8; 25];
        stream.read_exact(&mut interim).expect("read 100 continue");
        assert_eq!(&interim, b"HTTP/1.1 100 Continue\r\n\r\n");

        stream.write_all(body.as_bytes()).expect("write body");
        let mut resp = String::new();
        stream.read_to_string(&mut resp).expect("read 200");
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");

        let ev = rx
            .recv_timeout(Duration::from_secs(1))
            .expect("expect event");
        assert_eq!(ev.session_id(), "exp-1");
    }

    // 3. Transfer-Encoding: chunked decodes across chunks cleanly.
    {
        let p1 = r#"{"agent":"codex","#;
        let p2 = r#""state":"done","session_id":"chk-1"}"#;
        let req = format!(
            "POST /agent/event HTTP/1.1\r\nHost: 127.0.0.1\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{p1}\r\n{:x}\r\n{p2}\r\n0\r\n\r\n",
            p1.len(),
            p2.len()
        );
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect chunked");
        stream.write_all(req.as_bytes()).expect("write chunked");
        let mut resp = String::new();
        stream.read_to_string(&mut resp).expect("read chunked resp");
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");

        let ev = rx
            .recv_timeout(Duration::from_secs(1))
            .expect("chunked event");
        assert_eq!(ev.agent(), AgentKind::Codex);
        assert_eq!(ev.session_id(), "chk-1");
    }

    // 4. Slowloris partial header does not stall AgentServer::stop().
    let _slow = TcpStream::connect(("127.0.0.1", port)).expect("connect slow");
    let mut slow = _slow;
    slow.write_all(b"POST /agent/event HTTP/1.1\r\nHost: 127.0.0.1\r\n")
        .expect("write partial headers");
    let started = Instant::now();
    server.stop();
    assert!(
        started.elapsed() < Duration::from_millis(600),
        "stop() stalled for {:?}",
        started.elapsed()
    );
}
