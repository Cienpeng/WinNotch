use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::model::{AgentEvent, AgentKind, AgentState, AgentStatusError};

/// Default loopback TCP port matching `core_state::DEFAULT_AGENT_PORT`.
pub const DEFAULT_AGENT_PORT: u16 = 27182;

const MAX_HEADER_BYTES: usize = 4 * 1024;
const MAX_BODY_BYTES: usize = 12 * 1024;
const MAX_CHUNKED_WIRE_BYTES: usize = MAX_BODY_BYTES * 2 + 1024;
const MAX_CHUNK_LINE_BYTES: usize = 256;
const REQUEST_DEADLINE: Duration = Duration::from_millis(800);
const IO_POLL_SLICE: Duration = Duration::from_millis(120);
const WRITE_TIMEOUT: Duration = Duration::from_millis(250);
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
                            let _ = stream.set_read_timeout(Some(IO_POLL_SLICE));
                            let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
                            if let Some(event) = handle_connection(stream, &shutdown_worker) {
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

enum HttpReadError {
    Closed,
    Timeout,
    BadRequest,
    HeaderTooLarge,
    PayloadTooLarge,
}

struct HttpHead {
    method: String,
    path: String,
    query: Option<String>,
    content_length: Option<usize>,
    chunked: bool,
    expect_100_continue: bool,
}

fn handle_connection(mut stream: TcpStream, shutdown: &AtomicBool) -> Option<AgentEvent> {
    let deadline = Instant::now() + REQUEST_DEADLINE;
    let (head, leftover) = match read_http_headers(&mut stream, shutdown, deadline) {
        Ok(parsed) => parsed,
        Err(err) => {
            respond_read_error(&mut stream, err);
            return None;
        }
    };

    if head.path != "/agent/event" {
        write_response(
            &mut stream,
            "404 Not Found",
            r#"{"ok":false,"error":"not_found"}"#,
        );
        return None;
    }
    if !head.method.eq_ignore_ascii_case("POST") {
        write_response(
            &mut stream,
            "405 Method Not Allowed",
            r#"{"ok":false,"error":"method_not_allowed"}"#,
        );
        return None;
    }

    if let Some(expected) = head.content_length
        && expected > MAX_BODY_BYTES
    {
        write_response(
            &mut stream,
            "413 Payload Too Large",
            r#"{"ok":false,"error":"payload_too_large"}"#,
        );
        return None;
    }

    if head.expect_100_continue
        && leftover.is_empty()
        && (head.chunked || head.content_length.unwrap_or(0) > 0)
    {
        let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
        let _ = stream.flush();
    }

    let body_bytes = if head.chunked {
        match read_chunked_body(&mut stream, leftover, shutdown, deadline) {
            Ok(body) => body,
            Err(err) => {
                respond_read_error(&mut stream, err);
                return None;
            }
        }
    } else if let Some(expected) = head.content_length {
        match read_fixed_body(&mut stream, leftover, expected, shutdown, deadline) {
            Ok(body) => body,
            Err(err) => {
                respond_read_error(&mut stream, err);
                return None;
            }
        }
    } else {
        Vec::new()
    };

    match parse_agent_event(head.query.as_deref(), &body_bytes) {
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

fn respond_read_error(stream: &mut TcpStream, err: HttpReadError) {
    match err {
        HttpReadError::Closed => {}
        HttpReadError::Timeout => write_response(
            stream,
            "408 Request Timeout",
            r#"{"ok":false,"error":"request_timeout"}"#,
        ),
        HttpReadError::BadRequest => write_response(
            stream,
            "400 Bad Request",
            r#"{"ok":false,"error":"bad_request"}"#,
        ),
        HttpReadError::HeaderTooLarge => write_response(
            stream,
            "431 Request Header Fields Too Large",
            r#"{"ok":false,"error":"header_too_large"}"#,
        ),
        HttpReadError::PayloadTooLarge => write_response(
            stream,
            "413 Payload Too Large",
            r#"{"ok":false,"error":"payload_too_large"}"#,
        ),
    }
}

fn read_chunk_with_deadline(
    stream: &mut TcpStream,
    buf: &mut [u8],
    shutdown: &AtomicBool,
    deadline: Instant,
) -> Result<usize, HttpReadError> {
    loop {
        if shutdown.load(Ordering::Acquire) {
            return Err(HttpReadError::Closed);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(HttpReadError::Timeout);
        }
        let _ = stream.set_read_timeout(Some(remaining.min(IO_POLL_SLICE)));
        match stream.read(buf) {
            Ok(n) => return Ok(n),
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(_) => return Err(HttpReadError::Closed),
        }
    }
}

fn read_http_headers(
    stream: &mut TcpStream,
    shutdown: &AtomicBool,
    deadline: Instant,
) -> Result<(HttpHead, Vec<u8>), HttpReadError> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 1024];

    let header_end = loop {
        match read_chunk_with_deadline(stream, &mut chunk, shutdown, deadline)? {
            0 => {
                return Err(if buf.is_empty() {
                    HttpReadError::Closed
                } else {
                    HttpReadError::BadRequest
                });
            }
            n => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_header_end(&buf) {
                    if pos > MAX_HEADER_BYTES {
                        return Err(HttpReadError::HeaderTooLarge);
                    }
                    break pos;
                }
                if buf.len() > MAX_HEADER_BYTES + 4 {
                    return Err(HttpReadError::HeaderTooLarge);
                }
            }
        }
    };

    let head = parse_http_head(&buf[..header_end])?;
    let leftover = buf.split_off(header_end + 4);
    Ok((head, leftover))
}

fn parse_http_head(header_bytes: &[u8]) -> Result<HttpHead, HttpReadError> {
    let header_text = std::str::from_utf8(header_bytes).map_err(|_| HttpReadError::BadRequest)?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next().ok_or(HttpReadError::BadRequest)?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or(HttpReadError::BadRequest)?.to_owned();
    let target = parts.next().ok_or(HttpReadError::BadRequest)?;

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_owned(), Some(q.to_owned())),
        None => (target.to_owned(), None),
    };

    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    let mut expect_100_continue = false;

    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(HttpReadError::BadRequest);
        };
        let name = name.trim();
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-length") {
            let parsed = value
                .parse::<usize>()
                .map_err(|_| HttpReadError::BadRequest)?;
            if let Some(prev) = content_length
                && prev != parsed
            {
                return Err(HttpReadError::BadRequest);
            }
            content_length = Some(parsed);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            if value
                .split(',')
                .any(|tok| tok.trim().eq_ignore_ascii_case("chunked"))
            {
                chunked = true;
            }
        } else if name.eq_ignore_ascii_case("expect")
            && value.eq_ignore_ascii_case("100-continue")
        {
            expect_100_continue = true;
        }
    }

    Ok(HttpHead {
        method,
        path,
        query,
        content_length,
        chunked,
        expect_100_continue,
    })
}

fn read_fixed_body(
    stream: &mut TcpStream,
    mut body: Vec<u8>,
    expected: usize,
    shutdown: &AtomicBool,
    deadline: Instant,
) -> Result<Vec<u8>, HttpReadError> {
    if expected > MAX_BODY_BYTES {
        return Err(HttpReadError::PayloadTooLarge);
    }
    if body.len() >= expected {
        body.truncate(expected);
        return Ok(body);
    }
    body.reserve(expected - body.len());
    let mut chunk = [0_u8; 1024];
    while body.len() < expected {
        let to_read = (expected - body.len()).min(chunk.len());
        match read_chunk_with_deadline(stream, &mut chunk[..to_read], shutdown, deadline)? {
            0 => return Err(HttpReadError::BadRequest),
            n => body.extend_from_slice(&chunk[..n]),
        }
    }
    body.truncate(expected);
    Ok(body)
}

fn read_chunked_body(
    stream: &mut TcpStream,
    mut raw: Vec<u8>,
    shutdown: &AtomicBool,
    deadline: Instant,
) -> Result<Vec<u8>, HttpReadError> {
    let mut decoded = Vec::new();
    let mut cursor = 0usize;
    let mut wire_bytes = raw.len();
    let mut io_buf = [0_u8; 1024];

    let fill_more = |stream: &mut TcpStream,
                     raw: &mut Vec<u8>,
                     wire_bytes: &mut usize,
                     io_buf: &mut [u8; 1024]|
     -> Result<(), HttpReadError> {
        if *wire_bytes >= MAX_CHUNKED_WIRE_BYTES {
            return Err(HttpReadError::PayloadTooLarge);
        }
        let max_read = (MAX_CHUNKED_WIRE_BYTES - *wire_bytes).min(io_buf.len());
        match read_chunk_with_deadline(stream, &mut io_buf[..max_read], shutdown, deadline)? {
            0 => Err(HttpReadError::BadRequest),
            n => {
                raw.extend_from_slice(&io_buf[..n]);
                *wire_bytes += n;
                Ok(())
            }
        }
    };

    loop {
        // Read chunk-size line terminated by CRLF.
        let line_end = loop {
            if let Some(rel) = raw[cursor..].windows(2).position(|w| w == b"\r\n") {
                if rel > MAX_CHUNK_LINE_BYTES {
                    return Err(HttpReadError::BadRequest);
                }
                break cursor + rel;
            }
            if raw.len().saturating_sub(cursor) > MAX_CHUNK_LINE_BYTES + 2 {
                return Err(HttpReadError::BadRequest);
            }
            fill_more(stream, &mut raw, &mut wire_bytes, &mut io_buf)?;
        };

        let size_line =
            std::str::from_utf8(&raw[cursor..line_end]).map_err(|_| HttpReadError::BadRequest)?;
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        if size_hex.is_empty() {
            return Err(HttpReadError::BadRequest);
        }
        let chunk_size =
            usize::from_str_radix(size_hex, 16).map_err(|_| HttpReadError::BadRequest)?;
        cursor = line_end + 2;

        if chunk_size == 0 {
            return Ok(decoded);
        }
        if decoded.len().saturating_add(chunk_size) > MAX_BODY_BYTES {
            return Err(HttpReadError::PayloadTooLarge);
        }

        let needed = chunk_size + 2;
        while raw.len().saturating_sub(cursor) < needed {
            fill_more(stream, &mut raw, &mut wire_bytes, &mut io_buf)?;
        }
        if &raw[cursor + chunk_size..cursor + chunk_size + 2] != b"\r\n" {
            return Err(HttpReadError::BadRequest);
        }
        decoded.extend_from_slice(&raw[cursor..cursor + chunk_size]);
        cursor += needed;

        if cursor >= 4096 {
            raw.drain(..cursor);
            cursor = 0;
        }
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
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
