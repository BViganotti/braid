//! Minimal HTTP/1.1 request parsing and response writing.
//!
//! Braid serves only loopback clients and closes every connection. Requests are
//! bounded by header size, line size, header count and body size. Chunked
//! request bodies are not supported and are rejected explicitly.

use crate::json::{Json, percent_decode};
use std::fmt;
use std::io::{self, BufRead, Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HttpLimits {
    pub max_header_bytes: usize,
    pub max_line_bytes: usize,
    pub max_headers: usize,
    pub max_body_bytes: usize,
}

impl Default for HttpLimits {
    fn default() -> Self {
        Self {
            max_header_bytes: 64 * 1024,
            max_line_bytes: 8 * 1024,
            max_headers: 100,
            max_body_bytes: 2 * 1024 * 1024,
        }
    }
}

/// A parsed request. The body is raw bytes; route handlers decide the encoding.
#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub raw_query: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn query_value(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn body_text(&self) -> Result<&str, HttpError> {
        std::str::from_utf8(&self.body)
            .map_err(|_| HttpError::BadRequest("request body is not valid UTF-8".into()))
    }

    pub fn body_json(&self) -> Result<Json, HttpError> {
        let text = self.body_text()?;
        Json::parse(text).map_err(|e| HttpError::BadRequest(format!("invalid JSON body: {e}")))
    }

    pub fn is_api(&self) -> bool {
        self.path.starts_with("/api/")
    }
}

#[derive(Clone, Debug)]
pub enum HttpError {
    Io(String),
    BadRequest(String),
    TooLarge(String),
    Unsupported(String),
}

impl HttpError {
    pub fn status(&self) -> u16 {
        match self {
            HttpError::Io(_) => 500,
            HttpError::BadRequest(_) => 400,
            HttpError::TooLarge(_) => 413,
            HttpError::Unsupported(_) => 405,
        }
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HttpError::Io(message)
            | HttpError::BadRequest(message)
            | HttpError::TooLarge(message)
            | HttpError::Unsupported(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for HttpError {}

fn read_line<R: BufRead>(reader: &mut R, limit: usize) -> Result<Option<String>, HttpError> {
    let mut bytes = Vec::new();
    let mut limited = std::io::Read::take(&mut *reader, (limit + 1) as u64);
    limited
        .read_until(b'\n', &mut bytes)
        .map_err(|e| HttpError::Io(e.to_string()))?;
    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.len() > limit {
        return Err(HttpError::TooLarge(format!(
            "HTTP line exceeds {limit} bytes"
        )));
    }
    if bytes.ends_with(b"\n") {
        bytes.pop();
    }
    if bytes.ends_with(b"\r") {
        bytes.pop();
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| HttpError::BadRequest("HTTP header is not valid UTF-8".into()))
}

/// Reads exactly one HTTP/1.1 request.
pub fn read_request<R: BufRead>(
    reader: &mut R,
    limits: HttpLimits,
) -> Result<Request, HttpError> {
    let Some(request_line) = read_line(reader, limits.max_line_bytes)? else {
        return Err(HttpError::BadRequest("unexpected end of request".into()));
    };
    if request_line.is_empty() {
        return Err(HttpError::BadRequest("empty request line".into()));
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() != 3 {
        return Err(HttpError::BadRequest(
            "request line must be `METHOD PATH VERSION`".into(),
        ));
    }
    let method = parts[0].to_string();
    if !method
        .bytes()
        .all(|b| b.is_ascii_uppercase() || b == b'-')
        || method.is_empty()
    {
        return Err(HttpError::BadRequest("invalid HTTP method".into()));
    }
    if !matches!(parts[2], "HTTP/1.0" | "HTTP/1.1") {
        return Err(HttpError::BadRequest(
            "only HTTP/1.0 and HTTP/1.1 are supported".into(),
        ));
    }
    if !parts[1].starts_with('/') {
        return Err(HttpError::BadRequest("request target must start with `/`".into()));
    }
    let (path, raw_query) = match parts[1].split_once('?') {
        Some((path, query)) => (path.to_string(), query.to_string()),
        None => (parts[1].to_string(), String::new()),
    };
    if path.contains("..") || path.contains('\\') {
        return Err(HttpError::BadRequest("invalid path".into()));
    }
    let mut query = Vec::new();
    if !raw_query.is_empty() {
        for pair in raw_query.split('&').take(64) {
            let (key, value) = match pair.split_once('=') {
                Some((key, value)) => (percent_decode(key), percent_decode(value)),
                None => (percent_decode(pair), String::new()),
            };
            query.push((key, value));
        }
    }

    let mut headers = Vec::new();
    let mut header_bytes = request_line.len();
    loop {
        let Some(line) = read_line(reader, limits.max_line_bytes)? else {
            return Err(HttpError::BadRequest("unexpected end of headers".into()));
        };
        header_bytes = header_bytes.saturating_add(line.len() + 2);
        if header_bytes > limits.max_header_bytes {
            return Err(HttpError::TooLarge(format!(
                "HTTP headers exceed {} bytes",
                limits.max_header_bytes
            )));
        }
        if line.is_empty() {
            break;
        }
        if headers.len() >= limits.max_headers {
            return Err(HttpError::TooLarge(format!(
                "more than {} headers",
                limits.max_headers
            )));
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(HttpError::BadRequest("malformed header".into()));
        };
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() {
            return Err(HttpError::BadRequest("empty header name".into()));
        }
        headers.push((name, value.trim().to_string()));
    }

    let mut body = Vec::new();
    if let Some((_, transfer)) = headers
        .iter()
        .find(|(name, _)| name == "transfer-encoding")
    {
        if !transfer.eq_ignore_ascii_case("identity") {
            return Err(HttpError::BadRequest(
                "chunked or encoded request bodies are not supported".into(),
            ));
        }
    }
    if let Some((_, length)) = headers.iter().find(|(name, _)| name == "content-length") {
        let length: usize = length
            .parse()
            .map_err(|_| HttpError::BadRequest("invalid Content-Length".into()))?;
        if length > limits.max_body_bytes {
            return Err(HttpError::TooLarge(format!(
                "request body exceeds {} bytes",
                limits.max_body_bytes
            )));
        }
        body.resize(length, 0);
        reader
            .read_exact(&mut body)
            .map_err(|e| HttpError::BadRequest(format!("incomplete request body: {e}")))?;
    }

    Ok(Request {
        method,
        path,
        raw_query,
        query,
        headers,
        body,
    })
}

/// A response ready to be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn new(status: u16, content_type: &str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: vec![("content-type".to_string(), content_type.to_string())],
            body: body.into(),
        }
    }

    pub fn json(value: &Json) -> Self {
        Self::new(200, "application/json; charset=utf-8", value.to_json())
    }

    pub fn json_status(status: u16, value: &Json) -> Self {
        Self::new(
            status,
            "application/json; charset=utf-8",
            value.to_json(),
        )
    }

    pub fn text(status: u16, text: impl Into<String>) -> Self {
        Self::new(status, "text/plain; charset=utf-8", text.into())
    }

    pub fn error(status: u16, message: &str) -> Self {
        let body = Json::object()
            .with("ok", Json::Bool(false))
            .with("error", Json::string(message));
        Self::json_status(status, &body)
    }

    pub fn html(body: impl Into<String>) -> Self {
        Self::new(200, "text/html; charset=utf-8", body.into())
    }

    pub fn javascript(body: impl Into<String>) -> Self {
        Self::new(
            200,
            "application/javascript; charset=utf-8",
            body.into(),
        )
    }

    pub fn css(body: impl Into<String>) -> Self {
        Self::new(200, "text/css; charset=utf-8", body.into())
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    pub fn status_reason(status: u16) -> &'static str {
        match status {
            200 => "OK",
            204 => "No Content",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            413 => "Payload Too Large",
            500 => "Internal Server Error",
            _ => "Unknown",
        }
    }

    /// Writes the status line, headers and body. `include_body` is false for
    /// HEAD responses.
    pub fn write_to<W: Write>(&self, out: &mut W, include_body: bool) -> io::Result<()> {
        let mut headers = self.headers.clone();
        headers.push((
            "content-length".to_string(),
            self.body.len().to_string(),
        ));
        headers.push(("connection".to_string(), "close".to_string()));
        headers.push(("cache-control".to_string(), "no-store".to_string()));
        headers.push(("x-content-type-options".to_string(), "nosniff".to_string()));
        headers.push(("referrer-policy".to_string(), "no-referrer".to_string()));
        headers.push((
            "content-security-policy".to_string(),
            "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'"
                .to_string(),
        ));
        write!(
            out,
            "HTTP/1.1 {} {}\r\n",
            self.status,
            Self::status_reason(self.status)
        )?;
        for (name, value) in &headers {
            write!(out, "{name}: {value}\r\n")?;
        }
        write!(out, "\r\n")?;
        if include_body {
            out.write_all(&self.body)?;
        }
        out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn parse(raw: &str) -> Result<Request, HttpError> {
        let mut cursor = Cursor::new(raw.as_bytes());
        read_request(&mut cursor, HttpLimits::default())
    }

    #[test]
    fn parses_get_with_query_and_headers() {
        let req = parse("GET /api/analyze?token=abc%20d&x=1 HTTP/1.1\r\nHost: localhost\r\nX-Test: y\r\n\r\n").unwrap();
        assert_eq!(req.method, "GET");
        assert_eq!(req.path, "/api/analyze");
        assert_eq!(req.query_value("token"), Some("abc d"));
        assert_eq!(req.query_value("x"), Some("1"));
        assert_eq!(req.header("x-test"), Some("y"));
        assert!(req.is_api());
        assert!(req.body.is_empty());
    }

    #[test]
    fn parses_post_body() {
        let raw = "POST /api/analyze HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: 7\r\n\r\n{\"a\":1}";
        let req = parse(raw).unwrap();
        assert_eq!(req.body_text().unwrap(), "{\"a\":1}");
        assert_eq!(req.body_json().unwrap().get("a").unwrap().as_i64(), Some(1));
    }

    #[test]
    fn rejects_malformed_requests() {
        let bad = [
            "",
            "GET /\r\n\r\n",
            "GET  HTTP/1.1\r\n\r\n",
            "get / HTTP/1.1\r\n\r\n",
            "GET http://x/ HTTP/1.1\r\n\r\n",
            "GET /../etc HTTP/1.1\r\n\r\n",
            "GET / HTTP/2\r\n\r\n",
            "GET / HTTP/1.1\r\nBadHeader\r\n\r\n",
            "GET / HTTP/1.1\r\n: x\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: nope\r\n\r\n",
            "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: 5\r\n\r\nabc",
        ];
        for raw in bad {
            assert!(parse(raw).is_err(), "{raw:?} should fail");
        }
    }

    #[test]
    fn limits_are_enforced() {
        let limits = HttpLimits {
            max_header_bytes: 20,
            max_line_bytes: 30,
            max_headers: 2,
            max_body_bytes: 3,
        };
        let mut cursor = Cursor::new(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n".to_vec());
        assert!(read_request(&mut cursor, limits).is_err());

        let mut cursor = Cursor::new(b"POST / HTTP/1.1\r\nContent-Length: 10\r\n\r\n0123456789".to_vec());
        assert!(matches!(
            read_request(&mut cursor, limits),
            Err(HttpError::TooLarge(_))
        ));

        let mut cursor = Cursor::new(b"GET / HTTP/1.1\r\nA: 1\r\nB: 2\r\nC: 3\r\n\r\n".to_vec());
        assert!(read_request(
            &mut cursor,
            HttpLimits {
                max_headers: 2,
                ..HttpLimits::default()
            }
        )
        .is_err());
    }

    #[test]
    fn responses_have_security_headers_and_length() {
        let response = Response::json(&Json::object().with("ok", Json::Bool(true)));
        let mut out = Vec::new();
        response.write_to(&mut out, true).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("content-type: application/json"));
        assert!(text.contains("x-content-type-options: nosniff"));
        assert!(text.contains("content-security-policy"));
        assert!(text.contains("content-length: 11"));
        assert!(text.ends_with("{\"ok\":true}"));
        let mut head = Vec::new();
        response.write_to(&mut head, false).unwrap();
        assert!(!String::from_utf8(head).unwrap().ends_with("{\"ok\":true}"));
    }

    #[test]
    fn error_responses_are_json() {
        let response = Response::error(404, "missing");
        assert_eq!(response.status, 404);
        let json = Json::parse(&String::from_utf8(response.body).unwrap()).unwrap();
        assert_eq!(json.get("ok").unwrap().as_bool(), Some(false));
        assert_eq!(Response::status_reason(401), "Unauthorized");
        assert_eq!(Response::status_reason(999), "Unknown");
    }

    #[test]
    fn header_lookup_is_case_insensitive() {
        let req = parse("GET / HTTP/1.1\r\nX-Braid-Token: abc\r\n\r\n").unwrap();
        assert_eq!(req.header("x-braid-token"), Some("abc"));
        assert_eq!(req.header("missing"), None);
    }
}
