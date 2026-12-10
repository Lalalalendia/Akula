//! Compatibility exports for the shared lexical implementation.
pub use crate::text::lexical::sanitize::*;

#[cfg(test)]
mod tests {
    use super::sanitize_for_search;

    #[test]
    fn keeps_markdown_link_label_and_drops_url() {
        let cleaned = sanitize_for_search("see [NeuroNet](https://example.ru/path?x=1) now");
        assert_eq!(cleaned, "see NeuroNet now");
        assert!(!cleaned.contains("https"));
        assert!(!cleaned.contains("example"));
        assert!(!cleaned.contains("ru"));
    }

    #[test]
    fn leaves_wiki_links_alone() {
        assert_eq!(
            sanitize_for_search("see [[NeuroNet]] and [[Path/Note|alias]]"),
            "see [[NeuroNet]] and [[Path/Note|alias]]"
        );
    }

    #[test]
    fn strips_bare_urls() {
        let cleaned = sanitize_for_search("open https://site.com/a and www.foo.org/x end");
        assert_eq!(cleaned, "open  and  end");
        assert!(!cleaned.contains("https"));
        assert!(!cleaned.contains("site"));
        assert!(!cleaned.contains("www"));
    }

    #[test]
    fn empty_label_drops_whole_markdown_link() {
        assert_eq!(sanitize_for_search("x [](https://a.ru) y"), "x  y");
    }
}
