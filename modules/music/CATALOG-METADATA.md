# MUSIC-YA-02b — reusable provider catalog metadata

The product target is an integrated Yandex Music client. The prior
MUSIC-12b witness only counted search result IDs. This slice replaces
that counting-only parser with typed track, artist, album and playlist
metadata in the existing Core crate (serde_json, no new dependencies).
The existing ignored anonymous probe uses the same parser; no network
behavior, endpoints, credentials, UI or release settings are changed.

Reference: yamusic-rs 1.1.11, commit
[37a80265](https://github.com/SpolzerMod/yamusic-rs/blob/37a80265ed97882fc69341068c4f314f9a8f3a63/src/api.rs)
(search, parse_track, parse_artist, parse_album, parse_playlist).
Independent bounded implementation of the observed data format, not a
copy of upstream implementation or client identity. No external
font/assets, provider signing code or OAuth credentials imported.

Missing result groups differ from empty groups. Missing duration or
availability is unknown; availability alone cannot authorize playback.
Explicitly unavailable tracks are represented as such. Provider IDs
are constrained to canonical decimal strings. The parser does not
resolve arbitrary cover paths or grant URL/network authority. A malformed
group or row fails closed; schema compatibility with additional live
responses is not established by the synthetic tests.

Tests: existing public catalog witness tests and four new Core unit
tests (metadata mapping, empty/missing, hostile fields and size limits).
No new workflow. Direct provider access remains gated by
[CATALOG-FEASIBILITY.md](CATALOG-FEASIBILITY.md). This is reusable
catalog decoding, not live search, login, stream playback or a
complete native client.
