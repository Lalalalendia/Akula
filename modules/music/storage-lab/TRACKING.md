# MUSIC-02c2 — host bridge from playback to persistent history

TrackedOutput owns a fresh OutputWorker and exactly one FrameWriter. It is
driven by one trusted host via regular tick calls, not by the audio owner.
The storage package depends on the existing isolated WASAPI package, never
the reverse; their already-pinned registry packages are reused in the
combined storage lock (exact --locked CI and RustSec required).
The optional Windows open_local entrypoint uses managed native admission.

The host binds a fresh load/track/account/durable ID and allocates globally
unique durable owner identities. The output's original load ticket is
verified. First negotiated sample rate starts a writer; no reducer command
accepted until the SQLite session creation is committed. A failed
admission stops playback. Host must retry the exact reducer effect after
NotReady, not issue a replacement revision for an unacknowledged effect.

Tick copies the actual output snapshot, checks same owner/session,
nondecreasing revision/frames and stable rate, enqueues only changed
cumulative receipts. Queue Full is not a failure; the next tick retries
the latest high-water mark without additive deltas or unbounded buffering.
No invented UTC interval, no seek-position or submitted-frame credit.
A terminal snapshot is checkpointed while cleanup is pending. Only after
output join and cleaned terminal snapshot does the final receipt/outcome
enqueue. Retry Full until accepted, then verify exact committed terminal
receipt and writer join before Complete. No negotiated rate means no
frame-mode row. Panic, cleanup incomplete or storage error stops and
reports sticky failure, leaves committed prefix for explicit recovery.
Drop is not a durable finalization; accepted commands can drain. Keep the
host handle and tick through Complete; do not silently replace on failure.
A session admission across all host/writer lifetimes and durable owner ID
allocation across restarts remain separate work. There is no guarantee
of hard shutdown or zero loss of uncommitted frames on process crash.

Six portable integration tests exercise real OutputWorker threads with a
fake endpoint and real SQLite: exact natural end, delayed DB admission,
backpressure/final catch-up, seek/stop, duplicate durable ID, foreign load.
No new registry package versions, installed feature, hardware acceptance
or UTC bucket inference. No new workflows.
