//! One authorized MP3 in an ephemeral cache; never added to the user's library.
use akula_music::direct_ipc::{Command,Status,MAX_DURATION};
use aquilum_core::music_catalog::yandex::{Client,Session,Error};
use crate::music_helper_admission::DirectSession;
use std::{fs::{File,OpenOptions},os::windows::fs::OpenOptionsExt,sync::atomic::{AtomicBool,Ordering}};

pub(super) struct Playback{
    // Drop order matters: cancel/reap the helper before releasing the file pin.
    owner:DirectSession,_pin:File,_cache:tempfile::TempPath,
}
impl Playback{
    pub(super) fn start(client:&Client,session:&Session,track_id:&str,duration_ms:u64,cancel:&AtomicBool)
        ->Result<(Self,Status),Error>
    {
        if !(1..=MAX_DURATION).contains(&duration_ms){return Err(Error::InvalidTrack);}
        let stream=client.resolve_audio(session,track_id)?;
        let mut file=tempfile::Builder::new().prefix("akula-music-").suffix(".mp3").tempfile()
            .map_err(|_|Error::Io)?;
        client.transfer_audio(&stream,file.as_file_mut(),cancel)?;
        file.as_file().sync_all().map_err(|_|Error::Io)?;
        let cache=file.into_temp_path();
        let path:&std::path::Path=cache.as_ref();
        // Keep writes and renames blocked for the entire helper lifetime.
        let pin=OpenOptions::new().read(true).share_mode(1).open(path).map_err(|_|Error::Io)?;
        if cancel.load(Ordering::Acquire){return Err(Error::Cancelled);}
        let (owner,status)=DirectSession::open(path,duration_ms,cancel).map_err(|_|Error::Io)?;
        Ok((Self{owner,_pin:pin,_cache:cache},status))
    }
    pub(super) fn command(&mut self,command:Command,cancel:&AtomicBool)->Result<Status,Error>{
        self.owner.command(command,cancel).map_err(|_|Error::Io)
    }
}
