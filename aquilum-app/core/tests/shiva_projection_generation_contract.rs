//! SHIVA-C1: test-only durable visibility contract using real SQLite/Tantivy.
//! Mock authority and worker reply; NOT File Gate, production search, or an OS
//! sandbox. No existing index/schema, source file, release, or UI is changed.
//! A candidate can be returned only through the current authority+active row.
//! A stale searcher must not grant access. Serial fixture: production needs a
//! host-owned authority fence through result delivery, recovery and deletion.

use rusqlite::{params, Connection, OptionalExtension};
use tantivy::collector::TopDocs;
use tantivy::query::TermQuery;
use tantivy::schema::{Field, IndexRecordOption, Schema, Value, STORED, STRING, TEXT};
use tantivy::{doc, Index, IndexReader, ReloadPolicy, Searcher, TantivyDocument, Term};

#[derive(Clone, Debug)]
struct Snapshot {
    source: String,
    epoch: i64,
    hash: String,
}
struct Reply {
    source: String,
    hash: String,
    complete: bool,
    text: String,
}
impl Reply {
    fn complete(s: &Snapshot, text: &str) -> Self {
        Self { source: s.source.clone(), hash: s.hash.clone(), complete: true, text: text.into() }
    }
}

struct Lab {
    db: Connection,
    index: Index,
    reader: IndexReader,
    generation: Field,
    body: Field,
}
impl Lab {
    fn open(root: &std::path::Path) -> Self {
        let db = Connection::open(root.join("projection.sqlite")).unwrap();
        db.execute_batch(
            "PRAGMA synchronous=FULL;
             CREATE TABLE IF NOT EXISTS authority (
               source TEXT PRIMARY KEY, epoch INTEGER NOT NULL,
               hash TEXT NOT NULL, allowed INTEGER NOT NULL,
               active INTEGER);
             CREATE TABLE IF NOT EXISTS projection (
               generation INTEGER PRIMARY KEY AUTOINCREMENT,
               source TEXT NOT NULL, epoch INTEGER NOT NULL,
               hash TEXT NOT NULL, text TEXT NOT NULL);"
        ).unwrap();
        let dir = root.join("tantivy");
        std::fs::create_dir_all(&dir).unwrap();
        let index = if dir.join("meta.json").exists() {
            Index::open_in_dir(&dir).unwrap()
        } else {
            let mut b = Schema::builder();
            b.add_text_field("generation", STRING | STORED);
            b.add_text_field("body", TEXT);
            Index::create_in_dir(&dir, b.build()).unwrap()
        };
        let schema = index.schema();
        let generation = schema.get_field("generation").unwrap();
        let body = schema.get_field("body").unwrap();
        let reader = index.reader_builder().reload_policy(ReloadPolicy::Manual)
            .try_into().unwrap();
        Self { db, index, reader, generation, body }
    }

    fn set_authority(&self, source: &str, bytes: &[u8], allowed: bool) {
        let hash = blake3::hash(bytes).to_hex().to_string();
        // Any revoke, regrant or replacement creates a new authority epoch.
        self.db.execute(
            "INSERT INTO authority(source,epoch,hash,allowed,active)
             VALUES(?1,1,?2,?3,NULL)
             ON CONFLICT(source) DO UPDATE SET epoch=epoch+1,hash=excluded.hash,
             allowed=excluded.allowed,active=NULL",
            params![source, hash, allowed],
        ).unwrap();
    }

    fn snapshot(&self, source: &str, bytes: &[u8]) -> Option<Snapshot> {
        let hash = blake3::hash(bytes).to_hex().to_string();
        self.db.query_row(
            "SELECT epoch FROM authority WHERE source=?1 AND hash=?2 AND allowed=1",
            params![source, hash], |r| r.get(0),
        ).optional().unwrap().map(|epoch| Snapshot { source: source.into(), epoch, hash })
    }

    // Durable intent only. No Tantivy writer access here. The real host must
    // verify framed output, extractor identity and bounds before this boundary.
    fn stage(&self, snap: &Snapshot, reply: Reply) -> Option<i64> {
        if !reply.complete || reply.source != snap.source || reply.hash != snap.hash
            || reply.text.is_empty() || reply.text.len() > 2 * 1024 * 1024 {
            return None;
        }
        let n = self.db.execute(
            "INSERT INTO projection(source,epoch,hash,text)
             SELECT source,epoch,hash,?4 FROM authority
             WHERE source=?1 AND epoch=?2 AND hash=?3 AND allowed=1",
            params![snap.source, snap.epoch, snap.hash, reply.text],
        ).unwrap();
        (n == 1).then(|| self.db.last_insert_rowid())
    }

    fn write_index(&self, generation: i64) {
        let text: String = self.db.query_row(
            "SELECT text FROM projection WHERE generation=?1",
            [generation], |r| r.get(0),
        ).unwrap();
        let mut writer = self.index.writer(15_000_000).unwrap();
        let key = generation.to_string();
        // Replaying the same intent is idempotent.
        writer.delete_term(Term::from_field_text(self.generation, &key));
        writer.add_document(doc!(self.generation => key.as_str(), self.body => text.as_str())).unwrap();
        writer.commit().unwrap();
        self.reader.reload().unwrap();
    }

    fn candidates(&self, searcher: &Searcher, field: Field, term: &str) -> Vec<i64> {
        let query = TermQuery::new(Term::from_field_text(field, term), IndexRecordOption::Basic);
        searcher.search(&query, &TopDocs::with_limit(100).order_by_score()).unwrap()
            .into_iter().map(|(_, address)| {
                let d: TantivyDocument = searcher.doc(address).unwrap();
                // Do not store or expose text in the Tantivy document store.
                assert!(d.get_first(self.body).is_none());
                d.get_first(self.generation).unwrap().as_str().unwrap().parse().unwrap()
            }).collect()
    }

    fn publish(&self, generation: i64) -> bool {
        if self.candidates(&self.reader.searcher(), self.generation, &generation.to_string()) != [generation] {
            return false;
        }
        // Verify current authority at publication, and never roll back to an
        // older generation if two extractions for one revision finish out of order.
        self.db.execute(
            "UPDATE authority SET active=?1 WHERE allowed=1
             AND (active IS NULL OR active<=?1)
             AND EXISTS (SELECT 1 FROM projection p WHERE p.generation=?1
                 AND p.source=authority.source AND p.epoch=authority.epoch
                 AND p.hash=authority.hash)",
            [generation],
        ).unwrap() == 1
    }

    fn deliver(&self, generation: i64) -> Option<String> {
        // This is the only result-delivery path in the fixture. Even an old
        // reader's candidate is checked against LIVE authority before text.
        self.db.query_row(
            "SELECT p.text FROM projection p JOIN authority a ON a.source=p.source
             WHERE p.generation=?1 AND a.active=p.generation AND a.allowed=1
             AND a.epoch=p.epoch AND a.hash=p.hash",
            [generation], |r| r.get(0),
        ).optional().unwrap()
    }

    fn search(&self, word: &str) -> Vec<String> {
        self.candidates(&self.reader.searcher(), self.body, word)
            .into_iter().filter_map(|g| self.deliver(g)).collect()
    }

    fn recover(&self) {
        // Conservative recovery: discard every non-active intent, including
        // those with already committed Tantivy candidates. Orphan candidates
        // are invisible; physical index cleanup is a later production task.
        self.db.execute(
            "DELETE FROM projection WHERE NOT EXISTS (
               SELECT 1 FROM authority a WHERE a.source=projection.source
               AND a.active=projection.generation AND a.allowed=1
               AND a.epoch=projection.epoch AND a.hash=projection.hash)",
            [],
        ).unwrap();
    }
}

fn fixture() -> (tempfile::TempDir, Lab, Snapshot) {
    let dir = tempfile::tempdir().unwrap();
    let lab = Lab::open(dir.path());
    lab.set_authority("source", b"original", true);
    let snap = lab.snapshot("source", b"original").unwrap();
    (dir, lab, snap)
}
fn prepare(lab: &Lab, snap: &Snapshot, text: &str) -> i64 {
    lab.stage(snap, Reply::complete(snap, text)).unwrap()
}

#[test]
fn intent_and_committed_index_are_invisible_until_publication() {
    let (_dir, lab, snap) = fixture();
    let g = prepare(&lab, &snap, "secret marker");
    assert!(!lab.publish(g));
    assert!(lab.search("marker").is_empty());
    lab.write_index(g);
    assert!(lab.search("marker").is_empty());
    assert!(lab.publish(g));
    assert_eq!(lab.search("marker"), ["secret marker"]);
}

#[test]
fn revocation_before_index_commit_and_before_publish_denies_result() {
    let (_dir, lab, snap) = fixture();
    let g = prepare(&lab, &snap, "marker");
    lab.set_authority("source", b"original", false);
    lab.write_index(g);
    assert!(!lab.publish(g));
    assert!(lab.search("marker").is_empty());
    assert!(lab.stage(&snap, Reply::complete(&snap, "marker")).is_none());
}

#[test]
fn stale_searcher_candidate_does_not_authorize_delivery_after_revocation() {
    let (_dir, lab, snap) = fixture();
    let g = prepare(&lab, &snap, "secret marker");
    lab.write_index(g);
    assert!(lab.publish(g));
    let old = lab.reader.searcher();
    assert_eq!(lab.candidates(&old, lab.body, "marker"), [g]);
    lab.set_authority("source", b"original", false);
    assert_eq!(lab.candidates(&old, lab.body, "marker"), [g]);
    assert!(lab.deliver(g).is_none());
    assert!(lab.search("marker").is_empty());
    lab.set_authority("source", b"original", true);
    assert!(!lab.publish(g));
    assert!(lab.deliver(g).is_none());
}

#[test]
fn partial_mismatched_hash_and_other_source_cannot_stage() {
    let (_dir, lab, snap) = fixture();
    let mut reply = Reply::complete(&snap, "marker");
    reply.complete = false;
    assert!(lab.stage(&snap, reply).is_none());
    let mut reply = Reply::complete(&snap, "marker");
    reply.hash = "wrong".into();
    assert!(lab.stage(&snap, reply).is_none());
    let mut reply = Reply::complete(&snap, "marker");
    reply.source = "other".into();
    assert!(lab.stage(&snap, reply).is_none());
    assert!(lab.search("marker").is_empty());
}

#[test]
fn replacement_and_out_of_order_publication_do_not_reveal_old_revision() {
    let (_dir, lab, snap) = fixture();
    let old = prepare(&lab, &snap, "oldmarker");
    lab.write_index(old);
    assert!(lab.publish(old));
    lab.set_authority("source", b"replaced", true);
    assert!(lab.snapshot("source", b"original").is_none());
    assert!(lab.search("oldmarker").is_empty());
    let now = lab.snapshot("source", b"replaced").unwrap();
    let a = prepare(&lab, &now, "older");
    let b = prepare(&lab, &now, "newer");
    lab.write_index(b);
    assert!(lab.publish(b));
    lab.write_index(a);
    assert!(!lab.publish(a));
    assert!(!lab.publish(old));
    assert_eq!(lab.search("newer"), ["newer"]);
    assert!(lab.search("older").is_empty());
}

#[test]
fn restart_between_intent_index_commit_and_publication_is_fail_closed() {
    for committed in [false, true] {
        let (dir, lab, snap) = fixture();
        let active = prepare(&lab, &snap, "published");
        lab.write_index(active);
        assert!(lab.publish(active));
        let pending = prepare(&lab, &snap, "pending");
        if committed { lab.write_index(pending); }
        drop(lab);
        let reopened = Lab::open(dir.path());
        reopened.recover();
        assert_eq!(reopened.search("published"), ["published"]);
        assert!(reopened.search("pending").is_empty());
        assert!(!reopened.publish(pending));
    }
}

#[test]
fn repeated_index_commit_is_idempotent() {
    let (_dir, lab, snap) = fixture();
    let g = prepare(&lab, &snap, "marker");
    lab.write_index(g);
    lab.write_index(g);
    assert!(lab.publish(g));
    assert_eq!(lab.search("marker"), ["marker"]);
}

#[test]
fn distinct_sources_have_independent_authority() {
    let (_dir, lab, snap) = fixture();
    let a = prepare(&lab, &snap, "marker first");
    lab.set_authority("other", b"other original", true);
    let other = lab.snapshot("other", b"other original").unwrap();
    let b = prepare(&lab, &other, "marker second");
    for g in [a, b] { lab.write_index(g); assert!(lab.publish(g)); }
    lab.set_authority("source", b"original", false);
    assert_eq!(lab.search("marker"), ["marker second"]);
}

// SHIVA-C2: real registered/pinned reader + permission broker as a test-only
// authority oracle for the C1 staging fixture. No plugin runtime, shipping
// route, Shiva grant, or cross-process delivery fence is introduced.
mod real_source {
    use super::*;
    use aquilum_core::{Core, CoreEvent};
    use aquilum_core::files::gate;
    use aquilum_core::plugins::{
        AuthorizationLease, Capability, GrantScope, HostContext, HostPluginVaultReader,
        NoteResource, PermissionBroker, PluginInstanceHandle, PluginManifest, Resource,
        ScopedNoteHandle,
    };
    use std::{fs, sync::Arc};

    const SOURCE: &str = "source.md";
    const ORIGINAL: &[u8] = b"original marker";
    const CHANGED: &[u8] = b"modified marker";
    const LIMIT: u64 = 2 * 1024 * 1024;
    const MANIFEST: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"), "/../../docs/plugins/fixtures/valid-v1.json"
    ));

    fn live_matches(
        reader: &HostPluginVaultReader<'_>,
        broker: &PermissionBroker,
        instance: PluginInstanceHandle,
        note: &ScopedNoteHandle,
        lease: &AuthorizationLease,
        snapshot: &Snapshot,
    ) -> bool {
        let context = || HostContext::from_host_state(
            reader.host_vault_id(), Some(note.host_note_id()),
        );
        if broker.revalidate_lease(lease, context()).is_err()
            || snapshot.source != note.host_note_id().as_uuid().to_string()
        {
            return false;
        }
        let Ok(current) = reader.read_note_bounded(instance, note, LIMIT, context) else {
            return false;
        };
        current.content_hash == snapshot.hash
            && broker.revalidate_lease(lease, context()).is_ok()
    }

    #[derive(Clone, Copy)]
    enum Change {
        RevokeBeforePublish,
        RevokeAndRegrant,
        SameLengthEdit,
        SameBytesReplacement,
        ForgetWorkspace,
    }

    fn exercise(change: Change) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        let appdata = temp.path().join("appdata");
        let projection = temp.path().join("projection");
        for dir in [&root, &appdata, &projection] { fs::create_dir(dir).unwrap(); }
        let root = fs::canonicalize(root).unwrap();
        let core = Core::open(&appdata, Arc::new(|_: CoreEvent| {}));
        let workspace = core.ui_state.resolve_workspace(root.to_str().unwrap(), 1).unwrap();
        let path = root.join(SOURCE);
        gate::create_binary(&core, &path, ORIGINAL).unwrap();
        let broker = PermissionBroker::new();
        let reader = HostPluginVaultReader::open_registered(&core, &broker, &root).unwrap();
        let note = reader.bind_host_note(SOURCE).unwrap();
        let manifest = PluginManifest::parse_json(MANIFEST).unwrap();
        let instance = broker.register_host_package(&manifest, [0x4a; 32], reader.host_vault_id()).unwrap();
        let context = || HostContext::from_host_state(reader.host_vault_id(), Some(note.host_note_id()));
        let resource = Resource::Note(NoteResource::from_host_index(
            reader.host_vault_id(), note.host_note_id(), SOURCE,
        ).unwrap());
        assert!(reader.read_note_bounded(instance, &note, LIMIT, context).is_err());
        let grant = || broker.grant_host_approved(
            instance, Capability::NotesRead,
            GrantScope::selected_notes([note.host_note_id()]).unwrap(),
        ).unwrap();
        grant();
        let lease = broker.authorize(instance, context(), Capability::NotesRead, &resource).unwrap();
        let bytes = reader.read_note_bounded(instance, &note, LIMIT, context).unwrap();
        assert_eq!(bytes.bytes, ORIGINAL);
        let source_id = note.host_note_id().as_uuid().to_string();
        let lab = Lab::open(&projection);
        lab.set_authority(&source_id, &bytes.bytes, true);
        let snapshot = lab.snapshot(&source_id, &bytes.bytes).unwrap();
        assert_eq!(snapshot.hash, bytes.content_hash);
        // Mock worker receives bytes and opaque ID/hash, not a vault path.
        let text = std::str::from_utf8(&bytes.bytes).unwrap();
        let g = prepare(&lab, &snapshot, text);
        lab.write_index(g);
        let stale_searcher = lab.reader.searcher();
        assert_eq!(lab.candidates(&stale_searcher, lab.body, "marker"), [g]);
        assert!(live_matches(&reader, &broker, instance, &note, &lease, &snapshot));

        let publish = || {
            live_matches(&reader, &broker, instance, &note, &lease, &snapshot) && lab.publish(g)
        };
        let deliver = || -> Option<String> {
            // Serial correctness witness only: production needs a fence
            // across revalidation and result delivery, not a per-hit reread.
            if !live_matches(&reader, &broker, instance, &note, &lease, &snapshot) {
                return None;
            }
            let candidate = lab.deliver(g)?;
            broker.revalidate_lease(&lease, context()).ok()?;
            Some(candidate)
        };

        if matches!(change, Change::RevokeBeforePublish) {
            broker.revoke_all_for_host(instance).unwrap();
            assert!(!publish(), "revoked authority must not activate a committed candidate");
            assert!(lab.deliver(g).is_none());
        } else {
            assert!(publish());
            assert_eq!(deliver().as_deref(), Some("original marker"));
            match change {
                Change::RevokeAndRegrant => {
                    broker.revoke_all_for_host(instance).unwrap();
                    assert!(deliver().is_none());
                    grant();
                    // A fresh grant cannot resurrect a projection bound to
                    // the previously revoked lease.
                    assert!(reader.read_note_bounded(instance, &note, LIMIT, context).is_ok());
                }
                Change::SameLengthEdit => {
                    assert_eq!(ORIGINAL.len(), CHANGED.len());
                    fs::write(&path, CHANGED).unwrap();
                }
                Change::SameBytesReplacement => {
                    fs::rename(&path, root.join("old.md")).unwrap();
                    fs::write(&path, ORIGINAL).unwrap();
                }
                Change::ForgetWorkspace => core.ui_state.forget_workspace(workspace).unwrap(),
                Change::RevokeBeforePublish => unreachable!(),
            }
            // The old candidate and active row remain present. Actual
            // authority/revision revalidation denies before yielding text.
            assert_eq!(lab.deliver(g).as_deref(), Some("original marker"));
            assert!(deliver().is_none());
            assert!(!publish());
        }
        assert_eq!(lab.candidates(&stale_searcher, lab.body, "marker"), [g]);
        let expected = if matches!(change, Change::SameLengthEdit) { CHANGED } else { ORIGINAL };
        assert_eq!(fs::read(&path).unwrap(), expected);
        drop(reader);
        core.shutdown();
    }

    #[test]
    fn revoked_real_grant_cannot_publish_committed_candidate() {
        exercise(Change::RevokeBeforePublish);
    }
    #[test]
    fn revoke_regrant_cannot_resurrect_projection_bound_to_old_lease() {
        exercise(Change::RevokeAndRegrant);
    }
    #[test]
    fn real_same_length_content_change_denies_stale_projection() {
        exercise(Change::SameLengthEdit);
    }
    #[test]
    fn real_same_bytes_replacement_denies_old_file_identity() {
        exercise(Change::SameBytesReplacement);
    }
    #[test]
    fn forgotten_workspace_denies_active_projection() {
        exercise(Change::ForgetWorkspace);
    }
}
