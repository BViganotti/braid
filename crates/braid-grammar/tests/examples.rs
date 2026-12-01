use braid_grammar::Grammar;

fn example(name: &str) -> String {
    let path = format!("{}/../../examples/{name}.braid", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

fn input(name: &str) -> String {
    let path = format!("{}/../../examples/inputs/{name}.txt", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

#[test]
fn all_example_grammars_load_cleanly() {
    for name in ["calc", "json", "mini", "ambiguous", "lists"] {
        let src = example(name);
        let grammar = Grammar::parse(&src).unwrap_or_else(|d| panic!("{name}: {d:#?}"));
        assert!(!grammar.productions.is_empty(), "{name}");
        assert!(!grammar.summary().is_empty(), "{name}");
    }
}

#[test]
fn example_inputs_tokenize_without_errors() {
    for name in ["calc", "json", "mini", "ambiguous", "lists"] {
        let grammar = Grammar::parse(&example(name)).unwrap();
        let result = grammar.tokenize(&input(name));
        assert!(result.ok(), "{name}: {:?}", result.errors);
        assert!(!result.tokens.is_empty(), "{name}");
    }
}

#[test]
fn calc_input_has_expected_token_count() {
    let grammar = Grammar::parse(&example("calc")).unwrap();
    let result = grammar.tokenize(&input("calc"));
    assert_eq!(
        result.token_texts(),
        vec!["1", "+", "2", "*", "(", "3", "-", "4", ")", "^", "5"]
    );
}
