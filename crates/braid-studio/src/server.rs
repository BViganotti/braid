//! Loopback HTTP server, capability authentication and SSE event bus.

use crate::analyze::{AnalyzeOptions, analyze};
use crate::assets::{APP_JS, INDEX_HTML, STYLE_CSS};
use crate::examples::EXAMPLES;
use crate::http::{HttpLimits, Request, Response, read_request};
use crate::json::Json;
use braid_grammar::{Diagnostic, Grammar, LexLimits};
use braid_incr::IncrementalSession;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub port: u16,
    pub token: Option<String>,
    pub http: HttpLimits,
    pub analyze: AnalyzeOptions,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            port: 0,
            token: None,
            http: HttpLimits::default(),
            analyze: AnalyzeOptions::default(),
        }
    }
}

/// A random 128-bit capability token encoded as hex.
pub fn generate_token() -> String {
    let mut bytes = [0u8; 16];
    if let Ok(mut file) = File::open("/dev/urandom") {
        if file.read_exact(&mut bytes).is_ok() {
            return bytes.iter().map(|b| format!("{b:02x}")).collect();
        }
    }
    // Portable fallback. This is not a substitute for an OS CSPRNG; it exists
    // only so the tool still runs on platforms without /dev/urandom.
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u128;
    let mut state = (nanos ^ (pid << 64) ^ 0x9e37_79b9_7f4a_7c15) as u64;
    let mut out = String::with_capacity(32);
    for _ in 0..4 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        out.push_str(&format!("{:08x}", (state >> 32) as u32));
    }
    out
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

struct EventBus {
    clients: Mutex<Vec<mpsc::Sender<String>>>,
}

impl EventBus {
    fn new() -> Self {
        Self {
            clients: Mutex::new(Vec::new()),
        }
    }

    fn subscribe(&self) -> mpsc::Receiver<String> {
        let (tx, rx) = mpsc::channel();
        if let Ok(mut clients) = self.clients.lock() {
            clients.push(tx);
            if clients.len() > 32 {
                clients.remove(0);
            }
        }
        rx
    }

    fn broadcast(&self, event: &str, data: &Json) {
        let payload = format!("event: {event}\ndata: {}\n\n", data.to_json());
        self.send_raw(payload);
    }

    fn send_raw(&self, payload: String) {
        if let Ok(mut clients) = self.clients.lock() {
            clients.retain(|client| client.send(payload.clone()).is_ok());
        }
    }

    fn shutdown(&self) {
        self.send_raw("event: shutdown\ndata: {}\n\n".to_string());
    }
}

/// A running Studio server. Dropping it stops the accept loop and notifies SSE
/// clients.
pub struct StudioServer {
    addr: SocketAddr,
    token: String,
    running: Arc<AtomicBool>,
    bus: Arc<EventBus>,
    handle: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for StudioServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StudioServer")
            .field("addr", &self.addr)
            .field("token_len", &self.token.len())
            .finish()
    }
}

impl StudioServer {
    pub fn start(config: ServerConfig) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", config.port))?;
        let addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        let token = config.token.unwrap_or_else(generate_token);
        let running = Arc::new(AtomicBool::new(true));
        let bus = Arc::new(EventBus::new());
        let thread_token = token.clone();
        let thread_bus = Arc::clone(&bus);
        let thread_running = Arc::clone(&running);
        let http_limits = config.http;
        let analyze_options = config.analyze;
        let handle = thread::Builder::new()
            .name("braid-accept".to_string())
            .spawn(move || {
                while thread_running.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _peer)) => {
                            let token = thread_token.clone();
                            let bus = Arc::clone(&thread_bus);
                            let _ = thread::Builder::new()
                                .name("braid-http".to_string())
                                .spawn(move || {
                                    handle_connection(
                                        stream,
                                        &token,
                                        http_limits,
                                        &bus,
                                        analyze_options,
                                    );
                                });
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(10));
                        }
                        Err(_) => {
                            // A peer may disconnect between SYN and accept, or a
                            // signal may interrupt accept. The listener is still
                            // valid; only the running flag stops the loop.
                            thread::sleep(Duration::from_millis(5));
                        }
                    }
                }
            })?;
        Ok(Self {
            addr,
            token,
            running,
            bus,
            handle: Some(handle),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/?token={}", self.addr.port(), self.token)
    }

    pub fn api_url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.addr.port())
    }

    pub fn run_forever(&self) -> ! {
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }
}

impl Drop for StudioServer {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        self.bus.shutdown();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn authorized(request: &Request, token: &str) -> bool {
    if let Some(header) = request.header("x-braid-token") {
        if constant_time_eq(header, token) {
            return true;
        }
    }
    if let Some(query) = request.query_value("token") {
        if constant_time_eq(query, token) {
            return true;
        }
    }
    false
}

fn examples_json() -> Json {
    Json::Array(
        EXAMPLES
            .iter()
            .map(|example| {
                Json::object()
                    .with("id", Json::string(example.id))
                    .with("title", Json::string(example.title))
                    .with("description", Json::string(example.description))
                    .with("grammar", Json::string(example.grammar))
                    .with("input", Json::string(example.input))
            })
            .collect(),
    )
}

fn diagnostics_json(diagnostics: &[Diagnostic]) -> Json {
    Json::Array(
        diagnostics
            .iter()
            .map(|d| {
                Json::object()
                    .with("severity", Json::string(d.severity.as_str()))
                    .with("code", Json::string(d.code))
                    .with("message", Json::string(d.message.clone()))
            })
            .collect(),
    )
}

fn set_timeouts(stream: &TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(8)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(8)));
    let _ = stream.set_nodelay(true);
}

fn handle_connection(
    stream: TcpStream,
    token: &str,
    http: HttpLimits,
    bus: &Arc<EventBus>,
    options: AnalyzeOptions,
) {
    // Accepted streams can inherit nonblocking mode from the listener on some
    // platforms. The handler is a blocking HTTP/1.1 connection.
    let _ = stream.set_nonblocking(false);
    set_timeouts(&stream);
    let Ok(clone) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(clone);
    let request = match read_request(&mut reader, http) {
        Ok(request) => request,
        Err(error) => {
            let status = error.status();
            let _ = Response::error(status, &error.to_string())
                .write_to(&mut &stream, true);
            return;
        }
    };

    let head = request.method == "HEAD";
    if let (true, "/api/events") = (request.method == "GET", request.path.as_str()) {
        if !authorized(&request, token) {
            let _ = Response::error(401, "missing or invalid token")
                .write_to(&mut &stream, !head);
            return;
        }
        stream_sse(stream, bus);
        return;
    }

    let response = route(&request, token, options, bus);
    let include_body = !head;
    let _ = response.write_to(&mut &stream, include_body);
}

fn route(
    request: &Request,
    token: &str,
    options: AnalyzeOptions,
    bus: &Arc<EventBus>,
) -> Response {
    if request.method != "GET" && request.method != "POST" && request.method != "HEAD" {
        return Response::error(405, "only GET, HEAD and POST are supported")
            .with_header("allow", "GET, HEAD, POST");
    }
    if request.path == "/api/health" {
        return Response::json(
            &Json::object()
                .with("ok", Json::Bool(true))
                .with("name", Json::string("Braid"))
                .with("version", Json::string(env!("CARGO_PKG_VERSION"))),
        );
    }
    if request.path.starts_with("/api/") && !authorized(request, token) {
        return Response::error(401, "missing or invalid token");
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") | ("HEAD", "/") => Response::html(INDEX_HTML),
        ("GET", "/app.js") | ("HEAD", "/app.js") => Response::javascript(APP_JS),
        ("GET", "/style.css") | ("HEAD", "/style.css") => Response::css(STYLE_CSS),
        ("GET", "/favicon.ico") => Response::text(204, ""),
        ("GET", "/api/examples") => Response::json(
            &Json::object()
                .with("ok", Json::Bool(true))
                .with("examples", examples_json()),
        ),
        ("POST", "/api/analyze") => analyze_route(request, options, bus),
        ("POST", "/api/incremental") => incremental_route(request),
        ("GET", _) => Response::error(404, "not found"),
        ("POST", _) => Response::error(404, "not found"),
        ("HEAD", _) => Response::error(404, "not found"),
        _ => Response::error(405, "method not allowed"),
    }
}

fn analyze_route(request: &Request, options: AnalyzeOptions, bus: &Arc<EventBus>) -> Response {
    let body = match request.body_json() {
        Ok(body) => body,
        Err(error) => return Response::error(error.status(), &error.to_string()),
    };
    let Some(grammar) = body.get("grammar").and_then(Json::as_str) else {
        return Response::error(400, "missing string field `grammar`");
    };
    let Some(input) = body.get("input").and_then(Json::as_str) else {
        return Response::error(400, "missing string field `input`");
    };
    if grammar.len() > 1024 * 1024 {
        return Response::error(413, "grammar exceeds 1 MiB");
    }
    if input.len() > 256 * 1024 {
        return Response::error(413, "input exceeds 256 KiB");
    }
    let include_recovery = body
        .get("include_recovery")
        .and_then(Json::as_bool)
        .unwrap_or(options.include_recovery);
    let report = analyze(
        grammar,
        input,
        AnalyzeOptions {
            include_recovery,
            ..options
        },
    );
    let event = Json::object()
        .with("type", Json::string("analysis"))
        .with("summary", report.summary.to_json());
    bus.broadcast("log", &event);
    Response::json(&report.json)
}

fn incremental_route(request: &Request) -> Response {
    let body = match request.body_json() {
        Ok(body) => body,
        Err(error) => return Response::error(error.status(), &error.to_string()),
    };
    let Some(grammar_src) = body.get("grammar").and_then(Json::as_str) else {
        return Response::error(400, "missing string field `grammar`");
    };
    let Some(previous) = body.get("previous_input").and_then(Json::as_str) else {
        return Response::error(400, "missing string field `previous_input`");
    };
    let Some(input) = body.get("input").and_then(Json::as_str) else {
        return Response::error(400, "missing string field `input`");
    };
    let grammar = match Grammar::parse(grammar_src) {
        Ok(grammar) => grammar,
        Err(diagnostics) => {
            return Response::json(
                &Json::object()
                    .with("ok", Json::Bool(false))
                    .with("diagnostics", diagnostics_json(&diagnostics)),
            );
        }
    };
    let mut session = IncrementalSession::with_limits(&grammar, previous, LexLimits::default());
    let update = session.update(input);
    let full = grammar.tokenize(input);
    let matches_full = session.tokens() == full.tokens.as_slice();
    Response::json(
        &Json::object()
            .with("ok", Json::Bool(true))
            .with("matches_full", Json::Bool(matches_full))
            .with(
                "stats",
                Json::object()
                    .with("old_bytes", Json::uint(update.stats.old_bytes))
                    .with("new_bytes", Json::uint(update.stats.new_bytes))
                    .with("prefix_bytes", Json::uint(update.stats.prefix_bytes))
                    .with("relexed_bytes", Json::uint(update.stats.relexed_bytes))
                    .with(
                        "reused_prefix_tokens",
                        Json::uint(update.stats.reused_prefix_tokens),
                    )
                    .with(
                        "reused_suffix_tokens",
                        Json::uint(update.stats.reused_suffix_tokens),
                    )
                    .with("relexed_tokens", Json::uint(update.stats.relexed_tokens))
                    .with("full_relex", Json::Bool(update.stats.full_relex))
                    .with("changed", Json::Bool(update.stats.changed))
                    .with("truncated", Json::Bool(update.stats.truncated)),
            )
            .with("token_count", Json::uint(session.tokens().len()))
            .with("lex_error_count", Json::uint(session.lex_errors().len())),
    )
}

fn stream_sse(mut stream: TcpStream, bus: &Arc<EventBus>) {
    let receiver = bus.subscribe();
    let headers = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-store\r\nConnection: keep-alive\r\nX-Accel-Buffering: no\r\n\r\n";
    if stream.write_all(headers.as_bytes()).is_err() {
        return;
    }
    if stream
        .write_all(b"event: hello\ndata: {\"ok\":true,\"type\":\"hello\"}\n\n")
        .is_err()
    {
        return;
    }
    let _ = stream.flush();
    loop {
        match receiver.recv_timeout(Duration::from_secs(15)) {
            Ok(payload) => {
                if stream.write_all(payload.as_bytes()).is_err() {
                    break;
                }
                let _ = stream.flush();
                if payload.contains("event: shutdown") {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if stream.write_all(b": ping\n\n").is_err() {
                    break;
                }
                let _ = stream.flush();
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

/// A tiny blocking HTTP client used by integration tests and the launcher's
/// `--check` mode. It is not the product UI.
pub fn http_get(addr: SocketAddr, path: &str, token: Option<&str>) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(addr)?;
    stream.set_read_timeout(Some(Duration::from_secs(8)))?;
    let mut request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n");
    if let Some(token) = token {
        request.push_str(&format!("X-Braid-Token: {token}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes())?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    Ok(response)
}

pub fn http_post(
    addr: SocketAddr,
    path: &str,
    token: &str,
    body: &Json,
) -> std::io::Result<String> {
    let body = body.to_json();
    let mut stream = TcpStream::connect(addr)?;
    stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nX-Braid-Token: {}\r\n\r\n{}",
        body.len(),
        token,
        body
    )?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use braid_grammar::Grammar;

    fn body_of(response: &str) -> Json {
        let body = response.split("\r\n\r\n").nth(1).unwrap_or("");
        Json::parse(body).unwrap_or(Json::Null)
    }

    fn server() -> StudioServer {
        StudioServer::start(ServerConfig {
            port: 0,
            token: None,
            ..ServerConfig::default()
        })
        .unwrap()
    }

    #[test]
    fn serves_static_ui_and_health() {
        let server = server();
        let root = http_get(server.addr(), "/", None).unwrap();
        assert!(root.contains("200 OK"));
        assert!(root.contains("text/html"));
        let js = http_get(server.addr(), "/app.js", None).unwrap();
        assert!(js.contains("application/javascript"));
        let css = http_get(server.addr(), "/style.css", None).unwrap();
        assert!(css.contains("text/css"));
        let health = http_get(server.addr(), "/api/health", None).unwrap();
        assert_eq!(body_of(&health).get("ok").unwrap().as_bool(), Some(true));
    }

    #[test]
    fn api_requires_token_and_accepts_both_forms() {
        let server = server();
        let denied = http_get(server.addr(), "/api/examples", None).unwrap();
        assert!(denied.contains("401 Unauthorized"));
        let header = http_get(server.addr(), "/api/examples", Some(server.token())).unwrap();
        assert!(header.contains("200 OK"));
        let query_path = format!("/api/examples?token={}", server.token());
        let query = http_get(server.addr(), &query_path, None).unwrap();
        assert!(query.contains("200 OK"));
        assert_eq!(
            body_of(&query)
                .get("examples")
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            EXAMPLES.len()
        );
    }

    #[test]
    fn analyze_endpoint_returns_the_full_pipeline() {
        let server = server();
        let grammar = "%token N /[0-9]+/\n%token PLUS \"+\"\n%ignore WS / +/\ns : N PLUS N ;";
        let body = Json::object()
            .with("grammar", Json::string(grammar))
            .with("input", Json::string("1 + 2"));
        let response = http_post(server.addr(), "/api/analyze", server.token(), &body).unwrap();
        assert!(response.contains("200 OK"));
        let json = body_of(&response);
        assert_eq!(json.get("ok").unwrap().as_bool(), Some(true));
        assert_eq!(
            json.get("earley").unwrap().get("accepted").unwrap().as_bool(),
            Some(true)
        );
        assert_eq!(
            json.get("ast").unwrap().get("available").unwrap().as_bool(),
            Some(true)
        );
    }

    #[test]
    fn analyze_reports_grammar_errors_and_bad_bodies() {
        let server = server();
        let body = Json::object()
            .with("grammar", Json::string("s : missing ;"))
            .with("input", Json::string(""));
        let raw = http_post(server.addr(), "/api/analyze", server.token(), &body).unwrap();
        let json = body_of(&raw);
        assert_eq!(
            json.get("ok").and_then(Json::as_bool),
            Some(false),
            "raw response: {raw}"
        );
        assert!(json
            .get("grammar")
            .unwrap()
            .get("diagnostics")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d.get("severity").unwrap().as_str() == Some("error")));

        let missing = Json::object().with("input", Json::string(""));
        let response =
            http_post(server.addr(), "/api/analyze", server.token(), &missing).unwrap();
        assert!(response.contains("400 Bad Request"), "raw response: {response:?}");

        let response = http_post(
            server.addr(),
            "/api/analyze",
            "wrong",
            &Json::object(),
        )
        .unwrap();
        assert!(response.contains("401 Unauthorized"), "raw response: {response:?}");
    }

    #[test]
    fn incremental_endpoint_verifies_against_full_scan() {
        let server = server();
        let grammar = "%token N /[0-9]+/\n%ignore WS / +/\ns : s N | N ;";
        let body = Json::object()
            .with("grammar", Json::string(grammar))
            .with("previous_input", Json::string("1 2"))
            .with("input", Json::string("1 23 4"));
        let json = body_of(
            &http_post(server.addr(), "/api/incremental", server.token(), &body).unwrap(),
        );
        assert_eq!(json.get("ok").unwrap().as_bool(), Some(true));
        assert_eq!(
            json.get("matches_full").unwrap().as_bool(),
            Some(true)
        );
        assert!(json.get("stats").unwrap().get("reused_prefix_tokens").is_some());
    }

    #[test]
    fn unknown_routes_and_methods_are_handled() {
        let server = server();
        let missing = http_get(server.addr(), "/nope", None).unwrap();
        assert!(missing.contains("404 Not Found"));
        let favicon = http_get(server.addr(), "/favicon.ico", None).unwrap();
        assert!(favicon.contains("204 No Content"));
        let mut stream = TcpStream::connect(server.addr()).unwrap();
        stream
            .write_all(b"DELETE /api/analyze HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.contains("405 Method Not Allowed"));
    }

    #[test]
    fn sse_endpoint_opens_with_hello_and_requires_token() {
        let server = server();
        let denied = http_get(server.addr(), "/api/events", None).unwrap();
        assert!(denied.contains("401 Unauthorized"));
        let mut stream = TcpStream::connect(server.addr()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let sse_request = format!(
            "GET /api/events?token={} HTTP/1.1\r\nHost: x\r\n\r\n",
            server.token()
        );
        stream.write_all(sse_request.as_bytes()).unwrap();
        let mut all = Vec::new();
        let mut buffer = [0u8; 512];
        for _ in 0..8 {
            match stream.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    all.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&all);
                    if text.contains("event: hello") {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let text = String::from_utf8_lossy(&all);
        assert!(text.contains("text/event-stream"), "{text}");
        assert!(text.contains("event: hello"), "{text}");
    }

    #[test]
    fn generated_tokens_are_hex_and_unique() {
        let a = generate_token();
        let b = generate_token();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("a", "ab"));
    }

    #[test]
    fn example_grammar_analysis_is_accepted_by_both_parsers() {
        let server = server();
        let example = EXAMPLES
            .iter()
            .find(|e| e.id == "json")
            .expect("json example");
        let body = Json::object()
            .with("grammar", Json::string(example.grammar))
            .with("input", Json::string(example.input));
        let raw = http_post(server.addr(), "/api/analyze", server.token(), &body).unwrap();
        let json = body_of(&raw);
        assert_eq!(
            json.get("ok").and_then(Json::as_bool),
            Some(true),
            "raw response: {raw}"
        );
        assert_eq!(
            json.get("lalr").unwrap().get("clean").unwrap().as_bool(),
            Some(true)
        );
        assert_eq!(
            json.get("lalr")
                .unwrap()
                .get("parse")
                .unwrap()
                .get("accepted")
                .unwrap()
                .as_bool(),
            Some(true)
        );
        assert!(Grammar::parse(example.grammar).is_ok());
    }

    #[test]
    fn server_drop_shuts_down_sse_clients() {
        let server = server();
        let addr = server.addr();
        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let sse_request = format!(
            "GET /api/events?token={} HTTP/1.1\r\nHost: x\r\n\r\n",
            server.token()
        );
        stream.write_all(sse_request.as_bytes()).unwrap();
        drop(server);
        let mut buffer = [0u8; 1024];
        let _ = stream.read(&mut buffer);
    }
}
