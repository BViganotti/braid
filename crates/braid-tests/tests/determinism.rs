//! Deterministic output: the same grammar and input must produce byte-identical
//! structural results (timings are metadata and are excluded).

mod common;

use braid_ast::AstBuilder;
use braid_earley::{EarleyLimits, parse as earley_parse};
use braid_lalr::{build_default, parse as lalr_parse, ParseLimits};
use braid_studio::{AnalyzeOptions, Json, analyze};

fn strip_timings(value: &Json) -> Json {
    match value {
        Json::Object(items) => Json::Object(
            items
                .iter()
                .filter(|(key, _)| {
                    key != "timings" && key != "elapsed_ns" && key != "total_ms"
                })
                .map(|(key, value)| (key.clone(), strip_timings(value)))
                .collect(),
        ),
        Json::Array(items) => Json::Array(items.iter().map(strip_timings).collect()),
        other => other.clone(),
    }
}

#[test]
fn full_analysis_json_is_identical_without_timing_metadata() {
    let mut checked = 0usize;
    for case in common::all_cases().into_iter().take(12) {
        for input in case.positives.iter().take(2) {
            let first = analyze(&case.grammar, input, AnalyzeOptions::default());
            let second = analyze(&case.grammar, input, AnalyzeOptions::default());
            assert_eq!(
                strip_timings(&first.json).to_json(),
                strip_timings(&second.json).to_json(),
                "{} not deterministic for {input:?}",
                case.name
            );
            assert_eq!(first.summary.earley_accepted, second.summary.earley_accepted);
            assert_eq!(first.summary.lalr_accepted, second.summary.lalr_accepted);
            checked += 1;
        }
    }
    assert!(checked >= 20);
}

#[test]
fn lalr_tables_rebuild_identically_for_every_grammar() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        let first = build_default(&grammar).unwrap();
        let second = build_default(&grammar).unwrap();
        assert_eq!(first.states, second.states, "{} state mismatch", case.name);
        assert_eq!(first.actions, second.actions, "{} action mismatch", case.name);
        assert_eq!(first.conflicts, second.conflicts, "{} conflict mismatch", case.name);
        assert_eq!(first.stats, second.stats, "{} stats mismatch", case.name);
        let first_items: Vec<Vec<String>> = first
            .states
            .iter()
            .map(|s| s.item_strings(&grammar))
            .collect();
        let second_items: Vec<Vec<String>> = second
            .states
            .iter()
            .map(|s| s.item_strings(&grammar))
            .collect();
        assert_eq!(first_items, second_items, "{} display order mismatch", case.name);
    }
}

#[test]
fn earley_trees_stats_and_ast_json_are_stable() {
    for case in common::all_cases().into_iter().take(25) {
        let grammar = common::compile(&case);
        let input = &case.positives[0];
        let tokens = common::tokenize(&grammar, input);
        let first = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
        let second = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
        assert_eq!(first.tree, second.tree, "{} tree mismatch", case.name);
        assert_eq!(first.stats, second.stats, "{} stats mismatch", case.name);
        assert_eq!(
            first.ambiguity.ambiguous,
            second.ambiguity.ambiguous,
            "{} ambiguity mismatch",
            case.name
        );
        let builder = AstBuilder::new(&grammar);
        let ast_a = builder.build_with_tokens(&first.tree, &tokens).unwrap();
        let ast_b = builder.build_with_tokens(&second.tree, &tokens).unwrap();
        assert_eq!(ast_a.to_json(), ast_b.to_json(), "{} AST mismatch", case.name);
    }
}

#[test]
fn lalr_parse_and_conflict_order_are_stable() {
    for case in common::all_cases().into_iter().take(40) {
        let grammar = common::compile(&case);
        let table = build_default(&grammar).unwrap();
        let input = &case.positives[0];
        let tokens = common::tokenize(&grammar, input);
        let first = lalr_parse(&grammar, &table, &tokens, ParseLimits::default());
        let second = lalr_parse(&grammar, &table, &tokens, ParseLimits::default());
        assert_eq!(first.is_ok(), second.is_ok(), "{} acceptance mismatch", case.name);
        if let (Ok(a), Ok(b)) = (first, second) {
            assert_eq!(a.tree, b.tree);
            assert_eq!(a.steps, b.steps);
        }
        let summaries: Vec<String> = table
            .conflicts
            .iter()
            .map(|c| c.summary(&grammar))
            .collect();
        assert!(summaries.iter().all(|s| !s.is_empty()));
    }
}

#[test]
fn grammar_and_tokenizer_are_stable() {
    for case in common::all_cases() {
        let a = common::compile(&case);
        let b = common::compile(&case);
        assert_eq!(a.summary(), b.summary());
        assert_eq!(a.start, b.start);
        assert_eq!(a.terminals.len(), b.terminals.len());
        assert_eq!(a.productions.len(), b.productions.len());
        for input in case.positives.iter().take(1) {
            assert_eq!(a.tokenize(input).tokens, b.tokenize(input).tokens);
        }
    }
}
