//! LALR parser behavior under normal and adversarial token streams.

mod common;

use braid_ast::AstBuilder;
use braid_lalr::{LalrError, ParseLimits, build_default, parse};

#[test]
fn accepted_trees_cover_tokens_and_ast_builds() {
    let mut checked = 0usize;
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        let table = build_default(&grammar).unwrap();
        if !table.is_clean() {
            continue;
        }
        for input in &case.positives {
            let tokens = common::tokenize(&grammar, input);
            let result = parse(&grammar, &table, &tokens, ParseLimits::default())
                .unwrap_or_else(|e| panic!("{} {input:?}: {}", case.name, e.describe(&grammar)));
            assert!(result.steps > 0);
            assert_eq!(result.shifts + result.reductions + 1, result.steps);
            let mut indices = Vec::new();
            result.tree.token_indices(&mut indices);
            assert_eq!(indices, (0..tokens.len()).collect::<Vec<_>>());
            let ast = AstBuilder::new(&grammar)
                .build_with_tokens(&result.tree, &tokens)
                .unwrap();
            assert!(braid_ast::count_nodes(&ast) >= 1);
            checked += 1;
        }
    }
    assert!(checked >= 300, "only {checked} LALR parses checked");
}

#[test]
fn random_terminal_streams_never_panic() {
    let grammar = common::compile(&common::all_cases()[0]);
    let table = build_default(&grammar).unwrap();
    let mut state = 0x1234_5678u64;
    for case in 0..500 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let len = (state as usize) % 8;
        let tokens: Vec<braid_grammar::Token> = (0..len)
            .map(|index| {
                let terminal = ((state as usize) >> (index % 16)) % grammar.terminals.len();
                braid_grammar::Token::new(
                    terminal,
                    grammar.terminal_name(terminal),
                    braid_grammar::Span::new(index, index + 1),
                )
            })
            .collect();
        match parse(&grammar, &table, &tokens, ParseLimits::small()) {
            Ok(_) | Err(LalrError::Unexpected { .. }) | Err(LalrError::Limit { .. }) => {}
            Err(other) => panic!("case {case}: unexpected error {other:?}"),
        }
    }
}

#[test]
fn step_limit_and_invalid_tokens_are_structured() {
    let grammar = common::compile(&common::all_cases()[0]);
    let table = build_default(&grammar).unwrap();
    let tokens = grammar.tokenize("1 + 2 * 3 + 4").tokens;
    let error = parse(
        &grammar,
        &table,
        &tokens,
        ParseLimits {
            max_steps: 1,
            ..ParseLimits::default()
        },
    )
    .unwrap_err();
    assert!(matches!(error, LalrError::Limit { .. }));
    let invalid = vec![braid_grammar::Token::new(
        grammar.terminals.len() + 5,
        "?",
        braid_grammar::Span::new(0, 1),
    )];
    assert!(matches!(
        parse(&grammar, &table, &invalid, ParseLimits::default()),
        Err(LalrError::InvalidToken { .. })
    ));
}

#[test]
fn empty_input_and_expected_sets_are_reported() {
    let grammar = braid_grammar::Grammar::parse("s : | \"a\" ;").unwrap();
    let table = build_default(&grammar).unwrap();
    let result = parse(&grammar, &table, &[], ParseLimits::default()).unwrap();
    let mut indices = Vec::new();
    result.tree.token_indices(&mut indices);
    assert!(indices.is_empty());

    let grammar = common::compile(&common::all_cases()[0]);
    let table = build_default(&grammar).unwrap();
    let tokens = grammar.tokenize("+").tokens;
    let error = parse(&grammar, &table, &tokens, ParseLimits::default()).unwrap_err();
    assert!(!error.expected_terminals().is_empty());
    assert!(!error.describe(&grammar).is_empty());
}
