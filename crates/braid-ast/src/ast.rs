//! AST values, action evaluation and serialization.

use braid_grammar::{ActionExpr, Grammar, ParseNode, Span, Symbol};
use std::fmt;

/// A value produced by a semantic action.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Node(Node),
    Text(TextValue),
    /// A synthetic string produced by a string literal in an action. It does
    /// not contribute to source reconstruction.
    Str(String),
    List(ListValue),
    Nil,
}

/// A token leaf retained by the AST.
#[derive(Clone, Debug, PartialEq)]
pub struct TextValue {
    pub text: String,
    pub terminal: usize,
    pub terminal_name: String,
    pub span: Span,
    pub token_index: usize,
}

/// A list produced by the `list(...)` builder.
#[derive(Clone, Debug, PartialEq)]
pub struct ListValue {
    pub items: Vec<Value>,
    pub span: Span,
}

/// A constructed AST node.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub kind: String,
    /// Nonterminal this node came from.
    pub rule: String,
    pub production: usize,
    pub span: Span,
    pub children: Vec<Value>,
}

impl Node {
    pub fn new(kind: impl Into<String>, rule: impl Into<String>, span: Span) -> Self {
        Self {
            kind: kind.into(),
            rule: rule.into(),
            production: 0,
            span,
            children: Vec::new(),
        }
    }

    pub fn with_children(mut self, children: Vec<Value>) -> Self {
        self.children = children;
        self
    }

    pub fn is_leaf(&self) -> bool {
        self.children.is_empty()
    }

    pub fn child_nodes(&self) -> impl Iterator<Item = &Node> {
        self.children.iter().filter_map(|value| match value {
            Value::Node(node) => Some(node),
            Value::List(list) => list.items.iter().find_map(|v| match v {
                Value::Node(n) => Some(n),
                _ => None,
            }),
            _ => None,
        })
    }
}

impl Value {
    pub fn as_node(&self) -> Option<&Node> {
        match self {
            Value::Node(node) => Some(node),
            _ => None,
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Value::Text(text) => Some(text.text.as_str()),
            Value::Str(text) => Some(text.as_str()),
            _ => None,
        }
    }

    /// Appends token text in source order. Synthetic strings and list
    /// separators do not contribute.
    pub fn reconstruct_into(&self, out: &mut String) {
        match self {
            Value::Node(node) => {
                for child in &node.children {
                    child.reconstruct_into(out);
                }
            }
            Value::Text(text) => out.push_str(&text.text),
            Value::Str(_) => {}
            Value::List(list) => {
                for item in &list.items {
                    item.reconstruct_into(out);
                }
            }
            Value::Nil => {}
        }
    }
}

/// Reconstructs the significant source text covered by an AST.
pub fn reconstruct(node: &Node) -> String {
    let mut out = String::new();
    Value::Node(node.clone()).reconstruct_into(&mut out);
    out
}

/// Reconstructs a value.
pub fn reconstruct_value(value: &Value) -> String {
    let mut out = String::new();
    value.reconstruct_into(&mut out);
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AstLimits {
    pub max_nodes: usize,
    pub max_depth: usize,
}

impl Default for AstLimits {
    fn default() -> Self {
        Self {
            max_nodes: 400_000,
            max_depth: 2_048,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AstError {
    UnknownProduction(usize),
    ChildOutOfRange { production: usize, index: usize, len: usize },
    ExpectedToken,
    ExpectedKindString,
    UnknownBuilder(String),
    Limit(String),
    NotANode,
}

impl fmt::Display for AstError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AstError::UnknownProduction(p) => write!(f, "unknown production {p}"),
            AstError::ChildOutOfRange {
                production,
                index,
                len,
            } => write!(
                f,
                "action on production {production} references child ${index} of {len}"
            ),
            AstError::ExpectedToken => write!(f, "action expected a token value"),
            AstError::ExpectedKindString => write!(f, "node kind must be a string"),
            AstError::UnknownBuilder(name) => write!(f, "unknown AST builder `{name}`"),
            AstError::Limit(message) => write!(f, "AST limit: {message}"),
            AstError::NotANode => write!(f, "AST root is not a node"),
        }
    }
}

impl std::error::Error for AstError {}

/// Builds ASTs from concrete parse trees using the grammar's actions.
#[derive(Debug)]
pub struct AstBuilder<'g> {
    grammar: &'g Grammar,
    limits: AstLimits,
}

impl<'g> AstBuilder<'g> {
    pub fn new(grammar: &'g Grammar) -> Self {
        Self {
            grammar,
            limits: AstLimits::default(),
        }
    }

    pub fn with_limits(mut self, limits: AstLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Builds an AST root. If the start production's action yields a non-node
    /// value, it is wrapped in a node named after the start symbol so the
    /// result is always a tree.
    pub fn build(&self, tree: &ParseNode) -> Result<Node, AstError> {
        let mut budget = self.limits.max_nodes;
        let value = self.evaluate(tree, 0, &mut budget)?;
        match value {
            Value::Node(node) => Ok(node),
            other => {
                let (rule, production, span) = match tree {
                    ParseNode::Branch {
                        production,
                        lhs,
                        start,
                        end,
                        ..
                    } => (
                        self.grammar.nonterminal_name(*lhs).to_string(),
                        *production,
                        Span::new(*start, *end),
                    ),
                    ParseNode::Token { span, .. } => {
                        (self.grammar.nonterminal_name(self.grammar.start).to_string(), 0, *span)
                    }
                };
                Ok(Node {
                    kind: rule.clone(),
                    rule,
                    production,
                    span,
                    children: vec![other],
                })
            }
        }
    }

    pub fn evaluate(&self, tree: &ParseNode, depth: usize, budget: &mut usize) -> Result<Value, AstError> {
        if depth > self.limits.max_depth {
            return Err(AstError::Limit(format!(
                "nesting exceeds {}",
                self.limits.max_depth
            )));
        }
        if *budget == 0 {
            return Err(AstError::Limit(format!(
                "node count exceeds {}",
                self.limits.max_nodes
            )));
        }
        *budget -= 1;
        match tree {
            ParseNode::Token { terminal, index, span } => Ok(Value::Text(TextValue {
                text: {
                    // The token text is not stored in a ParseNode. Callers that
                    // need full text use `build_with_tokens`; a bare tree gets
                    // a synthetic marker.
                    String::new()
                },
                terminal: *terminal,
                terminal_name: self.grammar.terminal_name(*terminal).to_string(),
                span: *span,
                token_index: *index,
            })),
            ParseNode::Branch {
                production,
                lhs,
                start,
                end,
                children,
            } => {
                let Some(prod) = self.grammar.production(*production) else {
                    return Err(AstError::UnknownProduction(*production));
                };
                let span = Span::new(*start, *end);
                match &prod.action {
                    ActionExpr::Default => {
                        let mut values = Vec::with_capacity(children.len());
                        for (index, child) in children.iter().enumerate() {
                            let value = self.evaluate(child, depth + 1, budget)?;
                            let _ = index;
                            values.push(value);
                        }
                        Ok(Value::Node(Node {
                            kind: self.grammar.nonterminal_name(*lhs).to_string(),
                            rule: self.grammar.nonterminal_name(*lhs).to_string(),
                            production: *production,
                            span,
                            children: values,
                        }))
                    }
                    action => {
                        let value = self.evaluate_action(action, children, *production, span, depth, budget)?;
                        Ok(value)
                    }
                }
            }
        }
    }

    fn evaluate_action(
        &self,
        action: &ActionExpr,
        children: &[ParseNode],
        production: usize,
        span: Span,
        depth: usize,
        budget: &mut usize,
    ) -> Result<Value, AstError> {
        match action {
            ActionExpr::Default => {
                let mut values = Vec::with_capacity(children.len());
                for child in children {
                    values.push(self.evaluate(child, depth + 1, budget)?);
                }
                let node = self.grammar.production(production).ok_or(
                    AstError::UnknownProduction(production),
                )?;
                Ok(Value::Node(Node {
                    kind: self.grammar.nonterminal_name(node.lhs).to_string(),
                    rule: self.grammar.nonterminal_name(node.lhs).to_string(),
                    production,
                    span,
                    children: values,
                }))
            }
            ActionExpr::Child { index, .. } => {
                self.evaluate_child(children, *index, production, depth, budget)
            }
            ActionExpr::Str { value, .. } => Ok(Value::Str(value.clone())),
            ActionExpr::Call { name, args, .. } => match name.as_str() {
                "node" => {
                    let kind = match args.first() {
                        Some(ActionExpr::Str { value, .. }) => value.clone(),
                        _ => return Err(AstError::ExpectedKindString),
                    };
                    let mut values = Vec::with_capacity(args.len().saturating_sub(1));
                    for arg in args.iter().skip(1) {
                        values.push(self.evaluate_action(
                            arg, children, production, span, depth, budget,
                        )?);
                    }
                    let rule = self
                        .grammar
                        .production(production)
                        .map(|p| self.grammar.nonterminal_name(p.lhs).to_string())
                        .unwrap_or_else(|| self.grammar.nonterminal_name(self.grammar.start).to_string());
                    Ok(Value::Node(Node {
                        kind,
                        rule,
                        production,
                        span,
                        children: values,
                    }))
                }
                "empty" => {
                    let kind = match args.first() {
                        Some(ActionExpr::Str { value, .. }) => value.clone(),
                        _ => return Err(AstError::ExpectedKindString),
                    };
                    let rule = self
                        .grammar
                        .production(production)
                        .map(|p| self.grammar.nonterminal_name(p.lhs).to_string())
                        .unwrap_or_default();
                    Ok(Value::Node(Node {
                        kind,
                        rule,
                        production,
                        span,
                        children: Vec::new(),
                    }))
                }
                "list" => {
                    let mut items = Vec::new();
                    for arg in args {
                        let value = self.evaluate_action(
                            arg, children, production, span, depth, budget,
                        )?;
                        match value {
                            Value::List(list) => items.extend(list.items),
                            Value::Nil => {}
                            other => items.push(other),
                        }
                    }
                    Ok(Value::List(ListValue { items, span }))
                }
                "text" => {
                    let Some(arg) = args.first() else {
                        return Err(AstError::ExpectedToken);
                    };
                    match self.evaluate_action(arg, children, production, span, depth, budget)? {
                        Value::Text(text) => Ok(Value::Text(text)),
                        Value::Str(text) => Ok(Value::Text(TextValue {
                            text,
                            terminal: usize::MAX,
                            terminal_name: "<synthetic>".to_string(),
                            span: Span::empty(span.start),
                            token_index: usize::MAX,
                        })),
                        _ => Err(AstError::ExpectedToken),
                    }
                }
                "pass" => {
                    let Some(arg) = args.first() else {
                        return Err(AstError::ExpectedToken);
                    };
                    self.evaluate_action(arg, children, production, span, depth, budget)
                }
                other => Err(AstError::UnknownBuilder(other.to_string())),
            },
        }
    }

    fn evaluate_child(
        &self,
        children: &[ParseNode],
        index: usize,
        production: usize,
        depth: usize,
        budget: &mut usize,
    ) -> Result<Value, AstError> {
        if index == 0 || index > children.len() {
            return Err(AstError::ChildOutOfRange {
                production,
                index,
                len: children.len(),
            });
        }
        self.evaluate(&children[index - 1], depth + 1, budget)
    }

    /// Builds with the token stream available, so token leaves carry their
    /// exact source text. This is the API used by the Studio and tests.
    pub fn build_with_tokens(
        &self,
        tree: &ParseNode,
        tokens: &[braid_grammar::Token],
    ) -> Result<Node, AstError> {
        let mut budget = self.limits.max_nodes;
        let value = self.evaluate_tokens(tree, tokens, 0, &mut budget)?;
        match value {
            Value::Node(node) => Ok(node),
            other => {
                let (rule, production, span) = match tree {
                    ParseNode::Branch {
                        production,
                        lhs,
                        start,
                        end,
                        ..
                    } => (
                        self.grammar.nonterminal_name(*lhs).to_string(),
                        *production,
                        Span::new(*start, *end),
                    ),
                    ParseNode::Token { span, .. } => {
                        (self.grammar.nonterminal_name(self.grammar.start).to_string(), 0, *span)
                    }
                };
                Ok(Node {
                    kind: rule.clone(),
                    rule,
                    production,
                    span,
                    children: vec![other],
                })
            }
        }
    }

    fn evaluate_tokens(
        &self,
        tree: &ParseNode,
        tokens: &[braid_grammar::Token],
        depth: usize,
        budget: &mut usize,
    ) -> Result<Value, AstError> {
        if depth > self.limits.max_depth {
            return Err(AstError::Limit(format!(
                "nesting exceeds {}",
                self.limits.max_depth
            )));
        }
        if *budget == 0 {
            return Err(AstError::Limit(format!(
                "node count exceeds {}",
                self.limits.max_nodes
            )));
        }
        *budget -= 1;
        match tree {
            ParseNode::Token { terminal, index, span } => {
                let text = tokens
                    .get(*index)
                    .map(|t| t.text.clone())
                    .unwrap_or_default();
                Ok(Value::Text(TextValue {
                    text,
                    terminal: *terminal,
                    terminal_name: self.grammar.terminal_name(*terminal).to_string(),
                    span: *span,
                    token_index: *index,
                }))
            }
            ParseNode::Branch {
                production,
                lhs,
                start,
                end,
                children,
            } => {
                let Some(prod) = self.grammar.production(*production) else {
                    return Err(AstError::UnknownProduction(*production));
                };
                let span = Span::new(*start, *end);
                match &prod.action {
                    ActionExpr::Default => {
                        let mut values = Vec::with_capacity(children.len());
                        for child in children {
                            values.push(self.evaluate_tokens(
                                child,
                                tokens,
                                depth + 1,
                                budget,
                            )?);
                        }
                        Ok(Value::Node(Node {
                            kind: self.grammar.nonterminal_name(*lhs).to_string(),
                            rule: self.grammar.nonterminal_name(*lhs).to_string(),
                            production: *production,
                            span,
                            children: values,
                        }))
                    }
                    action => {
                        let mut budget_inner = *budget;
                        let value = self.evaluate_action_tokens(
                            action,
                            children,
                            tokens,
                            *production,
                            span,
                            depth,
                            &mut budget_inner,
                        )?;
                        *budget = budget_inner;
                        Ok(value)
                    }
                }
            }
        }
    }

    fn evaluate_action_tokens(
        &self,
        action: &ActionExpr,
        children: &[ParseNode],
        tokens: &[braid_grammar::Token],
        production: usize,
        span: Span,
        depth: usize,
        budget: &mut usize,
    ) -> Result<Value, AstError> {
        match action {
            ActionExpr::Default => {
                let mut values = Vec::with_capacity(children.len());
                for child in children {
                    values.push(self.evaluate_tokens(child, tokens, depth + 1, budget)?);
                }
                let lhs = self
                    .grammar
                    .production(production)
                    .map(|p| p.lhs)
                    .unwrap_or(self.grammar.start);
                Ok(Value::Node(Node {
                    kind: self.grammar.nonterminal_name(lhs).to_string(),
                    rule: self.grammar.nonterminal_name(lhs).to_string(),
                    production,
                    span,
                    children: values,
                }))
            }
            ActionExpr::Child { index, .. } => {
                if *index == 0 || *index > children.len() {
                    return Err(AstError::ChildOutOfRange {
                        production,
                        index: *index,
                        len: children.len(),
                    });
                }
                self.evaluate_tokens(&children[*index - 1], tokens, depth + 1, budget)
            }
            ActionExpr::Str { value, .. } => Ok(Value::Str(value.clone())),
            ActionExpr::Call { name, args, .. } => match name.as_str() {
                "node" => {
                    let kind = match args.first() {
                        Some(ActionExpr::Str { value, .. }) => value.clone(),
                        _ => return Err(AstError::ExpectedKindString),
                    };
                    let mut values = Vec::with_capacity(args.len().saturating_sub(1));
                    for arg in args.iter().skip(1) {
                        values.push(self.evaluate_action_tokens(
                            arg, children, tokens, production, span, depth, budget,
                        )?);
                    }
                    let rule = self
                        .grammar
                        .production(production)
                        .map(|p| self.grammar.nonterminal_name(p.lhs).to_string())
                        .unwrap_or_default();
                    Ok(Value::Node(Node {
                        kind,
                        rule,
                        production,
                        span,
                        children: values,
                    }))
                }
                "empty" => {
                    let kind = match args.first() {
                        Some(ActionExpr::Str { value, .. }) => value.clone(),
                        _ => return Err(AstError::ExpectedKindString),
                    };
                    let rule = self
                        .grammar
                        .production(production)
                        .map(|p| self.grammar.nonterminal_name(p.lhs).to_string())
                        .unwrap_or_default();
                    Ok(Value::Node(Node {
                        kind,
                        rule,
                        production,
                        span,
                        children: Vec::new(),
                    }))
                }
                "list" => {
                    let mut items = Vec::new();
                    for arg in args {
                        let value = self.evaluate_action_tokens(
                            arg, children, tokens, production, span, depth, budget,
                        )?;
                        match value {
                            Value::List(list) => items.extend(list.items),
                            Value::Nil => {}
                            other => items.push(other),
                        }
                    }
                    Ok(Value::List(ListValue { items, span }))
                }
                "text" => {
                    let Some(arg) = args.first() else {
                        return Err(AstError::ExpectedToken);
                    };
                    match self.evaluate_action_tokens(
                        arg, children, tokens, production, span, depth, budget,
                    )? {
                        Value::Text(text) => Ok(Value::Text(text)),
                        Value::Str(text) => Ok(Value::Text(TextValue {
                            text,
                            terminal: usize::MAX,
                            terminal_name: "<synthetic>".to_string(),
                            span: Span::empty(span.start),
                            token_index: usize::MAX,
                        })),
                        _ => Err(AstError::ExpectedToken),
                    }
                }
                "pass" => {
                    let Some(arg) = args.first() else {
                        return Err(AstError::ExpectedToken);
                    };
                    self.evaluate_action_tokens(
                        arg, children, tokens, production, span, depth, budget,
                    )
                }
                other => Err(AstError::UnknownBuilder(other.to_string())),
            },
        }
    }
}


impl Node {
    /// Serializes the node to compact JSON. The output is deterministic:
    /// object keys are written in a fixed order and children keep AST order.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        write_node(self, &mut out, 0);
        out
    }
}

impl Value {
    /// Serializes a value to compact JSON.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        write_value(self, &mut out, 0);
        out
    }
}

const JSON_MAX_DEPTH: usize = 4096;

fn write_node(node: &Node, out: &mut String, depth: usize) {
    if depth > JSON_MAX_DEPTH {
        out.push_str("{\"kind\":\"<error>\",\"message\":\"AST JSON depth limit exceeded\"}");
        return;
    }
    out.push_str("{\"kind\":");
    write_json_string(&node.kind, out);
    out.push_str(",\"rule\":");
    write_json_string(&node.rule, out);
    out.push_str(",\"production\":");
    out.push_str(&node.production.to_string());
    out.push_str(",\"span\":[");
    out.push_str(&node.span.start.to_string());
    out.push(',');
    out.push_str(&node.span.end.to_string());
    out.push_str("],\"children\":[");
    for (index, child) in node.children.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        write_value(child, out, depth + 1);
    }
    out.push_str("]}");
}

fn write_value(value: &Value, out: &mut String, depth: usize) {
    if depth > JSON_MAX_DEPTH {
        out.push_str("{\"kind\":\"<error>\",\"message\":\"AST JSON depth limit exceeded\"}");
        return;
    }
    match value {
        Value::Node(node) => write_node(node, out, depth),
        Value::Text(text) => {
            out.push_str("{\"kind\":\"text\",\"text\":");
            write_json_string(&text.text, out);
            out.push_str(",\"terminal\":");
            write_json_string(&text.terminal_name, out);
            out.push_str(",\"terminal_index\":");
            out.push_str(&text.terminal.to_string());
            out.push_str(",\"span\":[");
            out.push_str(&text.span.start.to_string());
            out.push(',');
            out.push_str(&text.span.end.to_string());
            out.push_str("],\"token\":");
            out.push_str(&text.token_index.to_string());
            out.push('}');
        }
        Value::Str(text) => {
            out.push_str("{\"kind\":\"string\",\"value\":");
            write_json_string(text, out);
            out.push('}');
        }
        Value::List(list) => {
            out.push_str("{\"kind\":\"list\",\"span\":[");
            out.push_str(&list.span.start.to_string());
            out.push(',');
            out.push_str(&list.span.end.to_string());
            out.push_str("],\"children\":[");
            for (index, item) in list.items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(item, out, depth + 1);
            }
            out.push_str("]}");
        }
        Value::Nil => out.push_str("{\"kind\":\"nil\"}"),
    }
}

/// Escapes one JSON string, including control characters.
pub fn write_json_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            ch if (ch as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

/// Utility used by tests and the Studio's tree export.
pub fn default_action_children(tree: &ParseNode) -> Vec<usize> {
    match tree {
        ParseNode::Token { .. } => Vec::new(),
        ParseNode::Branch { children, .. } => (0..children.len()).collect(),
    }
}

/// Returns the symbol kind for a tree child, used in diagnostics.
pub fn symbol_kind(grammar: &Grammar, production: usize, index: usize) -> Option<Symbol> {
    grammar
        .production(production)
        .and_then(|p| p.rhs.get(index).copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use braid_earley::{EarleyLimits, parse as earley_parse};
    use braid_grammar::Grammar;

    fn grammar(src: &str) -> Grammar {
        Grammar::parse(src).unwrap_or_else(|d| panic!("{d:#?}"))
    }

    fn ast_for(src: &str, input: &str) -> (Grammar, Node, Vec<braid_grammar::Token>) {
        let g = grammar(src);
        let toks = g.tokenize(input).tokens;
        let parsed = earley_parse(&g, &toks, EarleyLimits::default()).unwrap();
        let node = AstBuilder::new(&g)
            .build_with_tokens(&parsed.tree, &toks)
            .unwrap();
        (g, node, toks)
    }

    const CALC: &str = r#"
        %token NUMBER /[0-9]+/
        %token PLUS "+"
        %token STAR "*"
        %ignore WS / +/
        expr : expr PLUS expr => node("add", $1, $3)
             | expr STAR expr => node("mul", $1, $3)
             | NUMBER => node("num", $1)
             ;
    "#;

    #[test]
    fn builds_named_nodes() {
        let (_, ast, _) = ast_for(CALC, "1 + 2");
        assert_eq!(ast.kind, "add");
        assert!(!ast.is_leaf());
        assert!(ast
            .children
            .iter()
            .filter_map(|v| v.as_node())
            .any(|n| n.kind == "num"));
        assert!(reconstruct(&ast).contains('1'));
    }

    #[test]
    fn default_action_builds_rule_named_nodes() {
        let g = grammar("s : \"a\" \"b\" ;");
        let toks = g.tokenize("ab").tokens;
        let parsed = earley_parse(&g, &toks, EarleyLimits::default()).unwrap();
        let ast = AstBuilder::new(&g)
            .build_with_tokens(&parsed.tree, &toks)
            .unwrap();
        assert_eq!(ast.kind, "s");
        assert_eq!(ast.children.len(), 2);
        assert_eq!(ast.children[0].as_text(), Some("a"));
        assert_eq!(reconstruct(&ast), "ab");
    }

    #[test]
    fn lists_and_strings_and_pass() {
        let g = grammar(
            "%token ID /[a-z]+/\n%token COMMA \",\"\n%ignore WS / +/\ns : items ;\nitems : ID => list($1) | items COMMA ID => list($1, $3) ;",
        );
        let toks = g.tokenize("a, b, c").tokens;
        let parsed = earley_parse(&g, &toks, EarleyLimits::default()).unwrap();
        let ast = AstBuilder::new(&g)
            .build_with_tokens(&parsed.tree, &toks)
            .unwrap();
        let list = ast
            .children
            .iter()
            .find_map(|v| match v {
                Value::List(l) => Some(l),
                _ => None,
            })
            .expect("list");
        assert_eq!(list.items.len(), 3);
        assert_eq!(reconstruct(&ast), "abc");
    }

    #[test]
    fn text_values_keep_terminal_identity_and_spans() {
        let g = grammar("%token NUMBER /[0-9]+/\n%token PLUS \"+\"\ns : NUMBER PLUS NUMBER => node(\"add\", text($1), text($2), text($3)) ;");
        let toks = g.tokenize("1+22").tokens;
        let parsed = earley_parse(&g, &toks, EarleyLimits::default()).unwrap();
        let ast = AstBuilder::new(&g)
            .build_with_tokens(&parsed.tree, &toks)
            .unwrap();
        let mut text_count = 0;
        for child in &ast.children {
            match child {
                Value::Text(t) => {
                    text_count += 1;
                    assert!(t.terminal_name == "NUMBER" || t.terminal_name == "PLUS");
                    assert!(!t.text.is_empty());
                }
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(text_count, 3);
    }

    #[test]
    fn visitors_see_all_nodes_and_text() {
        struct Counter {
            nodes: usize,
            texts: usize,
        }
        impl crate::visit::Visitor for Counter {
            fn enter_node(&mut self, _: &Node) {
                self.nodes += 1;
            }
            fn visit_text(&mut self, _: &TextValue) {
                self.texts += 1;
            }
        }
        let (_, ast, _) = ast_for(CALC, "1 + 2");
        let mut counter = Counter { nodes: 0, texts: 0 };
        crate::visit::walk(&ast, &mut counter);
        assert!(counter.nodes >= 3);
        assert_eq!(counter.texts, 2);
    }

    #[test]
    fn json_is_deterministic_and_escaped() {
        let (_, ast, _) = ast_for(CALC, "1 + 2");
        let a = ast.to_json();
        let b = ast.to_json();
        assert_eq!(a, b);
        assert!(a.starts_with('{'));
        assert!(a.contains("\"kind\":\"add\""));
        let text = Value::Text(TextValue {
            text: "a\"b\\c\n".into(),
            terminal: 0,
            terminal_name: "T".into(),
            span: Span::new(0, 1),
            token_index: 0,
        });
        let json = text.to_json();
        assert!(json.contains("\\\""));
        assert!(json.contains("\\\\"));
        assert!(json.contains("\\n"));
    }

    #[test]
    fn action_limits_and_malformed_trees_error() {
        let g = grammar("%token A \"a\"\ns : A => node(\"s\", $1) ;");
        let toks = g.tokenize("a").tokens;
        let parsed = earley_parse(&g, &toks, EarleyLimits::default()).unwrap();
        let builder = AstBuilder::new(&g).with_limits(AstLimits {
            max_nodes: 1,
            max_depth: 8,
        });
        assert!(matches!(
            builder.build_with_tokens(&parsed.tree, &toks),
            Err(AstError::Limit(_))
        ));
        let bad = ParseNode::branch(99, 0, 0, 0, vec![]);
        assert!(matches!(
            AstBuilder::new(&g).build_with_tokens(&bad, &toks),
            Err(AstError::UnknownProduction(99))
        ));
    }

    #[test]
    fn evaluate_without_tokens_still_builds() {
        let g = grammar("s : \"a\" ;");
        let toks = g.tokenize("a").tokens;
        let parsed = earley_parse(&g, &toks, EarleyLimits::default()).unwrap();
        let ast = AstBuilder::new(&g).build(&parsed.tree).unwrap();
        assert_eq!(ast.kind, "s");
        assert_eq!(reconstruct(&ast), "");
    }

    #[test]
    fn span_of_root_covers_input() {
        let (_, ast, _) = ast_for(CALC, "1 + 2 * 3");
        assert_eq!(ast.span, Span::new(0, 9));
        assert_eq!(ast.rule, "expr");
    }
}
