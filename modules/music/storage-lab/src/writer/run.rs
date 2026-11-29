use super::WriterState;
use std::sync::Mutex;
mod work;
pub(super) use work::write;

pub(super) fn publish(state: &Mutex<WriterState>, value: WriterState) {
    *state.lock().unwrap_or_else(|e| e.into_inner())=value;
}
