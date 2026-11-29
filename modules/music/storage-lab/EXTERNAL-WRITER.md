# MUSIC-09b-b — bounded external history writer

The existing external-history database is now usable through a separate
cooperative SQLite owner. No native UI or automatic collection yet.

The host passes a stable, private local directory and profile scope
after explicit consent. A dedicated thread acquires the fixed
external-history.owner.lock and opens external-history.sqlite3; the
same lock remains held until the database connection is actually
closed, including a detached worker after the caller drops its handle.
Do not replace, delete or move the directory/lock while a writer lives.
Raw ExternalHistory access is not part of this ownership protocol.
This is not protection against arbitrary uncooperative processes.

A receipt is validated before its bounded metadata is copied.
Eight queued receipts plus at most one active database operation.
try_append returns Full/Busy without waiting; the host retains the
same receipt and must not skip the sequence. Queue admission is not a
durable acknowledgement. State::Ready exposes only the committed
session/sequence prefix; identical retries cannot advance the prefix
twice. A database conflict or I/O error stops processing, preserving
the last acknowledged prefix. Do not recover by silently creating
another session and replaying unknown receipts.

close removes the sender and drains the bounded accepted queue.
join_finished never joins a running thread. Drop detaches the drain;
it is not proof of persistence after process exit. The host should
keep the writer until the terminal state when possible. A raw scope
clear fences previously allocated sessions; production clear must
first stop sampling and await worker teardown.

Six real SQLite tests exercise commit/reopen/retry, backpressure under
a real write lock, failure prefix, competing/detached ownership,
clear fencing and input bounds. No new dependencies or CI workflow.
The native integration still needs consent, per-interval receipts,
bounded retry state, UTC mapping, status/clear UI and lifecycle tests.
