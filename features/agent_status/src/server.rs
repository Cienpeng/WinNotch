use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::Value;

use crate::model::{AgentEvent, AgentKind, AgentState, AgentStatusError};

/// Default loopback TCP port matching `core_state::DEFAULT_AGENT_PORT`.
pub const DEFAULT_AGENT_PORT: u16 = 27182;

const MAX_REQUEST_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 12 * 1024;
const IO_TIMEOUT: Duration = Duration::from_millis(400);
const WAKE_CONNECT_TIMEOUT: Duration = Duration::from_millis(120);

/// Minimal loopback-only HTTP/1.1 receiver for `POST /agent/event`.
///
/// Strictly binds `127.0.0.1:<port>` using `std::net::TcpListener`. Stopping the server
/// sets an atomic flag, performs a local loopback wake connect, and joins the worker thread
/// so the OS immediately releases the port with zero polling overhead.
pub struct AgentServer {
    port: u16,
    shutdown: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl AgentServer {
    /// Binds `127.0.0.1:<port>` and starts the background listener thread.
    pub fn start(
        port: u16,
        on_event: impl Fn(AgentEvent) + Send + 'static,
    ) -> Result<Self, AgentStatusError> {
        let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let listener = TcpListener::bind(addr).map_err(|err| AgentStatusError::BindFailed {
            port,
            reason: err.to_string(),
        })?;
        let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_worker = shutdown.clone();

        let worker = thread::Builder::new()
            .name("winnotch-agent-http".to_owned())
            .spawn(move || {
                tracing::info!(port = bound_port, "[agent-status] listening on loopback");
                for stream in listener.incoming() {
                    if shutdown_worker.load(Ordering::Acquire) {
                        break;
                    }
                    match stream {
                        Ok(stream) => {
                            let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
                            let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
                            if let Some(event) = handle_connection(stream) {
                                on_event(event);
                            }
                        }
                        Err(err) => {
                            if shutdown_worker.load(Ordering::Acquire) {
                                break;
                            }
                            tracing::debug!(?err, "[agent-status] accept error");
                        }
                    }
                }
                tracing::info!(port = bound_port, "[agent-status] listener stopped");
            })
            .map_err(|err| AgentStatusError::BindFailed {
                port: bound_port,
                reason: err.to_string(),
            })?;

        Ok(Self {
            port: bound_port,
            shutdown,
            worker: Some(worker),
        })
    }

    /// Returns the actual bound loopback TCP port.
    pub const fn port(&self) -> u16 {
        self.port
    }

    /// Signals shutdown, wakes the blocking `accept()`, and joins the listener thread.
    pub fn stop(&mut self) {
        if self.shutdown.swap(true, Ordering::AcqRel) {
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
            return;
        }
        let wake_addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port).into();
        let _ = TcpStream::connect_timeout(&wake_addr, WAKE_CONNECT_TIMEOUT);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for AgentServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn handle_connection(mut stream: TcpStream) -> Option<AgentEvent> {
    let request = read_http_request(&mut stream)?;
    let header_end = find_header_end(&request)?;
    let header_bytes = &request[..header_end];
    let body_bytes = &request[header_end + 4..];

    let header_text = std::str::from_utf8(header_bytes).ok()?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?;
    let target = parts.next()?;

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (target, None),
    };
    if path != "/agent/event" {
        write_response(
            &mut stream,
            "404 Not Found",
            r#"{"ok":false,"error":"not_found"}"#,
        );
        return None;
    }
    if !method.eq_ignore_ascii_case("POST") {
        write_response(
            &mut stream,
            "405 Method Not Allowed",
            r#"{"ok":false,"error":"method_not_allowed"}"#,
        );
        return None;
    }

    match parse_agent_event(query, body_bytes) {
        Some(event) => {
            write_response(&mut stream, "200 OK", r#"{"ok":true}"#);
            Some(event)
        }
        None => {
            write_response(
                &mut stream,
                "400 Bad Request",
                r#"{"ok":false,"error":"invalid_event"}"#,
            );
            None
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 1024];
    let mut content_length: Option<usize> = None;
    let mut header_end: Option<usize> = None;

    loop {
        if buf.len() >= MAX_REQUEST_BYTES {
            break;
        }
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let remaining = MAX_REQUEST_BYTES - buf.len();
                buf.extend_from_slice(&chunk[..n.min(remaining)]);
                if header_end.is_none()
                    && let Some(pos) = find_header_end(&buf)
                {
                    header_end = Some(pos);
                    content_length = parse_content_length(&buf[..pos]);
                    if content_length.is_none() {
                        break;
                    }
                }
                if let (Some(pos), Some(expected)) = (header_end, content_length) {
                    let capped = expected.min(MAX_BODY_BYTES);
                    let have = buf.len().saturating_sub(pos + 4);
                    if have >= capped {
                        break;
                    }
                }
            }
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut =>
            {
                break;
            }
            Err(_) => return None,
        }
    }
    if buf.is_empty() {
        return None;
    }
    Some(buf)
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn parse_content_length(header_bytes: &[u8]) -> Option<usize> {
    let text = std::str::from_utf8(header_bytes).ok()?;
    for line in text.split("\r\n").skip(1) {
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            return value.trim().parse::<usize>().ok();
        }
    }
    None
}

fn write_response(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

pub(crate) fn parse_agent_event(query: Option<&str>, body: &[u8]) -> Option<AgentEvent> {
    let mut agent: Option<AgentKind> = None;
    let mut state: Option<AgentState> = None;
    let mut session_id: Option<String> = None;
    let mut summary: Option<String> = None;

    if let Some(q) = query {
        for pair in q.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (raw_k, raw_v) = pair.split_once('=').unwrap_or((pair, ""));
            let key = percent_decode(raw_k);
            let val = percent_decode(raw_v);
            match key.as_str() {
                "source" | "agent" => {
                    if let Some(parsed) = AgentKind::parse_str(&val) {
                        agent = Some(parsed);
                    }
                }
                "state" => {
                    if let Some(parsed) = AgentState::parse_str(&val) {
                        state = Some(parsed);
                    }
                }
                "session_id" | "session" => {
                    if !val.trim().is_empty() {
                        session_id = Some(val);
                    }
                }
                "summary" | "message" if !val.trim().is_empty() => {
                    summary = Some(val);
                }
                _ => {}
            }
        }
    }

    if !body.is_empty()
        && let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(body)
    {
        if let Some(val) = map
            .get("agent")
            .or_else(|| map.get("source"))
            .and_then(Value::as_str)
            && let Some(parsed) = AgentKind::parse_str(val)
        {
            agent = Some(parsed);
        }
        if let Some(val) = map.get("state").and_then(Value::as_str)
            && let Some(parsed) = AgentState::parse_str(val)
        {
            state = Some(parsed);
        }
        if let Some(val) = map
            .get("session_id")
            .or_else(|| map.get("session"))
            .and_then(Value::as_str)
            && !val.trim().is_empty()
        {
            session_id = Some(val.to_owned());
        }
        if let Some(val) = map
            .get("summary")
            .or_else(|| map.get("message"))
            .and_then(Value::as_str)
            && !val.trim().is_empty()
        {
            summary = Some(val.to_owned());
        }
    }

    Some(AgentEvent::new(agent?, state?, session_id, summary))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../../../tests/agent_status/server_tests.rs"]
mod tests;
