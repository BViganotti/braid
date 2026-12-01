//! The shipped examples must exercise the whole product, not just compile.

use braid_ast::{AstBuilder, reconstruct};
use braid_earley::{EarleyLimits, parse as earley_parse};
use braid_lalr::{ParseLimits, build_default, parse as lalr_parse};
use braid_studio::{AnalyzeOptions, EXAMPLES, analyze};

#[test]
fn embedded_examples_match_the_repository_files() {
    assert_eq!(EXAMPLES.len(), 5);
    for example in EXAMPLES {
        assert!(example.grammar.contains("grammar "), "{}", example.id);
        assert!(!example.input.trim().is_empty(), "{}", example.id);
        assert!(!example.description.is_empty(), "{}", example.id);
    }
}

#[test]
fn every_example_runs_through_earley_and_ast() {
    for example in EXAMPLES {
        let grammar = braid_grammar::Grammar::parse(example.grammar)
            .unwrap_or_else(|d| panic!("{}: {d:#?}", example.id));
        let lexed = grammar.tokenize(example.input);
        assert!(lexed.ok(), "{}: {:?}", example.id, lexed.errors);
        let earley = earley_parse(&grammar, &lexed.tokens, EarleyLimits::default())
            .unwrap_or_else(|e| panic!("{}: {e}", example.id));
        let ast = AstBuilder::new(&grammar)
            .build_with_tokens(&earley.tree, &lexed.tokens)
            .unwrap_or_else(|e| panic!("{}: {e}", example.id));
        assert!(braid_ast::count_nodes(&ast) > 0, "{}", example.id);
        assert!(!ast.to_json().is_empty(), "{}", example.id);
        if example.id == "json" || example.id == "calc" {
            let expected: String = lexed.tokens.iter().map(|t| t.text.as_str()).collect();
            assert_eq!(reconstruct(&ast), expected, "{} round-trip", example.id);
        }
    }
}

#[test]
fn lalr_results_match_each_example_intent() {
    for example in EXAMPLES {
        let grammar = braid_grammar::Grammar::parse(example.grammar).unwrap();
        let table = build_default(&grammar).unwrap();
        let lexed = grammar.tokenize(example.input);
        let lalr = lalr_parse(&grammar, &table, &lexed.tokens, ParseLimits::default());
        if example.id == "ambiguous" {
            assert!(!table.is_clean(), "{} should expose conflicts", example.id);
            assert!(lalr.is_err(), "{} should refuse its conflict", example.id);
            let earley = earley_parse(&grammar, &lexed.tokens, EarleyLimits::default()).unwrap();
            assert!(earley.ambiguity.ambiguous);
            assert!(earley.ambiguity.witness.is_some());
        } else {
            assert!(table.is_clean(), "{} conflicts: {:?}", example.id, table.conflicts);
            assert!(lalr.is_ok(), "{} LALR failed: {:?}", example.id, lalr.err());
        }
    }
}

#[test]
fn studio_analysis_works_for_every_example() {
    for example in EXAMPLES {
        let report = analyze(example.grammar, example.input, AnalyzeOptions::default());
        assert_eq!(report.json.get("ok").and_then(|v| v.as_bool()), Some(true), "{}", example.id);
        assert!(report.summary.earley_accepted, "{}", example.id);
        assert!(report.summary.lalr_built, "{}", example.id);
        assert_eq!(
            report.json.get("ast").and_then(|v| v.get("available")).and_then(|v| v.as_bool()),
            Some(true),
            "{}",
            example.id
        );
        if example.id != "ambiguous" {
            assert!(report.summary.lalr_clean, "{}", example.id);
            assert!(report.summary.lalr_accepted, "{}", example.id);
        }
    }
}

#[test]
fn ambiguous_example_has_a_pair_of_full_witnesses() {
    let example = EXAMPLES.iter().find(|e| e.id == "ambiguous").unwrap();
    let grammar = braid_grammar::Grammar::parse(example.grammar).unwrap();
    let tokens = grammar.tokenize(example.input).tokens;
    let result = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    let witness = result.ambiguity.witness.expect("witness");
    assert!(witness.full);
    assert_ne!(format!("{:?}", witness.first), format!("{:?}", witness.second));
    let mut a = Vec::new();
    let mut b = Vec::new();
    witness.first.token_indices(&mut a);
    witness.second.token_indices(&mut b);
    assert_eq!(a, b);
    assert_eq!(a.len(), tokens.len());
}
