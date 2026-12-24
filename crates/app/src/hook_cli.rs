use std::io::{IsTerminal as _, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::sync::mpsc;
use std::time::Duration;

use agent_status::WIN_NOTCH_CLI_FLAG;
use core_state::{AppConfig, DEFAULT_AGENT_PORT};
use serde_json::{Value, json};

const HOOK_IO_TIMEOUT: Duration = Duration::from_millis(200);
const STDIN_SNIFF_TIMEOUT: Duration = Duration::from_millis(35);
const MAX_STDIN_BYTES: u64 = 8 * 1024;

#[derive(Debug, Default)]
struct HookCliArgs {
    agent: Option<String>,
    state: Option<String>,
    session: Option<String>,
    summary: Option<String>,
    port: Option<u16>,
}

/// Checks for `--winnotch-hook` at process startup before GPUI/tray/locks initialize.
///
/// Returns `Some(exit_code)` when invoked as a hook reporter so `main()` exits immediately.
/// Always returns `Some(0)` on connection failures or timeouts to avoid disrupting the agent.
pub(crate) fn try_run_hook_cli() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.iter().any(|arg| arg == WIN_NOTCH_CLI_FLAG) {
        return None;
    }

    let parsed = parse_args(&args);
    let Some(agent) = parsed.agent else {
        return Some(0);
    };
    let Some(state) = parsed.state else {
        return Some(0);
    };

    let (stdin_session, stdin_summary) = sniff_stdin_metadata();
    let session = parsed.session.or(stdin_session);
    let summary = parsed.summary.or(stdin_summary);

    let port = parsed.port.unwrap_or_else(load_configured_port);
    let payload = build_payload(&agent, &state, session.as_deref(), summary.as_deref());
    send_loopback_event(port, &payload);
    Some(0)
}

fn parse_args(args: &[String]) -> HookCliArgs {
    let mut parsed = HookCliArgs::default();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let next_val = || args.get(i + 1).cloned();
        if arg == "--agent" {
            if let Some(val) = next_val() {
                parsed.agent = Some(val);
                i += 1;
            }
        } else if let Some(val) = arg.strip_prefix("--agent=") {
            parsed.agent = Some(val.to_owned());
        } else if arg == "--state" {
            if let Some(val) = next_val() {
                parsed.state = Some(val);
                i += 1;
            }
        } else if let Some(val) = arg.strip_prefix("--state=") {
            parsed.state = Some(val.to_owned());
        } else if arg == "--session" || arg == "--session-id" {
            if let Some(val) = next_val() {
                parsed.session = Some(val);
                i += 1;
            }
        } else if let Some(val) = arg
            .strip_prefix("--session=")
            .or_else(|| arg.strip_prefix("--session-id="))
        {
            parsed.session = Some(val.to_owned());
        } else if arg == "--summary" {
            if let Some(val) = next_val() {
                parsed.summary = Some(val);
                i += 1;
            }
        } else if let Some(val) = arg.strip_prefix("--summary=") {
            parsed.summary = Some(val.to_owned());
        } else if arg == "--port" {
            if let Some(val) = next_val() {
                parsed.port = val.parse::<u16>().ok().filter(|p| *p > 0);
                i += 1;
            }
        } else if let Some(val) = arg.strip_prefix("--port=") {
            parsed.port = val.parse::<u16>().ok().filter(|p| *p > 0);
        }
        i += 1;
    }
    parsed
}

fn load_configured_port() -> u16 {
    AppConfig::load_default()
        .map(|cfg| cfg.agent().port())
        .unwrap_or(DEFAULT_AGENT_PORT)
}

fn sniff_stdin_metadata() -> (Option<String>, Option<String>) {
    if std::io::stdin().is_terminal() {
        return (None, None);
    }
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("winnotch-hook-stdin".to_owned())
        .spawn(move || {
            let mut buf = Vec::new();
            let _ = std::io::stdin().take(MAX_STDIN_BYTES).read_to_end(&mut buf);
            let _ = tx.send(buf);
        });

    let Ok(bytes) = rx.recv_timeout(STDIN_SNIFF_TIMEOUT) else {
        return (None, None);
    };
    if bytes.is_empty() {
        return (None, None);
    }
    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&bytes) else {
        return (None, None);
    };
    let session = map
        .get("session_id")
        .or_else(|| map.get("sessionId"))
        .or_else(|| map.get("session"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let summary = map
        .get("summary")
        .or_else(|| map.get("message"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    (session, summary)
}

fn build_payload(agent: &str, state: &str, session: Option<&str>, summary: Option<&str>) -> String {
    let mut obj = serde_json::Map::new();
    obj.insert("agent".to_owned(), json!(agent));
    obj.insert("state".to_owned(), json!(state));
    if let Some(s) = session.map(str::trim).filter(|s| !s.is_empty()) {
        obj.insert("session_id".to_owned(), json!(s));
    }
    if let Some(s) = summary.map(str::trim).filter(|s| !s.is_empty()) {
        obj.insert("summary".to_owned(), json!(s));
    }
    Value::Object(obj).to_string()
}

fn send_loopback_event(port: u16, json_body: &str) {
    let addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, HOOK_IO_TIMEOUT) else {
        return;
    };
    let _ = stream.set_read_timeout(Some(HOOK_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HOOK_IO_TIMEOUT));
    let req = format!(
        "POST /agent/event HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json_body}",
        json_body.len()
    );
    if stream.write_all(req.as_bytes()).is_ok() {
        let _ = stream.flush();
        let mut sink = [0_u8; 128];
        let _ = stream.read(&mut sink);
    }
}
