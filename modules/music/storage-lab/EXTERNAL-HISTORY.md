# MUSIC-09b-a — durable external observation history

Independent SQLite storage contract; not connected to the native UI yet.
The database has a separate application ID and schema from exact PCM
history. A caller supplies a dedicated local file and a local profile
scope, not a provider account ID. The host must obtain explicit consent
before collecting or persisting metadata and own its database worker.

One receipt contains a bounded estimated progress delta (1–8000 ms),
UTC time of the successful observation, and source/title/artist/album
metadata. It never asserts audible output, a verified play, provider
track ID or a precise wall-clock interval. Time windows use half-open
report timestamps [lo, hi); a sample crossing midnight is attributed
to its report time, not split into an invented playback interval.
Distinct counts group identical metadata tuples, across observation
sessions. A source may represent several websites or unrelated media.

SQLite WAL, FULL synchronous and foreign keys; format isolation is
checked before WAL configuration. Each new observer receives a durable
AUTOINCREMENT session ID. Contiguous receipts are committed in an
immediate transaction; identical retries are idempotent and conflicting
retries, missing sequences, wrong scope and backwards UTC stamps are
refused. No counter is inferred from uncommitted state after restart.
Logical clear cascades through a profile's history, fences its former
session IDs and never reuses them. It is not secure erase.

Seven real SQLite tests cover reopen/retry, conflicts, UTC windows,
scope isolation and clearing, bounds, cross-format refusal, and
concurrent duplicate delivery. Existing storage-lab CI executes them
on Linux and Windows; no new dependencies or workflows.

Follow-up before UI integration: one bounded worker owns all I/O, host
admission prevents concurrent overlapping observers, commits have
explicit acknowledgments, stop/close drain bounded receipts, and clear
is fenced against in-flight writes. No polling, automatic collection,
background lifetime or production database migration in this change.
