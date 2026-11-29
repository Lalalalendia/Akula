# MUSIC-04d3d — endpoint loss and explicit recovery

Non-shipping single-session local playback. Classify WASAPI device/resource
invalidation, audio service unavailable, and no default endpoint separately
from generic native faults. Only those known failures enter DeviceLost for
spawn_recoverable. Other faults remain terminal. Initial open failure remains
terminal, not an unbounded retry loop.

At loss, cancel the source, preserve cumulative confirmed receipts, drop
all interfaces for the invalid endpoint, hold output. Do not query invalid
padding or invent credit for an ambiguous native release. A stopped or
unavailable stream is not EOF. Reap the cancelled decoder without waiting
on its native I/O; no second decoder pool until join/drop. Old software
PCM is fenced and discarded by the next seek, not reused.

No automatic switch to a different physical output or autoplay. The host
must show DeviceLost, obtain an explicit recovery position, issue a fresh
same-session Seek revision, wait for Seeked, then issue the reducer's
fresh SetPaused. A pause/resume while DeviceLost only fences its revision.
The old clock remains cumulative; seek position is not listening time.
We deliberately do not infer a media position from elapsed or confirmed
frames because timestamps can be discontinuous. Recovery from a paused
device is detected when an operation reports invalidation; no notification
subscription or proactive default-device routing is implemented.

Each explicit seek tries one reopen of the current default endpoint on the
existing output owner. No endpoint exists concurrently with the retired
one. If unavailable, stay DeviceLost and wait for another explicit request,
not a retry storm. A new endpoint starts with zero receipts and the original
load ticket, then advances held to the new seek ticket. Recompute prefill
using its actual capacity. Retired device totals plus current receipts use
checked addition; no double credit or counter reset. Stop still has its
independent latch. Native open/read/stop calls can block their owner.

Seven portable threaded tests plus Windows HRESULT classification test.
Existing Windows type-check and Linux tests; no new dependencies/workflows.
Physical hot unplug, native decoder/device runtime, event notifications,
global admission, durable SQLite and release integration remain open.

References:
- https://learn.microsoft.com/en-us/windows/win32/coreaudio/recovering-from-an-invalid-device-error
- https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-immdeviceenumerator-getdefaultaudioendpoint
