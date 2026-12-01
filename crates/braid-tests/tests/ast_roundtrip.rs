//! AST construction, JSON serialization and token round-trip properties.

mod common;

use braid_ast::{AstBuilder, count_nodes, depth, leaf_count, reconstruct};
use braid_earley::{EarleyLimits, parse};
use braid_studio::Json;

#[test]
fn ast_reconstructs_every_significant_token_in_order() {
    let mut checked = 0usize;
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        for input in &case.positives {
            let tokens = common::tokenize(&grammar, input);
            let parsed = parse(&grammar, &tokens, EarleyLimits::default())
                .unwrap_or_else(|e| panic!("{}: {e}", case.name));
            let ast = AstBuilder::new(&grammar)
                .build_with_tokens(&parsed.tree, &tokens)
                .unwrap_or_else(|e| panic!("{}: {e}", case.name));
            let expected: String = tokens.iter().map(|t| t.text.as_str()).collect();
            assert_eq!(
                reconstruct(&ast),
                expected,
                "{} round-trip failed for {input:?}",
                case.name
            );
            assert_eq!(
                leaf_count(&ast),
                tokens.len(),
                "{} lost leaves for {input:?}",
                case.name
            );
            assert!(count_nodes(&ast) >= 1);
            assert!(depth(&ast) >= 1);
            assert_eq!(ast.span.start, tokens[0].span.start);
            assert_eq!(ast.span.end, tokens.last().unwrap().span.end);
            checked += 1;
        }
    }
    assert!(checked >= 350, "only {checked} ASTs checked");
}

#[test]
fn ast_json_round_trips_through_the_studio_parser() {
    let mut checked = 0usize;
    for case in common::all_cases().into_iter().take(50) {
        let grammar = common::compile(&case);
        for input in &case.positives {
            let tokens = common::tokenize(&grammar, input);
            let parsed = parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
            let ast = AstBuilder::new(&grammar)
                .build_with_tokens(&parsed.tree, &tokens)
                .unwrap();
            let json = ast.to_json();
            assert_eq!(json, ast.to_json(), "{} JSON not deterministic", case.name);
            let parsed_json = Json::parse(&json)
                .unwrap_or_else(|e| panic!("{} emitted invalid JSON: {e}", case.name));
            let reserialized = parsed_json.to_json();
            assert_eq!(reserialized, json);
            checked += 1;
        }
    }
    assert!(checked >= 180, "only {checked} JSON round-trips");
}

#[test]
fn ast_is_independent_of_grammar_action_dropping_punctuation() {
    // A list action that omits commas still has a well-defined reconstruction:
    // only retained leaves appear. This is honest, not a fabricated full text.
    let grammar = braid_grammar::Grammar::parse(
        "%token ID /[a-z]+/\n%token COMMA \",\"\n%ignore WS / +/\ns : items ;\nitems : ID => list($1) | items COMMA ID => list($1, $3) ;",
    )
    .unwrap();
    let tokens = grammar.tokenize("a, b").tokens;
    let parsed = parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    let ast = AstBuilder::new(&grammar)
        .build_with_tokens(&parsed.tree, &tokens)
        .unwrap();
    assert_eq!(reconstruct(&ast), "ab");
    assert_eq!(leaf_count(&ast), 2);
}

#[test]
fn invalid_manual_trees_are_errors_not_panics() {
    let grammar = braid_grammar::Grammar::parse("s : \"a\" ;").unwrap();
    let tokens = grammar.tokenize("a").tokens;
    let builder = AstBuilder::new(&grammar);
    let tree = braid_grammar::ParseNode::branch(999, 0, 0, 0, vec![]);
    assert!(builder.build_with_tokens(&tree, &tokens).is_err());
    let tree = braid_grammar::ParseNode::branch(0, 0, 0, 0, vec![]);
    let ast = builder.build_with_tokens(&tree, &tokens).unwrap();
    assert_eq!(count_nodes(&ast), 1);
}
