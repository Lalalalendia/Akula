use super::Reply;
use aquilum_core::music_catalog::yandex::{Account,Client,Credentials,Error,LoginPoll,Session};
use std::{sync::{OnceLock,atomic::{AtomicBool,Ordering},mpsc::SyncSender},thread,time::Duration};
static DEVICE:OnceLock<String>=OnceLock::new();
pub(super) fn client()->Result<Client,Error>{
    let credentials=crate::yandex_credentials::with_music_oauth_keys(|id,key|{
        let credentials=Credentials::new(id.to_owned(),key.to_owned())?;
        let signing=crate::yandex_credentials::with_music_stream_key(|owner,key|
            (owner==id).then(||zeroize::Zeroizing::new(key.to_owned())));
        match signing{
            Ok(Some(key))=>credentials.with_stream_key(key.to_string()),
            _=>Ok(credentials),
        }
    }).map_err(|_|Error::InvalidConfiguration)??;
    Ok(Client::new(credentials))
}
pub(super) fn login(client:&Client,output:&SyncSender<Reply>,cancel:&AtomicBool)->Result<(Account,Session),Error>{
    let device=DEVICE.get_or_init(||uuid::Uuid::new_v4().to_string());
    let mut attempt=client.begin_device_login(device)?;
    output.send(Reply::Code(attempt.user_code().to_owned())).map_err(|_|Error::Cancelled)?;
    loop{
        if cancel.load(Ordering::Acquire){return Err(Error::Cancelled);}
        if attempt.expires_after().is_zero(){return Err(Error::LoginExpired);}
        let delay=attempt.next_poll_after();
        if !delay.is_zero(){thread::sleep(delay.min(Duration::from_millis(100)));continue;}
        match client.poll_device_login(&mut attempt)?{
            LoginPoll::Waiting|LoginPoll::Pending=>{},
            LoginPoll::Authorized(session)=>{
                if cancel.load(Ordering::Acquire){return Err(Error::Cancelled);}
                let account=client.account(&session)?;
                return Ok((account,session));
            }
        }
    }
}
