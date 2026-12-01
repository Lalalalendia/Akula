# MUSIC-17a — resource and lifecycle evidence

Measure before choosing a hard memory or CPU ceiling. The installed helper
already has creation-time job ownership, a one-process job limit, a single
outstanding request, bounded IPC frames, a lifetime diagnostic byte budget,
and asynchronous cancellation. These do not imply a bound on native COM
memory or a measured idle CPU cost.

## Required automated witnesses

- The portable supervisor executes 128 independent media/mixer cycles,
  totaling 1,536 admitted commands after Hello. Each response is consumed
  before the next request. The test verifies Busy on another submission,
  both consent paths, status reads, explicit mutations, exact mutation
  counts, release, and a single cancellation. It uses up to two bounded
  CPU-pressure threads, always joined. This is a scripted transport test,
  not a measurement of a running player or speech recognition.
- The existing source-built Windows admission suite starts the real
  pinned helper three times. Sample the exact process handle at Ready,
  after a 500 ms idle window, and after 32 native read-only List calls
  when available. Record kernel + user CPU in 100 ns units, current and
  peak working set, private committed bytes, and handle count. Record
  the wall duration of the idle window. Never print session names.
  An unavailable native backend on the first List is reported as
  native_available=0; it does not prove native media enumeration.
  Other protocol/transport errors are failures. EOF must end each exact
  child, release pinned files, and leave the bounded diagnostic drain
  complete. The test never selects a real session or mutates a player.
  No new workflow or installed diagnostic/import is introduced.

Log markers: AKULA_MUSIC_MIXED_LOAD_PASS, AKULA_MUSIC_RESOURCE_SAMPLE,
AKULA_MUSIC_IDLE_DELTA, AKULA_MUSIC_NATIVE_READS,
AKULA_MUSIC_RESOURCE_LIFECYCLE_PASS. Measurements from CI describe its
specific runner, not a threshold or a guarantee for user hardware.

## Real acceptance still required

On a normal Windows 10/11 machine with the official Yandex player and
real audio output, record the helper and host CPU/private bytes/handle
counts at baseline, idle, playback, repeated seeks and volume changes,
and after session loss/reconnect. Test both the main and mini-player.
Repeat with the existing actual speech recognition job running on a
local video, including configured 1/4/8/16-thread modes where hardware
permits, job pause/cancel and low-memory admission. Compare the same
media and speech settings with and without music enabled; record
elapsed time, peak resources, failures and command latency. Check
history writes are acknowledged, no duplicate operations or orphan
processes survive close, and audio is unaffected by recognition.

Keep this distinction: synthetic contention and hosted helper lifecycle
are automated evidence, while official client behavior, physical audio
devices, actual Whisper contention and long-duration memory trends need
real-machine evidence. Do not publish a release or impose an arbitrary
hard resource ceiling on this evidence alone.
