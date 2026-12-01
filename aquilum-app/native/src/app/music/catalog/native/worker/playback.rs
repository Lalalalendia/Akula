//! Ephemeral authorized MP3 and exact image-bound helper ownership.
use akula_music::direct_ipc::{Command,Status,MAX_DURATION};
use aquilum_core::music_catalog::yandex::{Client,Session,Error};
use crate::music_helper_admission::DirectSession;
use std::{fs::{File,OpenOptions},os::windows::fs::OpenOptionsExt,sync::atomic::{AtomicBool,Ordering}};

pub(super) struct Prepared {
    _pin:File, cache:tempfile::TempPath,
}
impl Prepared{
    pub(super) fn load(client:&Client,session:&Session,track_id:&str,cancel:&AtomicBool)->Result<Self,Error>{
        if cancel.load(Ordering::Acquire){return Err(Error::Cancelled);}
        let stream=client.resolve_audio(session,track_id)?;
        let mut file=tempfile::Builder::new().prefix("akula-music-").suffix(".mp3").tempfile()
            .map_err(|_|Error::Io)?;
        client.transfer_audio(&stream,file.as_file_mut(),cancel)?;
        file.as_file().sync_all().map_err(|_|Error::Io)?;
        let cache=file.into_temp_path();
        let path:&std::path::Path=cache.as_ref();
        // Keep writes and renames blocked until the last reader is gone.
        let pin=OpenOptions::new().read(true).share_mode(1).open(path).map_err(|_|Error::Io)?;
        if cancel.load(Ordering::Acquire){return Err(Error::Cancelled);}
        Ok(Self{_pin:pin,cache})
    }
}

pub(super) struct Playback{
    // Drop order matters: cancel/reap the helper before releasing the file pin.
    owner:DirectSession,_prepared:Prepared,
}
impl Playback{
    pub(super) fn start(prepared:Prepared,duration_ms:u64,cancel:&AtomicBool)->Result<(Self,Status),Error>{
        if !(1..=MAX_DURATION).contains(&duration_ms){return Err(Error::InvalidTrack);}
        if cancel.load(Ordering::Acquire){return Err(Error::Cancelled);}
        let (owner,status)=DirectSession::open(prepared.cache.as_ref(),duration_ms,cancel).map_err(|_|Error::Io)?;
        Ok((Self{owner,_prepared:prepared},status))
    }
    pub(super) fn into_prepared(self)->Prepared{let Self{owner,_prepared}=self;drop(owner);_prepared}
    pub(super) fn command(&mut self,command:Command,cancel:&AtomicBool)->Result<Status,Error>{
        self.owner.command(command,cancel).map_err(|_|Error::Io)
    }
}
