//! Ambiguity detection and witness properties.

mod common;

use braid_earley::{EarleyLimits, parse};
use braid_grammar::{Grammar, ParseNode};

fn leaf_indices(node: &ParseNode) -> Vec<usize> {
    let mut out = Vec::new();
    node.token_indices(&mut out);
    out
}

fn render(node: &ParseNode) -> String {
    format!("{node:?}")
}

#[test]
fn precedence_family_is_ambiguous_with_real_witnesses() {
    let mut checked = 0usize;
    for case in common::all_cases()
        .iter()
        .filter(|c| c.name.starts_with("precedence-"))
    {
        let grammar = common::compile(case);
        let input = &case.positives[2];
        let tokens = common::tokenize(&grammar, input);
        let result = parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
        assert!(
            result.ambiguity.ambiguous,
            "{} should be ambiguous for {input:?}",
            case.name
        );
        let witness = result
            .ambiguity
            .witness
            .unwrap_or_else(|| panic!("{} has no witness", case.name));
        assert_ne!(render(&witness.first), render(&witness.second));
        assert_eq!(leaf_indices(&witness.first), leaf_indices(&witness.second));
        assert_eq!(
            leaf_indices(&witness.first),
            (0..tokens.len()).collect::<Vec<_>>()
        );
        assert!(witness.first.span().start <= witness.first.span().end);
        assert!(witness.span.start <= witness.span.end);
        assert!(witness.span.end <= input.len());
        assert!(result.ambiguity.ambiguous_nodes >= 1);
        checked += 1;
    }
    assert_eq!(checked, 20);
}

#[test]
fn unambiguous_families_report_no_ambiguity() {
    let mut checked = 0usize;
    for case in common::all_cases()
        .iter()
        .filter(|c| !c.name.starts_with("precedence-"))
    {
        let grammar = common::compile(case);
        for input in &case.positives {
            let tokens = common::tokenize(&grammar, input);
            let result = parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
            assert!(
                !result.ambiguity.ambiguous,
                "{} unexpectedly ambiguous for {input:?}: {:?}",
                case.name,
                result.ambiguity.note
            );
            assert!(result.ambiguity.witness.is_none());
            checked += 1;
        }
    }
    assert!(checked >= 300, "only {checked} unambiguous parses");
}

#[test]
fn dangling_else_witness_is_full_and_distinct() {
    let grammar = Grammar::parse(
        r#"
        %token IF "if"
        %token THEN "then"
        %token ELSE "else"
        %token OTHER "other"
        %ignore WS / +/
        stmt : IF expr THEN stmt | IF expr THEN stmt ELSE stmt | OTHER ;
        expr : OTHER ;
        "#,
    )
    .unwrap();
    let tokens = grammar
        .tokenize("if other then if other then other else other")
        .tokens;
    let result = parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    assert!(result.ambiguity.ambiguous);
    let witness = result.ambiguity.witness.expect("witness");
    assert!(witness.full);
    assert_ne!(render(&witness.first), render(&witness.second));
    assert_eq!(leaf_indices(&witness.first).len(), tokens.len());
    assert_eq!(leaf_indices(&witness.second).len(), tokens.len());
}

#[test]
fn unit_cycle_terminates_and_is_reported_honestly() {
    let grammar = Grammar::parse("s : s | \"a\" ;").unwrap();
    let tokens = grammar.tokenize("a").tokens;
    let result = parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    // The grammar is infinitely ambiguous. Braid bounds the cycle, reports
    // ambiguity and marks the forest truncated; it never pretends uniqueness.
    assert!(result.ambiguity.ambiguous);
    assert!(result.ambiguity.truncated);
    if let Some(witness) = result.ambiguity.witness {
        assert_ne!(render(&witness.first), render(&witness.second));
    }
}

#[test]
fn ambiguous_list_witnesses_are_token_identical() {
    let grammar = Grammar::parse(
        "%token ID /[a-z]+/\n%token COMMA \",\"\n%ignore WS / +/\ns : s COMMA s | ID ;",
    )
    .unwrap();
    let tokens = grammar.tokenize("a, b, c, d").tokens;
    let result = parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    assert!(result.ambiguity.ambiguous);
    let witness = result.ambiguity.witness.expect("witness");
    assert_eq!(leaf_indices(&witness.first), leaf_indices(&witness.second));
    assert!(witness.full);
}

#[test]
fn limited_ambiguity_is_never_reported_as_unambiguous() {
    let grammar = Grammar::parse(
        "%token ID /[a-z]+/\n%token COMMA \",\"\n%ignore WS / +/\ns : s COMMA s | ID ;",
    )
    .unwrap();
    let tokens = grammar.tokenize("a, b, c, d, e, f").tokens;
    let limits = EarleyLimits {
        max_alternatives: 2,
        ..EarleyLimits::default()
    };
    let result = parse(&grammar, &tokens, limits).unwrap();
    assert!(result.ambiguity.ambiguous);
    // Either a witness is available or the report explains truncation.
    assert!(result.ambiguity.witness.is_some() || result.ambiguity.truncated || result.ambiguity.note.is_some());
}
