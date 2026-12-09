//! Fail-closed validation of recovery evidence and transfer admission.
use super::*;

fn lowercase_blake3(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| {
        byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
    })
}

fn checked_note(root: &str, note: &str) -> bool {
    let path = Path::new(note);
    let root = Path::new(root);
    root.is_absolute()
        && path.is_absolute()
        && !root.components().any(|part| {
            matches!(part, std::path::Component::ParentDir | std::path::Component::CurDir)
        })
        && !path.components().any(|part| {
            matches!(part, std::path::Component::ParentDir | std::path::Component::CurDir)
        })
        && strip_root(root, path).is_some_and(|relative| !relative.as_os_str().is_empty())
}

pub(super) fn validate_cross_vault_hold(vault: &Path, record: CrossVaultHold) -> io::Result<()> {
    let transaction = uuid::Uuid::parse_str(&record.operation_id)
        .map_err(|_| denied("invalid cross-vault hold transaction id"))?;
    let expected_side_vault = match record.side {
        CrossVaultHoldSide::Source => &record.source_vault,
        CrossVaultHoldSide::Destination => &record.destination_vault,
    };
    if record.schema != 1
        || transaction.is_nil()
        || record.source_vault == record.destination_vault
        || identity(Path::new(&record.source_vault)) != record.source_vault
        || identity(Path::new(&record.destination_vault)) != record.destination_vault
        || expected_side_vault != &identity(vault)
        || !checked_note(&record.source_vault, &record.source_note)
        || !checked_note(&record.destination_vault, &record.destination_note)
        || !lowercase_blake3(&record.primary_blake3)
        || !lowercase_blake3(&record.history_inventory_blake3)
    {
        return Err(denied("invalid cross-vault hold identity, digest or schema"));
    }
    Ok(())
}

fn validate_existing_transfer(existing: &MoveIntent, kind: &str, from_note: &Path, to_note: &Path, from: &Path, to: &Path, same_tree: bool) -> io::Result<()> {
    if existing.kind != kind || existing.from_note != identity(from_note)
        || existing.to_note != identity(to_note)
        || existing.from_dir != identity(from) || existing.to_dir != identity(to)
        || existing.same_tree != same_tree
    {
        return Err(denied("another unfinished history transfer owns this workspace"));
    }
    Ok(())
}

pub(super) fn prepare_transfer(vault: &Path, kind: &str, from_note: &Path, to_note: &Path, from: &Path, to: &Path, same_tree: bool) -> io::Result<Option<MoveIntent>> {
    let existing = read_pending(vault)?;
    let manifest = if let Some(existing) = existing {
        validate_existing_transfer(&existing, kind, from_note, to_note, from, to, same_tree)?;
        existing
    } else {
        let from_files = inventory(from)?;
        let to_files = if same_tree { BTreeMap::new() } else { inventory(to)? };
        if from_files.is_empty() {
            if !to_files.is_empty() {
                return Err(denied("history source absent but destination already contains versions"));
            }
            return Ok(None);
        }
        let expected = union(&from_files, &to_files)?;
        let manifest = MoveIntent {
            schema: SCHEMA,
            vault: identity(vault),
            kind: kind.to_owned(),
            from_note: identity(from_note),
            to_note: identity(to_note),
            from_dir: identity(from),
            to_dir: identity(to),
            expected,
            same_tree,
        };
        write_intent(vault, &manifest)?;
        manifest
    };
    Ok(Some(manifest))
}
