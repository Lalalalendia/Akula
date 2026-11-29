# Akula — Windows music compatibility witness

This is an experimental unsigned executable, not an installer or a release
of Akula. It is built from the PR checkout with the locked Rust dependencies.
The package includes `yandex_client_probe.exe`, `SHA256SUMS.txt` and
`BUILD.txt` (source commit, PR head, target and SHA-256). No Rust installation
is needed. No credentials or media streams are read by this diagnostic.
It uses Windows system media controls for an already signed-in player.

## Manual test

Windows 10 version 1809+ or Windows 11, x64. Keep the official player open.
Extract the ZIP to an ordinary user-owned directory.

1. Optionally compare `Get-FileHash .\yandex_client_probe.exe -Algorithm SHA256`
   with SHA256SUMS.txt. The hash identifies the build, not a publisher signature.
2. Open the official Yandex Music desktop application or web player
   https://music.yandex.ru/ and start a track. Authenticate only there.
3. In PowerShell from the extracted directory, run:
   `.\yandex_client_probe.exe`.
4. Enter `list`, then `select INDEX`. Check the title, artist and app ID.
   If a browser session is ambiguous, do not control it.
5. Enter `pause`, `status`, `play`, `next`, `previous`, and
   `seek 15000` only if the corresponding capability is advertised.
   Verify the result in the actual player. Accepted is not audio evidence.
6. Close the selected player. A later `status` or control must fail, not
   silently switch to another application. Enter `quit` to exit.
   If a native call hangs, Ctrl+C terminates the diagnostic process.

Report Windows version, desktop/web player, list/selection visibility,
supported and observed command results, and behavior after closing the
player. Do not send access tokens, account credentials or private track
history. A runner startup test of `--help` does not exercise a live account,
real audio endpoint, or GSMTC session identity.

The existing Main PR gate requires the separate Windows music job only for
the existing music scope. Linux and Windows cross-checks are retained.
The Windows job executes media-control contracts and real SQLite/history
contracts on a hosted Windows machine, builds the x64 example with static
CRT, checks the PE architecture and launches --help before uploading a
14-day artifact. This is not a permanent distribution or signed release.
No new workflows or registry dependency versions. The actual Windows
Yandex witness remains manual; physical audio/decoder witnesses are not
substituted by these tests.
