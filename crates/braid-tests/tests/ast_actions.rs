//! Semantic action evaluation and AST query contract.

use braid_ast::{
    AstBuilder, AstError, AstLimits, Value, count_nodes, depth, find_nodes, leaf_count,
    reconstruct, text_values, walk,
};
use braid_earley::{EarleyLimits, parse};
use braid_grammar::{Grammar, ParseNode};
use braid_lalr::{ParseLimits, build_default, parse as lalr_parse};
use braid_studio::Json;

fn build(grammar: &Grammar, input: &str) -> (braid_ast::Node, Vec<braid_grammar::Token>) {
    let tokens = grammar.tokenize(input).tokens;
    let parsed = parse(grammar, &tokens, EarleyLimits::default()).unwrap();
    let ast = AstBuilder::new(grammar)
        .build_with_tokens(&parsed.tree, &tokens)
        .unwrap();
    (ast, tokens)
}

#[test]
fn node_list_text_and_string_values_work_together() {
    let grammar = Grammar::parse(
        r#"
        %token A "a"
        %token COMMA ","
        %ignore WS / +/
        s : parts => node("root", $1, "tag") ;
        parts : A => list(text($1))
              | parts COMMA A => list($1, text($2), text($3))
              ;
        "#,
    )
    .unwrap();
    let (ast, tokens) = build(&grammar, "a, a, a");
    assert_eq!(ast.kind, "root");
    assert_eq!(ast.children.len(), 2);
    assert!(matches!(ast.children[1], Value::Str(_)));
    let list = ast
        .children
        .iter()
        .find_map(|v| match v {
            Value::List(list) => Some(list),
            _ => None,
        })
        .unwrap();
    assert_eq!(list.items.len(), 5);
    assert_eq!(reconstruct(&ast), "a,a,a");
    assert_eq!(reconstruct(&ast), tokens.iter().map(|t| t.text.as_str()).collect::<String>());
    assert_eq!(leaf_count(&ast), 5);
}

#[test]
fn pass_and_empty_have_precise_results() {
    let grammar = Grammar::parse(
        "%token A \"a\"\ns : x => pass($1) ;\nx : A => node(\"x\", text($1)) ;",
    )
    .unwrap();
    let (ast, _) = build(&grammar, "a");
    assert_eq!(ast.kind, "x");
    assert_eq!(reconstruct(&ast), "a");

    let grammar = Grammar::parse("s : => empty(\"nothing\") ;").unwrap();
    let (ast, tokens) = build(&grammar, "");
    assert!(tokens.is_empty());
    assert_eq!(ast.kind, "nothing");
    assert!(ast.children.is_empty());
    assert_eq!(reconstruct(&ast), "");
    assert_eq!(count_nodes(&ast), 1);
}

#[test]
fn default_actions_preserve_every_token() {
    let grammar = Grammar::parse("%token A \"a\"\n%token B \"b\"\ns : x B ;\nx : A ;").unwrap();
    let (ast, tokens) = build(&grammar, "ab");
    assert_eq!(ast.kind, "s");
    assert_eq!(ast.children.len(), 2);
    assert_eq!(reconstruct(&ast), "ab");
    assert_eq!(leaf_count(&ast), tokens.len());
    let xs = find_nodes(&ast, "x");
    assert_eq!(xs.len(), 1);
    assert_eq!(depth(&ast), 2);
    assert_eq!(text_values(&ast).len(), 2);
}

#[test]
fn visitors_are_depth_first_and_symmetric() {
    struct Recorder {
        events: Vec<String>,
    }
    impl braid_ast::Visitor for Recorder {
        fn enter_node(&mut self, node: &braid_ast::Node) {
            self.events.push(format!("+{}", node.kind));
        }
        fn leave_node(&mut self, node: &braid_ast::Node) {
            self.events.push(format!("-{}", node.kind));
        }
        fn visit_text(&mut self, text: &braid_ast::TextValue) {
            self.events.push(text.text.clone());
        }
    }
    let grammar = Grammar::parse("%token A \"a\"\ns : x A ;\nx : A ;").unwrap();
    let (ast, _) = build(&grammar, "aa");
    let mut recorder = Recorder { events: Vec::new() };
    walk(&ast, &mut recorder);
    assert_eq!(recorder.events, vec!["+s", "+x", "a", "-x", "a", "-s"]);
}

#[test]
fn lalr_and_earley_build_the_same_ast_when_unambiguous() {
    let grammar = Grammar::parse(
        "%token A \"a\"\n%token B \"b\"\ns : A s B | A B ;",
    )
    .unwrap();
    let tokens = grammar.tokenize("aabb").tokens;
    let earley = parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
    let table = build_default(&grammar).unwrap();
    let lalr = lalr_parse(&grammar, &table, &tokens, ParseLimits::default()).unwrap();
    let builder = AstBuilder::new(&grammar);
    let a = builder.build_with_tokens(&earley.tree, &tokens).unwrap();
    let b = builder.build_with_tokens(&lalr.tree, &tokens).unwrap();
    assert_eq!(a, b);
    assert_eq!(reconstruct(&a), "aabb");
}

#[test]
fn malformed_manual_trees_return_errors() {
    let grammar = Grammar::parse("%token A \"a\"\ns : A => $1 ;").unwrap();
    let tokens = grammar.tokenize("a").tokens;
    let builder = AstBuilder::new(&grammar);
    let bad = ParseNode::branch(77, 0, 0, 1, vec![]);
    assert!(matches!(
        builder.build_with_tokens(&bad, &tokens),
        Err(AstError::UnknownProduction(77))
    ));
    // Production 0 is `s : A`, but this manual tree has no children.
    let bad = ParseNode::branch(0, 0, 0, 1, vec![]);
    assert!(matches!(
        builder.build_with_tokens(&bad, &tokens),
        Err(AstError::ChildOutOfRange { .. })
    ));
    let limits = AstBuilder::new(&grammar).with_limits(AstLimits {
        max_nodes: 1,
        max_depth: 8,
    });
    let good = ParseNode::branch(
        0,
        0,
        0,
        1,
        vec![ParseNode::token(0, 0, braid_grammar::Span::new(0, 1))],
    );
    assert!(matches!(
        limits.build_with_tokens(&good, &tokens),
        Err(AstError::Limit(_))
    ));
}

#[test]
fn ast_json_round_trips_and_escapes_control_characters() {
    let grammar = Grammar::parse("%token A /[a-z]+/\ns : A => node(\"root\", text($1), \"x\\n\") ;").unwrap();
    let (ast, _) = build(&grammar, "abc");
    let json = ast.to_json();
    assert_eq!(json, ast.to_json());
    let parsed = Json::parse(&json).unwrap();
    assert_eq!(parsed.to_json(), json);
    assert!(json.contains("\\n"));
    let text = Value::Text(braid_ast::TextValue {
        text: "a\"b\\c\u{01}".into(),
        terminal: 0,
        terminal_name: "A".into(),
        span: braid_grammar::Span::new(0, 1),
        token_index: 0,
    });
    let encoded = text.to_json();
    assert!(encoded.contains("\\\""));
    assert!(encoded.contains("\\\\"));
    assert!(encoded.contains("\\u0001"));
}
