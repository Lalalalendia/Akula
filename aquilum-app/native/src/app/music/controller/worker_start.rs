use super::Worker;
impl Worker {
    pub(in super::super) fn start() -> Result<Self, ()> {
        crate::music_helper_admission::start_candidate().map(Self::Helper)
    }
}
