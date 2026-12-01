//! Dedicated OS-protected Music refresh-token record; no S3 format changes.
use super::{wide,VaultError,Zeroizing,PCWSTR,PWSTR,CREDENTIALW,CredWriteW,CredDeleteW,
    CRED_TYPE_GENERIC,CRED_PERSIST_LOCAL_MACHINE,GetLastError,ERROR_NOT_FOUND};

// CRED_TYPE_GENERIC supports a blob up to 5 * 512 bytes on target Windows.
pub(in super::super) fn save_session(name:&str,id:&str,refresh:&str)->Result<(),VaultError>{
    if !(4..=128).contains(&id.len())||!id.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'))
        || refresh.is_empty()||refresh.len()>2560||!refresh.bytes().all(|b|b.is_ascii_graphic()){
        return Err(VaultError::InvalidKeys);
    }
    let mut target=wide(name);
    let mut user=wide(id);
    let mut blob=Zeroizing::new(refresh.as_bytes().to_vec());
    let credential=CREDENTIALW{
        Type:CRED_TYPE_GENERIC,TargetName:PWSTR(target.as_mut_ptr()),UserName:PWSTR(user.as_mut_ptr()),
        CredentialBlobSize:blob.len() as u32,CredentialBlob:blob.as_mut_ptr(),
        Persist:CRED_PERSIST_LOCAL_MACHINE,..Default::default()
    };
    unsafe{CredWriteW(&credential,0)}.map_err(|_|VaultError::Unavailable)
}

pub(in super::super) fn remove_session(name:&str)->Result<(),VaultError>{
    let target=wide(name);
    match unsafe{CredDeleteW(PCWSTR(target.as_ptr()),CRED_TYPE_GENERIC,None)}{
        Ok(())=>Ok(()),Err(_) if unsafe{GetLastError()}==ERROR_NOT_FOUND=>Ok(()),
        Err(_)=>Err(VaultError::Unavailable),
    }
}
