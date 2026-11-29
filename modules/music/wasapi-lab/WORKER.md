# MUSIC-04d3a — bounded decoder owner

The source factory runs on one named decoder thread; Source may be !Send,
so COM/MF objects never leave it. LocalSource wraps MediaDecoder with a
fixed source generation. Output owns DecodeWorker and Pump separately.
ready/feed never wait for the source. Four reusable 64 KiB allocations
move through a bounded channel and recycle queue; at most four packets
exist including in-flight and partially consumed ones. Actual packet
length is capped at about 20 ms and 64 KiB. No per-packet payload allocation.
Additional Rust PCM payload bound 256 KiB; total with decoder/pump
4 MiB + 256 KiB + 64 KiB + 256 KiB (excluding native buffers/overhead).
At 48 kHz stereo each 20 ms packet is 3840 bytes; allocated slots are
fixed max capacity, not a measured total process RSS.

One read per producer step, one push per consumer step. Backpressure
parks the decoder with a 10 ms fallback wakeup; recycle wakes it.
No-progress read parks, with 500 consecutive empty reads allowed at most
before failure. This is a count budget, not a native I/O timeout.
Source End follows queued PCM; only then end_input, and device drain
remains separate. Error/disconnect is not EOF. Native adapter reports
coarse Open/Decode error categories without exposing file paths.

Same-session retag of consumer is only for continuous audio (Ready/pause/
resume); the source generation and queued data stay valid. Producer pause
is cooperative; at most one in-flight native read may finish. Cancel
immediately fences feed, wakes waits, discards late results; join_finished
does not block on unfinished native I/O. Host must cancel and join before
replacement; a dropped handle detaches, not forcibly terminates the
native thread. No hard cancellation latency, global worker limit or
seek implementation claimed. Seeking requires a newly positioned source
and fresh channel; spawn_local currently starts at zero.

Eight portable tests, including a deliberately blocked source, FIFO
through tiny ring, bounded read count, stale tickets and failure/EOF.
Windows native wrapper cross-checked only. No new dependencies/workflows.
Physical output, native source runtime, seek, output scheduler, statistics
integration, RSS/CPU/ASR load and release activation remain open.
