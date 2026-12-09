use super::*;

fn parse_args(args: &[&str]) -> Result<Args, String> {
    parse_from(args.iter().map(|arg| (*arg).to_owned()))
}

fn error(args: &[&str]) -> String {
    parse_args(args).err().expect("expected an argument error")
}

#[test]
fn normal_flags_and_last_value_win() {
    let args = parse_args(&[
        "--vault", "first", "--data-dir", "data", "--size", "800x600",
        "--threads", "3", "--metrics", "metrics.json", "--trace",
        "--focus", "--keep-position", "--vault", "second", "--threads", "4",
    ]).unwrap();
    assert_eq!(args.vault, Some(PathBuf::from("second")));
    assert_eq!(args.data_dir, Some(PathBuf::from("data")));
    assert_eq!(args.size, Some(PhysicalSize::new(800, 600)));
    assert_eq!(args.threads, 4);
    assert_eq!(args.metrics, Some(PathBuf::from("metrics.json")));
    assert!(args.trace && args.focus && args.keep_position && args.restore);
}

#[test]
fn missing_values_and_malformed_numbers_keep_original_errors() {
    for flag in ["--vault", "--data-dir", "--size", "--file", "--threads", "--metrics", "--open"] {
        assert_eq!(error(&[flag]), format!("{flag}: нет значения"));
    }
    assert_eq!(error(&["--size", "800"]), "--size: нужно ШxВ, например 2881x1717");
    assert!(error(&["--size", "ax600"]).starts_with("--size: "));
    assert!(error(&["--threads", "65536"]).starts_with("--threads: "));
    assert_eq!(error(&["--definitely-not-an-akula-flag"]), "неизвестный аргумент --definitely-not-an-akula-flag");
}

#[test]
fn input_file_and_positional_open_preserve_vault_selection() {
    let dir = tempfile::tempdir().unwrap();
    let note = dir.path().join("note.md");
    std::fs::write(&note, "Тест UTF-8").unwrap();
    let note_arg = note.to_str().unwrap();
    let args = parse_args(&["--file", note_arg, "--open", note_arg]).unwrap();
    assert_eq!(args.text, "Тест UTF-8");
    assert!(!args.restore);
    assert_eq!(args.open, Some(note.clone()));
    assert_eq!(args.vault.as_deref(), Some(dir.path()));

    let args = parse_args(&[note_arg, "--vault", "chosen"]).unwrap();
    assert_eq!(args.open, Some(note.clone()));
    assert_eq!(args.vault, Some(PathBuf::from("chosen")));
    assert!(args.restore);
    assert_eq!(error(&[note_arg, note_arg]), format!("неизвестный аргумент {note_arg}"));

    let missing = dir.path().join("missing.md");
    let missing_arg = missing.to_str().unwrap();
    assert!(error(&["--file", missing_arg]).starts_with(&format!("--file {missing_arg}: ")));
}

#[cfg(not(feature = "installed"))]
#[test]
fn development_flags_and_replay_last_value_win() {
    let args = parse_args(&[
        "--paint-flashing", "--trace-frames", "frames.json",
        "--replay-scroll", "scroll.json", "--replay-fling", "fling.json",
        "--replay-graph", "graph.json", "--replay-focus", "focus.json",
    ]).unwrap();
    assert!(args.paint_flashing);
    assert_eq!(args.trace_frames, Some(PathBuf::from("frames.json")));
    let (kind, path) = args.replay.unwrap();
    assert!(kind == replay::Kind::Focus);
    assert_eq!(path, PathBuf::from("focus.json"));
    assert_eq!(error(&["--replay-scroll"]), "--replay-scroll: нет значения");
}

#[cfg(feature = "installed")]
#[test]
fn installed_build_does_not_dispatch_development_flags() {
    for flag in ["--paint-flashing", "--trace-frames", "--replay-scroll", "--replay-fling", "--replay-graph", "--replay-focus"] {
        assert_eq!(error(&[flag]), format!("неизвестный аргумент {flag}"));
    }
}

#[cfg(feature = "memory-probe")]
#[test]
fn memory_probe_notes_accumulate_in_order() {
    let args = parse_args(&["--memory-probe", "out.json", "--probe-note", "a.md", "--probe-note", "b.md"]).unwrap();
    assert_eq!(args.memory_probe, Some(PathBuf::from("out.json")));
    assert_eq!(args.probe_notes, vec![PathBuf::from("a.md"), PathBuf::from("b.md")]);
}

#[cfg(feature = "dicom-preview")]
#[test]
fn dicom_preview_keeps_exclusive_open_modes() {
    let args = parse_args(&["--open-dicom", "scan"]).unwrap();
    assert_eq!(args.open_dicom, Some(PathBuf::from("scan")));
    assert_eq!(error(&["--open", "note", "--open-dicom", "scan"]), "--open и --open-dicom нельзя использовать одновременно");
}
