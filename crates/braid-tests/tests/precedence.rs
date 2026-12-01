//! Precedence and associativity behavior in the LALR table and parser.

use braid_earley::{EarleyLimits, accepts};
use braid_grammar::{Grammar, ParseNode};
use braid_lalr::{ConflictKind, ParseLimits, Resolution, build_default, parse};

fn tokenize(grammar: &Grammar, input: &str) -> Vec<braid_grammar::Token> {
    let result = grammar.tokenize(input);
    assert!(result.ok(), "{:?}", result.errors);
    result.tokens
}

fn root(node: &ParseNode) -> usize {
    match node {
        ParseNode::Branch { production, .. } => *production,
        _ => panic!("root is a token"),
    }
}

fn parse_ok(grammar: &Grammar, input: &str) -> braid_grammar::ParseNode {
    let table = build_default(grammar).unwrap();
    let tokens = tokenize(grammar, input);
    parse(grammar, &table, &tokens, ParseLimits::default())
        .unwrap_or_else(|e| panic!("{input:?}: {}", e.describe(grammar)))
        .tree
}

#[test]
fn left_associativity_groups_to_the_left() {
    let grammar = Grammar::parse("%token N /[0-9]/\n%token PLUS \"+\"\n%left PLUS\ne : e PLUS e | N ;").unwrap();
    let tree = parse_ok(&grammar, "1+2+3");
    assert_eq!(root(&tree), 0);
    let left = &tree.children()[0];
    let right = &tree.children()[2];
    assert_eq!(root(left), 0, "left child should be another PLUS");
    assert_eq!(root(right), 1, "right child should be a number");
}

#[test]
fn right_associativity_groups_to_the_right() {
    let grammar = Grammar::parse("%token N /[0-9]/\n%token CARET \"^\"\n%right CARET\ne : e CARET e | N ;").unwrap();
    let tree = parse_ok(&grammar, "1^2^3");
    assert_eq!(root(&tree), 0);
    let left = &tree.children()[0];
    let right = &tree.children()[2];
    assert_eq!(root(left), 1);
    assert_eq!(root(right), 0, "right child should be another CARET");
}

#[test]
fn higher_precedence_binds_tighter() {
    let grammar = Grammar::parse(
        "%token N /[0-9]/\n%token PLUS \"+\"\n%token STAR \"*\"\n%left PLUS\n%left STAR\ne : e PLUS e | e STAR e | N ;",
    )
    .unwrap();
    let tree = parse_ok(&grammar, "1+2*3");
    assert_eq!(root(&tree), 0, "root should be PLUS");
    assert_eq!(root(&tree.children()[2]), 1, "right child should be STAR");
    let tree = parse_ok(&grammar, "1*2+3");
    assert_eq!(root(&tree), 0, "root should be PLUS");
    assert_eq!(root(&tree.children()[0]), 1, "left child should be STAR");
}

#[test]
fn resolved_conflicts_remain_visible() {
    let grammar = Grammar::parse(
        "%token N /[0-9]/\n%token PLUS \"+\"\n%token STAR \"*\"\n%left PLUS\n%left STAR\ne : e PLUS e | e STAR e | N ;",
    )
    .unwrap();
    let table = build_default(&grammar).unwrap();
    assert!(table.is_clean());
    assert!(!table.conflicts.is_empty());
    assert!(table
        .conflicts
        .iter()
        .all(|c| c.resolution != Resolution::Unresolved));
    assert!(table
        .conflicts
        .iter()
        .any(|c| c.resolution == Resolution::PrecedenceReduce));
    assert!(table
        .conflicts
        .iter()
        .any(|c| c.resolution == Resolution::PrecedenceShift));
    for conflict in &table.conflicts {
        assert!(!conflict.explanation.is_empty());
        assert_eq!(conflict.actions.len(), 2);
    }
}

#[test]
fn unary_minus_precedence_override_is_honored() {
    let grammar = Grammar::parse(
        "%token N /[0-9]/\n%token MINUS \"-\"\n%token STAR \"*\"\n%left STAR\ne : e STAR e | MINUS e %prec STAR | N ;",
    )
    .unwrap();
    let table = build_default(&grammar).unwrap();
    assert!(table.is_clean(), "{:?}", table.conflicts);
    let tree = parse_ok(&grammar, "-1*2");
    // Unary minus has STAR precedence and left associativity, so (-1) * 2.
    assert_eq!(root(&tree), 0, "root should be STAR");
    assert_eq!(root(&tree.children()[0]), 1, "left child should be unary minus");
}

#[test]
fn nonassociativity_refuses_chains_while_earley_accepts_them() {
    let grammar = Grammar::parse(
        "%token N /[0-9]/\n%token EQ \"==\"\n%nonassoc EQ\ne : e EQ e | N ;",
    )
    .unwrap();
    let table = build_default(&grammar).unwrap();
    assert!(!table.is_clean());
    assert!(table
        .conflicts
        .iter()
        .any(|c| c.resolution == Resolution::NonAssoc));
    let single = tokenize(&grammar, "1==2");
    assert!(parse(&grammar, &table, &single, ParseLimits::default()).is_ok());
    let chain = tokenize(&grammar, "1==2==3");
    let lalr = parse(&grammar, &table, &chain, ParseLimits::default());
    assert!(lalr.is_err());
    assert!(accepts(&grammar, &chain, EarleyLimits::default()).unwrap());
    assert!(lalr.unwrap_err().describe(&grammar).contains("conflict"));
}

#[test]
fn missing_precedence_is_not_guessed() {
    let grammar = Grammar::parse("%token N /[0-9]/\n%token PLUS \"+\"\ne : e PLUS e | N ;").unwrap();
    let table = build_default(&grammar).unwrap();
    assert!(!table.is_clean());
    let conflict = table
        .conflicts
        .iter()
        .find(|c| c.kind == ConflictKind::ShiftReduce)
        .expect("shift/reduce");
    assert_eq!(conflict.resolution, Resolution::Unresolved);
    assert!(conflict.resolved.is_none());
    let tokens = tokenize(&grammar, "1+2+3");
    assert!(parse(&grammar, &table, &tokens, ParseLimits::default()).is_err());
    assert!(accepts(&grammar, &tokens, EarleyLimits::default()).unwrap());
}

#[test]
fn same_level_operators_share_associativity() {
    let grammar = Grammar::parse(
        "%token N /[0-9]/\n%token PLUS \"+\"\n%token MINUS \"-\"\n%left PLUS MINUS\ne : e PLUS e | e MINUS e | N ;",
    )
    .unwrap();
    let tree = parse_ok(&grammar, "1+2-3");
    assert_eq!(root(&tree), 1, "root should be MINUS (last operator)");
    assert_eq!(root(&tree.children()[0]), 0, "left child should be PLUS");
}

#[test]
fn resolved_reduce_reduce_is_never_invented() {
    let grammar = Grammar::parse(
        "%token X \"x\"\ns : a | b ;\na : X ;\nb : X ;",
    )
    .unwrap();
    let table = build_default(&grammar).unwrap();
    assert!(!table.is_clean());
    assert!(table
        .conflicts
        .iter()
        .any(|c| c.kind == ConflictKind::ReduceReduce && c.is_unresolved()));
}
