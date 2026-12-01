//! A small, strict JSON implementation.
//!
//! Braid owns its JSON to keep the workspace dependency-free. The parser is
//! bounded by input size and nesting depth; the writer is deterministic and
//! preserves object insertion order.

use std::fmt;

/// JSON value with deterministic object ordering.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    pub message: String,
    /// Character offset into the input.
    pub offset: usize,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at character {}", self.message, self.offset)
    }
}

impl std::error::Error for JsonError {}

impl Json {
    pub fn parse(input: &str) -> Result<Json, JsonError> {
        Self::parse_with_limits(input, 64, 2 * 1024 * 1024)
    }

    pub fn parse_with_limits(
        input: &str,
        max_depth: usize,
        max_bytes: usize,
    ) -> Result<Json, JsonError> {
        if input.len() > max_bytes {
            return Err(JsonError {
                message: format!("JSON exceeds {max_bytes} bytes"),
                offset: 0,
            });
        }
        let mut parser = Parser {
            chars: input.chars().collect(),
            pos: 0,
            max_depth,
        };
        parser.skip_ws();
        let value = parser.value(0)?;
        parser.skip_ws();
        if parser.pos != parser.chars.len() {
            return Err(parser.error("trailing characters after JSON value"));
        }
        Ok(value)
    }

    pub fn object() -> Self {
        Json::Object(Vec::new())
    }

    pub fn array() -> Self {
        Json::Array(Vec::new())
    }

    pub fn string(text: impl Into<String>) -> Self {
        Json::String(text.into())
    }

    pub fn integer(value: i64) -> Self {
        Json::Number(value as f64)
    }

    pub fn uint(value: usize) -> Self {
        Json::Number(value as f64)
    }

    pub fn number(value: f64) -> Self {
        if value.is_finite() {
            Json::Number(value)
        } else {
            Json::Null
        }
    }

    pub fn bool(value: bool) -> Self {
        Json::Bool(value)
    }

    pub fn with(mut self, key: impl Into<String>, value: Json) -> Self {
        if let Json::Object(items) = &mut self {
            items.push((key.into(), value));
        }
        self
    }

    pub fn push(mut self, value: Json) -> Self {
        if let Json::Array(items) = &mut self {
            items.push(value);
        }
        self
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(items) => items
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Number(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        self.as_f64().and_then(|v| {
            if v.is_finite() && v >= i64::MIN as f64 && v <= i64::MAX as f64 {
                Some(v as i64)
            } else {
                None
            }
        })
    }

    pub fn as_usize(&self) -> Option<usize> {
        self.as_i64().and_then(|v| if v >= 0 { Some(v as usize) } else { None })
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn to_json(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }
}

impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_json())
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    max_depth: usize,
}

impl Parser {
    fn error(&self, message: impl Into<String>) -> JsonError {
        JsonError {
            message: message.into(),
            offset: self.pos,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek();
        if ch.is_some() {
            self.pos += 1;
        }
        ch
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\n' | '\r' | '\t')) {
            self.pos += 1;
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, JsonError> {
        if depth > self.max_depth {
            return Err(self.error(format!("JSON nesting exceeds {}", self.max_depth)));
        }
        self.skip_ws();
        match self.peek() {
            Some('n') => self.keyword("null", Json::Null),
            Some('t') => self.keyword("true", Json::Bool(true)),
            Some('f') => self.keyword("false", Json::Bool(false)),
            Some('"') => Ok(Json::String(self.string()?)),
            Some('[') => self.array(depth + 1),
            Some('{') => self.object(depth + 1),
            Some('-' | '0'..='9') => self.number(),
            Some(other) => Err(self.error(format!("unexpected character `{other}`"))),
            None => Err(self.error("unexpected end of JSON")),
        }
    }

    fn keyword(&mut self, word: &str, value: Json) -> Result<Json, JsonError> {
        for expected in word.chars() {
            if self.bump() != Some(expected) {
                return Err(self.error(format!("expected `{word}`")));
            }
        }
        Ok(value)
    }

    fn string(&mut self) -> Result<String, JsonError> {
        if self.bump() != Some('"') {
            return Err(self.error("expected a string"));
        }
        let mut out = String::new();
        loop {
            match self.bump() {
                Some('"') => return Ok(out),
                Some('\\') => match self.bump() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('/') => out.push('/'),
                    Some('b') => out.push('\u{08}'),
                    Some('f') => out.push('\u{0c}'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let first = self.hex4()?;
                        let scalar = if (0xD800..=0xDBFF).contains(&first) {
                            if self.bump() != Some('\\') || self.bump() != Some('u') {
                                return Err(self.error(
                                    "high surrogate must be followed by a low surrogate",
                                ));
                            }
                            let second = self.hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&second) {
                                return Err(self.error("invalid low surrogate"));
                            }
                            0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
                        } else if (0xDC00..=0xDFFF).contains(&first) {
                            return Err(self.error("lone low surrogate"));
                        } else {
                            first
                        };
                        let Some(ch) = char::from_u32(scalar) else {
                            return Err(self.error("invalid Unicode scalar"));
                        };
                        out.push(ch);
                    }
                    Some(other) => {
                        return Err(self.error(format!("invalid string escape `\\{other}`")))
                    }
                    None => return Err(self.error("unterminated string escape")),
                },
                Some(ch) if (ch as u32) < 0x20 => {
                    return Err(self.error("unescaped control character in string"))
                }
                Some(ch) => out.push(ch),
                None => return Err(self.error("unterminated string")),
            }
            if out.len() > 1024 * 1024 {
                return Err(self.error("JSON string exceeds 1 MiB"));
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, JsonError> {
        let mut value = 0u32;
        for _ in 0..4 {
            let Some(ch) = self.bump() else {
                return Err(self.error("unterminated Unicode escape"));
            };
            let Some(digit) = ch.to_digit(16) else {
                return Err(self.error("expected a hex digit in Unicode escape"));
            };
            value = value * 16 + digit;
        }
        Ok(value)
    }

    fn number(&mut self) -> Result<Json, JsonError> {
        let start = self.pos;
        if self.peek() == Some('-') {
            self.bump();
        }
        match self.peek() {
            Some('0') => {
                self.bump();
                if matches!(self.peek(), Some('0'..='9')) {
                    return Err(self.error("leading zero in number"));
                }
            }
            Some('1'..='9') => {
                while matches!(self.peek(), Some('0'..='9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(self.error("expected a digit")),
        }
        if self.peek() == Some('.') {
            self.bump();
            if !matches!(self.peek(), Some('0'..='9')) {
                return Err(self.error("expected a digit after decimal point"));
            }
            while matches!(self.peek(), Some('0'..='9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            self.bump();
            if matches!(self.peek(), Some('+' | '-')) {
                self.bump();
            }
            if !matches!(self.peek(), Some('0'..='9')) {
                return Err(self.error("expected an exponent digit"));
            }
            while matches!(self.peek(), Some('0'..='9')) {
                self.pos += 1;
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        let value: f64 = text
            .parse()
            .map_err(|_| self.error("number is not representable"))?;
        if !value.is_finite() {
            return Err(self.error("number is infinite"));
        }
        Ok(Json::Number(value))
    }

    fn array(&mut self, depth: usize) -> Result<Json, JsonError> {
        self.bump();
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(']') {
            self.bump();
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value(depth)?);
            self.skip_ws();
            match self.bump() {
                Some(',') => {
                    self.skip_ws();
                }
                Some(']') => return Ok(Json::Array(items)),
                _ => return Err(self.error("expected `,` or `]` in array")),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, JsonError> {
        self.bump();
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.bump();
            return Ok(Json::Object(items));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some('"') {
                return Err(self.error("expected a string object key"));
            }
            let key = self.string()?;
            self.skip_ws();
            if self.bump() != Some(':') {
                return Err(self.error("expected `:` after object key"));
            }
            let value = self.value(depth)?;
            items.push((key, value));
            self.skip_ws();
            match self.bump() {
                Some(',') => {
                    self.skip_ws();
                }
                Some('}') => return Ok(Json::Object(items)),
                _ => return Err(self.error("expected `,` or `}` in object")),
            }
        }
    }
}

impl Json {
    fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(true) => out.push_str("true"),
            Json::Bool(false) => out.push_str("false"),
            Json::Number(value) => {
                if !value.is_finite() {
                    out.push_str("null");
                } else if *value == 0.0 {
                    out.push('0');
                } else if value.fract() == 0.0 && value.abs() < 1e15 {
                    out.push_str(&format!("{value:.0}"));
                } else {
                    out.push_str(&format!("{value}"));
                }
            }
            Json::String(text) => write_string(text, out),
            Json::Array(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            Json::Object(items) => {
                out.push('{');
                for (index, (key, value)) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    write_string(key, out);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            ch if (ch as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

/// Percent-decodes a URL query component. Invalid escapes are preserved.
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_primitives_and_containers() {
        let j = Json::parse(r#"{"a":1,"b":[true,false,null,"x"],"c":{"d":-2.5e3}}"#).unwrap();
        assert_eq!(j.get("a").unwrap().as_i64(), Some(1));
        assert_eq!(j.get("b").unwrap().as_array().unwrap().len(), 4);
        assert_eq!(j.get("c").unwrap().get("d").unwrap().as_f64(), Some(-2500.0));
        assert_eq!(j.get("b").unwrap().as_array().unwrap()[2], Json::Null);
    }

    #[test]
    fn serializes_deterministically_and_round_trips() {
        let source = r#"{"z":1,"a":[null,true,"q\"\\\n"],"n":0.25}"#;
        let j = Json::parse(source).unwrap();
        let text = j.to_json();
        assert_eq!(text, j.to_json());
        assert_eq!(Json::parse(&text).unwrap(), j);
        assert!(text.contains("\\\""));
        assert!(text.contains("\\n"));
    }

    #[test]
    fn builders_preserve_order() {
        let j = Json::object()
            .with("b", Json::uint(2))
            .with("a", Json::string("x"));
        assert_eq!(j.to_json(), r#"{"b":2,"a":"x"}"#);
        assert_eq!(Json::array().push(Json::Null).push(Json::Bool(true)).to_json(), "[null,true]");
        assert_eq!(Json::number(f64::NAN), Json::Null);
        assert_eq!(Json::integer(-3).as_i64(), Some(-3));
    }

    #[test]
    fn unicode_escapes_and_surrogates() {
        let j = Json::parse(r#""\u00e9\uD83D\uDE00""#).unwrap();
        assert_eq!(j.as_str(), Some("é😀"));
        assert!(Json::parse(r#""\uD800""#).is_err());
        assert!(Json::parse(r#""\uDC00""#).is_err());
        assert!(Json::parse(r#""\uD800\u0041""#).is_err());
    }

    #[test]
    fn limits_and_malformed_inputs_are_errors() {
        let bad = [
            "", "{", "[1,]", "{\"a\"}", "{\"a\":}", "01", "1.", "1e", "-", "tru",
            "\"abc", "\"\\q\"", "{} x", "[1 2]", "{,}", "{\"a\":1,}", "\"\\u12\"",
            "\"\\uZZZZ\"", "\"a\nb\"", "NaN", "Infinity",
        ];
        for source in bad {
            assert!(Json::parse(source).is_err(), "{source:?} should fail");
        }
        let deep = format!("{}{}", "[".repeat(70), "]".repeat(70));
        assert!(Json::parse(&deep).is_err());
        let big = "x".repeat(2 * 1024 * 1024 + 1);
        assert!(Json::parse(&big).is_err());
    }

    #[test]
    fn percent_encoding_decodes_safely() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("a%ZZb"), "a%ZZb");
        assert_eq!(percent_decode("%C3%A9"), "é");
        assert_eq!(percent_decode("%"), "%");
    }

    #[test]
    fn numbers_keep_integer_rendering() {
        assert_eq!(Json::Number(42.0).to_json(), "42");
        assert_eq!(Json::Number(-0.0).to_json(), "0");
        assert_eq!(Json::Number(1.5).to_json(), "1.5");
        assert_eq!(Json::Number(1e20).to_json(), "100000000000000000000");
    }
}
