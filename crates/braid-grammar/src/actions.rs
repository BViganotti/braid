//! Semantic-action expressions.
//!
//! Braid actions are data, not executable user code. A production action can
//! select an RHS child (`$1`), produce a string literal, or call one of a
//! small set of tree constructors. This keeps grammar loading deterministic,
//! sandboxed and round-trippable.

use crate::diagnostic::{Diagnostic, Diagnostics};
use crate::lexer::{DslToken, DslTokenKind};
use crate::span::Span;

/// Maximum nesting of action calls.
pub const MAX_ACTION_DEPTH: usize = 32;
/// Maximum number of arguments in one call.
pub const MAX_ACTION_ARGS: usize = 64;

/// A semantic action attached to a production.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionExpr {
    /// Build a node named after the production's left-hand side.
    Default,
    /// Reference the 1-based RHS child at this index.
    Child { index: usize, span: Span },
    /// A synthetic string value. It does not contribute source text.
    Str { value: String, span: Span },
    /// A tree-constructor call.
    Call {
        name: String,
        args: Vec<ActionExpr>,
        span: Span,
    },
}

impl ActionExpr {
    pub fn span(&self) -> Option<Span> {
        match self {
            ActionExpr::Default => None,
            ActionExpr::Child { span, .. }
            | ActionExpr::Str { span, .. }
            | ActionExpr::Call { span, .. } => Some(*span),
        }
    }

    /// Renders the action back to DSL source.
    pub fn to_source(&self) -> String {
        match self {
            ActionExpr::Default => String::new(),
            ActionExpr::Child { index, .. } => format!("${index}"),
            ActionExpr::Str { value, .. } => format!("\"{}\"", escape(value)),
            ActionExpr::Call { name, args, .. } => {
                let args = args
                    .iter()
                    .map(ActionExpr::to_source)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{name}({args})")
            }
        }
    }

    /// Visits every child reference in the expression.
    pub fn children_used(&self, out: &mut Vec<usize>) {
        match self {
            ActionExpr::Default | ActionExpr::Str { .. } => {}
            ActionExpr::Child { index, .. } => out.push(*index),
            ActionExpr::Call { args, .. } => {
                for arg in args {
                    arg.children_used(out);
                }
            }
        }
    }

    fn depth(&self) -> usize {
        match self {
            ActionExpr::Default | ActionExpr::Child { .. } | ActionExpr::Str { .. } => 1,
            ActionExpr::Call { args, .. } => {
                1 + args.iter().map(ActionExpr::depth).max().unwrap_or(0)
            }
        }
    }
}

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

/// Parses the action expression beginning at `tokens[cursor]`.
///
/// Returns the expression and the number of tokens consumed. Errors are
/// reported to `diagnostics`; a best-effort expression is still returned so
/// the caller can continue parsing later rules.
pub fn parse_action(tokens: &[DslToken], cursor: usize, diagnostics: &mut Diagnostics) -> (ActionExpr, usize) {
    let mut parser = ActionParser {
        tokens,
        pos: cursor,
        diagnostics,
        depth: 0,
    };
    let expr = parser.expression();
    let consumed = parser.pos.saturating_sub(cursor);
    (expr, consumed)
}

struct ActionParser<'a> {
    tokens: &'a [DslToken],
    pos: usize,
    diagnostics: &'a mut Diagnostics,
    depth: usize,
}

impl<'a> ActionParser<'a> {
    fn peek(&self) -> &DslTokenKind {
        self.tokens
            .get(self.pos)
            .map(|t| &t.kind)
            .unwrap_or(&DslTokenKind::Eof)
    }

    fn span(&self) -> Span {
        self.tokens
            .get(self.pos)
            .map(|t| t.span)
            .unwrap_or_default()
    }

    fn bump(&mut self) -> DslTokenKind {
        let kind = self.peek().clone();
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
        kind
    }

    fn error(&mut self, code: &'static str, message: impl Into<String>, span: Span) {
        self.diagnostics
            .push(Diagnostic::error(code, message).with_span(span));
    }

    fn recover(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                DslTokenKind::LParen => {
                    depth += 1;
                    self.bump();
                }
                DslTokenKind::RParen => {
                    self.bump();
                    if depth == 0 {
                        return;
                    }
                    depth -= 1;
                }
                DslTokenKind::Comma | DslTokenKind::Pipe | DslTokenKind::Semi | DslTokenKind::Eof => {
                    if depth == 0 {
                        return;
                    }
                    self.bump();
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn expression(&mut self) -> ActionExpr {
        self.depth += 1;
        let result = if self.depth > MAX_ACTION_DEPTH {
            self.error(
                "G100",
                format!("action nesting exceeds {MAX_ACTION_DEPTH}"),
                self.span(),
            );
            self.recover();
            ActionExpr::Default
        } else {
            self.expression_inner()
        };
        self.depth = self.depth.saturating_sub(1);
        result
    }

    fn expression_inner(&mut self) -> ActionExpr {
        let start = self.span();
        match self.peek().clone() {
            DslTokenKind::Dollar => {
                self.bump();
                match self.peek().clone() {
                    DslTokenKind::Number(n) => {
                        self.bump();
                        let end = self.tokens.get(self.pos - 1).map(|t| t.span).unwrap_or(start);
                        if n == 0 {
                            self.error(
                                "G101",
                                "`$0` is invalid; RHS children are 1-based",
                                start.merge(end),
                            );
                        }
                        ActionExpr::Child {
                            index: n as usize,
                            span: start.merge(end),
                        }
                    }
                    other => {
                        self.error(
                            "G102",
                            format!("expected a child number after `$`, found {}", other.describe()),
                            start,
                        );
                        ActionExpr::Default
                    }
                }
            }
            DslTokenKind::String(value) => {
                self.bump();
                let end = self.tokens.get(self.pos - 1).map(|t| t.span).unwrap_or(start);
                ActionExpr::Str {
                    value,
                    span: start.merge(end),
                }
            }
            DslTokenKind::Ident(name) => {
                self.bump();
                if !matches!(self.peek(), DslTokenKind::LParen) {
                    self.error(
                        "G103",
                        format!("expected `(` after action builder `{name}`"),
                        start,
                    );
                    return ActionExpr::Default;
                }
                self.bump();
                let mut args = Vec::new();
                if matches!(self.peek(), DslTokenKind::RParen) {
                    self.bump();
                } else {
                    loop {
                        if args.len() >= MAX_ACTION_ARGS {
                            self.error(
                                "G104",
                                format!("action call has more than {MAX_ACTION_ARGS} arguments"),
                                self.span(),
                            );
                            self.recover();
                            break;
                        }
                        args.push(self.expression());
                        match self.peek() {
                            DslTokenKind::Comma => {
                                self.bump();
                                if matches!(self.peek(), DslTokenKind::RParen) {
                                    self.bump();
                                    break;
                                }
                            }
                            DslTokenKind::RParen => {
                                self.bump();
                                break;
                            }
                            other => {
                                self.error(
                                    "G105",
                                    format!("expected `,` or `)` in action, found {}", other.describe()),
                                    self.span(),
                                );
                                self.recover();
                                break;
                            }
                        }
                    }
                }
                let end = self
                    .tokens
                    .get(self.pos.saturating_sub(1))
                    .map(|t| t.span)
                    .unwrap_or(start);
                ActionExpr::Call {
                    name,
                    args,
                    span: start.merge(end),
                }
            }
            other => {
                self.error(
                    "G106",
                    format!("expected an action expression, found {}", other.describe()),
                    start,
                );
                self.bump();
                ActionExpr::Default
            }
        }
    }
}

/// Validates an action against a production RHS length and symbol shape.
///
/// `rhs_is_terminal` is indexed like the RHS and lets the validator check that
/// `text(...)` really points at a token.
pub fn validate_action(
    action: &ActionExpr,
    rhs_len: usize,
    rhs_is_terminal: &[bool],
    diagnostics: &mut Diagnostics,
) {
    if action.depth() > MAX_ACTION_DEPTH {
        diagnostics.push(
            Diagnostic::error(
                "G107",
                format!("action nesting exceeds {MAX_ACTION_DEPTH}"),
            )
            .with_optional_span(action.span()),
        );
        return;
    }
    let mut used = Vec::new();
    action.children_used(&mut used);
    for index in used {
        if index == 0 || index > rhs_len {
            diagnostics.push(
                Diagnostic::error(
                    "G108",
                    format!("`${index}` is outside the production's {rhs_len} RHS symbols"),
                )
                .with_optional_span(action.span()),
            );
        }
    }
    validate_call(action, rhs_is_terminal, diagnostics);
}

fn validate_call(action: &ActionExpr, rhs_is_terminal: &[bool], diagnostics: &mut Diagnostics) {
    let ActionExpr::Call { name, args, span } = action else {
        return;
    };
    match name.as_str() {
        "node" | "empty" => {
            if args.is_empty() {
                diagnostics.push(
                    Diagnostic::error(
                        "G109",
                        format!("`{name}` requires a string kind as its first argument"),
                    )
                    .with_span(*span),
                );
            } else if !matches!(args[0], ActionExpr::Str { .. }) {
                diagnostics.push(
                    Diagnostic::error(
                        "G110",
                        format!("`{name}` kind must be a string literal"),
                    )
                    .with_span(args[0].span().unwrap_or(*span)),
                );
            }
            if name == "empty" && args.len() > 1 {
                diagnostics.push(
                    Diagnostic::error(
                        "G111",
                        "`empty` takes only a kind string and builds a childless node",
                    )
                    .with_span(*span),
                );
            }
        }
        "text" => {
            if args.len() != 1 {
                diagnostics.push(
                    Diagnostic::error("G112", "`text` takes exactly one child reference")
                        .with_span(*span),
                );
            } else if let ActionExpr::Child { index, .. } = &args[0] {
                match rhs_is_terminal.get(index.saturating_sub(1)) {
                    Some(true) => {}
                    Some(false) => diagnostics.push(
                        Diagnostic::error(
                            "G113",
                            format!("`text(${index})` refers to a nonterminal, not a token"),
                        )
                        .with_span(*span),
                    ),
                    None => {}
                }
            } else if !matches!(args[0], ActionExpr::Str { .. }) {
                diagnostics.push(
                    Diagnostic::error(
                        "G114",
                        "`text` expects a token child reference such as `text($1)`",
                    )
                    .with_span(*span),
                );
            }
        }
        "list" => {}
        "pass" => {
            if args.len() != 1 {
                diagnostics.push(
                    Diagnostic::error("G115", "`pass` takes exactly one expression")
                        .with_span(*span),
                );
            }
        }
        other => {
            diagnostics.push(
                Diagnostic::error(
                    "G116",
                    format!(
                        "unknown action builder `{other}`; expected node, list, text, pass or empty"
                    ),
                )
                .with_span(*span),
            );
        }
    }
    for arg in args {
        validate_call(arg, rhs_is_terminal, diagnostics);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn action(src: &str) -> (ActionExpr, Diagnostics) {
        let lexed = lex(src);
        let mut d = Diagnostics::new();
        let (expr, _) = parse_action(&lexed.tokens, 0, &mut d);
        (expr, d)
    }

    #[test]
    fn parses_children_strings_and_calls() {
        let (expr, d) = action(r#"node("add", $1, "+", list($2, text($3)))"#);
        assert!(!d.has_errors(), "{d:?}");
        assert_eq!(expr.to_source(), r#"node("add", $1, "+", list($2, text($3)))"#);
        let mut used = Vec::new();
        expr.children_used(&mut used);
        assert_eq!(used, vec![1, 2, 3]);
    }

    #[test]
    fn parses_bare_values() {
        assert_eq!(action("$2").0.to_source(), "$2");
        assert_eq!(action(r#""tag""#).0.to_source(), r#""tag""#);
        assert_eq!(action("$2").0.span().unwrap().start, 0);
    }

    #[test]
    fn validates_bounds_and_terminal_text() {
        let mut d = Diagnostics::new();
        validate_action(&action("$3").0, 2, &[true, false], &mut d);
        assert!(d.has_errors());
        assert!(d.iter().any(|x| x.code == "G108"));

        let mut d = Diagnostics::new();
        validate_action(&action("text($2)").0, 2, &[true, false], &mut d);
        assert!(d.iter().any(|x| x.code == "G113"));

        let mut d = Diagnostics::new();
        validate_action(&action("text($1)").0, 2, &[true, false], &mut d);
        assert!(!d.has_errors());
    }

    #[test]
    fn rejects_unknown_builders_and_bad_kinds() {
        for src in [r#"bogus("x")"#, "node(1)", "empty(\"x\", $1)", "text()", "pass($1, $2)"] {
            let mut d = Diagnostics::new();
            validate_action(&action(src).0, 2, &[true, false], &mut d);
            assert!(d.has_errors(), "{src} should be invalid");
        }
    }

    #[test]
    fn recovers_from_syntax_errors() {
        for src in ["$", "$0", "node", "node(", "node(,)", "node(\"x\" $1)", "nested(unknown)"] {
            let (_, d) = action(src);
            assert!(d.has_errors() || src == "nested(unknown)", "{src}");
        }
    }

    #[test]
    fn escapes_round_trip() {
        let (expr, d) = action(r#""a\nb\"c\\d""#);
        assert!(!d.has_errors());
        assert_eq!(expr.to_source(), r#""a\nb\"c\\d""#);
    }

    #[test]
    fn depth_is_bounded() {
        let mut src = String::from("$1");
        for _ in 0..40 {
            src = format!("list({src})");
        }
        let (_, d) = action(&src);
        assert!(d.iter().any(|x| x.code == "G100"));
    }
}
