#![allow(dead_code)]
//! Shared fixtures for the Braid conformance suite.
//!
//! Grammars are generated deterministically, never fetched. The suite has
//! exactly 100 cases split into five families so failures name a stable case.

use braid_grammar::{Grammar, Token};

pub struct Case {
    pub name: String,
    pub grammar: String,
    pub positives: Vec<String>,
    pub negatives: Vec<String>,
}

pub fn all_cases() -> Vec<Case> {
    let mut cases = Vec::with_capacity(100);
    cases.extend(layered_expression_cases());
    cases.extend(precedence_expression_cases());
    cases.extend(list_cases());
    cases.extend(record_cases());
    cases.extend(statement_cases());
    assert_eq!(cases.len(), 100, "conformance suite size changed");
    cases
}

fn layered_expression_cases() -> Vec<Case> {
    let ops = [
        "+", "-", "*", "/", "^", "%", "&", "|", "++", "--", "<>", "<=", ">=", ":=", "**",
        "//", "&&", "||", "::", ".",
    ];
    let mut cases = Vec::new();
    for index in 0..40 {
        let op = ops[index % ops.len()];
        let name = format!("layered-{index:02}");
        let grammar = format!(
            "grammar G{index};\n\
             %start expr\n\
             %token NUM /[0-9]+/\n\
             %token ID /[a-z]+/\n\
             %token OP \"{op}\"\n\
             %token LP \"(\"\n\
             %token RP \")\"\n\
             %ignore WS /[ \\t\\r\\n]+/\n\
             expr : expr OP term | term ;\n\
             term : LP expr RP | NUM | ID ;\n"
        );
        let positives = vec![
            "a".to_string(),
            "1".to_string(),
            format!("a {op} b"),
            format!("(a {op} b) {op} 1"),
            "((a))".to_string(),
            format!("1 {op} (b {op} c) {op} d"),
        ];
        let negatives = vec![
            format!("{op} a"),
            format!("a {op}"),
            "()".to_string(),
            "a b".to_string(),
            "(a".to_string(),
        ];
        cases.push(Case {
            name,
            grammar,
            positives,
            negatives,
        });
    }
    cases
}

fn precedence_expression_cases() -> Vec<Case> {
    let pairs = [
        ("+", "*"),
        ("-", "/"),
        ("+", "^"),
        ("-", "*"),
        ("|", "&"),
        ("++", "**"),
        ("+", "%"),
        ("-", "^"),
        ("&", "|"),
        ("<", ">"),
        ("::", "."),
        ("||", "&&"),
        ("+", "::"),
        ("-", "&&"),
        ("|", "^"),
        ("/", "%"),
        ("+", ">"),
        ("-", "<"),
        ("&&", "**"),
        ("||", "%%"),
    ];
    let mut cases = Vec::new();
    for (index, (low, high)) in pairs.iter().enumerate() {
        let name = format!("precedence-{index:02}");
        let high_assoc = if index % 2 == 0 { "left" } else { "right" };
        let grammar = format!(
            "grammar P{index};\n\
             %start expr\n\
             %token NUM /[0-9]+/\n\
             %token LOW \"{low}\"\n\
             %token HIGH \"{high}\"\n\
             %token LP \"(\"\n\
             %token RP \")\"\n\
             %ignore WS /[ \\t\\r\\n]+/\n\
             %left LOW\n\
             %{high_assoc} HIGH\n\
             expr : expr LOW expr\n\
                  | expr HIGH expr\n\
                  | LP expr RP\n\
                  | NUM\n\
                  ;\n"
        );
        let positives = vec![
            "1".to_string(),
            format!("1 {low} 2"),
            format!("1 {low} 2 {high} 3"),
            format!("(1 {low} 2) {high} 3"),
            format!("1 {high} 2 {low} 3"),
            format!("((1))"),
        ];
        let negatives = vec![
            format!("1 {low}"),
            format!("{high} 1"),
            "()".to_string(),
            "1 2".to_string(),
        ];
        cases.push(Case {
            name,
            grammar,
            positives,
            negatives,
        });
    }
    cases
}

fn list_cases() -> Vec<Case> {
    let pairs = [
        ("[", "]", ","),
        ("(", ")", ";"),
        ("{", "}", "|"),
        ("<", ">", ":"),
        ("[[", "]]", ","),
    ];
    let mut cases = Vec::new();
    for index in 0..20 {
        let (open, close, separator) = pairs[index % pairs.len()];
        let name = format!("list-{index:02}");
        let grammar = format!(
            "grammar L{index};\n\
             %start list\n\
             %token ID /[a-z]+/\n\
             %token OPEN \"{open}\"\n\
             %token CLOSE \"{close}\"\n\
             %token SEP \"{separator}\"\n\
             %ignore WS /[ \\t\\r\\n]+/\n\
             list : OPEN CLOSE | OPEN items CLOSE ;\n\
             items : ID | items SEP ID ;\n"
        );
        let positives = vec![
            format!("{open}{close}"),
            format!("{open}a{close}"),
            format!("{open}a {separator} b {separator} c{close}"),
        ];
        let negatives = vec![
            format!("{open}a{separator}{close}"),
            format!("{open}a b{close}"),
            format!("a{close}"),
            format!("{open}a"),
        ];
        cases.push(Case {
            name,
            grammar,
            positives,
            negatives,
        });
    }
    cases
}

fn record_cases() -> Vec<Case> {
    let shapes = [
        ("{", "}", ":", ","),
        ("(", ")", "=", ";"),
        ("[", "]", "->", "|"),
        ("<", ">", ":", "&"),
        ("{{", "}}", "=>", ","),
    ];
    let mut cases = Vec::new();
    for index in 0..10 {
        let (open, close, colon, comma) = shapes[index % shapes.len()];
        let name = format!("record-{index:02}");
        let grammar = format!(
            "grammar R{index};\n\
             %start value\n\
             %token ID /[a-z]+/\n\
             %token NUM /[0-9]+/\n\
             %token OPEN \"{open}\"\n\
             %token CLOSE \"{close}\"\n\
             %token COLON \"{colon}\"\n\
             %token COMMA \"{comma}\"\n\
             %ignore WS /[ \\t\\r\\n]+/\n\
             value : NUM | ID | OPEN fields CLOSE ;\n\
             fields : ID COLON value | fields COMMA ID COLON value ;\n"
        );
        let positives = vec![
            "1".to_string(),
            "a".to_string(),
            format!("{open}a {colon} 1{close}"),
            format!("{open}a {colon} 1 {comma} b {colon} {open}c {colon} 2{close}{close}"),
        ];
        let negatives = vec![
            format!("{open}a{close}"),
            format!("{open}{colon} 1{close}"),
            format!("{open}a {colon}{close}"),
            format!("{open}{close}"),
        ];
        cases.push(Case {
            name,
            grammar,
            positives,
            negatives,
        });
    }
    cases
}

fn statement_cases() -> Vec<Case> {
    let shapes = [
        ("let", "=", ";", "+"),
        ("var", ":=", ".", "-"),
        ("set", "=", ";", "*"),
        ("def", "<-", ";", "+"),
        ("mut", "=", ",", "/"),
    ];
    let mut cases = Vec::new();
    for index in 0..10 {
        let (keyword, assign, semi, plus) = shapes[index % shapes.len()];
        let name = format!("statement-{index:02}");
        let grammar = format!(
            "grammar S{index};\n\
             %start program\n\
             %token LET \"{keyword}\"\n\
             %token ID /[a-z]+/\n\
             %token NUM /[0-9]+/\n\
             %token ASSIGN \"{assign}\"\n\
             %token SEMI \"{semi}\"\n\
             %token PLUS \"{plus}\"\n\
             %ignore WS /[ \\t\\r\\n]+/\n\
             program : stmt | program stmt ;\n\
             stmt : LET ID ASSIGN expr SEMI ;\n\
             expr : expr PLUS NUM | NUM ;\n"
        );
        let positives = vec![
            format!("{keyword} a {assign} 1{semi}"),
            format!("{keyword} a {assign} 1{plus} 2{semi} {keyword} b {assign} 3{semi}"),
        ];
        let negatives = vec![
            format!("{keyword} a {assign}{semi}"),
            format!("{keyword}{assign} 1{semi}"),
            format!("{keyword} a 1{semi}"),
            format!("{keyword} a {assign} 1"),
        ];
        cases.push(Case {
            name,
            grammar,
            positives,
            negatives,
        });
    }
    cases
}

pub fn compile(case: &Case) -> Grammar {
    Grammar::parse(&case.grammar).unwrap_or_else(|diagnostics| {
        panic!("case {} grammar failed: {diagnostics:#?}", case.name)
    })
}

pub fn tokenize(grammar: &Grammar, input: &str) -> Vec<Token> {
    let result = grammar.tokenize(input);
    assert!(
        result.ok(),
        "tokenization failed for {input:?}: {:?}",
        result.errors
    );
    result.tokens
}

pub fn tree_token_text(tree: &braid_grammar::ParseNode, tokens: &[Token]) -> String {
    let mut indices = Vec::new();
    tree.token_indices(&mut indices);
    indices
        .into_iter()
        .map(|index| tokens.get(index).map(|t| t.text.clone()).unwrap_or_default())
        .collect()
}
