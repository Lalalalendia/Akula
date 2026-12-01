# MUSIC-YA-02d — Yandex Music inside the native music window

The same device-code sequence as yamusic-rs is connected to a native
catalog page from both Player and Catalog. One explicit login starts a
bounded background owner; the user enters the displayed code at the fixed
Yandex OAuth page, then searches tracks, artists, albums and playlists
inside Akula. No browser launch for search. No password editor or token
value in widget state, no requests just from opening the page.

Use the explicit Configure application access action to save the registered
application's own OAuth ID/secret in a dedicated Windows Credential Manager
target using the existing masked credential dialog. This is an application
configuration step, not the user's Yandex password. No credentials bundled.
The session remains in memory for the lifetime of the catalog page, and
explicit sign-out requests remote revocation. Returning or closing cancels
the page owner; durable account session restoration is not implemented.
The device ID is stable during the current process only.

Search uses the real HTTPS client from #1263, not external UI automation,
and only presents actual returned metadata. Up to 25 rows per result group
are shown in the first version. Direct audio handoff, queue, cover display
and durable credential lifecycle remain open. No installer/version change.
Real access depends on an authorized Music app registration; CI has no
real credentials and cannot establish successful provider login.
