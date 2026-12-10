pub fn strip_frontmatter(text: &str) -> String {
    let Some((author, body)) = parse(text) else {
        return text.to_owned();
    };
    match author.filter(|value| !value.is_empty()) {
        Some(name) => {
            if body.is_empty() {
                name
            } else {
                format!("{name}\n{body}")
            }
        }
        None => body,
    }
}

fn parse(text: &str) -> Option<(Option<String>, String)> {
    let (yaml, body) = block(text)?;
    Some((extract_author(yaml), body.to_owned()))
}

struct Bounds {
    yaml_start: usize,
    yaml_end: usize,
    body_start: usize,
}

fn block(text: &str) -> Option<(&str, &str)> {
    let found = bounds(text)?;
    let body = text[found.body_start..].trim_start_matches(['\r', '\n']);
    Some((&text[found.yaml_start..found.yaml_end], body))
}

fn bounds(text: &str) -> Option<Bounds> {
    let lead = text.len() - text.trim_start().len();
    let after_open = text[lead..].strip_prefix("---")?;
    let first_break = after_open.find('\n')?;
    if !after_open[..first_break].trim().is_empty() {
        return None;
    }
    let yaml_start = lead + "---".len() + first_break + 1;
    let mut cursor = yaml_start;
    while cursor <= text.len() {
        let rest = &text[cursor..];
        let (line, step) = match rest.find('\n') {
            Some(position) => (&rest[..position], position + 1),
            None => (rest, rest.len()),
        };
        if line.trim() == "---" {
            return Some(Bounds {
                yaml_start,
                yaml_end: cursor,
                body_start: cursor + step,
            });
        }
        if step == 0 {
            break;
        }
        cursor += step;
    }
    None
}

pub fn body(text: &str) -> &str {
    bounds(text).map_or(text, |found| &text[found.body_start..])
}

pub fn yaml_block(text: &str) -> Option<&str> {
    block(text).map(|(yaml, _)| yaml)
}

pub fn set(text: &str, updates: &[(String, String)]) -> Result<String, String> {
    if updates.is_empty() {
        return Ok(text.to_owned());
    }
    let Some(found) = bounds(text) else {
        if text.trim_start().starts_with("---") {
            return Err(
                "Блок frontmatter открыт, но не закрыт разделителем «---» — исправьте заметку вручную"
                    .to_owned(),
            );
        }
        let created = updates
            .iter()
            .map(|(key, value)| entry(key, value))
            .collect::<Vec<_>>()
            .join("\n");
        return Ok(format!("---\n{created}\n---\n{text}"));
    };

    let mut lines = text[found.yaml_start..found.yaml_end]
        .lines()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    for (key, value) in updates {
        match lines.iter().position(|line| declares(line, key)) {
            Some(index) => {
                let existing = lines[index]
                    .split_once(':')
                    .map_or_else(|| key.clone(), |(name, _)| name.trim().to_owned());
                lines[index] = entry(&existing, value);
            }
            None => lines.push(entry(key, value)),
        }
    }

    let mut yaml = lines.join("\n");
    if !yaml.is_empty() {
        yaml.push('\n');
    }
    Ok(format!(
        "{}{yaml}{}",
        &text[..found.yaml_start],
        &text[found.yaml_end..]
    ))
}

fn entry(key: &str, value: &str) -> String {
    format!("{key}: {value}")
}

fn declares(line: &str, key: &str) -> bool {
    line.split_once(':')
        .is_some_and(|(name, _)| same_key(name, key))
}

fn same_key(left: &str, right: &str) -> bool {
    left.trim().to_lowercase() == right.trim().to_lowercase()
}

pub fn field(text: &str, wanted: &str) -> Option<String> {
    extract(block(text)?.0, wanted)
}

fn extract_author(yaml: &str) -> Option<String> {
    extract(yaml, "author")
}

fn extract(yaml: &str, wanted: &str) -> Option<String> {
    for line in yaml.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case(wanted) {
            continue;
        }
        let value = unquote(value.trim());
        if !value.is_empty() {
            return Some(value);
        }
    }
    None
}

pub fn unquote(value: &str) -> String {
    if (value.starts_with('"') && value.ends_with('"') && value.len() >= 2)
        || (value.starts_with('\'') && value.ends_with('\'') && value.len() >= 2)
    {
        value[1..value.len() - 1].trim().to_owned()
    } else {
        value.to_owned()
    }
}
