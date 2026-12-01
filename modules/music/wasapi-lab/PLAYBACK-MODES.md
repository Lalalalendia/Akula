# MUSIC-15b — native repeat and shuffle witness

The standalone Windows 10 1809+ diagnostic remains non-shipping; the same native mode implementation is now used by the private helper. GSMTC exposes optional
shuffle and auto-repeat state, separate advertised capabilities, and absolute
state requests. Unknown or invalid state never means off. Unsupported or
unknown state refuses a request. Each action requires the exact still-live
selected WinRT object; there is no fallback to the current session, no
toggle/replay, and no provider API or account credentials.

From the repo root, on the owner's Windows machine with the official player:

```powershell
cargo run --locked --manifest-path modules/music/wasapi-lab/Cargo.toml --example yandex_playback_modes
```

1. Start playback in the official client, type `list`, then `select INDEX`.
2. Verify source and track in the real client, type `confirm`, then `modes`.
3. If advertised and known, explicitly test `shuffle on`, `shuffle off`,
   `repeat track`, `repeat list` and `repeat off`. Verify the actual player
   state and restore the original settings. An accepted request alone is
   not proof that the mode changed.
4. Close the selected player. Further requests must fail, not reach
   another app. `list` and `select` invalidate approval. Quit the console
   if a synchronous WinRT call is stuck.

The portable permission contract covers all known/unknown state and capability
combinations. The Windows test covers repeat-value conversion, including unknown
native values. AKM4 carries the optional states and capabilities; both native player views expose supported absolute mode commands. The real Yandex client's capabilities remain unverified. Real acceptance is still required; no release was made. Volume is a separate problem: a
GSMTC app ID does not uniquely bind a WASAPI audio session, and global volume
is not player-specific. Do not select an arbitrary audio process or change
system volume as a fallback.

References:
- https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessionplaybackinfo
- https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessionplaybackcontrols
- https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssession
