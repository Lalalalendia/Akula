const EXCLUDED_TERMS: &[&str] = &[
    "com", "htm", "html", "http", "https", "net", "org", "ru", "www",
];

pub fn is_excluded_term(term: &str) -> bool {
    EXCLUDED_TERMS.binary_search(&term).is_ok()
}
