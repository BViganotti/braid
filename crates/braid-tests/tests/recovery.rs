//! Error recovery must be bounded and must never fabricate a successful parse.

mod common;

use braid_ast::AstBuilder;
use braid_earley::{EarleyLimits, parse as earley_parse};
use braid_grammar::{Grammar, Span, Token};
use braid_incr::{Edit, RecoveryOptions, recover, recover_default};

fn assert_recovery_is_truthful(grammar: &Grammar, original: &[Token], case: &str) {
    let snapshot = original.to_vec();
    let result = recover(grammar, original, RecoveryOptions::default());
    assert_eq!(original, snapshot.as_slice(), "{case}: recovery mutated input");
    assert!(result.attempts <= 40, "{case}: attempts exceeded budget");
    if result.recovered {
        assert!(!result.edits.is_empty(), "{case}: recovered without edits");
        assert!(result.edits.len() <= 4, "{case}: exceeded edit budget");
        let parsed = earley_parse(grammar, &result.tokens, EarleyLimits::default())
            .unwrap_or_else(|e| panic!("{case}: reported recovery without a parse: {e}"));
        let mut indices = Vec::new();
        parsed.tree.token_indices(&mut indices);
        assert_eq!(
            indices,
            (0..result.tokens.len()).collect::<Vec<_>>(),
            "{case}: recovered tree does not cover tokens"
        );
        let ast = AstBuilder::new(grammar)
            .build_with_tokens(&parsed.tree, &result.tokens)
            .unwrap_or_else(|e| panic!("{case}: recovered AST failed: {e}"));
        assert!(braid_ast::count_nodes(&ast) >= 1);
    } else {
        assert!(result.tree.is_none(), "{case}: failed recovery retained a tree");
        assert!(
            result.diagnostics.iter().any(|d| d.code == "R020"),
            "{case}: failed recovery lacks R020"
        );
    }
}

#[test]
fn recovery_is_truthful_across_all_negative_fixtures() {
    let mut attempted = 0usize;
    let mut recovered = 0usize;
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        for input in &case.negatives {
            let lexed = grammar.tokenize(input);
            if lexed.has_errors() {
                continue;
            }
            assert_recovery_is_truthful(
                &grammar,
                &lexed.tokens,
                &format!("{} / {input:?}", case.name),
            );
            attempted += 1;
            let result = recover_default(&grammar, &lexed.tokens);
            if result.recovered {
                recovered += 1;
            }
        }
    }
    assert!(attempted >= 300, "only {attempted} negative fixtures");
    assert!(recovered > 0, "no negative fixture was recoverable");
}

#[test]
fn missing_token_is_inserted_with_a_synthetic_token() {
    let grammar = Grammar::parse(
        "%token N /[0-9]+/\n%token PLUS \"+\"\n%ignore WS / +/\ns : N PLUS N ;",
    )
    .unwrap();
    let tokens = grammar.tokenize("1 +").tokens;
    let result = recover_default(&grammar, &tokens);
    assert!(result.recovered);
    assert_eq!(result.edits.len(), 1);
    assert!(matches!(result.edits[0], Edit::Insert { .. }));
    assert!(result.tokens.iter().any(|t| t.synthetic));
    assert!(result.tree.is_some());
    assert_eq!(result.tokens.len(), 3);
}

#[test]
fn extra_token_is_deleted() {
    let grammar = Grammar::parse(
        "%token N /[0-9]+/\n%token PLUS \"+\"\n%ignore WS / +/\ns : N PLUS N ;",
    )
    .unwrap();
    let tokens = grammar.tokenize("1 + + 2").tokens;
    let result = recover_default(&grammar, &tokens);
    assert!(result.recovered);
    assert!(result.edits.iter().any(|e| matches!(e, Edit::Delete { .. })));
    assert_eq!(result.tokens.len(), 3);
    assert!(!result.diagnostics.is_empty());
}

#[test]
fn impossible_syntax_is_not_fabricated() {
    let grammar = Grammar::parse(
        "%token N /[0-9]+/\n%token PLUS \"+\"\n%ignore WS / +/\ns : N PLUS N ;",
    )
    .unwrap();
    let tokens = grammar.tokenize("+ + + + + + + +").tokens;
    let result = recover(
        &grammar,
        &tokens,
        RecoveryOptions {
            max_edits: 1,
            max_candidates: 4,
            max_attempts: 12,
            earley: EarleyLimits::default(),
        },
    );
    // With one edit and this input, no valid 3-token N PLUS N stream exists.
    assert!(!result.recovered);
    assert!(result.tree.is_none());
    assert!(result.diagnostics.iter().any(|d| d.code == "R020"));
}

#[test]
fn malformed_token_indices_are_rejected_by_the_parser() {
    let grammar = Grammar::parse("s : \"a\" ;").unwrap();
    let tokens = vec![Token::new(99, "?", Span::new(0, 1))];
    let result = recover_default(&grammar, &tokens);
    assert!(!result.recovered);
    assert!(result.tree.is_none());
    assert!(!result.diagnostics.is_empty());
}
