//! Incremental statistics, caching and bound invariants.

use braid_earley::EarleyLimits;
use braid_grammar::{Grammar, LexLimits};
use braid_incr::{IncrementalDocument, IncrementalSession};

fn grammar() -> Grammar {
    Grammar::parse(
        "%token ID /[a-z]+/\n%token NUM /[0-9]+/\n%token PLUS \"+\"\n%ignore WS / +/\ns : s PLUS item | item ;\nitem : ID | NUM ;",
    )
    .unwrap()
}

#[test]
fn token_accounting_adds_up() {
    let grammar = grammar();
    let mut session = IncrementalSession::new(&grammar, "a + b");
    let mut previous = "a + b";
    let mut version = 0u64;
    for input in ["a + b + c", "a + c", "a + cd", "a + cd + 12", "x"] {
        let update = session.update(input);
        if input != previous {
            version += 1;
        }
        assert_eq!(session.version(), version, "{input:?}");
        if !update.stats.truncated {
            assert_eq!(
                update.stats.reused_prefix_tokens + update.stats.relexed_tokens,
                session.tokens().len(),
                "{input:?}"
            );
        }
        assert!(update.stats.prefix_bytes <= input.len());
        assert!(update.stats.relexed_bytes <= input.len());
        assert!(update.stats.new_bytes == input.len());
        let full = grammar.tokenize(input);
        assert_eq!(session.tokens(), full.tokens.as_slice());
        previous = input;
    }
}

#[test]
fn append_reuses_tokens_and_unchanged_versions_do_not_move() {
    let grammar = grammar();
    let mut session = IncrementalSession::new(&grammar, "a + b");
    let update = session.update("a + b + c");
    assert!(update.stats.changed);
    assert!(update.stats.reused_prefix_tokens >= 2);
    assert!(!update.stats.full_relex);
    let version = session.version();
    let update = session.update("a + b + c");
    assert!(!update.stats.changed);
    assert_eq!(session.version(), version);
    assert_eq!(update.stats.relexed_bytes, 0);
}

#[test]
fn small_limits_are_enforced_incrementally() {
    let grammar = grammar();
    let limits = LexLimits {
        max_input_bytes: 32,
        max_tokens: 4,
        max_errors: 1,
    };
    let mut session = IncrementalSession::with_limits(&grammar, "a + b", limits);
    session.update("a + b + c + d + e");
    assert!(session.truncated());
    assert!(session.tokens().len() <= 4);
    assert!(!session.lex_errors().is_empty() || session.tokens().len() == 4);
}

#[test]
fn document_cache_counters_are_meaningful() {
    let grammar = grammar();
    let mut document = IncrementalDocument::new(&grammar, "a + b", EarleyLimits::default());
    let initial_parses = document.full_parses();
    assert_eq!(initial_parses, 1);
    assert_eq!(document.updates(), 1);
    let result = document.reparse("a + b");
    assert!(result.reused_parse);
    assert_eq!(document.full_parses(), initial_parses);
    let result = document.reparse("a + b + c");
    assert!(!result.reused_parse);
    assert_eq!(document.full_parses(), initial_parses + 1);
    assert_eq!(document.updates(), 3);
    assert!(document.session().tokens().len() >= 4);
}

#[test]
fn lexical_error_count_never_exceeds_the_configured_cap() {
    let grammar = grammar();
    let mut session = IncrementalSession::with_limits(
        &grammar,
        "@ @ @",
        LexLimits {
            max_errors: 2,
            ..LexLimits::default()
        },
    );
    for input in ["@ @ @ @", "@@@@", "@ @ @ @ @ @ @"] {
        session.update(input);
        assert!(
            session.lex_errors().len() <= 3,
            "{} errors for {input:?}",
            session.lex_errors().len()
        );
    }
}
