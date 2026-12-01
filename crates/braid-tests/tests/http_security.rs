//! HTTP parsing and Studio security boundaries.

use braid_studio::http::{HttpError, HttpLimits, read_request};
use braid_studio::{Json, ServerConfig, StudioServer, http_get, http_post};
use std::io::{Cursor, Read, Write};

fn parse(raw: &[u8]) -> Result<braid_studio::http::Request, HttpError> {
    let mut cursor = Cursor::new(raw);
    read_request(&mut cursor, HttpLimits::default())
}

#[test]
fn request_target_validation_rejects_traversal_and_absolute_urls() {
    for target in [
        "/../etc/passwd",
        "/a/../../b",
        "http://example.com/",
        "/a\\b",
    ] {
        let raw = format!("GET {target} HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(parse(raw.as_bytes()).is_err(), "{target} should fail");
    }
    assert!(parse(b"GET /a//b?x=1 HTTP/1.1\r\nHost: x\r\n\r\n").is_ok());
    assert!(parse(b"GET /a%2e%2e/b HTTP/1.1\r\nHost: x\r\n\r\n").is_ok());
    // The path itself is not percent-decoded; only query values are.
}

#[test]
fn header_and_body_limits_are_hard() {
    let limits = HttpLimits {
        max_header_bytes: 80,
        max_line_bytes: 40,
        max_headers: 2,
        max_body_bytes: 4,
    };
    let mut cursor = Cursor::new(b"GET / HTTP/1.1\r\nHost: x\r\nA: 1\r\nB: 2\r\nC: 3\r\n\r\n".to_vec());
    assert!(matches!(
        read_request(&mut cursor, limits),
        Err(HttpError::TooLarge(_))
    ));
    let mut cursor = Cursor::new(b"POST / HTTP/1.1\r\nContent-Length: 5\r\n\r\nhello".to_vec());
    assert!(matches!(
        read_request(&mut cursor, limits),
        Err(HttpError::TooLarge(_))
    ));
    let mut cursor = Cursor::new(b"GET / HTTP/1.1\r\nX: ".to_vec());
    assert!(read_request(&mut cursor, limits).is_err());
}

#[test]
fn unsupported_and_malformed_requests_are_rejected() {
    assert!(parse(b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n").is_err());
    assert!(parse(b"POST / HTTP/1.1\r\nContent-Length: nope\r\n\r\n").is_err());
    assert!(parse(b"GET / HTTP/1.1\r\nBadHeader\r\n\r\n").is_err());
    assert!(parse(b"GET / HTTP/1.1\r\nX: \xff\r\n\r\n").is_err());
    assert!(parse(b"\xffGET / HTTP/1.1\r\n\r\n").is_err());
    assert!(parse(b"GET / HTTP/2.0\r\n\r\n").is_err());
    assert!(parse(b"G3T / HTTP/1.1\r\n\r\n").is_err());
    assert!(parse(b"GET / HTTP/1.1\r\nX-Test: ok\r\n\r\n").is_ok());
}

#[test]
fn oversized_body_is_rejected_by_the_server_without_reading_it_all() {
    let server = StudioServer::start(ServerConfig {
        port: 0,
        token: Some("security-test-token".to_string()),
        http: HttpLimits {
            max_body_bytes: 64,
            ..HttpLimits::default()
        },
        ..ServerConfig::default()
    })
    .unwrap();
    let mut stream = std::net::TcpStream::connect(server.addr()).unwrap();
    stream
        .write_all(
            b"POST /api/analyze HTTP/1.1\r\nHost: x\r\nContent-Length: 1000000\r\nX-Braid-Token: security-test-token\r\n\r\n",
        )
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.contains("413 Payload Too Large"), "{response}");
    assert!(!response.contains("security-test-token"));
}

#[test]
fn auth_does_not_leak_and_static_assets_are_public() {
    let server = StudioServer::start(ServerConfig {
        port: 0,
        token: Some("security-test-token".to_string()),
        ..ServerConfig::default()
    })
    .unwrap();
    assert!(server.addr().ip().is_loopback());
    let denied = http_get(server.addr(), "/api/examples", None).unwrap();
    assert!(denied.contains("401 Unauthorized"));
    assert!(!denied.contains("security-test-token"));
    let root = http_get(server.addr(), "/", None).unwrap();
    assert!(root.contains("200 OK"));
    assert!(!root.contains("access-control-allow-origin"));
    assert!(root.contains("content-security-policy"));
    let wrong = http_get(server.addr(), "/api/health", None).unwrap();
    assert!(wrong.contains("200 OK"));
    let invalid = http_post(
        server.addr(),
        "/api/analyze",
        "wrong",
        &Json::object().with("grammar", Json::string("s : \"a\" ;")).with("input", Json::string("a")),
    )
    .unwrap();
    assert!(invalid.contains("401 Unauthorized"));
    assert!(!invalid.contains("security-test-token"));
}

#[test]
fn method_errors_and_missing_fields_are_json() {
    let server = StudioServer::start(ServerConfig {
        port: 0,
        token: Some("security-test-token".to_string()),
        ..ServerConfig::default()
    })
    .unwrap();
    let mut stream = std::net::TcpStream::connect(server.addr()).unwrap();
    stream
        .write_all(b"OPTIONS /api/analyze HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.contains("405 Method Not Allowed"));
    assert!(response.contains("application/json"));

    let missing = http_post(
        server.addr(),
        "/api/analyze",
        "security-test-token",
        &Json::object().with("grammar", Json::string("s : \"a\" ;")),
    )
    .unwrap();
    assert!(missing.contains("400 Bad Request"));
    let body = missing.split("\r\n\r\n").nth(1).unwrap();
    let json = Json::parse(body).unwrap();
    assert_eq!(json.get("ok").unwrap().as_bool(), Some(false));
}
