//! Braid grammar foundation.
//!
//! This crate owns the grammar DSL, its model, semantic actions, the terminal
//! regular-expression engine and the bounded input scanner. Parser crates
//! consume the resolved [`Grammar`] and [`Token`] stream.

pub mod actions;
pub mod diagnostic;
pub mod lexer;
pub mod regex;
pub mod span;
pub mod tree;

pub use diagnostic::{Diagnostic, Diagnostics, Severity};
pub use span::{line_col, Span};
pub use tree::{ParseNode, Token};
