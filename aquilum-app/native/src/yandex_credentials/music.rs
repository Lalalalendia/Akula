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

