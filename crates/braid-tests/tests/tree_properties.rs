//! Structural invariants of concrete parse trees.

mod common;

use braid_earley::{EarleyLimits, parse as earley_parse};
use braid_grammar::{ParseNode, Token};

fn token_span(node: &ParseNode) -> Option<(usize, usize)> {
    match node {
        ParseNode::Token { span, .. } => Some((span.start, span.end)),
        ParseNode::Branch { children, .. } => {
            let mut out: Option<(usize, usize)> = None;
            for child in children {
                if let Some((start, end)) = token_span(child) {
                    out = Some(match out {
                        Some((lo, hi)) => (lo.min(start), hi.max(end)),
                        None => (start, end),
                    });
                }
            }
            out
        }
    }
}

fn check_tree(node: &ParseNode, tokens: &[Token], parent: Option<(usize, usize)>) {
    match node {
        ParseNode::Token { index, span, .. } => {
            let token = tokens.get(*index).unwrap_or_else(|| panic!("token {index} missing"));
            assert_eq!(*span, token.span, "leaf span differs from token span");
            if let Some((start, end)) = parent {
                assert!(start <= span.start && span.end <= end, "leaf escapes parent");
            }
        }
        ParseNode::Branch {
            start,
            end,
            children,
            ..
        } => {
            assert!(start <= end, "negative branch span");
            if let Some((pstart, pend)) = parent {
                assert!(*start >= pstart && *end <= pend, "branch escapes parent");
            }
            let mut previous_end = *start;
            for child in children {
                let span = child.span();
                assert!(span.start >= previous_end, "children overlap or are unordered");
                previous_end = span.end;
                check_tree(child, tokens, Some((*start, *end)));
            }
            match token_span(node) {
                Some((lo, hi)) => {
                    assert_eq!((*start, *end), (lo, hi), "branch span must cover its leaves");
                }
                None => assert_eq!(*start, *end, "empty branch must be zero width"),
            }
        }
    }
}

#[test]
fn earley_trees_are_ordered_and_nested_for_all_fixtures() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        for input in &case.positives {
            let tokens = common::tokenize(&grammar, input);
            let parsed = earley_parse(&grammar, &tokens, EarleyLimits::default())
                .unwrap_or_else(|e| panic!("{} {input:?}: {e}", case.name));
            check_tree(&parsed.tree, &tokens, None);
            let mut indices = Vec::new();
            parsed.tree.token_indices(&mut indices);
            assert_eq!(
                indices,
                (0..tokens.len()).collect::<Vec<_>>(),
                "{} {input:?}",
                case.name
            );
            assert!(parsed.tree.node_count() >= 1);
            assert!(parsed.tree.depth() >= 1);
        }
    }
}

#[test]
fn ambiguity_witnesses_are_well_formed() {
    for case in common::all_cases()
        .iter()
        .filter(|c| c.name.starts_with("precedence-"))
    {
        let grammar = common::compile(case);
        let tokens = common::tokenize(&grammar, &case.positives[2]);
        let parsed = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
        let witness = parsed.ambiguity.witness.expect("witness");
        check_tree(&witness.first, &tokens, None);
        check_tree(&witness.second, &tokens, None);
        assert_eq!(witness.first.span(), witness.second.span());
        let mut a = Vec::new();
        let mut b = Vec::new();
        witness.first.token_indices(&mut a);
        witness.second.token_indices(&mut b);
        assert_eq!(a, b);
    }
}

#[test]
fn empty_productions_have_zero_width_spans() {
    let grammar = braid_grammar::Grammar::parse("s : a \"x\" ;\na : | ;").unwrap();
    let tokens = grammar.tokenize("x").tokens;
    let parsed = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    check_tree(&parsed.tree, &tokens, None);
    let a = parsed
        .tree
        .children()
        .iter()
        .find(|child| matches!(child, ParseNode::Branch { .. }))
        .expect("a branch");
    assert_eq!(a.span(), braid_grammar::Span::new(0, 0));
}

#[test]
fn tree_rendering_names_every_node() {
    let grammar = braid_grammar::Grammar::parse("%token A \"a\"\ns : A ;").unwrap();
    let tokens = grammar.tokenize("a").tokens;
    let parsed = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    let rule_names: Vec<String> = grammar.nonterminals.iter().map(|n| n.name.clone()).collect();
    let terminal_names: Vec<String> = grammar.terminals.iter().map(|t| t.name.clone()).collect();
    let rendered = parsed.tree.render(&rule_names, &terminal_names);
    assert!(rendered.contains("s (p0)"), "{rendered}");
    assert!(rendered.contains("A #0"), "{rendered}");
}
