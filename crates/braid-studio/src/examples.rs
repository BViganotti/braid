//! Built-in examples compiled into the Studio binary.
//!
//! The files live in `examples/`; `include_str!` embeds them so the Studio
//! works with no filesystem access and no network.

/// One built-in grammar and its sample input.
#[derive(Clone, Copy, Debug)]
pub struct Example {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub grammar: &'static str,
    pub input: &'static str,
}

macro_rules! embed {
    ($id:literal, $title:literal, $desc:literal, $grammar:literal, $input:literal) => {
        Example {
            id: $id,
            title: $title,
            description: $desc,
            grammar: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/", $grammar)),
            input: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/inputs/", $input)),
        }
    };
}

/// JSON first: it is unambiguous and is the best first-run demo.
pub const EXAMPLES: &[Example] = &[
    embed!(
        "json",
        "JSON",
        "Unambiguous recursive object/array grammar with lists and literal terminals.",
        "json.braid",
        "json.txt"
    ),
    embed!(
        "calc",
        "Calculator",
        "Ambiguous expression grammar with precedence. Earley sees every derivation; LALR resolves the conflicts.",
        "calc.braid",
        "calc.txt"
    ),
    embed!(
        "mini",
        "Mini language",
        "Statements, blocks, comments, strings and an intentionally classic expression grammar.",
        "mini.braid",
        "mini.txt"
    ),
    embed!(
        "lists",
        "Lists",
        "Nullable and left-recursive list productions with explicit list actions.",
        "lists.braid",
        "lists.txt"
    ),
    embed!(
        "ambiguous",
        "Dangling else",
        "A deliberately ambiguous grammar for ambiguity witnesses and an unresolved LALR shift/reduce conflict.",
        "ambiguous.braid",
        "ambiguous.txt"
    ),
];

pub fn find(id: &str) -> Option<&'static Example> {
    EXAMPLES.iter().find(|example| example.id == id)
}

pub fn default_example() -> &'static Example {
    &EXAMPLES[0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use braid_grammar::Grammar;

    #[test]
    fn every_embedded_example_parses_and_tokenizes() {
        for example in EXAMPLES {
            let grammar = Grammar::parse(example.grammar)
                .unwrap_or_else(|d| panic!("{}: {d:#?}", example.id));
            let result = grammar.tokenize(example.input);
            assert!(result.ok(), "{}: {:?}", example.id, result.errors);
            assert!(!result.tokens.is_empty(), "{}", example.id);
            assert!(!example.description.is_empty());
        }
    }

    #[test]
    fn lookup_and_default() {
        assert_eq!(default_example().id, "json");
        assert_eq!(find("calc").map(|e| e.title), Some("Calculator"));
        assert!(find("missing").is_none());
    }
}
