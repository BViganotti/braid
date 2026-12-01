//! Studio report schema and option behavior without starting the server.

use braid_studio::{AnalyzeOptions, Json, analyze};

fn get<'a>(value: &'a Json, path: &[&str]) -> &'a Json {
    let mut current = value;
    for key in path {
        current = current
            .get(key)
            .unwrap_or_else(|| panic!("missing path {path:?}"));
    }
    current
}

fn number(value: &Json) -> f64 {
    value.as_f64().unwrap_or_else(|| panic!("expected number, got {value:?}"))
}

fn boolean(value: &Json) -> bool {
    value.as_bool().unwrap_or_else(|| panic!("expected boolean, got {value:?}"))
}

#[test]
fn successful_report_has_the_documented_types() {
    let source = braid_studio::EXAMPLES
        .iter()
        .find(|e| e.id == "json")
        .unwrap();
    let report = analyze(source.grammar, source.input, AnalyzeOptions::default()).json;
    assert!(boolean(get(&report, &["ok"])));
    assert_eq!(get(&report, &["phase"]).as_str(), Some("analysis"));
    for key in ["grammar", "input", "earley", "lalr", "ast", "recovery", "timings", "summary"] {
        assert!(report.get(key).is_some(), "missing {key}");
    }
    assert!(!get(&report, &["grammar", "terminals"]).as_array().unwrap().is_empty());
    assert!(!get(&report, &["grammar", "productions"]).as_array().unwrap().is_empty());
    let tokens = get(&report, &["input", "tokens"]).as_array().unwrap();
    assert!(!tokens.is_empty());
    for token in tokens {
        for key in ["index", "terminal", "name", "text", "span", "synthetic"] {
            assert!(token.get(key).is_some(), "token missing {key}");
        }
        assert!(number(get(token, &["span", "start"])) >= 0.0);
    }
    assert!(boolean(get(&report, &["earley", "accepted"])));
    assert!(number(get(&report, &["earley", "stats", "states"])) > 0.0);
    assert!(boolean(get(&report, &["lalr", "built"])));
    assert!(boolean(get(&report, &["lalr", "clean"])));
    assert!(boolean(get(&report, &["lalr", "parse", "accepted"])));
    assert!(!get(&report, &["lalr", "states"]).as_array().unwrap().is_empty());
    assert!(boolean(get(&report, &["ast", "available"])));
    assert!(boolean(get(&report, &["ast", "round_trip"])));
    assert!(number(get(&report, &["timings", "total_ms"])) >= 0.0);
    assert!(number(get(&report, &["summary", "tokens"])) > 0.0);
}

#[test]
fn grammar_failure_report_has_no_fake_analysis() {
    let report = analyze("s : missing ;", "", AnalyzeOptions::default()).json;
    // The partial grammar is returned, but the pipeline is still marked not ok
    // and the grammar diagnostics carry the error.
    assert!(!boolean(get(&report, &["ok"])));
    assert_eq!(get(&report, &["phase"]).as_str(), Some("analysis"));
    let diagnostics = get(&report, &["grammar", "diagnostics"]).as_array().unwrap();
    assert!(diagnostics.iter().any(|d| d.get("severity").and_then(Json::as_str) == Some("error")));
}

#[test]
fn early_grammar_failure_returns_only_phase_grammar() {
    let report = analyze("%token A \"a\" ;", "", AnalyzeOptions::default()).json;
    assert!(!boolean(get(&report, &["ok"])));
    assert_eq!(get(&report, &["phase"]).as_str(), Some("grammar"));
    assert!(report.get("earley").unwrap() == &Json::Null);
    assert!(report.get("lalr").unwrap() == &Json::Null);
    assert!(report.get("ast").unwrap() == &Json::Null);
    assert!(report.get("recovery").unwrap() == &Json::Null);
}

#[test]
fn failed_parse_reports_recovery_and_expected_tokens() {
    let report = analyze(
        "%token N /[0-9]+/\n%token PLUS \"+\"\n%ignore WS / +/\ns : N PLUS N ;",
        "1 +",
        AnalyzeOptions::default(),
    )
    .json;
    assert!(!boolean(get(&report, &["earley", "accepted"])));
    let failure = get(&report, &["earley", "error", "failure"]);
    assert!(number(get(failure, &["furthest"])) >= 1.0);
    assert!(!get(failure, &["expected_terminals"]).as_array().unwrap().is_empty());
    assert!(boolean(get(&report, &["recovery", "attempted"])));
    assert!(boolean(get(&report, &["recovery", "recovered"])));
    assert!(!get(&report, &["recovery", "edits"]).as_array().unwrap().is_empty());
}

#[test]
fn recovery_can_be_disabled_and_ambiguity_is_explicit() {
    let report = analyze(
        "%token ID /[a-z]+/\n%token COMMA \",\"\n%ignore WS / +/\ns : s COMMA s | ID ;",
        "a, b, c",
        AnalyzeOptions {
            include_recovery: false,
            ..AnalyzeOptions::default()
        },
    )
    .json;
    assert!(boolean(get(&report, &["earley", "accepted"])));
    assert!(boolean(get(&report, &["earley", "ambiguity", "ambiguous"])));
    assert!(matches!(
        get(&report, &["earley", "ambiguity", "witness"]),
        Json::Object(_)
    ));
    assert!(!boolean(get(&report, &["recovery", "attempted"])));
    assert!(get(&report, &["recovery", "tree"]) == &Json::Null);
}
