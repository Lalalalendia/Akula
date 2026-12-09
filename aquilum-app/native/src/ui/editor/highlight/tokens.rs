use std::ops::Range;

use super::{Lang, Token};

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

pub fn tokens(line: &str, lang: Lang) -> Vec<(Range<usize>, Token)> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut prev = ' ';
    let mut in_tag = false;
    while i < line.len() {
        let rest = &line[i..];
        let c = rest.chars().next().unwrap_or(' ');
        if let Some(end) = comment_end(rest, i, c, lang) {
            out.push((i..end, Token::Comment));
            i = end;
            continue;
        }
        if let Some(range) = markup_tag_range(line, rest, c, lang) {
            i = range.end;
            out.push((range, Token::Keyword));
            in_tag = true;
            prev = 'a';
            continue;
        }
        if lang == Lang::Markup && c == '>' {
            in_tag = false;
        }
        if quoted_start(c, prev, lang) {
            let end = quoted_end(bytes, i, c);
            let key = matches!(lang, Lang::Json) && line[end..].trim_start().starts_with(':');
            out.push((i..end, if key { Token::Property } else { Token::String }));
            i = end;
            prev = c;
            continue;
        }
        if c.is_ascii_digit() && !word_char(prev) {
            let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_')).map_or(line.len(), |j| i + j);
            out.push((i..end, Token::Number));
            i = end;
            prev = '0';
            continue;
        }
        if word_char(c) && !c.is_ascii_digit() {
            let end = word_end(rest, i, lang);
            if let Some(token) = classify_word(line, i, end, prev, in_tag, lang) {
                out.push((i..end, token));
            }
            i = end;
            prev = 'a';
            continue;
        }
        prev = c;
        i += c.len_utf8();
    }
    out
}

fn comment_end(rest: &str, i: usize, c: char, lang: Lang) -> Option<usize> {
    // No supported comment marker begins with any other character.
    // Keep language-specific checks at the possible prefix only.
    if !matches!(c, '/' | '#' | '-' | '<') {
        return None;
    }
    let open = lang.comment().iter().find(|m| rest.starts_with(**m))?;
    let close = match *open {
        "/*" => rest[2..].find("*/").map(|j| i + j + 4),
        "<!--" => rest[4..].find("-->").map(|j| i + j + 7),
        _ => None,
    };
    Some(close.unwrap_or(i + rest.len()))
}

fn markup_tag_range(line: &str, rest: &str, c: char, lang: Lang) -> Option<Range<usize>> {
    if lang != Lang::Markup || c != '<' {
        return None;
    }
    let name = rest[1..].trim_start_matches(['/', '!']);
    let start = line.len() - name.len();
    let len = name.find(|c: char| !(c.is_alphanumeric() || c == '-')).unwrap_or(name.len());
    (len > 0).then(|| start..start + len)
}

fn quoted_start(c: char, prev: char, lang: Lang) -> bool {
    matches!(c, '"' | '\'' | '\x60') && !(c == '\'' && lang == Lang::Rust && prev.is_alphanumeric())
}

fn quoted_end(bytes: &[u8], i: usize, c: char) -> usize {
    let mut j = i + 1;
    while j < bytes.len() {
        if bytes[j] == b'\\' {
            j += 2;
            continue;
        }
        if bytes[j] == c as u8 {
            j += 1;
            break;
        }
        j += 1;
    }
    j.min(bytes.len())
}

fn word_end(rest: &str, i: usize, lang: Lang) -> usize {
    rest.find(|c: char| !word_char(c) && c != '-' || (c == '-' && !matches!(lang, Lang::Css | Lang::Markup)))
        .map_or(i + rest.len(), |j| i + j)
}

fn classify_word(line: &str, i: usize, end: usize, prev: char, in_tag: bool, lang: Lang) -> Option<Token> {
    let word = &line[i..end];
    let after = line[end..].trim_start();
    let keywords = lang.keywords();
    // The fixed SQL/Dataview keyword sets contain ASCII-only words.
    // Match those words without allocating a temporary lowercase String.
    let is_keyword = if matches!(lang, Lang::Sql | Lang::Dataview) {
        keywords.iter().any(|keyword| word.eq_ignore_ascii_case(keyword))
    } else {
        keywords.contains(&word)
    };
    if is_keyword {
        Some(Token::Keyword)
    } else if in_tag || (lang == Lang::Css && after.starts_with(':')) || (lang == Lang::Yaml && after.starts_with(':') && line[..i].trim().is_empty()) {
        Some(Token::Property)
    } else if after.starts_with('(') || (lang == Lang::Rust && after.starts_with('!')) {
        Some(Token::Function)
    } else if prev == '.' {
        Some(Token::Property)
    } else if word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && !matches!(lang, Lang::Yaml | Lang::Shell | Lang::Sql | Lang::Dataview) {
        Some(Token::Type)
    } else {
        None
    }
}
