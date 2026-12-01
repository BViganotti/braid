//! Nullable nonterminals, epsilon productions and empty input.

use braid_ast::AstBuilder;
use braid_earley::{EarleyError, EarleyLimits, accepts, parse as earley_parse};
use braid_grammar::{Grammar, ParseNode};
use braid_lalr::{build_default, parse as lalr_parse, ParseLimits};

fn both_accept(grammar: &Grammar, input: &str) {
    let tokens = grammar.tokenize(input).tokens;
    let earley = earley_parse(grammar, &tokens, EarleyLimits::default())
        .unwrap_or_else(|e| panic!("Earley rejected {input:?}: {e}"));
    let table = build_default(grammar).unwrap();
    assert!(
        table.is_clean(),
        "unexpected LALR conflicts for {input:?}: {:?}",
        table.conflicts
    );
    let lalr = lalr_parse(grammar, &table, &tokens, ParseLimits::default())
        .unwrap_or_else(|e| panic!("LALR rejected {input:?}: {}", e.describe(grammar)));
    let mut a = Vec::new();
    let mut b = Vec::new();
    earley.tree.token_indices(&mut a);
    lalr.tree.token_indices(&mut b);
    assert_eq!(a, b);
}

#[test]
fn epsilon_only_start_accepts_empty_input() {
    let grammar = Grammar::parse("s : | \"a\" ;").unwrap();
    both_accept(&grammar, "");
    both_accept(&grammar, "a");
    let tokens = grammar.tokenize("").tokens;
    let parsed = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    let ast = AstBuilder::new(&grammar)
        .build_with_tokens(&parsed.tree, &tokens)
        .unwrap();
    assert_eq!(braid_ast::leaf_count(&ast), 0);
    assert_eq!(braid_ast::reconstruct(&ast), "");
}

#[test]
fn independently_nullable_prefix_and_suffix_cover_all_combinations() {
    let grammar = Grammar::parse(
        "%token A \"a\"\n%token B \"b\"\ns : x y ;\nx : A | ;\ny : B | ;",
    )
    .unwrap();
    for input in ["", "a", "b", "ab"] {
        both_accept(&grammar, input);
    }
    for input in ["ba", "aa", "bb"] {
        let tokens = grammar.tokenize(input).tokens;
        assert!(!accepts(&grammar, &tokens, EarleyLimits::default()).unwrap());
    }
}

#[test]
fn nullable_list_entries_parse_both_parsers() {
    let grammar = Grammar::parse(
        r#"
        %token A "a"
        %token L "["
        %token R "]"
        %ignore WS / +/
        s : L items R ;
        items : | items A ;
        "#,
    )
    .unwrap();
    for input in ["[]", "[a]", "[a a a]", "[ ]"] {
        both_accept(&grammar, input);
    }
    let tokens = grammar.tokenize("[]").tokens;
    let table = build_default(&grammar).unwrap();
    let parsed = lalr_parse(&grammar, &table, &tokens, ParseLimits::default()).unwrap();
    let ast = AstBuilder::new(&grammar)
        .build_with_tokens(&parsed.tree, &tokens)
        .unwrap();
    assert_eq!(braid_ast::reconstruct(&ast), "[]");
}

#[test]
fn cyclic_nullable_grammar_terminates_in_earley() {
    let grammar = Grammar::parse("%token X \"x\"\ns : a ;\na : s | X ;").unwrap();
    let tokens = grammar.tokenize("x").tokens;
    let result = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    assert!(result.ambiguity.ambiguous || result.ambiguity.truncated);
    let empty = grammar.tokenize("").tokens;
    assert!(!accepts(&grammar, &empty, EarleyLimits::default()).unwrap());
}

#[test]
fn nullable_failure_reports_the_next_terminal() {
    let grammar = Grammar::parse("%token X \"x\"\ns : a X ;\na : | ;").unwrap();
    let tokens = grammar.tokenize("y").tokens;
    match earley_parse(&grammar, &tokens, EarleyLimits::default()) {
        Err(EarleyError::NoParse(info)) => {
            assert_eq!(info.furthest, 0);
            let x = grammar.terminal_by_literal("x").unwrap();
            assert!(info.expected_terminals.contains(&x));
        }
        other => panic!("expected failure, got {other:?}"),
    }
}

#[test]
fn empty_tree_spans_are_zero_width() {
    let grammar = Grammar::parse("s : | \"a\" ;").unwrap();
    let tokens = grammar.tokenize("").tokens;
    let parsed = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    assert_eq!(parsed.tree.span(), braid_grammar::Span::new(0, 0));
    assert_eq!(parsed.tree.node_count(), 1);
    assert!(matches!(parsed.tree, ParseNode::Branch { .. }));
}

#[test]
fn nullable_sequences_do_not_drop_tokens() {
    let grammar = Grammar::parse(
        "%token A \"a\"\n%token B \"b\"\ns : x y z ;\nx : A | ;\ny : B | ;\nz : A | ;",
    )
    .unwrap();
    for input in ["", "a", "b", "aa", "ab", "ba", "bb", "aba", "bab"] {
        let tokens = grammar.tokenize(input).tokens;
        if accepts(&grammar, &tokens, EarleyLimits::default()).unwrap() {
            let parsed = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
            let mut indices = Vec::new();
            parsed.tree.token_indices(&mut indices);
            assert_eq!(indices, (0..tokens.len()).collect::<Vec<_>>());
        }
    }
}
