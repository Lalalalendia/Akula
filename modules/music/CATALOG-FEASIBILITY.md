# MUSIC-12b — direct catalog feasibility gate

Status: offline witness accepted; live anonymous catalog access NOT established.
On 2026-11-30 the isolated GitHub Actions runner returned HTTP 451 for the
single public request. This is a result from that runner, not proof of denial
on every user's network or of a missing account credential. Stop the network
experiment; do not circumvent the denial. The endpoint is community-documented
and may change. Evidence: https://github.com/Lalalalendia/Akula/actions/runs/46518818028 .

## Evidence and route selection

- The official Yandex ID OAuth documentation describes registered app permissions
  and identity data, not a published Music catalog grant:
  https://yandex.ru/dev/id/doc/ru/register-client
  https://yandex.ru/dev/id/doc/ru/
- Official Music terms describe personal use within provided technical
  capabilities, subject to provider limits:
  https://yandex.ru/legal/music_termsofuse/ru
- The unofficial MarshalX library documents search and supports unauthenticated
  operation with limitations. Its token guide says creating one's own Music
  OAuth app is not available. This is a community claim, not an official grant:
  https://ym.marshal.dev/client/
  https://ym.marshal.dev/yandex_music._client.search/
  https://github.com/MarshalX/yandex-music-api/blob/main/docs/source/token.md
- yamu 0.1.2 is an unofficial Rust client, not an authorization solution:
  https://docs.rs/yamu/latest/yamu/

Do not import a provider SDK, copy another client's OAuth ID, intercept
cookies/tokens, or attempt to circumvent an access denial. The existing
YANDEX.md authorization gate remains in force. Browser handoff and Windows
transport remain independently useful.

## Manual read-only witness

From repository root, using the existing locked Core dependency graph:

```sh
cargo test --locked --manifest-path aquilum-app/Cargo.toml -p aquilum-core --test music_catalog_readonly
cargo test --locked --manifest-path aquilum-app/Cargo.toml -p aquilum-core --test music_catalog_readonly live_anonymous_catalog_probe -- --ignored --exact --nocapture
```

The first command runs tests without provider network calls. The second explicitly
submits a single fixed public query, without authentication, impersonation, or
retry. It checks HTTP 200 and a nonempty bounded search-result shape. It rejects
redirects, oversized bodies, invalid/missing IDs, invalid titles, and malformed
JSON. It prints only a row count on success, never raw metadata or response bodies.
Timeout, access denial, rate limiting, schema changes and empty results do
not establish viability. Stop on failure; no alternate endpoints or credentials.
The 10-second HTTP deadline is not a hard process kill bound on DNS.

If the live test succeeds, separately assess permitted use before admitting
a real read-only adapter, and design cancellable bounded requests, pagination,
error classification and provider link handling. If it fails, retain browser
handoff and seek an authorized integration path. This test is not a native
catalog, playlist management, My Wave, media playback, or a release feature.
No new dependency, workflow, application binary, or network activity in
ordinary CI.
