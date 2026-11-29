# MUSIC-09c-a — committed period reports

Read-only reporting contract, independent of the pending native history
UI integration. The host supplies UTC millisecond boundaries for local
calendar day, week, month and a shared exclusive cutoff. Week and month
starts are independent: neither is assumed to contain the other.
All-time starts at the Unix epoch; future report timestamps are excluded.
The host owns timezone/DST conversion; the storage layer does not guess
a timezone or use fixed 24-hour days for local calendars.

One SQL grouping and one read transaction produce all four totals from
the same committed snapshot. Each total includes estimated milliseconds,
number of committed receipts and distinct source/title/artist/album
metadata tuples. Receipt counts are NOT track plays; labels are NOT
provider-unique tracks. Attribution remains to the recorded report
timestamp, not an inferred interval.

The reader opens an existing external-history.sqlite3 with SQLite
READ_ONLY (no CREATE), checks its application ID and schema version,
and refuses foreign databases or nonregular files. Missing history in
an existing data directory is explicitly reported as absent/zero; I/O,
invalid ranges and corrupt/foreign history remain errors. No schema
migration, writer lock acquisition, media session access or history
creation. Ordinary WAL/SHM sidecars may be managed by SQLite; the host
must use a stable private directory, not an immutable DB copy.

A dedicated bounded worker allows one outstanding request including an
unread reply. The UI can request, poll and close without waiting for
SQLite. A fresh query sees newly committed rows; closing the handle
does not interrupt a running SQLite query. No idle polling or periodic
automatic refresh is imposed. SQL work depends on history size, so the
host should reuse one reader and throttle refreshes; no hard execution
time or query memory guarantee is claimed.

Seven real SQLite tests cover empty/missing history, independent period
boundaries and comparison to individual totals, per-period label
identity, invalid inputs, foreign DB rejection, uncommitted WAL rows,
and bounded asynchronous refresh/close. No new dependencies, database
migration or CI workflow. Native calendar bounds, UI and refresh policy
are follow-up integration.

MUSIC-09c-b adds process-wide exclusive admission for the native reader.
The lease lives inside the actual worker and survives a detached query.
The isolated storage API remains available for independent callers.
An eighth SQLite contract checks exclusive admission and teardown.
