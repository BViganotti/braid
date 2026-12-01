//! Earley/LALR agreement on the 100-grammar suite.

mod common;

use braid_ast::AstBuilder;
use braid_earley::{EarleyLimits, accepts, parse as earley_parse};
use braid_lalr::{ParseLimits, build_default, parse as lalr_parse};

#[test]
fn generated_lalr_parsers_agree_with_earley_on_clean_tables() {
    let cases = common::all_cases();
    let mut clean = 0usize;
    let mut checked = 0usize;
    for case in &cases {
        let grammar = common::compile(case);
        let table = build_default(&grammar)
            .unwrap_or_else(|e| panic!("{} table build failed: {e}", case.name));
        if !table.is_clean() {
            // A conflicted grammar is reported, not silently guessed. Its
            // language may still be parsed by Earley; agreement is only
            // meaningful for tables the LALR parser can execute.
            continue;
        }
        clean += 1;
        for input in case.positives.iter().chain(case.negatives.iter()) {
            let lexed = grammar.tokenize(input);
            if lexed.has_errors() || lexed.truncated {
                continue;
            }
            let earley = accepts(&grammar, &lexed.tokens, EarleyLimits::default())
                .unwrap_or_else(|e| panic!("{} Earley error on {input:?}: {e}", case.name));
            let lalr = lalr_parse(&grammar, &table, &lexed.tokens, ParseLimits::default());
            let lalr_ok = lalr.is_ok();
            assert_eq!(
                earley, lalr_ok,
                "{} disagrees on {input:?}: earley={earley} lalr={lalr_ok} {:?}",
                case.name,
                lalr.err().map(|e| e.describe(&grammar))
            );
            if lalr_ok {
                let result = lalr.unwrap();
                let mut indices = Vec::new();
                result.tree.token_indices(&mut indices);
                assert_eq!(
                    indices,
                    (0..lexed.tokens.len()).collect::<Vec<_>>(),
                    "{} LALR tree did not cover the token stream for {input:?}",
                    case.name
                );
            }
            checked += 1;
        }
    }
    assert!(
        clean >= 95,
        "expected at least 95 clean LALR tables, found {clean}"
    );
    assert!(checked >= 700, "only {checked} agreement checks ran");
}

#[test]
fn unambiguous_grammars_build_the_same_ast_from_either_parser() {
    let mut compared = 0usize;
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        let table = build_default(&grammar).unwrap();
        if !table.is_clean() {
            continue;
        }
        for input in &case.positives {
            let tokens = common::tokenize(&grammar, input);
            let earley = earley_parse(&grammar, &tokens, EarleyLimits::default())
                .unwrap_or_else(|e| panic!("{}: {e}", case.name));
            if earley.ambiguity.ambiguous {
                continue;
            }
            let lalr = lalr_parse(&grammar, &table, &tokens, ParseLimits::default())
                .unwrap_or_else(|e| panic!("{}: {}", case.name, e.describe(&grammar)));
            let builder = AstBuilder::new(&grammar);
            let earley_ast = builder
                .build_with_tokens(&earley.tree, &tokens)
                .unwrap_or_else(|e| panic!("{}: {e}", case.name));
            let lalr_ast = builder
                .build_with_tokens(&lalr.tree, &tokens)
                .unwrap_or_else(|e| panic!("{}: {e}", case.name));
            assert_eq!(
                earley_ast, lalr_ast,
                "{} ASTs differ for {input:?}",
                case.name
            );
            compared += 1;
        }
    }
    assert!(compared >= 200, "only {compared} AST comparisons ran");
}

#[test]
fn precedence_grammars_are_lalr_clean_but_earley_ambiguous() {
    let cases = common::all_cases();
    let mut precedence = 0usize;
    for case in cases.iter().filter(|c| c.name.starts_with("precedence-")) {
        let grammar = common::compile(case);
        let table = build_default(&grammar).unwrap();
        assert!(table.is_clean(), "{} should resolve with precedence", case.name);
        assert!(
            !table.conflicts.is_empty(),
            "{} should expose resolved conflicts",
            case.name
        );
        let input = &case.positives[2];
        let tokens = common::tokenize(&grammar, input);
        let earley = earley_parse(&grammar, &tokens, EarleyLimits::default()).unwrap();
        assert!(
            earley.ambiguity.ambiguous,
            "{} should be ambiguous to Earley for {input:?}",
            case.name
        );
        precedence += 1;
    }
    assert_eq!(precedence, 20);
}

#[test]
fn conflicted_tables_never_claim_a_clean_parse() {
    // Dangling else is ambiguous and LALR-conflicted. The parser must refuse
    // rather than pick a branch.
    let grammar = braid_grammar::Grammar::parse(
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
    let table = build_default(&grammar).unwrap();
    assert!(!table.is_clean());
    let tokens = grammar.tokenize("if other then if other then other else other").tokens;
    let error = lalr_parse(&grammar, &table, &tokens, ParseLimits::default()).unwrap_err();
    assert!(error.describe(&grammar).contains("conflict"));
}
