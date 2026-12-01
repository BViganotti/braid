//! Concrete parse trees shared by the Earley and LALR parsers.
//!
//! A tree is fully materialized: children reference concrete productions and
//! token indices, never a parse-forest alternative. Ambiguity lives in the
//! Earley forest; once a tree is selected it is a plain value.

use crate::span::Span;

/// A lexical token produced by the grammar scanner.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Token {
    /// Index into [`crate::grammar::Grammar::terminals`].
    pub terminal: usize,
    /// Exact source text of the token.
    pub text: String,
    /// Byte span in the original input.
    pub span: Span,
    /// Synthetic tokens come from error recovery and have no source extent.
    pub synthetic: bool,
}

impl Token {
    pub fn new(terminal: usize, text: impl Into<String>, span: Span) -> Self {
        Self {
            terminal,
            text: text.into(),
            span,
            synthetic: false,
        }
    }

    pub fn synthetic(terminal: usize, text: impl Into<String>, at: usize) -> Self {
        Self {
            terminal,
            text: text.into(),
            span: Span::empty(at),
            synthetic: true,
        }
    }
}

/// A node of a concrete parse tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseNode {
    /// A terminal leaf. `index` points into the token vector used for parsing.
    Token {
        terminal: usize,
        index: usize,
        span: Span,
    },
    /// A production application.
    Branch {
        production: usize,
        lhs: usize,
        start: usize,
        end: usize,
        children: Vec<ParseNode>,
    },
}

impl ParseNode {
    pub fn token(terminal: usize, index: usize, span: Span) -> Self {
        ParseNode::Token {
            terminal,
            index,
            span,
        }
    }

    pub fn branch(
        production: usize,
        lhs: usize,
        start: usize,
        end: usize,
        children: Vec<ParseNode>,
    ) -> Self {
        ParseNode::Branch {
            production,
            lhs,
            start,
            end,
            children,
        }
    }

    pub fn span(&self) -> Span {
        match self {
            ParseNode::Token { span, .. } => *span,
            ParseNode::Branch { start, end, .. } => Span::new(*start, *end),
        }
    }

    pub fn is_token(&self) -> bool {
        matches!(self, ParseNode::Token { .. })
    }

    pub fn children(&self) -> &[ParseNode] {
        match self {
            ParseNode::Token { .. } => &[],
            ParseNode::Branch { children, .. } => children,
        }
    }

    /// Counts branches and leaves, saturating at `usize::MAX`.
    pub fn node_count(&self) -> usize {
        let mut n = 1usize;
        for child in self.children() {
            n = n.saturating_add(child.node_count());
        }
        n
    }

    pub fn depth(&self) -> usize {
        1 + self
            .children()
            .iter()
            .map(ParseNode::depth)
            .max()
            .unwrap_or(0)
    }

    /// Token indices referenced by the tree, in left-to-right order.
    pub fn token_indices(&self, out: &mut Vec<usize>) {
        match self {
            ParseNode::Token { index, .. } => out.push(*index),
            ParseNode::Branch { children, .. } => {
                for child in children {
                    child.token_indices(out);
                }
            }
        }
    }

    /// Indented rendering used by docs, tests and the Studio fallback view.
    pub fn render(&self, grammar_rule_names: &[String], terminal_names: &[String]) -> String {
        let mut out = String::new();
        self.render_into(&mut out, 0, grammar_rule_names, terminal_names);
        out
    }

    fn render_into(
        &self,
        out: &mut String,
        depth: usize,
        rules: &[String],
        terminals: &[String],
    ) {
        for _ in 0..depth {
            out.push_str("  ");
        }
        match self {
            ParseNode::Token { terminal, index, .. } => {
                let name = terminals.get(*terminal).map(String::as_str).unwrap_or("?");
                out.push_str(&format!("{name} #{index}\n"));
            }
            ParseNode::Branch {
                production,
                lhs,
                children,
                ..
            } => {
                let name = rules.get(*lhs).map(String::as_str).unwrap_or("?");
                out.push_str(&format!("{name} (p{production})\n"));
                for child in children {
                    child.render_into(out, depth + 1, rules, terminals);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(t: usize, i: usize, at: usize) -> ParseNode {
        ParseNode::token(t, i, Span::new(at, at + 1))
    }

    #[test]
    fn counts_depth_and_token_order() {
        let tree = ParseNode::branch(
            0,
            0,
            0,
            2,
            vec![
                leaf(0, 0, 0),
                ParseNode::branch(1, 1, 1, 2, vec![leaf(1, 1, 1)]),
            ],
        );
        assert_eq!(tree.node_count(), 4);
        assert_eq!(tree.depth(), 3);
        let mut indices = Vec::new();
        tree.token_indices(&mut indices);
        assert_eq!(indices, vec![0, 1]);
        assert_eq!(tree.span(), Span::new(0, 2));
        assert!(!tree.is_token());
        assert_eq!(tree.children().len(), 2);
    }

    #[test]
    fn render_names_everything() {
        let tree = ParseNode::branch(3, 1, 0, 1, vec![leaf(2, 0, 0)]);
        let out = tree.render(&["lhs".into(), "Other".into()], &["T0".into(), "T1".into(), "NUM".into()]);
        assert!(out.contains("Other (p3)"));
        assert!(out.contains("NUM #0"));
        assert_eq!(leaf(0, 0, 4).span(), Span::new(4, 5));
        assert!(leaf(0, 0, 4).is_token());
        assert_eq!(leaf(0, 0, 4).children().len(), 0);
    }

    #[test]
    fn synthetic_tokens_have_empty_spans() {
        let tok = Token::synthetic(1, "+", 7);
        assert!(tok.synthetic);
        assert_eq!(tok.span, Span::empty(7));
        let real = Token::new(1, "+", Span::new(6, 7));
        assert!(!real.synthetic);
    }
}
