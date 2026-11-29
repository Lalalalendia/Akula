# MUSIC-04d3b — single-session output owner

An external Player reducer supplies a fresh Load ticket, then observes the
Ready snapshot and submits its SetPaused effects in order. This lab exposes
a single continuous local track, not a released player or queue executor.
Ready is not playing. One named output thread creates its own WASAPI STA;
the existing separate decoder creates its MTA. Only the source PCM packets,
not COM objects, cross the boundary.

Eight queued pause/resume commands (try_send), stale/foreign tickets fenced;
stop has an independent atomic latch. Success of enqueue is not execution.
Poll a copied snapshot to acknowledge revisions; no shared lock across
device or decoder operations. One decoder feed and one device transfer per
step; 5 ms active / 20 ms held fallback polling and wake on commands.
No busy spin, no new payload allocations; polling constants and 250 ms
software ring / 50 ms initial prefill are initial policies, not benchmarks.
A short/empty track never waits for an unreachable prefill. Ended requires
source EOF, software queue empty and device padding zero. Native error is
not EOF; retry only definite no-consumption backpressure.

Pause settles the old device counter before authorizing a new clock
revision. RenderedClock uses cumulative confirmed device frames, not
decoded or submitted PCM; elapsed_ms is derived once from that count.
Retain queue on pause, preserve continuous PCM across resume. Stop settles
the endpoint conservatively and releases it before waiting for decoder
cleanup. cleaned means decoder joined and device disposed; wait for it
before replacement. No hard native-call cancellation; Drop requests stop
without joining. Panics are surfaced by join_finished; host must not
silently replace a stuck session. No seek, device-change recovery, SQLite
writes, network or installed activation in this slice.

Six portable fake-device/real-thread tests for short/empty EOF, prefill,
pause fencing, retry, fatal submit and blocked-source stop. Existing CI
checks Linux and type-checks Windows; no real hardware claim. An additional
ignored native WAV-to-WASAPI end-to-end witness is available:

```powershell
cargo test --locked --manifest-path modules/music/wasapi-lab/Cargo.toml --test local_decode local_wav_through_both_native_owners_has_exact_confirmed_frames -- --ignored --nocapture
```

This deliberately silent 100 ms fixture must confirm exactly 4800 frames
at 48 kHz and clean up both owners. Requires a usable Windows audio endpoint.
