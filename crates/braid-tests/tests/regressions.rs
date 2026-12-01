//! Regression tests for bugs found by the local gates.

use braid_earley::{EarleyLimits, parse as earley_parse};
use braid_grammar::{Grammar, LexLimits};
use braid_incr::IncrementalSession;
use braid_studio::http::{HttpLimits, read_request};
use std::io::Cursor;

#[test]
fn incomplete_http_headers_are_rejected_not_treated_as_blank() {
    let mut cursor = Cursor::new(b"GET / HTTP/1.1\r\nX-Test: value".to_vec());
    assert!(read_request(&mut cursor, HttpLimits::default()).is_err());
    let mut cursor = Cursor::new(b"GET / HTTP/1.1\r\n\r\n".to_vec());
    assert!(read_request(&mut cursor, HttpLimits::default()).is_ok());
}

#[test]
fn incremental_lexical_errors_are_capped_after_merging() {
    let grammar = Grammar::parse("%token ID /[a-z]+/\n%ignore WS / +/\ns : s ID | ID ;").unwrap();
    let limits = LexLimits {
        max_errors: 3,
        ..LexLimits::default()
    };
    let mut session = IncrementalSession::with_limits(&grammar, "@", limits);
    for input in ["@ @", "@ @ @", "@ @ @ @", "a @ b @ c @"] {
        session.update(input);
        assert!(
            session.lex_errors().len() <= 4,
            "too many errors for {input:?}: {}",
            session.lex_errors().len()
        );
        let full = grammar.tokenize_with_limits(input, limits);
        assert_eq!(session.lex_errors().len(), full.errors.len(), "{input:?}");
    }
}

#[test]
fn earley_branch_spans_do_not_include_trailing_ignored_space() {
    let grammar = Grammar::parse("%token A \"a\"\n%ignore WS / +/\ns : x ;\nx : A ;").unwrap();
    let tokens = grammar.tokenize("a   ").tokens;
    let result = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    assert_eq!(result.tree.span(), braid_grammar::Span::new(0, 1));
}

#[test]
fn skipped_derivations_force_an_ambiguous_report() {
    let grammar = Grammar::parse("s : s | \"a\" ;").unwrap();
    let tokens = grammar.tokenize("a").tokens;
    let result = earley_parse(
        &grammar,
        &tokens,
        EarleyLimits {
            max_alternatives: 1,
            ..EarleyLimits::default()
        },
    )
    .unwrap();
    assert!(result.ambiguity.ambiguous);
    assert!(result.ambiguity.truncated);
    assert!(result.ambiguity.note.is_some());
}
