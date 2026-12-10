//! History relocation under the existing process and service locks.
use super::*;
use crate::files::relocate::{move_folder, remove_empty_ancestors, Placement};
use crate::path_resolution::same_path;

impl HistoryService {
    /// Legacy void API; use try_* in File Gate to report history failures
    /// separately from an already successful primary file relocation.
    pub fn moved(&self, roots: Roots<'_>, from: &Path, to: &Path) {
        if let Err(error) = self.try_moved(roots, from, to) {
            report(from, "не перенесена", &error.to_string());
        }
    }

    // Admission is checked both before waiting and while holding the history locks.
    fn relocation_lock(&self, action: &'static str) -> Result<HistoryFilesStateGuard<'_>, HistoryMoveFailure> {
        if self.denies_unverified_history_writes() {
            return Err(HistoryMoveFailure::new(action,
                "direct history mutation refused by enrolled workspace HOLD", false));
        }
        let Some(state) = self.files_lock() else {
            return Err(HistoryMoveFailure::new(action, "history mutex poisoned", false));
        };
        if self.denies_unverified_history_writes() {
            return Err(HistoryMoveFailure::new(action,
                "participant HOLD activated before direct history relocation", false));
        }
        Ok(state)
    }

    pub fn try_moved(&self, roots: Roots<'_>, from: &Path, to: &Path) -> Result<(), HistoryMoveFailure> {
        let action = "move history";
        let mut state = self.relocation_lock(action)?;
        state.roots = roots(); // Rename admission's registry snapshot, not cached roots.
        let (Some(source), Some(target)) = (
            locate(&mut state, roots, from),
            locate(&mut state, roots, to),
        ) else {
            return Ok(());
        };
        state.assert_retry_pair(&source.key, &target.key, action)?;
        if !same_path(&source.vault, &target.vault) {
            // The legacy source-only journal cannot protect a second Core
            // that has registered only the destination workspace.
            // Normal File Gate preflight rejects this BEFORE the primary
            // note move; refuse any direct call here without relocating
            // history or claiming a successful transfer.
            state.quarantine(
                &source.key,
                &target.key,
                &[source.vault.as_path(), target.vault.as_path()],
                "cross-vault history transfer requires bilateral admission",
            );
            return Err(HistoryMoveFailure::new(
                action,
                "cross-vault history transfer refused: source-only recovery is unsafe",
                false,
            ));
        }
        if !allowed_history_directory(&source.vault, &source.dir)
            || !allowed_history_directory(&target.vault, &target.dir)
        {
            state.quarantine(&source.key, &target.key, &[source.vault.as_path(), target.vault.as_path()], "unsafe history directory");
            return Err(HistoryMoveFailure::new(action, "unsafe history directory", false));
        }
        if let Err(error) = recovery::transfer(
            &source.vault,
            "move",
            from,
            to,
            &source.vault,
            &target.vault,
            &source.dir,
            &target.dir,
            || self.move_history(&source.dir, &target.dir, Placement::Workspace, &source.vault),
        ) {
            state.quarantine(&source.key, &target.key, &[source.vault.as_path(), target.vault.as_path()], &error.to_string());
            return Err(HistoryMoveFailure::new(action, error, true));
        }
        let note = state.notes.remove(&source.key);
        state.notes.remove(&target.key);
        if let Some(mut note) = note {
            note.dir = target.dir;
            state.notes.insert(target.key.clone(), note);
        }
        state.release_pair(&source.key, &target.key);
        Ok(())
    }
    pub fn trashed(&self, roots: Roots<'_>, note: &Path, trashed_at: &Path) {
        if let Err(error) = self.try_trashed(roots, note, trashed_at) {
            report(note, "не перемещена в корзину", &error.to_string());
        }
    }

    pub fn try_trashed(&self, roots: Roots<'_>, note: &Path, trashed_at: &Path) -> Result<(), HistoryMoveFailure> {
        let action = "trash history";
        let mut state = self.relocation_lock(action)?;
        let Some(located) = locate(&mut state, roots, note) else {
            return Ok(());
        };
        let trash = trash_path(&located.vault);
        let Some(in_trash) = relative_inside(&trash, trashed_at) else {
            return Err(HistoryMoveFailure::new(action, "trash destination outside workspace trash root", false));
        };
        let target = store::history_dir(&trash, &in_trash);
        let destination_key = identity(trashed_at);
        state.assert_retry_pair(&located.key, &destination_key, action)?;
        if !allowed_history_directory(&located.vault, &located.dir)
            || !allowed_history_directory(&trash, &target)
        {
            state.quarantine(&located.key, &destination_key, &[located.vault.as_path()], "unsafe history directory");
            return Err(HistoryMoveFailure::new(action, "unsafe history directory", false));
        }
        if let Err(error) = recovery::transfer(
            &located.vault,
            "trash",
            note,
            trashed_at,
            &located.vault,
            &trash,
            &located.dir,
            &target,
            || self.move_history(&located.dir, &target, Placement::Trash, &located.vault),
        ) {
            state.quarantine(&located.key, &destination_key, &[located.vault.as_path()], &error.to_string());
            return Err(HistoryMoveFailure::new(action, error, true));
        }
        let note = state.notes.remove(&located.key);
        if let Some(mut note) = note {
            note.dir = target;
            state.notes.insert(destination_key.clone(), note);
        }
        state.release_pair(&located.key, &destination_key);
        Ok(())
    }

    pub fn restored(&self, roots: Roots<'_>, trashed_at: &Path, restored: &Path) {
        if let Err(error) = self.try_restored(roots, trashed_at, restored) {
            report(restored, "не восстановлена из корзины", &error.to_string());
        }
    }

    pub fn try_restored(&self, roots: Roots<'_>, trashed_at: &Path, restored: &Path) -> Result<(), HistoryMoveFailure> {
        let action = "restore history";
        let mut state = self.relocation_lock(action)?;
        let Some(located) = locate(&mut state, roots, restored) else {
            return Ok(());
        };
        let trash = trash_path(&located.vault);
        let Some(in_trash) = relative_inside(&trash, trashed_at) else {
            return Err(HistoryMoveFailure::new(action, "trash source outside workspace trash root", false));
        };
        let source = store::history_dir(&trash, &in_trash);
        let source_key = identity(trashed_at);
        state.assert_retry_pair(&source_key, &located.key, action)?;
        if !allowed_history_directory(&trash, &source)
            || !allowed_history_directory(&located.vault, &located.dir)
        {
            state.quarantine(&source_key, &located.key, &[located.vault.as_path()], "unsafe history directory");
            return Err(HistoryMoveFailure::new(action, "unsafe history directory", false));
        }
        if let Err(error) = recovery::transfer(
            &located.vault,
            "restore",
            trashed_at,
            restored,
            &trash,
            &located.vault,
            &source,
            &located.dir,
            || self.move_history(&source, &located.dir, Placement::Workspace, &trash),
        ) {
            state.quarantine(&source_key, &located.key, &[located.vault.as_path()], &error.to_string());
            return Err(HistoryMoveFailure::new(action, error, true));
        }
        let note = state.notes.remove(&source_key);
        state.notes.remove(&located.key);
        if let Some(mut note) = note {
            note.dir = located.dir;
            state.notes.insert(located.key.clone(), note);
        }
        state.release_pair(&source_key, &located.key);
        Ok(())
    }

    /// A deterministic fault test can interrupt after exactly one version
    /// moved. Failed transfers never advance in-memory note paths.
    fn move_history(&self, from: &Path, to: &Path, placement: Placement, base: &Path) -> Result<(), FileCommandError> {
        #[cfg(test)]
        self.fail_history_relocation_if_requested(from, to)?;
        move_folder(from, to, placement)?;
        remove_empty_ancestors(from, base);
        Ok(())
    }

    #[cfg(test)]
    fn fail_history_relocation_if_requested(&self, from: &Path, to: &Path) -> Result<(), FileCommandError> {
        let mut pending = self.next_fault.lock().unwrap();
        let fault = match *pending {
            Some(HistoryFault::MoveBefore) => Some(HistoryFault::MoveBefore),
            Some(HistoryFault::MoveAfterOneFile) => Some(HistoryFault::MoveAfterOneFile),
            _ => None,
        };
        if fault.is_none() {
            return Ok(());
        }
        *pending = None;
        drop(pending);
        if fault == Some(HistoryFault::MoveAfterOneFile) && from.is_dir() {
            if let Some(entry) = fs::read_dir(from)?.next() {
                let entry = entry?;
                if entry.file_type()?.is_file() {
                    fs::create_dir_all(to)?;
                    fs::rename(entry.path(), to.join(entry.file_name()))?;
                }
            }
        }
        Err(FileCommandError::Io {
            message: "injected interrupted history transfer".to_owned(),
        })
    }
}
