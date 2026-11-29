# MUSIC-02c1 — durable cumulative frames and SQLite writer

Schema v2 migrates the accepted v1 interval history in an immediate
transaction, preserving sessions/segments/outcomes. New frame-mode sessions
use the same account/track/session metadata but a separate frame_counter
row; SQL triggers prevent mixing interval and frame histories. Each
persistent session is bound to the initial playback owner and generation;
UNIQUE(owner,generation) prevents duplicate binding across durable IDs.
The trusted host must allocate owner IDs uniquely across persisted history
and never replay a deleted ID. SQLite INTEGER limits identifiers/frames to
positive/nonnegative signed 64-bit values. Rate is fixed at 8–384 kHz.

FrameReceipt is the exact cumulative device-confirmed frame count, sample
rate and Ticket (not decoded/submitted PCM, seek position or wall time).
Higher revision with unchanged counter is valid; lower revision or counter
regression, wrong owner/generation/rate/account fails. Repeats of the
current receipt are idempotent. Skipped intermediate receipts are fine;
write the latest high-water mark, never additive deltas. Final receipt
and outcome commit atomically; later modifications reject. Explicit
Interrupted recovery can close a known-dead frame session without guessing
missing data. Generic finish for other outcomes is rejected in frame mode.
Account deletion still requires closed sessions and host stale-event fence.

frame_totals reports lifetime frame-mode track-audio milliseconds (floor
once per session), sessions with audio, qualified sessions and unique
qualified provider/track keys. Initial qualification: >=30 s or the full
shorter track. Includes actual partial/failed/interrupted sessions and
repeated tracks separately. This is not exact human wall time or UTC bucket
placement; old interval query reports only interval-mode histories.

FrameWriter starts a dedicated SQLite owner for one freshly allocated
persistent session ID. Eight fixed command slots, plus at most one command
in flight. try_checkpoint/try_finish do not perform I/O or block on SQLite;
Full means retry later with a newer cumulative snapshot, not count a delta.
Committed state reflects the durable acknowledgment, not queue acceptance.
A final receipt includes all previously confirmed frames and must be retried
if Full, then await committed outcome and join_finished. On SQL/protocol
error writer fails, committed prefix recoverable via Store::frame_progress.
Drop closes the queue; accepted writes may drain but no implicit finish.
Do not start a replacement writer for the same durable ID; explicit
ownership/recovery is a host responsibility. No hard writer shutdown
deadline or power-loss guarantee. Global storage admission not implemented.

The API is ready to consume the WASAPI Snapshot's ticket, sample_rate and
confirmed_frames on the host side; no live output-to-writer wiring yet.
Do not synthesize UTC segments from cumulative samples. Later timestamp
evidence and exclusive ownership/fencing are separate deliverables.
Eight real SQLite frame tests and four real threaded writer tests; no new
dependencies or workflows, no installed activation. Native Windows runtime
and physical output remain unverified.
