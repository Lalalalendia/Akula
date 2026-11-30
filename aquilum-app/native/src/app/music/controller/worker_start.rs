use super::{Worker, ExternalWorker};
impl Worker {
    pub(in super::super) fn start() -> Result<Self, ()> {
        match crate::music_helper_admission::start_candidate() {
            Some(result) => result.map(Self::Helper),
            None => ExternalWorker::start_native().map(Self::Native).map_err(|_| ()),
        }
    }
}
