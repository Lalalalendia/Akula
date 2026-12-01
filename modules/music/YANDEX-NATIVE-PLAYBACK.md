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
