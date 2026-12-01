//! Resource limits must produce structured errors, not hangs or panics.

use braid_ast::{AstBuilder, AstLimits};
use braid_earley::{EarleyError, EarleyLimits, LimitKind, parse as earley_parse};
use braid_grammar::{Grammar, LexLimits};
use braid_lalr::{TableError, TableLimits, build};
use braid_incr::{RecoveryOptions, recover_default, recover};

#[test]
fn grammar_source_and_declaration_limits_are_structured() {
    let huge = "x".repeat(1024 * 1024 + 1);
    let diagnostics = Grammar::parse(&huge).unwrap_err();
    assert!(diagnostics.iter().any(|d| d.code == "G001"));

    let mut tokens = String::new();
    for index in 0..600 {
        tokens.push_str(&format!("%token T{index} \"x{index}\"\n"));
    }
    tokens.push_str("s : T0 ;\n");
    let diagnostics = Grammar::parse(&tokens).unwrap_err();
    assert!(diagnostics.iter().any(|d| d.code == "G319"), "{diagnostics:#?}");

    let mut rules = String::new();
    for index in 0..520 {
        rules.push_str(&format!("r{index} : \"x{index}\" ;\n"));
    }
    let diagnostics = Grammar::parse(&rules).unwrap_err();
    assert!(diagnostics.iter().any(|d| d.code == "G322"), "{diagnostics:#?}");

    let deep_action = format!(
        "s : \"a\" => {} ;",
        format!("{} $1 {}", "node(\"a\", ".repeat(40), ")".repeat(40))
    );
    let diagnostics = Grammar::parse(&deep_action).unwrap_err();
    assert!(diagnostics.iter().any(|d| d.code == "G100" || d.code == "G107"));
}

#[test]
fn lexical_limits_are_reported_and_stop_scanning() {
    let grammar = Grammar::parse("%token N /[0-9]+/\n%ignore WS / +/\ns : s N | N ;").unwrap();
    let input = "1 ".repeat(10_000);
    let result = grammar.tokenize_with_limits(
        &input,
        LexLimits {
            max_input_bytes: 1024,
            max_tokens: 50,
            max_errors: 2,
        },
    );
    assert!(result.truncated);
    assert!(result.tokens.len() <= 50);
    assert!(result.errors.iter().any(|d| d.code == "L001" || d.code == "L002"));
}

#[test]
fn earley_limits_are_structured() {
    let grammar = Grammar::parse(
        "%token N /[0-9]+/\n%token PLUS \"+\"\n%ignore WS / +/\ne : e PLUS e | N ;",
    )
    .unwrap();
    let tokens = grammar.tokenize("1 + 2 + 3 + 4 + 5 + 6 + 7").tokens;
    for limits in [
        EarleyLimits {
            max_tokens: 1,
            ..EarleyLimits::default()
        },
        EarleyLimits {
            max_states: 2,
            ..EarleyLimits::default()
        },
        EarleyLimits {
            max_states_per_set: 1,
            ..EarleyLimits::default()
        },
        EarleyLimits {
            max_alternatives: 1,
            ..EarleyLimits::default()
        },
    ] {
        match earley_parse(&grammar, &tokens, limits) {
            Err(EarleyError::Limit { kind, .. }) => {
                assert!(matches!(
                    kind,
                    LimitKind::Tokens
                        | LimitKind::States
                        | LimitKind::SetStates
                        | LimitKind::Alternatives
                        | LimitKind::TreeDepth
                ));
            }
            Ok(result) => {
                // An alternative cap can still return a tree, but it must be
                // marked truncated and ambiguous rather than silently clean.
                assert!(result.ambiguity.truncated);
                assert!(result.ambiguity.ambiguous);
                assert!(result.ambiguity.note.is_some());
            }
            Err(other) => panic!("unexpected earley error: {other}"),
        }
    }
}

#[test]
fn table_limits_are_structured() {
    let grammar = Grammar::parse(
        "%token N /[0-9]+/\n%token PLUS \"+\"\n%token STAR \"*\"\n%ignore WS / +/\ne : e PLUS e | e STAR e | N ;",
    )
    .unwrap();
    let errors = [
        build(
            &grammar,
            TableLimits {
                max_canonical_states: 1,
                max_items_per_state: 2000,
                max_cells: 100_000,
            },
        )
        .unwrap_err(),
        build(
            &grammar,
            TableLimits {
                max_canonical_states: 2000,
                max_items_per_state: 1,
                max_cells: 100_000,
            },
        )
        .unwrap_err(),
        build(
            &grammar,
            TableLimits {
                max_canonical_states: 2000,
                max_items_per_state: 2000,
                max_cells: 1,
            },
        )
        .unwrap_err(),
    ];
    assert!(matches!(errors[0], TableError::TooManyStates { .. }));
    assert!(matches!(errors[1], TableError::TooManyItems { .. }));
    assert!(matches!(errors[2], TableError::TooManyCells { .. }));
}

#[test]
fn ast_and_recovery_limits_are_explicit() {
    let grammar = Grammar::parse("e : \"a\" \"b\" ;").unwrap();
    let tokens = grammar.tokenize("ab").tokens;
    let parsed = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    let ast = AstBuilder::new(&grammar).with_limits(AstLimits {
        max_nodes: 1,
        max_depth: 100,
    });
    assert!(ast.build_with_tokens(&parsed.tree, &tokens).is_err());
    let ast = AstBuilder::new(&grammar).with_limits(AstLimits {
        max_nodes: 100,
        max_depth: 0,
    });
    assert!(ast.build_with_tokens(&parsed.tree, &tokens).is_err());

    let grammar = Grammar::parse(
        "%token N /[0-9]+/\n%token PLUS \"+\"\n%ignore WS / +/\ns : N PLUS N ;",
    )
    .unwrap();
    let tokens = grammar.tokenize("1 + + 2").tokens;
    let result = recover(
        &grammar,
        &tokens,
        RecoveryOptions {
            max_edits: 0,
            max_candidates: 4,
            max_attempts: 4,
            earley: EarleyLimits::default(),
        },
    );
    assert!(!result.recovered);
    assert!(result.diagnostics.iter().any(|d| d.code == "R020"));
    let rescued = recover_default(&grammar, &tokens);
    assert!(rescued.recovered);
    assert!(!rescued.edits.is_empty());
}
