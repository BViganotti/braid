//! Braid's local Studio server, JSON, analysis pipeline and embedded UI.

pub mod analyze;
pub mod assets;
pub mod examples;
pub mod http;
pub mod json;
pub mod server;

pub use analyze::{AnalysisReport, AnalyzeOptions, Summary, analyze};
pub use examples::{EXAMPLES, Example, default_example, find};
pub use json::Json;
pub use server::{ServerConfig, StudioServer, generate_token, http_get, http_post};
