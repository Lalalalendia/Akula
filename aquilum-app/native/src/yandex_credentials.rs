//! Native, explicitly user-invoked Yandex Object Storage key vault.
//!
//! Never serialize S3 secrets to AppConfig, SQLite, a user's knowledge base,
//! logs or clipboard. Windows input is through CredUI's masked password entry,
//! Other platforms intentionally fail closed until their own secure stores

use aquilum_core::settings::models::YandexS3Onboarding;
#[cfg(feature = "s3-pair-beta")]
mod imported;
#[cfg(feature = "s3-pair-beta")]
pub(crate) use imported::{save_profile_keys, with_profile_keys};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultError {
    InvalidBucket,
    InvalidKeys,
    MissingKeys,
    Unavailable,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    Cancelled,
}

fn check_bucket(bucket: &str) -> Result<(), VaultError> {
    if bucket.is_empty() || !YandexS3Onboarding::valid_bucket(bucket) {
        return Err(VaultError::InvalidBucket);
    }
    Ok(())
}

/// The credential target is bucket-specific; switching settings to a different
/// bucket can never silently reuse the previous bucket's key pair.
pub fn target_name(bucket: &str) -> Result<String, VaultError> {
    check_bucket(bucket)?;
    Ok(format!("Akula/YandexObjectStorage/v1/{bucket}"))
}

pub fn present(bucket: &str) -> Result<bool, VaultError> {
    check_bucket(bucket)?;
    #[cfg(target_os = "windows")]
    {
        windows_vault::present(bucket)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(VaultError::Unsupported)
    }
}

pub fn prompt_and_save(
    bucket: &str,
    title: &str,
    instructions: &str,
) -> Result<SaveOutcome, VaultError> {
    check_bucket(bucket)?;
    #[cfg(target_os = "windows")]
    {
        windows_vault::prompt_and_save(bucket, title, instructions)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (title, instructions);
        Err(VaultError::Unsupported)
    }
}

/// Access the saved bucket-specific keys only within a short-lived closure.
/// Intended for an explicitly invoked **background** read-only probe after
/// PR #408 is accepted. Never invoke this from settings render/GUI callbacks,
/// serialize the values, return them in closure output, or log SDK errors.
///
/// This function performs NO network operation or authorization itself.
#[allow(dead_code)]
pub(crate) fn with_stored_keys<R>(
    bucket: &str,
    action: impl FnOnce(&str, &str) -> R,
) -> Result<R, VaultError> {
    check_bucket(bucket)?;
    #[cfg(target_os = "windows")]
    {
        windows_vault::with_stored_keys(bucket, action)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = action;
        Err(VaultError::Unsupported)
    }
}

/// A point-in-time recheck after an explicit read-only network request.
/// No key bytes escape this helper; this does NOT guarantee that a key
/// cannot be replaced again after the check returns.
#[allow(dead_code)]
pub(crate) fn still_matches(bucket: &str, expected_id: &str, expected_secret: &str) -> bool {
    with_stored_keys(bucket, |id, secret| {
        id == expected_id && secret == expected_secret
    }).unwrap_or(false)
}

pub fn remove(bucket: &str) -> Result<(), VaultError> {
    check_bucket(bucket)?;
    #[cfg(target_os = "windows")]
    {
        windows_vault::remove(bucket)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(VaultError::Unsupported)
    }
}

// Fixed namespace for application credentials, distinct from every S3 bucket.
#[cfg(all(windows,feature="music-control-preview"))]
const MUSIC_OAUTH_TARGET:&str="Akula/YandexMusic/OAuth/v1";
#[cfg(all(windows,feature="music-control-preview"))]
const MUSIC_STREAM_TARGET:&str="Akula/YandexMusic/Stream/v1";
#[cfg(all(windows,feature="music-control-preview"))]
pub(crate) fn with_music_stream_key<R>(action:impl FnOnce(&str,&str)->R)->Result<R,VaultError>{
    windows_vault::with_named_keys(MUSIC_STREAM_TARGET,action)
}
#[cfg(all(windows,feature="music-control-preview"))]
pub(crate) fn prompt_music_stream(title:&str,instructions:&str)->Result<SaveOutcome,VaultError>{
    windows_vault::prompt_named(MUSIC_STREAM_TARGET,title,instructions)
}
#[cfg(all(windows,feature="music-control-preview"))]
pub(crate) fn with_music_oauth_keys<R>(action:impl FnOnce(&str,&str)->R)->Result<R,VaultError>{
    windows_vault::with_named_keys(MUSIC_OAUTH_TARGET,action)
}
#[cfg(all(windows,feature="music-control-preview"))]
pub(crate) fn prompt_music_oauth(title:&str,instructions:&str)->Result<SaveOutcome,VaultError>{
    windows_vault::prompt_named(MUSIC_OAUTH_TARGET,title,instructions)
}

#[cfg(target_os = "windows")]
mod windows_vault;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn targets_are_strict_and_bucket_scoped() {
        assert_ne!(target_name("bucket-one").unwrap(), target_name("bucket-two").unwrap());
        assert_eq!(target_name("bucket-one").unwrap(),
            "Akula/YandexObjectStorage/v1/bucket-one");
        for invalid in ["", "x", "bucket.with.dots", "https://example.invalid", "../steal"] {
            assert_eq!(target_name(invalid), Err(VaultError::InvalidBucket));
        }
    }
    // This is an actual Windows Credential Manager round-trip with strictly
    // disposable, non-Yandex test bytes. No CredUI prompt, network, or real
    // account key is involved, so it also runs on noninteractive CI runners.
    #[cfg(target_os = "windows")]
    #[test]
    fn windows_credential_manager_isolated_roundtrip() {
        use super::windows_vault::wide;
        use std::time::{SystemTime, UNIX_EPOCH};
        use windows::core::PWSTR;
        use windows::Win32::Security::Credentials::{
            CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
        };
        use zeroize::Zeroizing;

        // A per-run bucket name cannot collide with a user's ordinary
        // credentials. Never use the example/production bucket name.
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let bucket = format!("akula-test-{}-{now}", std::process::id());
        let target = target_name(&bucket).unwrap();
        struct RemoveOnDrop(String);
        impl Drop for RemoveOnDrop {
            fn drop(&mut self) { let _ = super::remove(&self.0); }
        }
        let _guard = RemoveOnDrop(bucket.clone());

        assert!(!present(&bucket).unwrap(), "new target unexpectedly already exists");

        let mut target_utf16 = wide(&target);
        let mut user_utf16 = wide("akula-test-access-id");
        let mut save_fake = |payload: &[u8]| {
            let mut secret = Zeroizing::new(payload.to_vec());
            let credential = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(target_utf16.as_mut_ptr()),
                UserName: PWSTR(user_utf16.as_mut_ptr()),
                CredentialBlobSize: secret.len() as u32,
                CredentialBlob: secret.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                ..Default::default()
            };
            unsafe { CredWriteW(&credential, 0) }.expect("test-only write to Credential Manager");
        };

        save_fake(b"synthetic-test-secret-v1");
        assert!(still_matches(&bucket, "akula-test-access-id", "synthetic-test-secret-v1"));
        assert!(present(&bucket).unwrap());
        assert_eq!(with_stored_keys(&bucket, |id, secret| {
            id == "akula-test-access-id" && secret == "synthetic-test-secret-v1"
        }), Ok(true));
        assert!(!present("akula-test-unrelated-bucket").unwrap());
        assert_eq!(with_stored_keys("akula-test-unrelated-bucket", |_, _| ()),
            Err(VaultError::MissingKeys));

        // Updating the same bucket must retain the same target identity.
        save_fake(b"synthetic-test-secret-v2");
        assert!(!still_matches(&bucket, "akula-test-access-id", "synthetic-test-secret-v1"),
            "old S3 authorization must not survive a Windows credential overwrite");
        assert!(still_matches(&bucket, "akula-test-access-id", "synthetic-test-secret-v2"));
        assert_eq!(with_stored_keys(&bucket, |_, secret| {
            secret == "synthetic-test-secret-v2"
        }), Ok(true));
        // Corrupt stored bytes must fail closed: malformed legacy or
        // overwritten Credential Manager entries are never sent to an SDK.
        save_fake(b"non-graphic\nsecret");
        assert_eq!(with_stored_keys(&bucket, |_, _| ()),
            Err(VaultError::InvalidKeys));
        save_fake(b"synthetic-test-secret-v2");
        assert!(present(&bucket).unwrap());
        remove(&bucket).expect("test-only delete from Credential Manager");
        assert!(!present(&bucket).unwrap(), "delete must revoke local presence");
        assert!(!still_matches(&bucket, "akula-test-access-id", "synthetic-test-secret-v2"));
        assert_eq!(with_stored_keys(&bucket, |_, _| ()),
            Err(VaultError::MissingKeys));
        remove(&bucket).expect("repeated delete should be idempotent");
        assert_eq!(remove("not.valid"), Err(VaultError::InvalidBucket));
    }

    // This is the ACTUAL Microsoft CredUI dialog called by Akula, not a
    // credential store API substitute. A separate ephemeral Windows CI
    // process must first observe its masked password field and send Escape
    // through the OS. Never run on a developer's Windows account.
    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "requires real Windows desktop and scripts/test-yandex-credui-cancel.ps1"]
    fn windows_credui_cancel_real_os_dialog_does_not_persist() {
        assert_eq!(std::env::var("RUNNER_ENVIRONMENT").as_deref(), Ok("github-hosted"));
        assert_eq!(std::env::var("RUNNER_OS").as_deref(), Ok("Windows"));
        assert_eq!(std::env::var("AKULA_CREDUI_CANCEL_CI").as_deref(), Ok("1"));
        use std::time::{SystemTime, UNIX_EPOCH};
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)
            .expect("system clock before Unix epoch").as_nanos();
        let bucket = format!("akula-credui-cancel-{}-{nonce}", std::process::id());
        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = super::remove(&self.0);
            }
        }
        let _cleanup = Cleanup(bucket.clone());
        assert_eq!(present(&bucket), Ok(false), "synthetic target must not exist");
        let outcome = prompt_and_save(
            &bucket,
            "Akula CredUI Cancel QA",
            "This is an isolated test. Do not enter any real credentials. Cancel.",
        );
        assert_eq!(outcome, Ok(SaveOutcome::Cancelled),
            "Escape must cancel native Windows CredUI without storing keys");
        assert_eq!(present(&bucket), Ok(false),
            "Cancelling native Windows CredUI must not write any credentials");
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn unsupported_platform_never_prompts_or_writes_credentials() {
        assert_eq!(present("bucket-one"), Err(VaultError::Unsupported));
        assert_eq!(remove("bucket-one"), Err(VaultError::Unsupported));
        assert_eq!(with_stored_keys("bucket-one", |_, _| ()), Err(VaultError::Unsupported));
        assert_eq!(with_stored_keys("", |_, _| ()), Err(VaultError::InvalidBucket));
        assert_eq!(prompt_and_save("bucket-one", "title", "message"),
            Err(VaultError::Unsupported));
    }
}
