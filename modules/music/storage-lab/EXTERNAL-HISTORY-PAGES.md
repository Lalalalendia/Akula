# MUSIC-09f-c1 — bounded observation history pages

Read-only history receipts, not verified plays or inferred complete tracks.
The host supplies a half-open UTC window, optional exact source label,
search field (track, artist, album or all three), literal search substring,
and page size 1–100. Search is ASCII case-insensitive; non-ASCII is
case-sensitive. No wildcard interpretation or SQL string interpolation.
Search is capped at 256 UTF-8 bytes; the exact source at 2048 bytes.
Stored metadata is validated before copying into the result.

Order is newest first using the total key
(observed_at_ms, session_id, seq). The exclusive keyset continuation
retains the original filter and page size; LIMIT+1 detects another page.
No OFFSET, full-history Rust vector or persistent transaction across UI
interaction. Each page reads a fresh committed snapshot: new newer
receipts require refresh; a concurrent backdated insert may appear on
a later page and deletion may remove rows. A single forward traversal
cannot return the same key twice. Refresh on filter change and discard
all cached pages/cursors after history clearing. This is not a frozen
export snapshot. Query work and SQLite temporary memory depend on the
archive size; performance measurements and any index migration are
separate follow-ups.

Reuses the existing read-only format guard: absent history is explicit,
foreign/corrupt data is an error, and no DB is created or migrated.
The generic reader keeps one pending request (including an unread
reply). History, dashboard and totals readers share the same process
exclusive admission; native UI should switch modes and await actual
reader teardown before starting the next one. No new dependencies,
schema changes, workflows, automatic collection or native UI yet.

Seven real SQLite tests cover input/absence, timestamp ties and
scope/ranges, literal field/source filtering, concurrent page changes,
committed WAL visibility, format/metadata validation and shared reader
admission/continuation.
