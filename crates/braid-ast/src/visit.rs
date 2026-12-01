//! AST visitors and read-only queries.

use crate::ast::{ListValue, Node, TextValue, Value};

/// A depth-first AST visitor.
pub trait Visitor {
    fn enter_node(&mut self, _node: &Node) {}
    fn leave_node(&mut self, _node: &Node) {}
    fn visit_text(&mut self, _text: &TextValue) {}
    fn visit_list(&mut self, _list: &ListValue) {}
}

/// Walks a node, visiting children in order.
pub fn walk(node: &Node, visitor: &mut impl Visitor) {
    visitor.enter_node(node);
    for child in &node.children {
        walk_value(child, visitor);
    }
    visitor.leave_node(node);
}

/// Walks a value.
pub fn walk_value(value: &Value, visitor: &mut impl Visitor) {
    match value {
        Value::Node(node) => walk(node, visitor),
        Value::Text(text) => visitor.visit_text(text),
        Value::List(list) => {
            visitor.visit_list(list);
            for item in &list.items {
                walk_value(item, visitor);
            }
        }
        Value::Str(_) | Value::Nil => {}
    }
}

/// Counts nodes (not text leaves or list wrappers).
pub fn count_nodes(node: &Node) -> usize {
    let mut count = 0;
    count_into(node, &mut count);
    count
}

fn count_into(node: &Node, count: &mut usize) {
    *count = count.saturating_add(1);
    for child in &node.children {
        match child {
            Value::Node(n) => count_into(n, count),
            Value::List(list) => {
                for item in &list.items {
                    if let Value::Node(n) = item {
                        count_into(n, count);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Maximum nesting depth of nodes. A leaf has depth 1.
pub fn depth(node: &Node) -> usize {
    1 + node
        .children
        .iter()
        .map(depth_of_value)
        .max()
        .unwrap_or(0)
}

fn depth_of_value(value: &Value) -> usize {
    match value {
        Value::Node(node) => depth(node),
        Value::List(list) => list.items.iter().map(depth_of_value).max().unwrap_or(0),
        _ => 0,
    }
}

/// Finds all nodes with the exact kind, in source order.
pub fn find_nodes<'a>(root: &'a Node, kind: &str) -> Vec<&'a Node> {
    let mut out = Vec::new();
    find_into(root, kind, &mut out);
    out
}

fn find_into<'a>(node: &'a Node, kind: &str, out: &mut Vec<&'a Node>) {
    if node.kind == kind {
        out.push(node);
    }
    for child in &node.children {
        match child {
            Value::Node(n) => find_into(n, kind, out),
            Value::List(list) => {
                for item in &list.items {
                    if let Value::Node(n) = item {
                        find_into(n, kind, out);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Collects all token text values in source order.
pub fn text_values<'a>(root: &'a Node) -> Vec<&'a TextValue> {
    let mut out = Vec::new();
    texts_into(root, &mut out);
    out
}

fn texts_into<'a>(node: &'a Node, out: &mut Vec<&'a TextValue>) {
    for child in &node.children {
        match child {
            Value::Text(text) => out.push(text),
            Value::Node(n) => texts_into(n, out),
            Value::List(list) => {
                for item in &list.items {
                    match item {
                        Value::Text(text) => out.push(text),
                        Value::Node(n) => texts_into(n, out),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// Counts token leaves.
pub fn leaf_count(node: &Node) -> usize {
    text_values(node).len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Value;
    use braid_grammar::Span;

    fn sample() -> Node {
        let mut root = Node::new("root", "s", Span::new(0, 3));
        root.children.push(Value::Text(TextValue {
            text: "a".into(),
            terminal: 0,
            terminal_name: "A".into(),
            span: Span::new(0, 1),
            token_index: 0,
        }));
        let mut inner = Node::new("inner", "x", Span::new(1, 3));
        inner.children.push(Value::Text(TextValue {
            text: "b".into(),
            terminal: 1,
            terminal_name: "B".into(),
            span: Span::new(1, 2),
            token_index: 1,
        }));
        root.children.push(Value::Node(inner));
        root.children.push(Value::List(ListValue {
            span: Span::new(2, 3),
            items: vec![Value::Node(Node::new("inner", "x", Span::new(2, 3)))],
        }));
        root
    }

    struct Record {
        nodes: Vec<String>,
        texts: usize,
        lists: usize,
    }

    impl Visitor for Record {
        fn enter_node(&mut self, node: &Node) {
            self.nodes.push(node.kind.clone());
        }
        fn visit_text(&mut self, _: &TextValue) {
            self.texts += 1;
        }
        fn visit_list(&mut self, _: &ListValue) {
            self.lists += 1;
        }
    }

    #[test]
    fn walk_is_depth_first() {
        let mut r = Record {
            nodes: Vec::new(),
            texts: 0,
            lists: 0,
        };
        walk(&sample(), &mut r);
        assert_eq!(r.nodes, vec!["root", "inner", "inner"]);
        assert_eq!(r.texts, 2);
        assert_eq!(r.lists, 1);
    }

    #[test]
    fn queries_handle_lists() {
        let root = sample();
        assert_eq!(count_nodes(&root), 3);
        assert_eq!(leaf_count(&root), 2);
        assert_eq!(find_nodes(&root, "inner").len(), 2);
        assert_eq!(find_nodes(&root, "missing").len(), 0);
        assert_eq!(text_values(&root)[1].text, "b");
        assert_eq!(depth(&root), 2);
        assert_eq!(depth(&Node::new("leaf", "x", Span::empty(0))), 1);
    }
}
