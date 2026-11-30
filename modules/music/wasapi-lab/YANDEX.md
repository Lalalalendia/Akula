# MUSIC-05a — official client / Windows media-control witness

The first target is personal Yandex Music. As of 2026-11-29, its official
desktop client and web player are documented. Public Yandex ID OAuth
documents authentication and identity scopes, not a public full Music
catalog/stream permission. No native music API authorization has been
verified. Do not copy another client's OAuth identity, cookies or tokens
or bypass content restrictions. Seek independent approval before a
direct provider adapter. This witness controls an existing external
player via documented Windows Global System Media Transport Controls
(GSMTC), not Yandex network endpoints or decoded audio.

## Manual Windows witness

Windows 10 version 1809+ (official Yandex client may have additional
requirements); a signed-in official app or browser already playing.
Run in a separate local console from the repository root:

```powershell
cargo run --locked --manifest-path modules/music/wasapi-lab/Cargo.toml --example yandex_client_probe
```

1. Open https://music.yandex.ru/ or the official installed desktop app
   https://music.yandex.ru/download/. Sign in there, never in the probe.
2. Start a track. Type `list`. Find the intended source app.
3. Type `select INDEX`. Check the displayed source/title/artist/album.
   An unsuccessful selection clears the old target. Browser app IDs can
   represent multiple websites; they do not prove
   the source is Yandex. Do not select unrelated or ambiguous sessions.
4. Type `confirm` after verifying the selected session. Only a matching
   confirmation enables commands; re-listing, re-selection or an error
   revokes confirmation. Type `status`, then test `pause`, `play`, `next`, `previous`,
   and `seek 15000` only if advertised capabilities allow them. Seek uses
   absolute media timeline milliseconds. Verify on the actual player.
5. Close the chosen player. A later request must fail or be refused,
   never target another app. `list` invalidates the previous selection.
   Re-select explicitly. `quit` releases the diagnostic; does not stop
   playback or change login/session cookies.

The probe holds the exact selected WinRT object, enumerates current
sessions on each operation, requires one matching object, caps lists at
64, and refuses unavailable operations. COM identity comparison may be
conservative; a recreated object requires re-selection. Session contents
can change within one browser app; explicit operator confirmation is
required. A session can disappear between checking and invoking; the
request is still directed to the selected object, no automatic retry
or fallback to the current/default media session. Metadata is bounded
and escaped for local console display, not retained.

No volume, playlist/search, My Wave API, stream extraction, artwork
downloads, credentials, background monitoring, account linkage, UI
or statistics writes. External playback/timeline/position are reported
by another client, not verified rendered PCM. Do NOT credit these
snapshots to the exact frame-based history. Future external observation
would need a separately labeled approximate metric and clear identity.
WinRT calls are synchronous on the standalone diagnostic owner and may
block; never run it on the application UI/audio callback. No new crate
versions or workflows; extends features of existing windows 0.62.2.
Six portable safety contracts; existing Windows cross-check covers the
example. Actual Yandex session visibility/commands remain to be tested
on the owner's Windows machine; no live account test in CI.

## Sources

- https://music.yandex.ru/download/
- https://yandex.ru/support/music/ru/registration-and-login
- https://yandex.ru/dev/id/doc/ru/index.html
- https://yandex.ru/legal/authid_api/ru
- https://yandex.ru/legal/music_termsofuse/ru
- https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssession
- https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessionmanager
