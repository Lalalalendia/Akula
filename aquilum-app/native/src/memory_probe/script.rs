use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone)]
pub enum Step {
    OpenNote(PathBuf),
    Same(PathBuf),
    Tab(usize),
    OpenSettings,
    CloseSettings,
    OpenGraph,
    CloseTab,
    Reader(PathBuf),
    CloseReader,
    ReaderMove(bool),
    ReaderMode(bool),
    Scroll(f64),
    Video,
    Wait,
    Mark(String),
    Evict(String),
    Minimize(bool),
}

pub(super) fn parse(line: &str) -> Option<((String, Step), Duration)> {
    let mut words = line.trim().splitn(3, ' ');
    let pause = Duration::from_millis(words.next()?.parse().ok()?);
    let action = words.next()?;
    let arg = words.next().unwrap_or("").to_owned();
    let step = parse_action(action, &arg)?;
    Some(((arg, step), pause))
}

fn parse_action(action: &str, arg: &str) -> Option<Step> {
    Some(match action {
        "open" => Step::OpenNote(arg.to_owned().into()),
        "same" => Step::Same(arg.to_owned().into()),
        "tab" => Step::Tab(arg.parse().ok()?),
        "settings" => Step::OpenSettings,
        "close-settings" => Step::CloseSettings,
        "graph" => Step::OpenGraph,
        "close-tab" => Step::CloseTab,
        "scroll" => Step::Scroll(arg.parse().ok()?),
        "video" => Step::Video,
        "wait" => Step::Wait,
        "mark" => Step::Mark(arg.to_owned()),
        "evict" => Step::Evict(arg.to_owned()),
        "minimize" => Step::Minimize(true),
        "restore" => Step::Minimize(false),
        _ => reader_step(action, arg)?,
    })
}

fn reader_step(action: &str, arg: &str) -> Option<Step> {
    Some(match action {
        "reader" => Step::Reader(arg.into()),
        "close-reader" => Step::CloseReader,
        "reader-next" => Step::ReaderMove(true),
        "reader-prev" => Step::ReaderMove(false),
        "reader-mode" => match arg {
            "paged" => Step::ReaderMode(false),
            "scrolled" => Step::ReaderMode(true),
            _ => return None,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_modes_paths_and_unknown_actions_keep_script_contract() {
        let ((arg, step), pause) = parse("25 reader a folder/book.pdf").unwrap();
        assert_eq!(arg, "a folder/book.pdf");
        assert_eq!(pause, Duration::from_millis(25));
        assert!(matches!(step, Step::Reader(path) if path == PathBuf::from("a folder/book.pdf")));
        assert!(matches!(parse("0 reader-mode paged").unwrap().0.1, Step::ReaderMode(false)));
        assert!(matches!(parse("0 reader-mode scrolled").unwrap().0.1, Step::ReaderMode(true)));
        assert!(parse("0 reader-mode wrong").is_none());
        assert!(parse("0 unknown-action").is_none());
    }
}
