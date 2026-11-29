# MUSIC-05b — bounded host control for the official external client

The existing yandex_client_probe now drives ExternalWorker rather than
calling WinRT on the caller thread. This is still a non-shipping witness,
not the installed music interface or a native Yandex catalog client.

One native worker per process (managed start_native); one command and
one reply slot, with exactly one outstanding operation including unread
replies. Opening, Ready, Failed and Closed states; nonblocking submit,
poll, stop and join_finished. The backend is constructed/dropped inside
its own owner, and can be !Send. A blocked WinRT call is not forcibly
cancelled; the native reservation survives handle drop until actual
resource disposal. No automatic reconnect, retry or background polling.
Console waits for each response; Ctrl+C exits that process if OS I/O hangs.

Every listing and selection token is scoped to the current process's
worker lifetime and request ID. List invalidates the previous selection;
select requires that exact listing token, and invalid index/failure
clears the previous target. Status/control/clear requires the current
selection token; a stale token cannot call the backend. A native error
clears the current selection. Native Probe rechecks exact live object
and advertised capabilities. There is still a check/use race if the
external client changes its session contents during a request. Explicit
operator verification remains necessary; no URL/app-name guessing.
A rejected operation is not retried. Accepted is not evidence that
audio was rendered, and never writes to the exact-frame history.

Eight portable threaded contracts: token revisions, cross-owner tokens,
invalid/vanished sessions, failed selection/list, rejected command,
opening/unread response backpressure, stop during blocked call, startup
failure. Existing pinned windows dependency; no new registry packages
or workflows. Windows cross-check covers the actual console and backend. See
[WINDOWS-WITNESS.md](WINDOWS-WITNESS.md) for the standalone CI artifact.
Real signed-in Yandex playback, performance, search/playlists, exact
external listening statistics and installed UI still require evidence.
