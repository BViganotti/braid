//! Earley forest and ambiguity report invariants.

mod common;

use braid_earley::{EarleyError, EarleyLimits, LimitKind, parse};

#[test]
fn stats_and_reports_are_consistent_across_the_suite() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        for input in case.positives.iter().take(2) {
            let tokens = common::tokenize(&grammar, input);
            let result = parse(&grammar, &tokens, EarleyLimits::default())
                .unwrap_or_else(|e| panic!("{} {input:?}: {e}", case.name));
            assert_eq!(
                result.stats.ambiguous_nodes,
                result.ambiguity.ambiguous_nodes,
                "{}",
                case.name
            );
            assert!(result.stats.states >= 1);
            assert!(result.stats.sets >= 1);
            assert!(result.stats.max_set_states <= result.stats.states);
            assert!(result.stats.derivations >= 1);
            assert!(result.stats.completion_spans >= 1);
            if result.ambiguity.ambiguous {
                assert!(
                    result.ambiguity.witness.is_some()
                        || result.ambiguity.truncated
                        || result.ambiguity.note.is_some(),
                    "{} ambiguity has no explanation",
                    case.name
                );
            } else {
                assert!(result.ambiguity.witness.is_none());
            }
            if let Some(witness) = &result.ambiguity.witness {
                assert_ne!(format!("{:?}", witness.first), format!("{:?}", witness.second));
                assert_eq!(witness.first.span(), witness.second.span());
            }
        }
    }
}

#[test]
fn every_positive_parse_covers_the_whole_token_stream() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        for input in &case.positives {
            let tokens = common::tokenize(&grammar, input);
            let result = parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
            let mut indices = Vec::new();
            result.tree.token_indices(&mut indices);
            assert_eq!(indices, (0..tokens.len()).collect::<Vec<_>>());
            assert_eq!(result.tree.span().start, tokens[0].span.start);
            assert_eq!(
                result.tree.span().end,
                tokens.last().unwrap().span.end
            );
        }
    }
}

#[test]
fn failures_are_never_returned_with_a_tree() {
    let grammar = common::compile(&common::all_cases()[0]);
    let tokens = grammar.tokenize("+ +").tokens;
    match parse(&grammar, &tokens, EarleyLimits::default()) {
        Err(EarleyError::NoParse(info)) => {
            assert!(info.furthest <= tokens.len());
            assert!(info.expected_terminals.iter().all(|t| *t < grammar.terminals.len()));
        }
        other => panic!("expected NoParse, got {other:?}"),
    }
}

#[test]
fn cycle_and_alternative_limits_are_honest() {
    let grammar = braid_grammar::Grammar::parse("s : s | \"a\" ;").unwrap();
    let tokens = grammar.tokenize("a").tokens;
    let result = parse(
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

    let grammar = braid_grammar::Grammar::parse("s : \"a\" ;").unwrap();
    match parse(
        &grammar,
        &tokens,
        EarleyLimits {
            max_states: 0,
            ..EarleyLimits::default()
        },
    ) {
        Err(EarleyError::Limit { kind, .. }) => {
            assert!(matches!(kind, LimitKind::States | LimitKind::SetStates));
        }
        other => panic!("expected state limit, got {other:?}"),
    }
}
