use crate::decode_worker::DecodeWorker;
use crate::output_worker::{Action, Command, Device, OutputPhase, PlaybackError, session::Session};

pub(super) fn apply<D: Device>(session: &mut Session<D>, decoder: &mut Option<DecodeWorker>,
    command: Command) -> Result<(), PlaybackError>
{
    let current = session.snapshot.ticket;
    let ticket = command.ticket;
    if ticket.owner() != current.owner() || ticket.session() != current.session()
        || ticket.revision() <= current.revision() { return Ok(()); }
    let result = match command.action {
        Action::Pause(_) if session.snapshot.phase == OutputPhase::DeviceLost =>
            session.fence_lost(ticket),
        Action::Pause(paused) => decoder.as_mut().ok_or(PlaybackError::Protocol)
            .and_then(|worker| session.pause_command(worker, ticket, paused)),
        Action::Seek(position) => session.begin_seek(decoder, ticket, position),
    };
    match result {
        Ok(()) => Ok(()),
        Err(e) => session.recover_loss(decoder, Some(ticket), e),
    }
}
