# MUSIC-02c3 — exclusive managed history and restart identity

Schema v3 transactionally preserves v1/v2 histories, initializes the
monotonic SQLite owner sequence from the greatest existing frame owner,
and creates a managed_session marker. Allocation is an immediate
transaction, takes the max of the persisted sequence and current owners,
checks signed-64-bit exhaustion, and never resets on account deletion.
Managed IDs are generated as managed:<owner>, one fresh controller and
single-track session per acquisition. Gaps are allowed; restore/copy of
an older DB is outside the identity guarantee.

HistoryOwner::acquire accepts an existing private, stable local directory.
Canonicalize directory, fixed history.sqlite3 and history.owner.lock,
reject non-regular file/symlink paths. File::try_lock (Rust >=1.89) takes
an exclusive OS lock without waiting for a competing owner. Busy fails
closed. Keep the sidecar file in place: no unlink/replace, aliasing via
hardlinks, concurrent directory move, copied database, network FS, or
untrusted filesystem mutation. Lock acquisition/migration/recovery are
blocking setup on a host/background owner, never an audio callback.

Only a managed row (marker inserted in the same transaction as the
frame-counter row) may be automatically closed Interrupted, and only
after exclusive lock acquisition. Never infer death from a heartbeat,
PID or elapsed time. All unmarked legacy/raw histories are left alone.
Keep last committed frames; no inferred extra audio, no rewrite of
already terminal outcomes. Normal raw Store::open does not recover.
Low-level laboratory Store/FrameWriter/TrackedOutput constructors are
not a mandatory cross-process sandbox; all managed writers/recovery
must follow this protocol. Do not mix raw writes with managed operation.

HistoryOwner is single-use, no Clone. It creates a fresh Player/load and
binds a private HistoryLease to TrackedOutput. Existing audio admission
retains an opaque shared lifetime guard through decoder/output owner
and queued resource disposal (including seek and detached I/O). The
SQLite writer retains the same lease until its connection/work returns
or unwinds. Complete releases host lease only after both joins and
durable terminal receipt. Drop signals stop and closes writer queue,
but does not release the OS lock while either owner still holds a lease.
A stuck native call keeps Busy; no forced kill or recovery based on age.
A process death releases its OS file handle; SQLite recovery preserves
committed prefix. No additional registry dependencies or workflows.

Seven substantive tests plus a child-process helper: 16 concurrent
acquisitions, v2 migration/legacy preservation, normal completion and
deletion without ID reuse, dropped host with blocked decoder, exhaustion,
a detached writer blocked in SQLite, and real killed process with active
managed session and preserved confirmed prefix. The process witness uses real SQLite and fake endpoint.
Native Windows managed path is not a hardware test; full installed
integration, UTC evidence and power-loss/storage failure remain open.
