//! Activation validation without taking ownership of caller-held fences.
use super::*;
use super::super::filegate_custody_identity::StoredCustodyIdentity;

pub(super) fn verified_editor_config(admission: &RegisteredReadAdmission<'_>, profile_db: PathBuf, custody_db: PathBuf, custody_scope: &Path, binding: RegisteredS3Binding, verified: &StoredCustodyIdentity) -> Result<ActiveEditorGuard, FileCommandError> {
    if verified.workspace_id != binding.workspace_id || verified.vault_id != binding.vault_id {
        return Err(refused("cooperative editor VaultId is not consistent"));
    }
    Ok(ActiveEditorGuard {
        root: admission.registered_root_path().to_path_buf(),
        profile_db,
        custody_db,
        scope: fs::canonicalize(custody_scope)?,
        binding,
    })
}

pub(super) fn check_editor_overlap(registry: &[ActiveEditorGuard], config: &ActiveEditorGuard) -> Result<bool, FileCommandError> {
    let mut already_active = false;
    for previous in registry.iter() {
        if previous.root.starts_with(&config.root) || config.root.starts_with(&previous.root) {
            // Never switch an armed root to a different custody config in
            // memory. Even an identical reactivation must re-prove the
            // shared host enrollment, not return early on a cached flag.
            if previous != config {
                return Err(refused("ambiguous or conflicting cooperative editor root"));
            }
            already_active = true;
        }
    }
    Ok(already_active)
}

pub(super) fn enroll_host_editor(core: &Core, config: &ActiveEditorGuard, verified: &StoredCustodyIdentity) -> Result<(), FileCommandError> {
    if core.requires_installed_host_epoch() {
        use super::super::host_custody_registry::{HostCustodyRecord, PhysicalObjectId};
        let record = HostCustodyRecord {
            root_path: fs::canonicalize(&config.root)?
                .to_str().ok_or_else(|| refused("non-UTF8 shared host root"))?
                .to_owned(),
            root_identity: PhysicalObjectId {
                device: verified.registered_root_volume,
                file: verified.registered_root_file,
            },
            vault_id: config.binding.vault_id,
            profile_id: config.binding.profile_id.clone(),
            custody_scope_path: fs::canonicalize(&config.scope)?
                .to_str().ok_or_else(|| refused("non-UTF8 shared custody scope"))?
                .to_owned(),
            lock_identity: PhysicalObjectId {
                device: verified.lock_volume,
                file: verified.lock_file,
            },
        };
        // The verified appdata binding already checked the OS lock and
        // registered root; the durable host record must agree with it.
        if record.root_identity.device != config.binding.local_root_device
            || record.root_identity.file != config.binding.local_root_file
            || record.vault_id != verified.vault_id
        {
            return Err(refused("host and S3 physical identity mismatch"));
        }
        core.enroll_installed_host_s3_participant(&record)?;
    }
    Ok(())
}
