# MUSIC-04d3e — managed session admission

All native OutputWorker::spawn_local calls now use SessionAdmission::global:
one process-wide slot for this managed entrypoint. Acquire atomically before
allocating any PCM pool or starting decoder/output owners. Invalid load is
rejected before acquisition; a busy slot rejects without calling factories.
Independent SessionAdmission::default domains and raw lab constructors remain
available for isolated tests. They are not a process-wide quota or an API
intended for installed application integration.

The reservation is shared by the output owner, replacement factory,
decoder consumer and decoder thread. It is not held solely by a UI handle.
The decoder consumer's last field retains it through queue/payload disposal.
The decoder thread retains it until producer::run returns or unwinds, after
its source and buffers are dropped. The output thread retains it through
run cleanup or unwind. Last reservation drop releases the atomic slot.
Spawn errors release the slot only after any surviving decoder state is
disposed. No mutex around native I/O. Stop/Drop only signal cancellation,
not immediate cleanup. A stuck native call holds the slot rather than
allowing unbounded orphaned workers; application shutdown may still need
process-level recovery. A panic or nonblocking Drop is not successful join
evidence. The slot protects managed resources, not exact OS-thread exit
timing after the last resource is released.

The same reservation spans seek/device loss/recovery, including old decoder
join/drop and new decoder allocation. A new endpoint cannot coexist with
the old endpoint in the existing recovery path. Normal cleaned publication
now follows decoder join AND drop, then owner return releases the slot.
A terminal handle may remain for reading its final snapshot after slot
release. Never infer availability from cleaned alone: call admission
atomically and handle Busy.

Eight portable tests cover sixteen concurrent callers, blocked-read Drop,
output panic with a surviving decoder, source/device open failure, natural
completion/reuse, seek replacement and invalid-ticket rejection. These use
fake devices and actual Rust threads. No new dependencies/workflows.
OS thread creation failures, physical Windows, hard native cancellation,
real resource consumption and installed-app integration are not witnessed.
