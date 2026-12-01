use super::{VaultError,SaveOutcome,windows_vault};
// Fixed namespace for application credentials, distinct from every S3 bucket.
const MUSIC_OAUTH_TARGET:&str="Akula/YandexMusic/OAuth/v1";
const MUSIC_STREAM_TARGET:&str="Akula/YandexMusic/Stream/v1";
pub(crate) fn with_music_stream_key<R>(action:impl FnOnce(&str,&str)->R)->Result<R,VaultError>{
    windows_vault::with_named_keys(MUSIC_STREAM_TARGET,action)
}
pub(crate) fn prompt_music_stream(title:&str,instructions:&str)->Result<SaveOutcome,VaultError>{
    windows_vault::prompt_named(MUSIC_STREAM_TARGET,title,instructions)
}
pub(crate) fn with_music_oauth_keys<R>(action:impl FnOnce(&str,&str)->R)->Result<R,VaultError>{
    windows_vault::with_named_keys(MUSIC_OAUTH_TARGET,action)
}
pub(crate) fn prompt_music_oauth(title:&str,instructions:&str)->Result<SaveOutcome,VaultError>{
    windows_vault::prompt_named(MUSIC_OAUTH_TARGET,title,instructions)
}


const SESSION_TARGET:&str="Akula/YandexMusic/Refresh/v1";
pub(crate) fn with_music_session<R>(action:impl FnOnce(&str,&str)->R)->Result<Option<R>,VaultError>{
    match windows_vault::with_named_secret(SESSION_TARGET,1,2560,action){
        Ok(value)=>Ok(Some(value)),Err(VaultError::MissingKeys)=>Ok(None),Err(e)=>Err(e),
    }
}
pub(crate) fn save_music_session(id:&str,refresh:&str)->Result<(),VaultError>{
    windows_vault::save_session(SESSION_TARGET,id,refresh)
}
pub(crate) fn forget_music_session()->Result<(),VaultError>{
    windows_vault::remove_session(SESSION_TARGET)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn windows_music_session_roundtrip_isolated_from_real_targets(){
        let target=format!("Akula/Test/MusicRefresh/{}",uuid::Uuid::new_v4());
        struct Cleanup(String);
        impl Drop for Cleanup{fn drop(&mut self){let _=windows_vault::remove_session(&self.0);}}
        let _cleanup=Cleanup(target.clone());
        let token="fixture".repeat(75);
        windows_vault::save_session(&target,"fixture-client",&token).unwrap();
        assert_eq!(windows_vault::with_named_secret(&target,1,2560,|id,key|id=="fixture-client"&&key==token),Ok(true));
        windows_vault::save_session(&target,"fixture-client","rotated-fixture").unwrap();
        assert_eq!(windows_vault::with_named_secret(&target,1,2560,|_,key|key=="rotated-fixture"),Ok(true));
        windows_vault::remove_session(&target).unwrap();
        assert_eq!(windows_vault::with_named_secret(&target,1,2560,|_,_|()),Err(VaultError::MissingKeys));
        assert!(windows_vault::save_session(&target,"bad client","token").is_err());
    }
}
