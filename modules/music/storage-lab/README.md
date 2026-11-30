# MUSIC-02b — SQLite listening history (non-shipping lab)

This package carries the prior SQLite branch's storage implementation,
isolated from the dependency-free akula-music domain and WASAPI lab. It
uses the existing application-pinned rusqlite 0.41.1 bundled backend.
The lock retains application-pinned versions with Cargo's actual standalone
resolution: the first CI run removed unified workspace-only dependencies.
Every build remains --locked; a lock mismatch fails CI. Both the existing required dependency audit and the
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

## MUSIC-08f3b1 — storage-only dependency boundary

The default `playback-adapter` feature preserves the complete existing lab,
including local output tracking and managed playback. Consumers of external
history can set `default-features = false`: SQLite, external reporting,
maintenance, raw exact history and its writer remain available without a
normal dependency on the WASAPI crate. Only the two audio-adapter integration
targets require the default feature; the managed writer lease unit test still
runs in both configurations. No schema or lockfile change is intended.
The native app keeps its existing dependency selection until the helper-host
cutover, so this change does not require a new application lock resolution.
The existing Linux and Windows music lanes test both configurations and reject
a WASAPI dependency in the normal storage-only graph. This is a dependency
boundary, not proof of Win7 installed compatibility or live Yandex access.

Run: `cargo test --locked --no-default-features --manifest-path modules/music/storage-lab/Cargo.toml`
