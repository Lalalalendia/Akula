# MUSIC-YA-02e — one-track native playback

The native catalog selects an actual returned track, resolves authorized raw
MP3, transfers the complete bounded audio file into an ephemeral cache and
hands that path to the release-bound music helper. The same image identity,
Windows Job Object, private pipes and single admission lease are reused.
The original AKM5 external-control route stays compatible; the AKD1 preface
selects direct playback using DirectPlayer, Media Foundation and WASAPI.

One owner and one track. Pause/resume, bounded relative seek, stop, actual
confirmed-output position and terminal cleanup. The cached MP3 is not added
to a library and the helper is stopped before the file pin is released.
Closing the catalog cancels network/child ownership. Separate OAuth and
audio-signing configuration is stored in the OS vault, keyed to the same
registered client ID. No foreign credentials, alternative client identity,
new dependency, release or workflow. Full transfer precedes playback:
progressive startup, queue, background playback and listening-history
integration remain open. Real login, authorized stream access and physical
output require end-to-end acceptance; fixture tests are not that evidence.

Session persistence: the refresh token (not the access token) is stored in
Windows Credential Manager, bound to the configured OAuth application ID.
Opening the native catalog attempts a refresh only if a saved grant exists;
interactive device login still requires a user action. A missing/invalid or
foreign grant never triggers an automatic consent flow. Transient errors
preserve the stored grant; a definitively invalid grant is removed. Refresh
rotation is saved before account verification, and the account is displayed
only after account/status succeeds. Sign-out tries local deletion and remote
revocation separately; failure to remove local credentials is reported.
A separate local-only remove action works without a network or app config.
Tests use synthetic credential targets, never real account secrets. The
device identifier is process-local; persistent device ID is still open.

Queue: selecting a track creates a bounded ordered queue from that result
through the remaining 25 visible results. Unavailable, duplicate and
unknown-duration tracks are excluded. The standalone Player reducer owns
selection; one admitted helper owns actual audio. Next/previous operate
on the same queue; previous restarts the current track after four seconds
or when there is no previous track. Automatic transition requires a joined
natural end, and an outstanding stop takes priority over navigation. The
queue stops at its end. No speculative advance after errors or stop.
The next-five preview is local. Repeat/shuffle, playlist/wave sources,
prefetch and background playback remain open. No new dependency.

MUSIC-YA-02h: start a single background transfer of the next queue ID when
confirmed playing position is within 45 seconds of the current track's end.
The task shares the client/session for its lifetime and only prepares an
ephemeral pinned MP3 (64 MiB limit). It never creates an audio helper.
Take the matching preparation once on transition; cancel and join on a
mismatch, stop, sign-out or owner shutdown. A matching denial/error is
reported rather than silently retried. Expired authorization prevents reuse.
At most two MP3s (current and next, 128 MiB total file-data limit), no new
registry dependencies. Stop intent survives a racing natural end. A slow
transfer may still delay the next track; HTTP cancellation is cooperative,
not instantaneous. This is not progressive startup or gapless playback.

MUSIC-YA-02i: repeat off/one/all and shuffle are native queue modes. Manual
next bypasses single-track repeat, natural joined completion honors it;
queue repeat wraps to the first track. Shuffle permutes only unplayed rows
and disabling it restores their original relative order, preserving current
and visited entries. The status/command request carries the current natural
next ID; obsolete transfers are cancelled without starting a second one.
Single-track repeat reuses the already prepared file after joined completion
when the same track is selected and authorization is still valid. No extra
helper, registry dependency, or persistent audio cache. Modes reset with a
new search queue; playlist/wave parity and live provider acceptance remain open.
