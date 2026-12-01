//! UI assets compiled into the binary.

pub const INDEX_HTML: &str = include_str!("../../../assets/index.html");
pub const APP_JS: &str = include_str!("../../../assets/app.js");
pub const STYLE_CSS: &str = include_str!("../../../assets/style.css");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_are_embedded_and_original() {
        assert!(INDEX_HTML.contains("<title>Braid"));
        assert!(INDEX_HTML.contains("app.js"));
        assert!(!INDEX_HTML.contains("http://"));
        assert!(!INDEX_HTML.contains("https://"));
        assert!(APP_JS.contains("api/analyze"));
        assert!(!STYLE_CSS.contains("@import"));
        assert!(!STYLE_CSS.contains("url(http"));
    }
}
