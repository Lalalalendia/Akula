# MUSIC-04b — device FIFO accounting reference

This is a non-shipping single-owner model, not a WASAPI or GStreamer driver.
The caller owns one dedicated FIFO stream, serializes successful native
submissions and padding observations, and must not mix foreign submissions.
Preflight before native submission; record only after successful native
release. No mutation between preflight and record. If submit fails, the
caller must retain/retry the PCM or explicitly abort; do not credit it.

Source PCM prefix and underrun-silence suffix are tracked as coalesced runs.
Maximum 4096 runs, at most 2 seconds and 4 MiB-equivalent PCM16 frame capacity.
Allocate once; no growth on submission/observation. Backpressure applies
before native release if either bound is exhausted. A successful padding
observation retires FIFO frames; only source-audio frames increment the
session total. This estimates frames consumed by the device stream, not
physical audibility or sound pressure. Failed/unknown padding is not zero.
No wall-clock, seek position, or silence padding contributes to statistics.

Before advancing a ticket, stop/quiesce and settle old padding using the
old ticket; retain the queue for pause/resume only if the device guarantees
retention. Reset mode is valid only after successful device reset and drops
unconfirmed frames without credit. Device loss with unknown final padding
requires conservative abandonment and a new stream/ledger; never estimate
a missing receipt from wall time. New session/owner requires a new ledger.
Real native I/O, device loss handling, PCM retry ownership, RenderedClock
and SQLite wiring, hardware measurements, and Rust CI are still required.
Eight new contract tests are staged; no new dependencies or workflows.
