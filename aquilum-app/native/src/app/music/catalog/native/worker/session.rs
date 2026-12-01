//! Restore only a previously saved refresh grant. No secrets reach UI replies.
use super::{Reply,Start,login};
use aquilum_core::music_catalog::yandex::{Client,Session,Account,Error};
use crate::yandex_credentials::{self as vault,VaultError};
use std::sync::{atomic::{AtomicBool,Ordering},mpsc::SyncSender};

fn cancelled(cancel:&AtomicBool)->Result<(),Error>{
    if cancel.load(Ordering::Acquire){Err(Error::Cancelled)}else{Ok(())}
}
pub(super) fn forget()->Result<(),Error>{
    vault::forget_music_session().map_err(|_|Error::CredentialStore)
}
fn remember(session:&Session)->Result<bool,Error>{
    match session.with_refresh_token(vault::save_music_session){
        Some(result)=>result.map(|_|true).map_err(|_|Error::CredentialStore),
        None=>{forget()?;Ok(false)}
    }
}
/// A restore never starts interactive authorization by itself. A definitive
/// stale grant can be discarded; transient network errors keep the grant.
fn restore(client:&Client)->Result<Option<Session>,Error>{
    let saved=match vault::with_music_session(|id,refresh|client.resume(id,refresh)){
        Ok(value)=>value,Err(VaultError::InvalidKeys)=>{forget()?;return Ok(None);},
        Err(_)=>return Err(Error::CredentialStore),
    };
    match saved{
        None=>Ok(None),Some(Ok(session))=>Ok(Some(session)),
        Some(Err(Error::WrongClient|Error::LoginExpired|Error::AccessExpired|Error::InvalidConfiguration))=>{
            forget()?;Ok(None)
        }
        Some(Err(error))=>Err(error),
    }
}
pub(super) fn sign_in(client:&Client,output:&SyncSender<Reply>,cancel:&AtomicBool,mode:Start)
    ->Result<Option<(Account,Session,bool)>,Error>
{
    cancelled(cancel)?;
    let session=match restore(client)?{
        Some(session)=>session,
        None if mode==Start::Restore=>return Ok(None),
        None=>login::login(client,output,cancel)?,
    };
    // Persist rotation before a following account request can fail. The
    // initial interactive login itself checks cancellation before returning.
    let remembered=remember(&session)?;
    cancelled(cancel)?;
    let account=client.account(&session)?;
    cancelled(cancel)?;
    Ok(Some((account,session,remembered)))
}
pub(super) fn fresh(client:&Client,session:&mut Session)->Result<(),Error>{
    if session.expires_after().is_zero(){
        client.refresh(session)?;
        remember(session)?;
    }
    Ok(())
}
pub(super) fn sign_out(client:&Client,session:Session)->Result<(),Error>{
    // Always try both. Never claim local logout if vault deletion failed.
    let local=forget();
    let remote=client.revoke(session);
    local.and(remote)
}
