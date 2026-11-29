use super::{HistoryOwner, HistoryError};
use crate::{tracking::{HistorySession, TrackedOutput}, valid_text};
use akula_music::playback::{Player, Ticket, Track, pcm::Format};
use akula_music_wasapi_lab::{
    decode_worker::{Source, SourceError},
    output_worker::{SessionAdmission, Device, DeviceFault},
};

impl HistoryOwner {
    pub(super) fn prepare(&self, account:String, track:Track)->Result<(Player,HistorySession),HistoryError> {
        valid_text(&account,128)?;
        valid_text(track.key().provider(),64)?;
        valid_text(track.key().id(),512)?;
        if track.duration_ms()>i64::MAX as u64 {return Err(HistoryError::Invalid)}
        let mut player=Player::new(self.lease.owner);
        let load=player.replace(vec![track.clone()],0).map_err(|_|HistoryError::Invalid)?.ticket();
        let session=HistorySession{account,id:self.lease.session_id(),load,track};
        Ok((player,session))
    }

    /// Consume the single-use owner. Generic lab devices use an explicit
    /// admission domain; the native entrypoint uses the global domain.
    pub fn start_with<D,S,R>(self, admission:&SessionAdmission, account:String, track:Track,
        source:impl FnOnce(Ticket)->Result<S,SourceError>+Send+'static,
        open:impl FnOnce(Format,Ticket)->Result<D,DeviceFault>+Send+'static,
        reopen:impl FnMut(Format,Ticket)->Result<D,DeviceFault>+Send+'static,
        replace:impl Fn(Ticket,u64)->Result<R,SourceError>+Send+Sync+'static)
        ->Result<(Player,TrackedOutput),HistoryError>
    where D:Device+'static,S:Source+'static,R:Source+'static
    {
        let (player,session)=self.prepare(account,track)?;
        let load=session.load;
        let output=admission.spawn_recoverable_guarded(load,Some(self.lease.clone()),
            move || source(load),open,reopen,replace).map_err(HistoryError::Output)?;
        let tracked=TrackedOutput::bind_managed(output,self.lease,session).map_err(HistoryError::Tracking)?;
        Ok((player,tracked))
    }
}
