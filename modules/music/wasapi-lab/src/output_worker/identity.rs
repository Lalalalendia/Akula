use super::OutputWorker;
use akula_music::playback::Ticket;

impl OutputWorker {
    /// Identity of the original load, unaffected by seek/pause/recovery.
    pub fn load_ticket(&self) -> Ticket { self.load }
}
