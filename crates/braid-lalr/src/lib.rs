//! Braid's LALR(1) analysis, table generation and parser.

pub mod conflict;
pub mod first;
pub mod items;
pub mod parser;
pub mod tables;

pub use conflict::{Action, Conflict, ConflictKind, Resolution};
pub use first::{GrammarAnalysis, first_of_symbols, symbols_nullable};
pub use items::{Item, Lr1Item, augmented_production, display_item, production_len, production_lhs};
pub use parser::{LalrError, LalrResult, ParseLimits, parse};
pub use tables::{Cell, LalrState, LalrTable, TableError, TableLimits, TableStats, build, build_default};
