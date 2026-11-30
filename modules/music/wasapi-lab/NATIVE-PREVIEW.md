# MUSIC-08b — Akula external music control for modern Windows

The normal modern Windows NSIS beta candidate is built with
`installed,music-control-preview` and includes the Music rail button.
The separate unsigned Windows x64 development artifact tests the same
feature combination but is not an installer. Both candidate paths stage the bound akula-music.exe alongside akula-app.exe. Both are non-release CI
artifacts. The base `installed` feature and signed Win7/10/11 publisher
are unchanged: WinRT media APIs require Windows 10 1809+ and new static
imports must not break the audited Win7 executable. No guest loader.

## Try it on Windows 10 1809+ / Windows 11

Open and sign in to the official Yandex Music client or
https://music.yandex.ru/ first, then start a track. The preview does not
handle passwords, tokens, cookies, or audio streams. In the modern
NSIS candidate, start Akula normally. For the separate development ZIP,
extract it to a separate folder and use an isolated test vault and data
directory:

```powershell
$vault = Join-Path $PWD 'music-test-vault'
$data = Join-Path $PWD 'music-test-data'
New-Item -ItemType Directory -Force $vault,$data | Out-Null
.\akula-app.exe --vault "$vault" --data-dir "$data"
```

Click the music-note icon on the left rail. Select the intended session,
review track/artist/source metadata, then confirm. Buttons are only shown
for advertised supported commands. After each command a single status
readback runs; an accepted command is not evidence that audio played.
Refresh manually when the external player changes. Browser app IDs do
not identify the website. Do not select ambiguous/unrelated sessions.
Ordinary dialog close stops the controller; it does not stop or log out the
external player. An explicit Continue recording in background action is available
only for an approved selected session with an active persistent recorder. A closing helper retains its admission lease until teardown.

## Architecture and verification

Uses the portable HelperWorker with supervised private IPC and process-wide helper admission,
revision-scoped list and selected tokens, one pending operation, no
automatic retry/fallback. User approval is additional UI state, not an
OS/session-identity guarantee. No credentials, provider account state or exact-frame credit, no SQLite call or synchronous WinRT call on the
UI thread. Poll only while opening or handling a request (100 ms);
15 s host timeout abandons the request; the supervisor owns child cancellation and reaping. No idle host polling by default. After explicit selection/confirmation,
Start estimated statistics requests one status immediately and then one
status every five seconds after each reply. Stop, re-list, session loss,
timeout or ordinary dialog close stops sampling. Explicit background transfer
keeps the same controller, selection, history writer, deadlines and one pending
request in the app rather than the modal. The rail button highlights active
recording and names recording/draining/stopped state. Reopening Music returns
the same controller; ordinary close or Stop ends it. No selection, collection
or auto-resume at application startup. Browser sessions can change media;
consent is for the selected session, not a verified Yandex account.
Controls discard the preceding baseline, with no automatic command retry.
The external player owns playback and can change session contents.

Forty native feature tests use a threaded fake backend or supervised scripted IPC and real UI card
construction: explicit confirmation, stale/foreign tokens, single
readback after rejection, source-change/session-loss fence, timeout,
seek/display/locales, opt-in/out, stale selections, bounded polling, persistence consent,
confirmed SQLite commits, failure recovery, asynchronous drain, local
calendar boundaries, read-only report refresh, cached period and category
selection, consistent totals/rankings until explicit refresh, explicit
background admission, committed observations across dialog ownership transfer,
source-loss stop with no replacement or retries, explicit deletion confirmation,
recording admission fence, cached report invalidation, busy-owner refusal,
history reader handoff, bounded page navigation, draft filtering and admission,
acknowledged IPC confirmation and failure fencing, export, grouped history, individual receipt deletion,
and the cached listening activity / 30-day UTC timeline.
The separate portable observation reducer credits only plausible forward
position changes between timely Playing reports with identical source,
title, artist and album; slow reads, pauses, jumps and long gaps break
credit. There are at most 256 distinct metadata labels per window; a plus
sign indicates additional labels. This is volatile estimated playback
progress, NOT audible output or verified plays. Pauses or seeks hidden
between samples are unknowable. The ordinary estimate stays in memory. An additional explicit Save
estimated statistics on this device action enables local history. It
uses the app data directory (not the vault), external-history.sqlite3
and its cooperative owner lock, local scope, and one unacknowledged
receipt at a time. Each timely positive delta is rounded down separately;
its UTC report timestamp and metadata are committed by a dedicated
SQLite thread. No exact audio, account linkage or inferred listening
interval. Sampling waits for durable acknowledgment. The dialog shows
committed/admitted receipt counts, and stop drains the current receipt.
Ordinary first close stops observation and drains asynchronously; closing again
or terminating the process can leave writes unconfirmed. Shutdown stops the
controller and attempts one nonblocking drain step; no guarantee of flushing
an unacknowledged receipt on process exit. Errors stop
persistence and remain visible; voluntary in-memory observation is still
available. The saved statistics section explicitly refreshes a read-only
committed snapshot for today, the Monday–Sunday week, calendar month and
all time. Uses system local time at request, UTC boundaries, a fixed
snapshot cutoff and earliest valid local midnight (including gaps/folds).
The same committed SQLite snapshot also includes top ten tracks, artists
and albums for each period, ordered by estimated playback time (not play
counts), with source and metadata identity preserved. Missing artist or
album labels are excluded from their own rankings. Period/category
selection uses cached results without another query. The read
worker has process-wide admission retained through detached completion;
no player selection, history creation or collection is required to read.
Manage local music history provides a separate confirmation and cancel action.
Only after recording and its writer drain stop may the user confirm whole-scope
logical deletion. A one-shot background task obtains the same recorder lock;
active owners are refused. While deletion is pending, the dialog remains open,
new sampling and report refresh are rejected, and cached totals/rankings are
invalidated. On success, reset the local volatile estimate and show the committed
number of removed observations. No automatic retry or new collection, no
secure erase of old database pages/backups. Browse saved history opens a distinct, read-only mode after observation and
writer drain stop. It releases the idle dashboard worker and waits for actual
teardown before acquiring the shared reader lease. Search is explicit, literal,
ASCII-case-insensitive with a 256-byte cap; choose track, artist, album or all
fields and a local calendar period. Newest-first pages contain 25 committed
receipts (not track plays), with at most 32 previous-page requests retained.
Back waits for reader teardown before enabling dashboard refresh. No
collection or play commands in browse mode. Explicit individual receipt deletion
is available for raw rows with generation-bound confirmation, an exclusive writer
lock, transactional session retirement and post-delete refresh. It is not group deletion. Missing/empty history
and read errors are distinct. Each page is a new committed snapshot, not an
archive-wide transaction. Restart consent policy,
Unicode case folding and real GUI background witness remain follow-ups. The tests do not prove live Yandex/physical audio or
a rendered GUI interaction. The required Windows music lane compiles
the actual installed-feature app, executes these tests, builds a separate
x64 dev EXE with debug symbols disabled, checks its PE architecture and
uploads it with provenance and SHA-256. The existing modern NSIS lane
also builds and installs the candidate and checks the music button and
dialog through OS UIA without selecting or commanding a real session.
No signed publication, new registry package version or new workflow.
Real Yandex playback and the signed Win7-compatible release remain open.

## Helper-only host candidate

The host's normal music dependency graph contains `akula-music` and the storage-only adapter, not `akula-music-wasapi-lab`. The real UI always uses the bound helper, with no in-process fallback for unbound or rejected builds. Fake threaded adapters remain test-only. The unsigned ZIP includes the exact two EXEs and both hashes; the signed legacy publisher is unchanged. Normal Cargo graph separation does not itself prove that all host PE imports are compatible with Windows 7. Real installed UI, media session and signed release/OS acceptance remain separate gates.

The bound development artifact is exercised before upload using the actual host's
debug-only handshake check. It requires Ready and observed teardown with no
media selection or commands, rejects a missing and a same-size modified helper,
then restarts the restored helper despite invalid runtime identity variables.
Only disposable staged helper bytes are changed; the original is restored and
rehashed. The diagnostic switch is excluded from release builds.
