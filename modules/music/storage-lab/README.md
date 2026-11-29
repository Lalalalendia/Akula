# MUSIC-02b — SQLite listening history (non-shipping lab)

This package carries the prior SQLite branch's storage implementation,
isolated from the dependency-free akula-music domain and WASAPI lab. It
uses the existing application-pinned rusqlite 0.41.1 bundled backend.
The initial lock is a candidate subset of the application resolution,
including target-specific dependencies and possibly unified feature
edges. Cargo --locked must verify it; any proposed lock diff is diagnostic
only and fails CI. Both the existing required dependency audit and the
periodic RustSec watchdog audit this standalone lock.

Dedicated local SQLite database. WAL, FULL synchronous, foreign keys,
application/schema version, account/track/session identity, immediate
transactions. Append-only confirmed normal-speed intervals with contiguous
sequence and nonoverlap in one session; exact retry is idempotent.
Range queries clip [lo, hi) in UTC and union overlapping tracks for wall
time, with separate summed track time. Progress reports committed prefix,
last sequence and explicit outcome. Reopening does not finalize any active
session. Only a host that owns its lifecycle and knows it has died may
mark Interrupted. Clearing an account is logical deletion; the host must
fence stale events and stop active sessions first. No secure-erase claim.

The store does not convert an output snapshot's cumulative frame count
into wall-clock intervals. A cumulative count across pause, seek or
underrun is insufficient evidence of their precise UTC placement. The
next integration must keep confirmed totals independent of clock mapping
and preserve account/session fencing, pause/seek, retry and crash
semantics. No SQLite call on the audio owner. Neither live Yandex access
nor production DB migration/installation is activated.

Tests include real SQLite interval/identity/retry/account checks, durable
progress and a child process killed with an uncommitted segment after a
committed segment. The parent verifies only committed progress survives.
This is process termination, not a power-loss/storage-controller test.
No claim of hard clock or multi-process ownership fencing yet.

Run: cargo test --manifest-path modules/music/storage-lab/Cargo.toml --locked
