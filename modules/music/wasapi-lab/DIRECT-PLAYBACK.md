# MUSIC-YA-02a — native playback vertical (non-shipping)

The product target is an integrated music client, not GSMTC control of an
already playing application. See the owner-priority MUSIC-YA-02 requirements
in [Notion](https://app.notion.com/p/42532a84beec811cb9fec65016530b8e).

The reference [yamusic-rs 508c3bb5](https://github.com/SpolzerMod/yamusic-rs/tree/508c3bb5c8df61743769f340037bec79f02fe552)
uses a playback owner, source generations and decoded audio. Akula already has
the corresponding Player reducer, bounded decoder and native output owners.
DirectPlayer connects those existing components: Ready automatically admits
playback, pause/resume and seek require acknowledged tickets, seek reanchors
the media position without crediting it as listening, and stop/cleanup remain
explicit. No second decoder stack, GUI toolkit, dependency or copied donor
code. This is a functional single-track coordinator, not a local library.

The manual opt-in witness uses an explicitly supplied permitted local audio
file. Supply its known duration in milliseconds and run on Windows:

```powershell
cargo run --locked --manifest-path modules/music/wasapi-lab/Cargo.toml --example direct_music_player -- "C:\Music\example.wav" 120000
```

It plays directly through the existing Media Foundation/WASAPI pipeline, not
through an external player. Tests use actual worker threads and a simulated
device; they do not prove physical sound or provider playback.

Provider source resolution, stream transport, queue execution across tracks,
history binding and shipping UI/IPC are still open. Keep the existing released
external-control mode unchanged while implementing native playback. Do not
mistake this witness for a native Yandex client. Direct Yandex credentials and
stream rights remain subject to the gate in ../CATALOG-FEASIBILITY.md; no
network call, copied OAuth identity or access-denial workaround in this slice.
GPLv3/AGPLv3 combination is possible under section 13 with license obligations;
any actual donor code import still requires notices and source provenance.
