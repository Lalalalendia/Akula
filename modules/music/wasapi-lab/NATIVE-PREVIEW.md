# MUSIC-08b — Akula external music control for modern Windows

The normal modern Windows NSIS beta candidate is built with
`installed,music-control-preview` and includes the Music rail button.
The separate unsigned Windows x64 development artifact tests the same
feature combination but is not an installer. Both are non-release CI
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
.\aquilum-native.exe --vault "$vault" --data-dir "$data"
```

Click the music-note icon on the left rail. Select the intended session,
review track/artist/source metadata, then confirm. Buttons are only shown
for advertised supported commands. After each command a single status
readback runs; an accepted command is not evidence that audio played.
Refresh manually when the external player changes. Browser app IDs do
not identify the website. Do not select ambiguous/unrelated sessions.
Close the modal to stop the controller; it does not stop or log out the
external player. A timed-out native call can still hold the admission.

## Architecture and verification

Uses existing ExternalWorker with process-wide native admission,
revision-scoped list and selected tokens, one pending operation, no
automatic retry/fallback. User approval is additional UI state, not an
OS/session-identity guarantee. No persistent metadata or account state,
no exact-frame credit, no SQLite call or synchronous WinRT call on the
UI thread. Poll only while opening or handling a request (100 ms);
15 s host timeout abandons the request and stops the worker without
forcing cancellation of a native call. No idle host polling by default. After explicit selection/confirmation,
Start estimated statistics requests one status immediately and then one
status every five seconds after each reply, only while the dialog is open.
Stop, re-list, session loss, timeout or closing the window stops sampling.
Controls discard the preceding baseline, with no automatic command retry.
The external player owns playback and can change session contents.

Nine native feature tests use a threaded fake backend and real UI card
construction: explicit confirmation, stale/foreign tokens, single
readback after rejection, source-change/session-loss fence, timeout,
seek/display/locales, opt-in/out, stale selections and bounded polling.
The separate portable observation reducer credits only plausible forward
position changes between timely Playing reports with identical source,
title, artist and album; slow reads, pauses, jumps and long gaps break
credit. There are at most 256 distinct metadata labels per window; a plus
sign indicates additional labels. This is volatile estimated playback
progress, NOT audible output or verified plays. Pauses or seeks hidden
between samples are unknowable. No data are written to SQLite or the
vault; closing the dialog discards the estimate. The tests do not prove live Yandex/physical audio or
a rendered GUI interaction. The required Windows music lane compiles
the actual installed-feature app, executes these tests, builds a separate
x64 dev EXE with debug symbols disabled, checks its PE architecture and
uploads it with provenance and SHA-256. The existing modern NSIS lane
also builds and installs the candidate and checks the music button and
dialog through OS UIA without selecting or commanding a real session.
No signed publication, new registry package version or new workflow.
Real Yandex playback and the signed Win7-compatible release remain open.
