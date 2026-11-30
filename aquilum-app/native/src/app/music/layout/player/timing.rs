use super::observation::position;
use akula_music::external::MediaStatus;
use crate::i18n::t;

/// The player reports media-item time. It need not expose the whole item
/// as seekable; a valid duration is useful even with seeking disabled.
pub(in super::super::super) fn time_label(s:&MediaStatus)->String {
    if let Some((elapsed,duration))=s.track_timing.and_then(|r|r.progress(s.position_ticks)) {
        format!("{} / {} ({})",position(elapsed),position(duration),t("musicPreview.reportedDuration"))
    }else{
        format!("{} · {}",position(s.position_ticks),t("musicPreview.durationUnknown"))
    }
}
