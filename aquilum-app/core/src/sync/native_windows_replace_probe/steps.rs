//! Test-only Windows probe phases. Never grants production replacement authority.
use super::*;

pub(super) fn write_stage(root: &File, stage_leaf: &str, backup_leaf: &str, updated: &[u8]) -> Result<PinnedFileIdentity, ProbeError> {
    // Do not overwrite an existing backup, even in a throwaway test directory.
    if pinned_windows::open_optional_child(root, backup_leaf)
        .map_err(io)?
        .is_some()
    {
        return Err(ProbeError::Invalid);
    }
    let mut stage =
        pinned_windows::create_stage_child(root, stage_leaf).map_err(io)?;
    stage.write_all(updated).map_err(io)?;
    stage.sync_all().map_err(io)?;
    let staged_id = identity(&stage)?;
    drop(stage);
    Ok(staged_id)
}

pub(super) fn verify_before_replace(root_path: &Path, root: &File, root_id: (u32,u64), leaf: &str, stage_leaf: &str, backup_leaf: &str, expected_id: PinnedFileIdentity, staged_id: PinnedFileIdentity, original: &[u8], updated: &[u8]) -> Result<(), ProbeError> {
    let observed_root =
        pinned_windows::open_root(root_path).map_err(io)?;
    if pinned_windows::file_identity(root).map_err(io)? != root_id
        || pinned_windows::file_identity(&observed_root).map_err(io)? != root_id
        || read_child(root, leaf, original.len())?
            != (expected_id, original.to_vec())
        || read_child(root, stage_leaf, updated.len())?
            != (staged_id, updated.to_vec())
        || pinned_windows::open_optional_child(root, backup_leaf)
            .map_err(io)?
            .is_some()
    {
        return Err(ProbeError::Invalid);
    }
    drop(observed_root);
    Ok(())
}

pub(super) fn verify_after_replace(root: &File, root_id: (u32,u64), leaf: &str, stage_leaf: &str, backup_leaf: &str, expected_id: PinnedFileIdentity, staged_id: PinnedFileIdentity, original: &[u8], updated: &[u8]) -> Result<(), ProbeError> {
    let dest = read_child(root, leaf, updated.len())
        .map_err(|e| ProbeError::Ambiguous(format!("new-name audit: {e:?}")))?;
    let backup = read_child(root, backup_leaf, original.len())
        .map_err(|e| ProbeError::Ambiguous(format!("backup audit: {e:?}")))?;
    if dest != (staged_id, updated.to_vec())
        || backup != (expected_id, original.to_vec())
        || pinned_windows::open_optional_child(root, stage_leaf)
            .map_err(|e| ProbeError::Ambiguous(format!("stage audit: {e:?}")))?
            .is_some()
        || pinned_windows::file_identity(root)
            .map_err(|e| ProbeError::Ambiguous(format!("root audit: {e:?}")))?
            != root_id
    {
        return Err(ProbeError::Ambiguous(
            "postflight identity or byte mismatch".into(),
        ));
    }
    Ok(())
}
