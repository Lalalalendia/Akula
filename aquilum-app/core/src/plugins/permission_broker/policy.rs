use super::{BrokerError, Capability, GrantScope, HostContext, PermissionGrantStore, RegisteredInstance, Resource};

pub(super) fn unix_seconds() -> Result<i64, BrokerError> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| BrokerError::InvalidExpiry)?;
    i64::try_from(elapsed.as_secs()).map_err(|_| BrokerError::InvalidExpiry)
}

pub(super) fn verify_store_epoch(
    store: Option<&PermissionGrantStore>,
    record: &RegisteredInstance,
) -> Result<(), BrokerError> {
    if let Some(store) = store {
        if store.epoch(record.vault, &record.identity)? != record.storage_epoch {
            return Err(BrokerError::StaleLease);
        }
    }
    Ok(())
}

pub(super) fn check_request(
    record: &RegisteredInstance,
    context: HostContext,
    capability: Capability,
    resource: &Resource,
) -> Result<(), BrokerError> {
    if record.vault != context.vault {
        return Err(BrokerError::WrongVault);
    }
    if !resource_matches(capability, resource, context) {
        return Err(BrokerError::InvalidResource);
    }
    if !record.declarations.contains(&capability_tag(capability)) {
        return Err(BrokerError::UndeclaredCapability);
    }
    if !record
        .grants
        .iter()
        .any(|grant| {
            grant.capability == capability
                && grant.expires_at.is_none_or(|until| {
                    unix_seconds().is_ok_and(|now| now < until)
                })
                && grant_allows(&grant.scope, resource, context)
        })
    {
        return Err(BrokerError::Denied);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ActionClass {
    Ui,
    VaultNote,
    Network,
    HostAction,
}

fn class(capability: Capability) -> ActionClass {
    match capability {
        Capability::UiCommand | Capability::UiPanel => ActionClass::Ui,
        Capability::NotesRead
        | Capability::NotesSearch
        | Capability::NotesPatch
        | Capability::NotesCreate
        | Capability::NotesTrash
        | Capability::AttachmentsRead
        | Capability::AttachmentsWrite
        | Capability::EventsSubscribe => ActionClass::VaultNote,
        Capability::NetworkFetch => ActionClass::Network,
        Capability::ClipboardRead
        | Capability::ClipboardWrite
        | Capability::AiInvoke => ActionClass::HostAction,
    }
}

pub(super) fn scope_is_valid(capability: Capability, scope: &GrantScope) -> bool {
    match (class(capability), scope) {
        (ActionClass::Ui | ActionClass::HostAction, GrantScope::Action) => true,
        (ActionClass::Network, GrantScope::NetworkHost(_)) => true,
        (ActionClass::VaultNote, GrantScope::CurrentNote | GrantScope::WholeVault) => true,
        (ActionClass::VaultNote, GrantScope::SelectedNotes(selected)) => !selected.is_empty(),
        (ActionClass::VaultNote, GrantScope::Folder(_)) => true,
        _ => false,
    }
}

fn resource_matches(capability: Capability, resource: &Resource, context: HostContext) -> bool {
    match (class(capability), resource) {
        (ActionClass::Ui, Resource::Ui) => true,
        (ActionClass::HostAction, Resource::HostAction) => true,
        (ActionClass::Network, Resource::Network(_)) => true,
        (ActionClass::VaultNote, Resource::Note(note)) => note.vault == context.vault,
        _ => false,
    }
}

fn grant_allows(scope: &GrantScope, resource: &Resource, context: HostContext) -> bool {
    match (scope, resource) {
        (GrantScope::Action, Resource::Ui | Resource::HostAction) => true,
        (GrantScope::CurrentNote, Resource::Note(note)) => context.current_note == Some(note.id),
        (GrantScope::SelectedNotes(selected), Resource::Note(note)) => selected.contains(&note.id),
        (GrantScope::Folder(folder), Resource::Note(note)) => note.path.is_inside(folder),
        (GrantScope::WholeVault, Resource::Note(_)) => true,
        (GrantScope::NetworkHost(granted), Resource::Network(target)) => granted == target,
        _ => false,
    }
}

// Keep this mapping explicit. A future permission added to PluginManifest
// must deliberately receive a tag and a resource classification.
// These are private policy keys, not a stable wire representation.
pub(super) fn capability_tag(capability: Capability) -> u8 {
    match capability {
        Capability::UiCommand => 1,
        Capability::UiPanel => 2,
        Capability::NotesRead => 3,
        Capability::NotesSearch => 4,
        Capability::NotesPatch => 5,
        Capability::NotesCreate => 6,
        Capability::NotesTrash => 7,
        Capability::AttachmentsRead => 8,
        Capability::AttachmentsWrite => 9,
        Capability::EventsSubscribe => 10,
        Capability::NetworkFetch => 11,
        Capability::ClipboardRead => 12,
        Capability::ClipboardWrite => 13,
        Capability::AiInvoke => 14,
    }
}
