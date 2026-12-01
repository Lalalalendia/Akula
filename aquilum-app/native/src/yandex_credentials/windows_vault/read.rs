use super::{wide,ReadCredential,VaultError,target_name,Zeroizing,PCWSTR,CREDENTIALW,CredReadW,CRED_TYPE_GENERIC,GetLastError,ERROR_NOT_FOUND};

/// Decode only credentials written to Akula's versioned per-bucket target.
/// Never expose any decoded values to a settings control or error string.
pub(in super::super) fn with_stored_keys<R>(
    bucket: &str,
    action: impl FnOnce(&str, &str) -> R,
) -> Result<R, VaultError> {
    let name = target_name(bucket)?;
    with_named_keys(&name,action)
}

pub(in super::super) fn with_named_keys<R>(
    name:&str, action:impl FnOnce(&str,&str)->R,
)->Result<R,VaultError>{
    with_named_secret(name,8,255,action)
}

pub(in super::super) fn with_named_secret<R>(
    name:&str,min:usize,max:usize,action:impl FnOnce(&str,&str)->R,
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
        || !(min..=max).contains(&(stored.CredentialBlobSize as usize))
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

