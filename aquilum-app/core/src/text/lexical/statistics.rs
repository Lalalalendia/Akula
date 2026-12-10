//! Token frequencies using the same analyzer as indexing.
use super::pipeline::indexing_tokenizer;
use std::collections::HashMap;
use tantivy::tokenizer::TokenStream;

pub struct TokenStatistics {
    pub frequencies: HashMap<String, u32>,
}

pub fn token_statistics(text: &str) -> TokenStatistics {
    let mut frequencies = HashMap::new();
    indexing_tokenizer().token_stream(text).process(&mut |token| {
        if token.text.chars().count() >= 2 {
            let frequency = frequencies.entry(token.text.clone()).or_insert(0u32);
            *frequency = frequency.saturating_add(1);
        }
    });
    TokenStatistics { frequencies }
}
