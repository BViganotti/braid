//! The 100-grammar conformance suite: compile, tokenize, accept, reject.

mod common;

use braid_earley::{EarleyLimits, accepts, parse};

#[test]
fn suite_contains_exactly_one_hundred_cases() {
    let cases = common::all_cases();
    assert_eq!(cases.len(), 100);
    let mut names = std::collections::BTreeSet::new();
    for case in &cases {
        assert!(names.insert(case.name.clone()), "duplicate case {}", case.name);
        assert!(!case.positives.is_empty(), "{} has no positives", case.name);
        assert!(!case.negatives.is_empty(), "{} has no negatives", case.name);
    }
}

#[test]
fn every_grammar_compiles_without_errors() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        assert!(grammar.production_count() > 0, "{}", case.name);
        assert!(
            grammar.reachable_nonterminals().iter().all(|r| *r),
            "{} has unreachable nonterminals",
            case.name
        );
    }
}

#[test]
fn every_positive_input_is_accepted_and_preserves_tokens() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        for input in &case.positives {
            let tokens = common::tokenize(&grammar, input);
            let result = parse(&grammar, &tokens, EarleyLimits::default())
                .unwrap_or_else(|e| panic!("{} rejected {input:?}: {e}", case.name));
            assert_eq!(
                common::tree_token_text(&result.tree, &tokens),
                tokens.iter().map(|t| t.text.as_str()).collect::<String>(),
                "{} token order changed for {input:?}",
                case.name
            );
            assert!(accepts(&grammar, &tokens, EarleyLimits::default()).unwrap());
        }
    }
}

#[test]
fn every_negative_input_is_rejected() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        for input in &case.negatives {
            let result = grammar.tokenize(input);
            if result.has_errors() || result.truncated {
                continue;
            }
            assert!(
                !accepts(&grammar, &result.tokens, EarleyLimits::default()).unwrap(),
                "{} accepted negative input {input:?}",
                case.name
            );
        }
    }
}

#[test]
fn suite_covers_all_five_families() {
    let cases = common::all_cases();
    let count = |prefix: &str| cases.iter().filter(|c| c.name.starts_with(prefix)).count();
    assert_eq!(count("layered-"), 40);
    assert_eq!(count("precedence-"), 20);
    assert_eq!(count("list-"), 20);
    assert_eq!(count("record-"), 10);
    assert_eq!(count("statement-"), 10);
}
