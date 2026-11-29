# MUSIC-04d3c — seek fencing and local positioning

Single continuous track in non-shipping lab. New Seek uses the same session
and higher reducer revision. The device is stopped and old padding settled,
then Reset discards only unconfirmed pending frames. The existing
RenderedClock keeps its cumulative confirmed frames and authorizes Held
under the seek ticket. Pump reset discards ring and staged packet.
Old decode worker is cancelled immediately. No replacement source/pool
until old worker joined and dropped. Native ReadSample/open may block;
Seeking waits without blocking the caller, Stop stays independent of
the queue, and cleanup remains explicit. A superseding seek before
replacement opens uses the newer position. A late old command is ignored.
A replacement format mismatch fails closed; no sample-rate rebase.
Command failure snapshots carry the attempted command ticket only after
settlement on the previous device ticket.

spawn_seekable accepts a factory that must only spawn a decoder thread
(no blocking source I/O on the output owner). spawn without this factory
rejects Seek. Windows spawn_local supplies a factory reopening the same
explicit path on the decoder MTA. SetCurrentPosition uses checked
100-ns VT_I8 units, followed by timestamp-based conservative whole-frame
prefix trimming before transferring PCM. A fresh reader at zero needs
no native seek. The 500-empty-read budget still applies to long preroll.
Microsoft does not guarantee exact seeking; timestamps may be rounded,
or first sample may be later than requested. Seeked { requested_ms } means
source open/position request succeeded and format matched, NOT the first
frame's measured media timestamp. No actual position or duration is added
to listening statistics. Controller receives this requested-position
acknowledgment and issues a fresh SetPaused before any resumed output.
Hardware/runtime accuracy for compressed media is not established.

Eight-command queue and prior PCM payload caps unchanged. Old and new
decoder packet pools are not simultaneously retained across seek.
No force-killing native calls, device-change recovery, SQLite writes,
source URL, or release activation. Seven threaded fake-device seek tests
and three portable timestamp trim tests, plus a native PCM WAV seek test
(no physical endpoint needed). Existing Linux/Windows cross-check only;
run native WAV witness on Windows before claiming actual seek precision.

Reference: https://learn.microsoft.com/en-us/windows/win32/api/mfreadwrite/nf-mfreadwrite-imfsourcereader-setcurrentposition
