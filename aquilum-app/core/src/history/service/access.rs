//! Version access, names and read-only cold history evidence.
use super::*;
use crate::files::document::read_text;

impl HistoryService {
    /// P0g-3d-05: reconstruct a *non-authoritative* exact external version
    /// observation from the registered note after HistoryService reopens.
    ///
    /// This is a bounded read with the process HistoryService mutex held.
    /// It cannot grant a File Gate write, S3 apply/ACK, V8 receipt promotion
    /// or ConfirmedBaseline advancement. Nor does it prove a power-cut-safe
    /// directory entry or exclude hostile same-UID namespace replacement.
    #[allow(dead_code)]
    pub(crate) fn inspect_cold_external_version(
        &self,
        roots: Roots<'_>,
        note: &Path,
        id: &str,
        expected_hash: &str,
        expected_length: u64,
    ) -> Result<InertColdHistoryNote, HistorySaveFailure> {
        const LIMIT: u64 = 32 * 1024 * 1024;
        let good_hash = expected_hash.len() == 64
            && expected_hash.bytes().all(|b|
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !good_hash || expected_length > LIMIT || id.is_empty() {
            return Err(HistorySaveFailure::new(
                "cold history proof", "invalid immutable version bounds",
            ));
        }

        let Some(mut state) = self.files_lock() else {
            return Err(HistorySaveFailure::new(
                "cold history lock", "history mutex poisoned",
            ));
        };
        let located = save_steps::locate_cold_note(&mut state, roots, note)?;
        // Filename and Source::External must BOTH originate from the parser
        // for THIS note's history directory, not from untrusted receipt text.
        let listed = store::versions(&located.dir).into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| HistorySaveFailure::new(
                "cold history version", "version ID absent for registered note",
            ))?;
        if listed.source != Source::External {
            return Err(HistorySaveFailure::new(
                "cold history version", "version was not an external CreateNew",
            ));
        }
        let name = located.dir.join(&listed.id);
        let _file = save_steps::read_cold_history_file(&name, expected_hash, expected_length, LIMIT)?;
        // Bind the readback to the resolved registered location. This is
        // deliberately not the non-Clone VerifiedHistoryVersion write token.
        Ok(InertColdHistoryNote {
            registered_root: located.vault,
            note: note.to_path_buf(),
            version_id: listed.id,
            content_hash: expected_hash.to_owned(),
            content_length: expected_length,
        })
    }

    pub fn name(
        &self,
        roots: Roots<'_>,
        note: &Path,
        id: Option<&str>,
        name: &str,
    ) -> Option<String> {
        if self.denies_unverified_history_writes() { return None; }
        let Some(mut state) = self.files_lock() else {
            return None;
        };
        if self.denies_unverified_history_writes() { return None; }
        let located = locate(&mut state, roots, note)?;
        if history_blocked(&state, &located) || !allowed_history_directory(&located.vault, &located.dir) {
            return None;
        }
        let target = match id {
            Some(id) => Some(
                store::versions(&located.dir)
                    .into_iter()
                    .find(|version| version.id == id)?
                    .id,
            ),
            None => store::versions(&located.dir).last().map(|v| v.id.clone()),
        };
        name_version(&self.device, &located.dir, target, name)
    }

    pub fn page(
        &self,
        roots: Roots<'_>,
        note: &Path,
        offset: usize,
        limit: usize,
    ) -> HistoryPage {
        let Some(mut state) = self.files_lock() else {
            return HistoryPage::default();
        };
        let Some(located) = locate(&mut state, roots, note) else {
            return HistoryPage::default();
        };
        if history_blocked(&state, &located) || !allowed_history_directory(&located.vault, &located.dir) {
            return HistoryPage::default();
        }
        let current = read_text(note).ok();
        let names = store::names(&located.dir);
        let versions = store::versions(&located.dir);
        HistoryPage {
            total: versions.len(),
            versions: versions
                .into_iter()
                .rev()
                .skip(offset)
                .take(limit)
                .map(|mut version| {
                    version.name = names.get(&version.id).cloned();
                    version.is_current = current
                        .as_deref()
                        .is_some_and(|text| store::has_text(&located.dir, &version, text));
                    version
                })
                .collect(),
        }
    }

    pub fn version(
        &self,
        roots: Roots<'_>,
        note: &Path,
        id: Option<&str>,
    ) -> Option<VersionTexts> {
        let Some(mut state) = self.files_lock() else {
            return None;
        };
        let located = locate(&mut state, roots, note)?;
        if history_blocked(&state, &located) || !allowed_history_directory(&located.vault, &located.dir) {
            return None;
        }
        let versions = store::versions(&located.dir);
        let id = id?;
        let index = versions.iter().position(|version| version.id == id)?;
        let previous = index
            .checked_sub(1)
            .and_then(|previous| store::read_version(&located.dir, &versions[previous]));
        Some(VersionTexts {
            text: store::read_version(&located.dir, &versions[index])?,
            previous,
        })
    }
}
