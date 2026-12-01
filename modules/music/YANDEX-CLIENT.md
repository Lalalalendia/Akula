# MUSIC-YA-02c — actual Yandex Music client

Reference: yamusic-rs 1.1.11 at
[37a80265](https://github.com/SpolzerMod/yamusic-rs/tree/37a80265ed97882fc69341068c4f314f9a8f3a63),
src/auth.rs, src/api.rs and src/stream.rs. The working flow is adapted into
Akula Core, not another external-player controller. Independently authored
Rust; no foreign OAuth client ID/secret, shared signing key or GUI assets
copied. Uses the existing ureq, serde_json, ring and zeroize dependencies.

* Device authorization: POST device/code, display user code, poll token
  at the advertised interval, refresh and revoke. The browser is used
  for consent, not audio playback. Request content/read permissions only.
* Read account/status and search with the actual OAuth token and existing
  typed catalog parser. Unknown subscription or availability is not a grant.
* Resolve raw MP3 through get-file-info using signing material explicitly
  authorized for this integration; stream the provider-issued HTTPS URL
  into a bounded private playback cache without sending it the OAuth token.
  No DRM bypass, no preview promotion, no borrowed official-client identity,
  no fallback after access denial. Caller discards incomplete transfers.
* All requests run on a background owner, fixed origins, no redirects,
  bounded bodies, and redacted errors.

This is actual network code but CI uses fixtures, no real account or
credentials. Runtime needs authorized OAuth application credentials and
(for audio resolution) authorized stream signing material. These are not
bundled. API availability with those credentials is not established by unit
tests. The native UI and isolated WASAPI helper still need to consume the
client; no installer activation or release change. Secret storage, queue
execution and progressive playback remain integration work. The initial
transfer accepts one bounded MP3, not full donor feature parity.
