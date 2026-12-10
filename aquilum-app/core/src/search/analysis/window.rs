//! Compatibility exports for the shared bounded text window.
pub use crate::text::analysis_window::{read_window, window, WINDOW_BYTES};

#[cfg(test)]
mod tests {
    use super::{read_window, window, WINDOW_BYTES};

    #[test]
    fn short_text_is_taken_whole() {
        assert_eq!(window("одна строка\nвторая"), "одна строка\nвторая");
    }

    #[test]
    fn long_text_is_cut_at_the_last_line_break_inside_the_window() {
        let line = "строка из слов\n";
        let text = line.repeat(WINDOW_BYTES / line.len() + 10);
        let taken = window(&text);
        assert!(taken.len() <= WINDOW_BYTES && taken.ends_with('\n'));
        assert!(WINDOW_BYTES - taken.len() < line.len());
    }

    #[test]
    fn a_single_long_line_is_cut_at_a_char_boundary() {
        let text = "ж".repeat(WINDOW_BYTES);
        let taken = window(&text);
        assert!(taken.len() <= WINDOW_BYTES && taken.len() > WINDOW_BYTES - 2);
    }

    #[test]
    fn file_window_matches_text_window() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("note.md");
        let text = "слово ".repeat(WINDOW_BYTES / 5) + "\nконец";
        std::fs::write(&path, &text).unwrap();
        assert_eq!(read_window(&path).unwrap(), window(&text));
    }
}
