//! Shared font-family selection for Reader and UI; no theme state or font registration.
use std::borrow::Cow;
use masonry::parley::FontFamily;

macro_rules! symbols {
    ($stack:literal) => {
        concat!($stack, ", \"Microsoft YaHei\", \"Microsoft JhengHei\", \"Yu Gothic\", \"Malgun Gothic\", \"Noto Sans CJK SC\", \"Noto Sans CJK TC\", \"Noto Sans CJK JP\", \"Noto Sans CJK KR\", \"PingFang SC\", \"PingFang TC\", \"Hiragino Sans\", \"Apple SD Gothic Neo\", \"Segoe UI Emoji\", \"Apple Color Emoji\", \"Noto Color Emoji\", \"Segoe UI Symbol\", \"Cambria Math\", \"Apple Symbols\", \"STIX Two Math\", \"Noto Sans Math\", \"Noto Sans Symbols 2\", \"DejaVu Sans\"")
    };
}

pub fn editor_font(family: &str) -> FontFamily<'static> {
    match family {
        "Inter" => ui_font("Inter"),
        "iA Writer Quattro" => FontFamily::Source(Cow::Borrowed(symbols!("\"iA Writer Quattro\", sans-serif"))),
        "iA Writer Mono" => FontFamily::Source(Cow::Borrowed(symbols!("\"iA Writer Mono\", monospace"))),
        other => FontFamily::Source(Cow::Owned(format!("\"{other}\", {}", symbols!("\"iA Writer Quattro\", sans-serif")))),
    }
}

pub fn ui_font(family: &str) -> FontFamily<'static> {
    let base = symbols!("Inter, \"Inter Cyrillic\", sans-serif");
    let stack = match family {
        "Inter" | "" => base.to_owned(),
        other => format!("\"{other}\", {base}"),
    };
    FontFamily::Source(Cow::Owned(stack))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(family: FontFamily<'static>) -> Cow<'static, str> {
        let FontFamily::Source(stack) = family else {
            panic!("expected font-family source stack");
        };
        stack
    }

    #[test]
    fn reader_and_ui_keep_the_same_fallback_order() {
        for name in ["Inter", "", "iA Writer Mono", "iA Writer Quattro", "Georgia"] {
            let editor = source(editor_font(name));
            let ui = source(ui_font(name));
            assert_eq!(editor, source(crate::ui::theme::editor_font(name)));
            assert_eq!(ui, source(crate::ui::theme::ui_font(name)));
            assert!(editor.ends_with("\"DejaVu Sans\""));
            assert!(ui.ends_with("\"DejaVu Sans\""));
        }
        let inter = source(editor_font("Inter"));
        assert!(inter.starts_with("Inter, \"Inter Cyrillic\", sans-serif"));
        assert_eq!(inter, source(ui_font("")));
        let mono = source(editor_font("iA Writer Mono"));
        assert!(mono.starts_with("\"iA Writer Mono\", monospace"));
        let custom = source(editor_font("Georgia"));
        assert!(custom.starts_with("\"Georgia\", \"iA Writer Quattro\", sans-serif"));
    }
}
