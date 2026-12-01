//! Braid grammar foundation.
//!
//! This crate owns the grammar DSL, its model, semantic actions, the terminal
//! regular-expression engine and the bounded input scanner. Parser crates
//! consume the resolved [`Grammar`] and [`Token`] stream.

pub mod actions;
pub mod diagnostic;
pub mod grammar;
pub mod lexer;
pub mod regex;
pub mod scanner;
pub mod span;
pub mod syntax;
pub mod tree;

pub use actions::ActionExpr;
pub use diagnostic::{Diagnostic, Diagnostics, Severity};
pub use grammar::{
    Assoc, Grammar, Nonterminal, Precedence, Production, Symbol, Terminal, TerminalPattern,
};
pub use scanner::{LexLimits, TokenizeResult};
pub use span::{line_col, Span};
pub use tree::{ParseNode, Token};
