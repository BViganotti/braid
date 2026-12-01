//! JSON parser/writer properties used by the Studio protocol.

use braid_studio::Json;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() as usize) % n
    }
}

fn random_string(rng: &mut Rng) -> String {
    let alphabet = [
        'a', 'Z', '0', ' ', '\n', '\t', '"', '\\', 'é', '😀', '\u{01}', '/', ':',
    ];
    let len = rng.below(12);
    (0..len).map(|_| alphabet[rng.below(alphabet.len())]).collect()
}

fn random_json(rng: &mut Rng, depth: usize) -> Json {
    if depth == 0 {
        return match rng.below(4) {
            0 => Json::Null,
            1 => Json::Bool(rng.below(2) == 0),
            2 => Json::integer(rng.below(2000) as i64 - 1000),
            _ => Json::string(random_string(rng)),
        };
    }
    match rng.below(6) {
        0 | 1 => Json::array()
            .push(random_json(rng, depth - 1))
            .push(random_json(rng, depth - 1)),
        2 | 3 => Json::object()
            .with(random_string(rng), random_json(rng, depth - 1))
            .with(random_string(rng), random_json(rng, depth - 1)),
        _ => random_json(rng, 0),
    }
}

#[test]
fn generated_json_round_trips_through_the_parser() {
    let mut rng = Rng(0x1234_5678_9abc_def0);
    for _ in 0..500 {
        let value = random_json(&mut rng, 4);
        let text = value.to_json();
        let parsed = Json::parse(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
        assert_eq!(parsed, value, "round-trip mismatch: {text}");
        assert_eq!(parsed.to_json(), text);
    }
}

#[test]
fn escapes_and_unicode_survive() {
    let values = [
        "quote\" backslash\\ newline\n tab\t null\0 bell\u{07}",
        "é ü 😀 漢字",
        "\u{1F600}\u{1F601}",
        "control\u{01}\u{1f}",
    ];
    for text in values {
        let value = Json::string(text);
        let encoded = value.to_json();
        let decoded = Json::parse(&encoded).unwrap();
        assert_eq!(decoded.as_str(), Some(text));
    }
    let escaped = Json::parse(r#""\u00e9\uD83D\uDE00""#).unwrap();
    assert_eq!(escaped.as_str(), Some("é😀"));
}

#[test]
fn malformed_json_never_panics_and_is_rejected() {
    let alphabet = b"{}[],:\"\\/ntf0123456789.eE+- \n\t";
    let mut rng = Rng(999);
    for case in 0..1000 {
        let len = rng.below(64);
        let mut bytes = Vec::with_capacity(len);
        for _ in 0..len {
            bytes.push(alphabet[rng.below(alphabet.len())]);
        }
        let text = String::from_utf8_lossy(&bytes);
        if let Ok(value) = Json::parse(&text) {
            // If it parsed, serialization must produce valid JSON again.
            let encoded = value.to_json();
            assert!(Json::parse(&encoded).is_ok(), "case {case}: {text:?}");
        }
    }
}

#[test]
fn depth_and_size_limits_are_enforced() {
    let deep = format!("{}{}", "[".repeat(70), "]".repeat(70));
    assert!(Json::parse(&deep).is_err());
    let at_limit = format!("{}{}", "[".repeat(60), "]".repeat(60));
    assert!(Json::parse(&at_limit).is_ok());
    assert!(Json::parse_with_limits(&deep, 10, 1024).is_err());
    assert!(Json::parse_with_limits("1", 10, 1).is_ok());
    assert!(Json::parse_with_limits("12", 10, 1).is_err());
}

#[test]
fn number_rendering_is_valid_json_and_stable() {
    let values = [
        Json::integer(0),
        Json::integer(-1),
        Json::integer(42),
        Json::number(1.5),
        Json::number(1e20),
        Json::number(-0.0),
        Json::number(f64::NAN),
        Json::number(f64::INFINITY),
    ];
    for value in values {
        let text = value.to_json();
        let parsed = Json::parse(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
        assert_eq!(parsed.to_json(), text);
    }
    assert_eq!(Json::number(f64::NAN).to_json(), "null");
    assert_eq!(Json::number(42.0).to_json(), "42");
}

#[test]
fn object_order_is_insertion_order() {
    let value = Json::object()
        .with("z", Json::uint(1))
        .with("a", Json::uint(2))
        .with("m", Json::uint(3));
    assert_eq!(value.to_json(), r#"{"z":1,"a":2,"m":3}"#);
    let parsed = Json::parse(&value.to_json()).unwrap();
    assert_eq!(parsed.get("a").unwrap().as_i64(), Some(2));
    assert_eq!(parsed.get("missing"), None);
    assert!(parsed.as_array().is_none());
    assert_eq!(Json::string("x").as_str(), Some("x"));
}
