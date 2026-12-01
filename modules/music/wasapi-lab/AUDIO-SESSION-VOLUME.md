# MUSIC-15d — explicit audio-session volume

The Windows media transport API identifies media sessions, not unique Core
Audio sessions. The default render endpoint exposes audio-session instance
identifiers. The mixer control therefore needs its own user-approved target.
Do not infer a target from the media title, app ID, process ID, or the first
session. Shared audio sessions can contain more than music; this is not a
per-tab or per-track volume promise.

The portable binding keeps exact endpoint + session-instance identity,
bounded enumeration, separate listing and selection revisions, explicit
confirmation, and revocation on missing, duplicate, stale or failed lookup.
Native Core Audio enumerates the default console render device and excludes
system-sound and expired sessions. Level is 0–100 percent, mute is independent.
Every read or write resolves the same live identity again, with no default
endpoint master-volume fallback, guessing, automatic unmute or replay. A
device change or session replacement requires fresh selection. A failed
readback after a write is uncertain, not authorization to repeat it.

Manual diagnostic (Windows owner machine, no new dependency):

```powershell
cargo run --locked --manifest-path modules/music/wasapi-lab/Cargo.toml --example audio_session_volume
```

Open the official player, start audio, and open the Windows Volume Mixer.
Use list, select INDEX, verify the intended row, then confirm. Record the
original level and mute state. Change level and mute, check the selected
audio session and another application's level independently, then restore
the original settings. Switch the default endpoint or close/reopen the
player; old commands must fail instead of touching a replacement session.

AKM5 integrates this adapter with the existing supervised helper and
both player views. The full window lists, selects and confirms audio
sessions; after confirmation, both views expose a release-to-commit
0–100% slider, explicit mute/unmute and refresh. Readback supplies the
displayed level. An unavailable session clears mixer approval without
clearing media approval; reconnect never restores a stale mixer target.
No new EXE or dependency. The standalone console diagnostic remains
non-shipping. Non-default endpoints and live Yandex acceptance remain
outside this stage.

References:
- https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nf-audiopolicy-iaudiosessioncontrol2-getsessioninstanceidentifier
- https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nf-audiopolicy-iaudiosessioncontrol2-getprocessid
- https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nn-audioclient-isimpleaudiovolume
