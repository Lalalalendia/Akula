use super::*;
use aquilum_core::background_jobs::Segment;
use masonry::core::{PointerButton, PointerButtonEvent, PointerEvent, PointerState};
use masonry::dpi::PhysicalPosition;
use masonry::kurbo::Point;
use sha2::{Digest, Sha256};
use std::path::Path;

const VIDEO_ID: &str = "OfflineClip";
const NOTE: &str = "https://youtu.be/OfflineClip";

fn offline_note(h: &mut Harness, bytes: &[u8]) -> (PathBuf, PathBuf, Point, Point) {
    let library = crate::video::library::Library::new(
        &h.app.workspace.data_dir,
        &[h.vault.path().to_owned()],
    )
    .unwrap();
    let video = library.published(VIDEO_ID, "mp4").unwrap();
    std::fs::write(&video, bytes).unwrap();
    let note = h.write_note("video.md", NOTE);
    h.app.open(&mut h.root, note.clone());
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        h.step();
        let body = h.app.note_ids.as_ref().unwrap().body;
        let widget = body.get(&h.root).unwrap();
        if let Some((frame, action)) = widget.inner().video_points_for_test(0) {
            let transform = widget.ctx().window_transform();
            return (video, note, transform * frame, transform * action);
        }
        assert!(
            Instant::now() < deadline,
            "downloaded video was not resolved in the note"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn saved_transcript(queue: &mut Queue, source: &Path, original: &[u8]) -> i64 {
    let job = queue
        .enqueue(&Spec {
            kind: speech::KIND.into(),
            source: source.canonicalize().unwrap().to_str().unwrap().into(),
            revision: Sha256::digest(original)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            recipe: "existing transcript for a manually chosen audio track".into(),
        })
        .unwrap();
    let lease = queue
        .claim(speech::KIND, Some(job), Duration::from_secs(10))
        .unwrap()
        .unwrap();
    queue.set_total(&lease, 1).unwrap();
    queue
        .append(
            &lease,
            &Segment {
                ordinal: 0,
                start_ms: 0,
                end_ms: 2_000,
                payload: serde_json::to_vec(&[speech::Cue {
                    start_ms: 200,
                    end_ms: 1_500,
                    text: "original recognition".into(),
                }])
                .unwrap(),
            },
        )
        .unwrap();
    queue.finish(&lease).unwrap();
    speech::edits::save(
        queue,
        job,
        speech::edits::CueId {
            window: 0,
            index: 0,
        },
        0,
        "my corrected line",
    )
    .unwrap();
    job
}

fn secondary_click(h: &mut Harness, at: Point) {
    let state = PointerState {
        position: PhysicalPosition::new(at.x, at.y),
        count: 1,
        scale_factor: 1.0,
        ..PointerState::default()
    };
    h.root
        .handle_pointer_event(PointerEvent::Down(PointerButtonEvent {
            pointer: super::super::MOUSE,
            button: Some(PointerButton::Secondary),
            state: state.clone(),
        }));
    h.root
        .handle_pointer_event(PointerEvent::Up(PointerButtonEvent {
            pointer: super::super::MOUSE,
            button: Some(PointerButton::Secondary),
            state,
        }));
    h.step();
}

fn wait_for_text(h: &mut Harness, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        h.app.tick(&mut h.root, Instant::now());
        let Some(Popup::Transcript(editor)) = h.app.popup.as_ref() else {
            panic!("video did not open the standalone transcript editor");
        };
        if let Some(page) = editor.page_for_test() {
            assert!(
                page.rows
                    .iter()
                    .any(|row| row.cue.text.to_lowercase().contains(expected)),
                "{page:?}"
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "transcript did not produce text: {:?}",
            h.app.workspace.speech().view()
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn offline_youtube_menu_and_toolbar_reopen_the_existing_edited_transcript() {
    let mut h = Harness::new();
    let original = b"opaque offline YouTube fixture";
    let (video, note, frame, action) = offline_note(&mut h, original);
    let mut queue = Queue::open(&h.app.workspace.data_dir.join("media-jobs.sqlite")).unwrap();
    let job = saved_transcript(&mut queue, &video, original);
    assert!(h.app.workspace.speech.get().is_none());

    secondary_click(&mut h, frame);
    let Some(Popup::EditorMenu { layer, commands }) = &h.app.popup else {
        panic!("secondary click did not open the video menu");
    };
    assert!(
        matches!(commands.as_slice(), [crate::app::editor_requests::EditorCommand::VideoTranscript(path)] if path == &video)
    );
    h.send(*layer, crate::ui::menu::MenuChoice::Item(0));
    wait_for_text(&mut h, "my corrected line");
    let Some(Popup::Transcript(editor)) = &h.app.popup else {
        unreachable!()
    };
    let close = editor
        .buttons_for_test(crate::ui::settings::transcript::Button::Close)
        .unwrap();
    h.send(close, crate::ui::widgets::Pressed);

    h.click(action.x, action.y);
    h.step();
    wait_for_text(&mut h, "my corrected line");
    let jobs = queue.list(speech::KIND, None, 8).unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].id, job);
    assert_eq!(std::fs::read(video).unwrap(), original);
    assert_eq!(std::fs::read_to_string(note).unwrap(), NOTE);
}

#[test]
#[ignore = "requires explicitly supplied local speech tools and a spoken MP4"]
fn offline_youtube_toolbar_runs_local_speech_without_settings() {
    let argument =
        |key| PathBuf::from(std::env::var_os(key).unwrap_or_else(|| panic!("missing {key}")));
    let original = std::fs::read(argument("AKULA_ASR_VIDEO_SAMPLE")).unwrap();
    let keys = [
        "AKULA_ASR_PROBE",
        "AKULA_ASR_FFMPEG",
        "AKULA_ASR_ENGINE",
        "AKULA_ASR_MODEL",
        "AKULA_ASR_VAD",
    ];
    assert_toolbar_recognition(&original, keys.map(argument));
}

pub(super) fn assert_toolbar_recognition(original: &[u8], tools: [PathBuf; 5]) {
    let mut h = Harness::new();
    let (video, note, _, action) = offline_note(&mut h, original);
    for (tool, path) in Tool::ALL.into_iter().zip(tools) {
        h.app.workspace.speech().send(Command::SetTool(tool, path));
    }
    wait(&mut h, View::ready);
    h.click(action.x, action.y);
    h.step();
    wait_for_text(&mut h, "fellow americans");
    let queue = Queue::open(&h.app.workspace.data_dir.join("media-jobs.sqlite")).unwrap();
    let jobs = queue.list(speech::KIND, None, 8).unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].state, State::Completed);
    assert_eq!(
        Path::new(&jobs[0].spec.source),
        video.canonicalize().unwrap()
    );
    assert_eq!(std::fs::read(video).unwrap(), original);
    assert_eq!(std::fs::read_to_string(note).unwrap(), NOTE);
}
