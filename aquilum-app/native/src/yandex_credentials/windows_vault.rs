use super::{SaveOutcome, VaultError, target_name};
use std::ffi::c_void;
use zeroize::Zeroizing;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_CANCELLED, ERROR_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredUIPromptForCredentialsW, CredWriteW, CREDENTIALW,
    CREDUI_INFOW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    CREDUI_FLAGS_ALWAYS_SHOW_UI, CREDUI_FLAGS_DO_NOT_PERSIST,
    CREDUI_FLAGS_GENERIC_CREDENTIALS,
};

pub(super) fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn zero_terminated_len(text: &[u16]) -> usize {
    text.iter().position(|c| *c == 0).unwrap_or(text.len())
}

/// Windows allocates one credential buffer for CredReadW. Return it on
/// *every* path, including corrupt credential values and callback panics.
struct ReadCredential(*mut CREDENTIALW);
impl Drop for ReadCredential {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CredFree(self.0.cast::<c_void>()) };
        }
    }
}

/// Decode only credentials written to Akula's versioned per-bucket target.
/// Never expose any decoded values to a settings control or error string.
pub(super) fn with_stored_keys<R>(
    bucket: &str,
    action: impl FnOnce(&str, &str) -> R,
) -> Result<R, VaultError> {
    let name = target_name(bucket)?;
    with_named_keys(&name,action)
}

pub(super) fn with_named_keys<R>(
    name:&str, action:impl FnOnce(&str,&str)->R,
)->Result<R,VaultError>{
    let target = wide(name);
    let mut raw: *mut CREDENTIALW = std::ptr::null_mut();
    if unsafe { CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut raw) }.is_err() {
        return if unsafe { GetLastError() } == ERROR_NOT_FOUND {
            Err(VaultError::MissingKeys)
        } else {
            Err(VaultError::Unavailable)
        };
    }
    let allocation = ReadCredential(raw);
    if raw.is_null() {
        return Err(VaultError::Unavailable);
    }
    // CredReadW returns a Windows-owned NUL-terminated UserName. We bound
    // inspection and reject untrusted/non-ASCII values before allocating
    // application strings. This is not a substitute for WinAPI's validity.
    let stored = unsafe { &*allocation.0 };
    let username = stored.UserName.0;
    if username.is_null() || stored.CredentialBlob.is_null()
        || !(8..=255).contains(&(stored.CredentialBlobSize as usize))
    {
        return Err(VaultError::InvalidKeys);
    }
    let mut len = 0usize;
    while len <= 128 && unsafe { *username.add(len) } != 0 {
        len += 1;
    }
    if !(3..=128).contains(&len) {
        return Err(VaultError::InvalidKeys);
    }
    let wide_user = unsafe { std::slice::from_raw_parts(username, len) };
    if !wide_user.iter().all(|c| {
        *c < 128 && ((*c as u8).is_ascii_alphanumeric()
            || *c == u16::from(b'-') || *c == u16::from(b'_'))
    }) {
        return Err(VaultError::InvalidKeys);
    }
    let id = Zeroizing::new(
        String::from_utf16(wide_user).map_err(|_| VaultError::InvalidKeys)?
    );
    let secret_blob = Zeroizing::new(unsafe {
        std::slice::from_raw_parts(stored.CredentialBlob, stored.CredentialBlobSize as usize)
            .to_vec()
    });
    if !secret_blob.iter().all(u8::is_ascii_graphic) {
        return Err(VaultError::InvalidKeys);
    }
    // The UTF-8 conversion is a transient duplicate. Both copies are
    // zeroized on every path, including unwinding through the closure.
    let secret = Zeroizing::new(
        String::from_utf8(secret_blob.to_vec()).map_err(|_| VaultError::InvalidKeys)?
    );
    // Release the extra OS allocation before invoking user code.
    // No Win32 credential pointers escape this function.
    drop(allocation);
    Ok(action(&id, &secret))
}

pub(super) fn present(bucket: &str) -> Result<bool, VaultError> {
    let name = target_name(bucket)?;
    let target = wide(&name);
    let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
    // No credential bytes are copied into the app; the OS-allocated
    // structure is immediately returned to Windows with CredFree.
    let result = unsafe {
        CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut cred)
    };
    if result.is_err() {
        let code = unsafe { GetLastError() };
        return if code == ERROR_NOT_FOUND {
            Ok(false)
        } else {
            Err(VaultError::Unavailable)
        };
    }
    let allocated = ReadCredential(cred);
    if allocated.0.is_null() {
        return Err(VaultError::Unavailable);
    }
    Ok(true)
}

pub(super) fn remove(bucket: &str) -> Result<(), VaultError> {
    let name = target_name(bucket)?;
    let target = wide(&name);
    match unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) } {
        Ok(()) => Ok(()),
        Err(_) => {
            let code = unsafe { GetLastError() };
            if code == ERROR_NOT_FOUND { Ok(()) } else { Err(VaultError::Unavailable) }
        }
    }
}

/// Standard Windows credential dialog: first text field = Access Key ID,
/// masked password field = Secret Access Key. Force Windows itself not to
/// persist; only a validated pair is explicitly written by Akula below.
pub(super) fn prompt_and_save(
    bucket: &str,
    title: &str,
    instructions: &str,
) -> Result<SaveOutcome, VaultError> {
    let name = target_name(bucket)?;
    prompt_named(&name,title,instructions)
}

pub(super) fn prompt_named(name:&str,title:&str,instructions:&str)->Result<SaveOutcome,VaultError>{
    let mut target = wide(name);
    let caption = wide(title);
    let details = wide(instructions);
    let info = CREDUI_INFOW {
        cbSize: std::mem::size_of::<CREDUI_INFOW>() as u32,
        pszCaptionText: PCWSTR(caption.as_ptr()),
        pszMessageText: PCWSTR(details.as_ptr()),
        ..Default::default()
    };
    // Zeroizing overwrites buffers on every exit, including cancel and
    // any error. Do not create UI TextEditor buffers for these secrets.
    let mut user = Zeroizing::new(vec![0u16; 256]);
    let mut pass = Zeroizing::new(vec![0u16; 256]);
    let rc = unsafe {
        CredUIPromptForCredentialsW(
            Some(&info), PCWSTR(target.as_ptr()), None, 0,
            &mut user[..], &mut pass[..], None,
            CREDUI_FLAGS_GENERIC_CREDENTIALS
                | CREDUI_FLAGS_ALWAYS_SHOW_UI
                | CREDUI_FLAGS_DO_NOT_PERSIST,
        )
    };
    if rc == ERROR_CANCELLED {
        return Ok(SaveOutcome::Cancelled);
    }
    if rc != ERROR_SUCCESS {
        return Err(VaultError::Unavailable);
    }

    let user_len = zero_terminated_len(&user);
    let pass_len = zero_terminated_len(&pass);
    // This is only syntax validation; key validity/permissions are NOT
    // proven until the separate, user-approved read-only S3 probe.
    if !(3..=128).contains(&user_len)
        || !(8..=255).contains(&pass_len)
        || !user[..user_len].iter().all(|c| {
            *c < 128 && ((*c as u8).is_ascii_alphanumeric()
                || *c == u16::from(b'-') || *c == u16::from(b'_'))
        })
    {
        return Err(VaultError::InvalidKeys);
    }
    let secret = Zeroizing::new(
        String::from_utf16(&pass[..pass_len]).map_err(|_| VaultError::InvalidKeys)?
    );
    if !secret.as_bytes().iter().all(u8::is_ascii_graphic) {
        return Err(VaultError::InvalidKeys);
    }
    let mut secret_bytes = Zeroizing::new(secret.as_bytes().to_vec());
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_mut_ptr()),
        UserName: PWSTR(user.as_mut_ptr()),
        CredentialBlobSize: secret_bytes.len() as u32,
        CredentialBlob: secret_bytes.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // Atomic Windows Credential Manager replace scoped to this bucket.
    // No conversion to AWS SDK capability and no implicit network probe.
    unsafe { CredWriteW(&credential, 0) }.map_err(|_| VaultError::Unavailable)?;
    Ok(SaveOutcome::Saved)
}
