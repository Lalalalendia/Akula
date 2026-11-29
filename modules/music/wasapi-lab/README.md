# MUSIC-04c — non-shipping Windows WASAPI lab

This independent workspace uses the already pinned windows 0.62.2 package
family from the application lock. The initial standalone lock was extracted
from those existing registry entries and must pass Cargo --locked. No new
registry package or native application dependency is intended. Existing
Application checks runs packet-shape tests on Linux and checks the Windows
MSVC target (including test targets) without a new PR workflow.
Cross-checking is not linking, executing or hardware acceptance.

The adapter opens a dedicated shared-mode PCM16 default endpoint (mono/stereo),
requests 200 ms, validates the actual capacity against DeviceLedger, and
owns COM on the opening STA thread. It cannot be sent/shared across threads.
The host must run it on a dedicated owner, not the UI. No automatic start,
network, decoder, installed-feature activation or release change.

Submit borrowed source samples plus a silence count. The adapter checks
frame alignment, native capacity and ledger limits before GetBuffer; the
same thread copies PCM, zeroes the silence suffix, releases, and only then
records the packet. Caller retains input until success. Padding failures,
unknown native release, stop/reset failure and ledger divergence poison
the stream and attempt to stop it. No fabricated zero-padding receipt.
Pause stops and settles old padding before advancing the ticket. Seek
resets only after stop and settlement; unconfirmed frames are discarded.
New session/owner or device loss requires explicit close and a new stream.
The last confirmed total remains readable after failure. The counter
measures frames consumed from the endpoint queue, not physical audibility.
Source silence is track audio; generated underrun silence is excluded.

Manual Windows witness (silent, ignored by default):
```powershell
cargo test --locked --manifest-path modules/music/wasapi-lab/Cargo.toml --test real_endpoint -- --ignored --nocapture --test-threads=1
```

Open requires an accessible endpoint and supported format. Prepare authorizes
a revision while the endpoint remains stopped; start requires nonempty
native padding. A stopped/prepared stream must not consume frames, and an
unexpected padding change poisons it. See [PUMP.md](PUMP.md) for the bounded
handoff and its retry contract. Event-driven scheduling, device-change
notification, media decoding, output-clock/SQLite bridge, UI, physical
measurements and performance under ASR load remain follow-ups. No claim of
hardware success.
