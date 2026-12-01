//! Scanner contract: longest match, ties, ignores, spans and limits.

use braid_grammar::{Grammar, LexLimits, Span};

fn grammar() -> Grammar {
    Grammar::parse(
        r#"
        %token IF "if"
        %token ID /[a-z]+/
        %token NUM /[0-9]+/
        %token PLUS "+"
        %token LBRACE "{"
        %token RBRACE "}"
        %token STRING /"([^"\\]|\\.)*"/
        %ignore WS /[ \t\r\n]+/
        %ignore COMMENT /\/\/[^\n]*/
        s : s item | item ;
        item : IF | ID | NUM | PLUS | LBRACE | RBRACE | STRING ;
        "#,
    )
    .unwrap()
}

#[test]
fn longest_match_and_declaration_order_are_deterministic() {
    let grammar = grammar();
    let result = grammar.tokenize("iffy if 12");
    assert!(result.ok(), "{:?}", result.errors);
    assert_eq!(result.token_texts(), vec!["iffy", "if", "12"]);
    assert_eq!(result.tokens[0].terminal, 1);
    assert_eq!(result.tokens[1].terminal, 0);

    let grammar = Grammar::parse("%token A \"a\"\n%token AB \"ab\"\ns : A AB ;").unwrap();
    let result = grammar.tokenize("ab");
    assert_eq!(result.tokens.len(), 1);
    assert_eq!(result.tokens[0].terminal, 1);
}

#[test]
fn ignores_record_spans_and_comments_do_not_leak() {
    let grammar = grammar();
    let input = "  // hello\nif 12 // tail";
    let result = grammar.tokenize(input);
    assert!(result.ok(), "{:?}", result.errors);
    assert_eq!(result.token_texts(), vec!["if", "12"]);
    assert!(!result.ignored.is_empty());
    for span in &result.ignored {
        assert!(input.get(span.start..span.end).is_some());
    }
    assert_eq!(result.tokens[0].span, Span::new(11, 13));
    assert_eq!(result.tokens[1].span, Span::new(14, 16));
}

#[test]
fn strings_keep_escapes_and_unicode_spans_are_byte_accurate() {
    let grammar = grammar();
    let input = "\"a\\\"b\" \"é😀\"";
    let result = grammar.tokenize(input);
    assert!(result.ok(), "{:?}", result.errors);
    assert_eq!(result.tokens.len(), 2);
    assert_eq!(result.tokens[0].text, "\"a\\\"b\"");
    assert_eq!(result.tokens[1].text, "\"é😀\"");
    assert!(input.get(result.tokens[1].span.start..result.tokens[1].span.end).is_some());
    assert_eq!(result.tokens[1].span.end, input.len());
}

#[test]
fn lexical_errors_have_spans_and_respect_the_budget() {
    let grammar = grammar();
    let result = grammar.tokenize_with_limits(
        "if @ if # if $",
        LexLimits {
            max_errors: 2,
            ..LexLimits::default()
        },
    );
    assert!(result.has_errors());
    assert_eq!(result.tokens.len(), 3);
    assert!(result.errors.iter().any(|d| d.code == "L003"));
    assert!(result.errors.iter().any(|d| d.code == "L004"));
    assert!(result.errors.iter().all(|d| d.span.is_some()));
}

#[test]
fn token_and_byte_limits_mark_truncation() {
    let grammar = grammar();
    let result = grammar.tokenize_with_limits(
        "if if if if if",
        LexLimits {
            max_tokens: 3,
            ..LexLimits::default()
        },
    );
    assert!(result.truncated);
    assert_eq!(result.tokens.len(), 3);
    assert!(result.errors.iter().any(|d| d.code == "L002"));

    let result = grammar.tokenize_with_limits(
        "if if if",
        LexLimits {
            max_input_bytes: 2,
            ..LexLimits::default()
        },
    );
    assert!(result.truncated);
    assert!(result.errors.iter().any(|d| d.code == "L001"));
}

#[test]
fn empty_and_ignored_only_inputs_are_clean() {
    let grammar = grammar();
    for input in ["", "   ", "\n\t", "// comment only"] {
        let result = grammar.tokenize(input);
        assert!(result.ok(), "{input:?}: {:?}", result.errors);
        assert!(result.tokens.is_empty());
    }
}

#[test]
fn literal_terminals_can_include_spaces_and_newlines() {
    let grammar = Grammar::parse("%token TWO \"  \"\ns : TWO TWO ;").unwrap();
    let result = grammar.tokenize("    ");
    assert!(result.ok());
    assert_eq!(result.tokens.len(), 2);
    assert!(result.tokens.iter().all(|t| t.text == "  "));
}

#[test]
fn tokenize_result_helpers_are_consistent() {
    let grammar = grammar();
    let result = grammar.tokenize("if");
    assert!(result.ok());
    assert!(!result.has_errors());
    assert_eq!(result.input_len, 2);
    assert_eq!(result.token_texts(), vec!["if"]);
}
