# MUSIC-04d1 — bounded PCM handoff and native prefill

The single-owner Pump owns the existing PcmBuffer and one preallocated
staging packet: at most ceil(rate/50) frames (about 20 ms), 64 KiB, and no
larger than the ring. The ring remains bounded by its 4 MiB payload limit.
At most one submit per transfer. An unsuccessful, definitely unconsumed
submission retains the exact staged bytes; retry only on a known refusal
(such as ledger Full/TooFragmented). Native/unknown failure is terminal
for that stream, never retry ambiguously accepted audio. No allocations or
I/O in Pump's steady-state path; a sink is separately responsible for its
own work. The producer retains any unaccepted push suffix.

Host sequence:
1. Load same-ticket Pump/device on dedicated owners. Feed PCM, then retag
   when Ready authorizes a new revision; quiesce the old producer first.
2. Device prepare, then transfer using current available_frames and submit.
   Start only with nonempty pending device data. Initial prefill does not
   count as playback. Host target prefill is not yet a measured choice.
3. Poll and transfer at most one packet per step; no busy-spin. NeedInput
   is starvation, not end. InputDrained means source and Pump exhausted,
   not device-drained; wait for native receipts before finalizing.
4. Pause: quiesce producer, settle device, retag Pump, preserve queued and
   staged PCM. Seek: quiesce, settle/reset device, reset Pump, seek source.
   New track/owner gets new instances. Fatal error abandons pending data,
   retains only previously confirmed statistics.

No forced silence packets from Pump; the OS may output silence on underrun.
No compressed decoder, scheduler, thread-safe handoff or SQLite binding
yet. Seven portable tests and two ignored Windows endpoint witnesses.
No new registry dependencies, workflows or installed activation.
