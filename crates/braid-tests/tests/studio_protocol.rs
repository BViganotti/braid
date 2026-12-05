//! Headless Studio protocol contract.

use braid_studio::{EXAMPLES, Json, ServerConfig, StudioServer, http_get, http_post};
use std::thread;

fn body_of(response: &str) -> Json {
    let body = response.split("\r\n\r\n").nth(1).unwrap_or("");
    Json::parse(body).unwrap_or(Json::Null)
}

fn start() -> StudioServer {
    StudioServer::start(ServerConfig {
        port: 0,
        token: None,
        ..ServerConfig::default()
    })
    .expect("server")
}

#[test]
fn studio_serves_assets_and_security_headers() {
    let server = start();
    let root = http_get(server.addr(), "/", None).unwrap();
    assert!(root.contains("200 OK"));
    assert!(root.contains("content-security-policy"));
    assert!(root.contains("x-content-type-options: nosniff"));
    assert!(root.contains("Braid"));
    let js = http_get(server.addr(), "/app.js", None).unwrap();
    assert!(js.contains("application/javascript"));
    assert!(js.contains("api/analyze"));
    let css = http_get(server.addr(), "/style.css", None).unwrap();
    assert!(css.contains("text/css"));
    let health = http_get(server.addr(), "/api/health", None).unwrap();
    let health = body_of(&health);
    assert_eq!(health.get("ok").unwrap().as_bool(), Some(true));
    assert_eq!(health.get("name").unwrap().as_str(), Some("Braid"));
}

#[test]
fn examples_endpoint_matches_embedded_examples() {
    let server = start();
    let path = format!("/api/examples?token={}", server.token());
    let response = http_get(server.addr(), &path, None).unwrap();
    let json = body_of(&response);
    let examples = json.get("examples").unwrap().as_array().unwrap();
    assert_eq!(examples.len(), EXAMPLES.len());
    for (remote, local) in examples.iter().zip(EXAMPLES) {
        assert_eq!(remote.get("id").unwrap().as_str(), Some(local.id));
        assert_eq!(remote.get("grammar").unwrap().as_str(), Some(local.grammar));
        assert_eq!(remote.get("input").unwrap().as_str(), Some(local.input));
    }
}

#[test]
fn analyze_endpoint_exposes_the_documented_report_shape() {
    let server = start();
    for example in EXAMPLES {
        let body = Json::object()
            .with("grammar", Json::string(example.grammar))
            .with("input", Json::string(example.input));
        let response = http_post(server.addr(), "/api/analyze", server.token(), &body).unwrap();
        assert!(response.contains("200 OK"), "{}", example.id);
        let report = body_of(&response);
        for key in [
            "ok",
            "grammar",
            "input",
            "earley",
            "lalr",
            "ast",
            "recovery",
            "timings",
            "summary",
        ] {
            assert!(report.get(key).is_some(), "{} missing {key}", example.id);
        }
        assert_eq!(report.get("ok").unwrap().as_bool(), Some(true), "{}", example.id);
        assert_eq!(
            report
                .get("summary")
                .unwrap()
                .get("earley_accepted")
                .unwrap()
                .as_bool(),
            Some(true)
        );
        let tokens = report
            .get("input")
            .unwrap()
            .get("tokens")
            .unwrap()
            .as_array()
            .unwrap();
        assert!(!tokens.is_empty());
    }
}

#[test]
fn malformed_requests_and_auth_are_rejected() {
    let server = start();
    let no_token = http_get(server.addr(), "/api/examples", None).unwrap();
    assert!(no_token.contains("401 Unauthorized"));
    let bad_token = http_get(server.addr(), "/api/examples?token=nope", None).unwrap();
    assert!(bad_token.contains("401 Unauthorized"));

    let bad_body = "{bad";
    let bad_json = format!(
        "POST /api/analyze HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nX-Braid-Token: {}\r\n\r\n{}",
        bad_body.len(),
        server.token(),
        bad_body
    );
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(server.addr()).unwrap();
    stream.write_all(bad_json.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.contains("400 Bad Request"));
}

#[test]
fn incremental_endpoint_verifies_and_reports_stats() {
    let server = start();
    let example = EXAMPLES.iter().find(|e| e.id == "json").unwrap();
    let edited = example.input.replace("\"braid\"", "\"braid2\"");
    let body = Json::object()
        .with("grammar", Json::string(example.grammar))
        .with("previous_input", Json::string(example.input))
        .with("input", Json::string(edited.clone()));
    let response = http_post(server.addr(), "/api/incremental", server.token(), &body).unwrap();
    let json = body_of(&response);
    assert_eq!(json.get("ok").unwrap().as_bool(), Some(true));
    assert_eq!(json.get("matches_full").unwrap().as_bool(), Some(true));
    assert!(json.get("stats").unwrap().get("prefix_bytes").is_some());
    let analyzed = Json::object()
        .with("grammar", Json::string(example.grammar))
        .with("input", Json::string(edited));
    let response = http_post(server.addr(), "/api/analyze", server.token(), &analyzed).unwrap();
    assert_eq!(body_of(&response).get("ok").unwrap().as_bool(), Some(true));
}

#[test]
fn concurrent_analysis_requests_are_isolated() {
    let server = start();
    let addr = server.addr();
    let token = server.token().to_string();
    let mut handles = Vec::new();
    for worker in 0..4 {
        let token = token.clone();
        handles.push(thread::spawn(move || {
            let example = &EXAMPLES[worker % EXAMPLES.len()];
            for _ in 0..6 {
                let body = Json::object()
                    .with("grammar", Json::string(example.grammar))
                    .with("input", Json::string(example.input));
                let response =
                    http_post(addr, "/api/analyze", &token, &body).unwrap();
                assert!(response.contains("200 OK"));
                let report = body_of(&response);
                assert_eq!(report.get("ok").unwrap().as_bool(), Some(true));
            }
        }));
    }
    for handle in handles {
        handle.join().expect("worker");
    }
}

#[test]
fn sse_endpoint_requires_auth_and_sends_hello() {
    use std::io::{Read, Write};
    let server = start();
    let denied = http_get(server.addr(), "/api/events", None).unwrap();
    assert!(denied.contains("401 Unauthorized"));
    let mut stream = std::net::TcpStream::connect(server.addr()).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    let request = format!(
        "GET /api/events?token={} HTTP/1.1\r\nHost: x\r\n\r\n",
        server.token()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut all = Vec::new();
    let mut buffer = [0u8; 512];
    for _ in 0..8 {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                all.extend_from_slice(&buffer[..n]);
                if String::from_utf8_lossy(&all).contains("event: hello") {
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
