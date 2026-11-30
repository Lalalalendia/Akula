# MUSIC-12a — explicit search handoff

The first catalog surface accepts a bounded text query or pre-fills from the explicitly approved, idle media session. The user submits to a fixed HTTPS Yandex Music web search URL; it never auto-opens, retrieves results, handles credentials, changes playback or persists queries. UTF-8 query data is encoded as one value; unsupported/empty/oversized inputs are refused. The existing external helper continues independently while the form is open. Back restores the latest music state. The route is a web UI convention, not a documented catalog API. Verify on the owner's browser; CI has no live Yandex account.

## Next: direct catalog adapter gate

The public Yandex Music help documents web catalog search and collection behavior, not a public third-party catalog API. Community MarshalX/yandex-music-api describes undocumented search and account endpoints. Preserve the existing YANDEX.md authorization gate: do not copy another client's OAuth identity, cookies or tokens or bypass media restrictions. Separate provider discovery (read-only search, bounded responses, timeouts, rate limits, explicit credential consent/revocation) from local Windows transport. Do not expose native catalog results until a real authorized route passes a live witness; playlists and My Wave require separate account/action capability checks. No Python dependency, extra helper or new workflow for this slice.

Sources: https://yandex.ru/support/music/ru/library ; https://github.com/MarshalX/yandex-music-api ; https://yandex.ru/legal/music_termsofuse/ru .
