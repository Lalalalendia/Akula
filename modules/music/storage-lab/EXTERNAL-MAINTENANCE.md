# MUSIC-09f-a — cooperative external history maintenance

The new maintenance contract provides explicit, whole-scope logical
deletion for the separate external-history SQLite file. The caller must
obtain confirmation and stop observation before starting the operation.
It acquires exactly the same cooperative OS file lock as the recorder,
including while a detached writer drains. Active ownership is refused,
not waited on or forcibly interrupted. No retry loop, new observer,
database creation or migration. The existing stable private directory is
required; the owner lock file can be created for an absent history.

READ_WRITE without CREATE, application ID/schema verification, foreign
keys and FULL synchronous. Count the affected receipts and delete all
sessions for the requested scope in a single immediate transaction.
Cascades remove receipts and stale session IDs cannot be reused.
Other scopes and the separate exact-audio database remain untouched.
An acknowledgment is returned only after commit and connection/lock
teardown. Failure rolls back the transaction. Repeating the operation
returns zero affected rows. Deletion is logical, not secure erase;
older read snapshots, WAL pages and backups may retain deleted content.

ClearTask is a one-shot background worker with process-wide admission
held through actual worker completion. Polling/join-finished never
waits for database work. Dropping its handle does not cancel a confirmed
operation. The host must keep its lifecycle state, invalidate cached
reports and prevent starting a new observation until it receives the
result. No native UI or automatic deletion in this slice.

Six real SQLite tests cover absent history, invalid input, scope and
stale session fencing, refusal during active/detached writer drain,
rollback on actual SQL error, format protection, and asynchronous
committed receipt delivery. Existing storage CI; no new dependencies,
schema version or workflow.
