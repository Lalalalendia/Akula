use super::pipeline::word_analyzer;
use std::cmp::Ordering;
use std::collections::HashMap;
use tantivy::tokenizer::{RawTokenizer, TextAnalyzer, TokenStream};

pub(crate) fn surface_word_tokenizer() -> TextAnalyzer {
    // WordSpans already produces a single alphanumeric word. Running the
    // document sanitizer for every surface form only copies that word twice.
    word_analyzer(RawTokenizer::default())
}

pub fn stem_surface_labels(title: &str, body: &str) -> HashMap<String, String> {
    stem_surface_labels_with_tokenizer(title, body, surface_word_tokenizer())
}

pub(crate) fn stem_surface_labels_with_tokenizer(title: &str, body: &str, mut analyzer: TextAnalyzer) -> HashMap<String, String> {
    let mut surfaces = HashMap::<&str, u32>::new();
    for text in [title, body] {
        for surface in alphanumeric_words(text).filter(|surface| surface.chars().nth(1).is_some()) {
            *surfaces.entry(surface).or_insert(0) += 1;
        }
    }
    let mut best = HashMap::<String, (&str, u32)>::new();
    for (surface, count) in surfaces {
        let Some(stem) = stem_token(&mut analyzer, surface).filter(|stem| stem.chars().nth(1).is_some()) else {
            continue;
        };
        let chosen = best.entry(stem).or_insert((surface, count));
        if preference(&(surface, count), chosen) == Ordering::Greater {
            *chosen = (surface, count);
        }
    }
    best.into_iter().map(|(stem, (surface, _))| (stem, surface.to_owned())).collect()
}

fn preference((left, left_count): &(&str, u32), (right, right_count): &(&str, u32)) -> Ordering {
    left_count
        .cmp(right_count)
        .then_with(|| right.chars().count().cmp(&left.chars().count()))
        .then_with(|| right.cmp(left))
}

pub(crate) fn stem_token(analyzer: &mut TextAnalyzer, surface: &str) -> Option<String> {
    let mut stem = None;
    analyzer.token_stream(surface).process(&mut |token| {
        if stem.is_none() && !token.text.is_empty() {
            stem = Some(token.text.clone());
        }
    });
    stem
}

fn alphanumeric_words(text: &str) -> impl Iterator<Item = &str> {
    WordSpans { text, cursor: 0 }
}

struct WordSpans<'a> {
    text: &'a str,
    cursor: usize,
}

impl<'a> Iterator for WordSpans<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        while self.cursor < self.text.len() {
            let ch = self.text[self.cursor..].chars().next()?;
            if ch.is_alphanumeric() {
                break;
            }
            self.cursor += ch.len_utf8();
        }
        if self.cursor >= self.text.len() {
            return None;
        }
        let start = self.cursor;
        while self.cursor < self.text.len() {
            let ch = self.text[self.cursor..].chars().next()?;
            if !ch.is_alphanumeric() {
                break;
            }
            self.cursor += ch.len_utf8();
        }
        Some(&self.text[start..self.cursor])
    }
}
