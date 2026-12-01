# MUSIC-08c — shared host/helper contract (protocol v5; v1–v4 historical)

Architecture: one signed NSIS, Win7-compatible main EXE without static WinRT imports, PDF sidecar, and a separately built modern Windows music helper. Launch the helper only after an explicit music action and a supported-OS check. No localhost listener, public named pipe, credential transfer, or automatic fallback to another session. Host/helper communication uses inherited stdin/stdout pipes, with a separate bounded diagnostic channel. The helper is an ordinary user process, not a service or elevation path.

## Stages and acceptance

1. 08c: move the existing portable media types/selection checks into akula-music; preserve the WASAPI crate's public facade. Define bounded versioned request/reply framing. Test round trips, limits, UTF-8, partial frames, direction and unknown tags. No new dependencies, workflows or installed feature changes.
2. 08d: actual helper executable with existing WinRT owner and one command in flight. Enforce strictly increasing nonzero request IDs, exact listing/selection revision, explicit host confirmation before commands, no retry, clean EOF. Test service on a fake backend and real subprocess, including stale, malformed, incompatible-version and truncated input. Never transmit account, path or audio data.
3. 08e: host-side transport uses only the portable crate; reuse UI model and worker token contract. Resolve one exact absolute, installer-owned helper location; validate release-bound executable digest and version; never search PATH or invoke shell. Reject reparse/path substitutions per existing custody contract. No helper on unsupported OS, no launch at startup or idle. No WinRT linkage in signed main EXE.
4. 08f: bounded queues, asynchronous pipe I/O, deadlines, cancellation, process ownership and reaping. Use private inherited pipes and restricted handle inheritance. Use a Windows kill-on-close Job Object (or equivalent audited lifecycle); prove parent kill, child hang/crash, blocked I/O, restart and no orphan processes. Never auto-replay an uncertain media command. Test memory and idle CPU.
5. 08g: adapt the existing signed release staging/manifest and NSIS install/update/uninstall from two EXEs to three, without relaxing legacy Win7 PE checks on the host/PDF binaries. Explicitly audit helper as modern-only; bind exact three hashes to signed package provenance, check installer-installed bytes, refuse missing/unexpected/tampered files and ensure previous release upgrade preserves vault/settings. No arbitrary additional sidecars or protected video-bundle enablement.
6. 08h: actual clean Win7 SP1 start without loading the helper; Win10 1809+ and Win11 installed GUI and helper lifecycle; owner-signed candidate verification; real official Yandex session selected explicitly by user. Signed publication remains a separate approved operation. Do not claim internal streaming, rendered audio, cross-device history, or Yandex account access from GSMTC control.

## Wire contract

Header: ASCII AKM5, one byte direction (1=request, 2=reply), nonzero little-endian u64 request ID, little-endian u32 payload length (1..135168). Length checked before allocation; strict UTF-8 and 512 Unicode scalar values / 2048 bytes per string; at most 64 session names; known fixed tags/booleans/capability bits; no trailing bytes. Clean EOF only before a new frame; truncation fails. One reply matches one request; successful List and Select use the request ID as revision. Framing is not authentication or authorization: service/host enforcement belongs in 08d/08e. A malformed stream is fatal; do not resynchronize or retry. Process supervision and read/write deadlines are not provided by the codec.

Run the existing required Application music lane and Windows music contracts. No release or native runtime change in 08c.

## MUSIC-08d — helper service contract

The existing protocol is not yet a published compatibility surface. Add Hello (request tag 6), Ready (reply tag 9), Confirm (request tag 5) and Confirmed (reply tag 8). Hello must be first and unique. Ready confirms the wire version, not native playback availability. WinRT is lazily opened only by the first List, after a valid handshake. Backend opening failure is terminal. Strictly increasing IDs, one serial request/reply, explicit confirmation of the exact selected revision; clear on relist, reselection, stale/failed command or native error. A rejected command is reported once, never replayed; a broken output pipe is terminal even if the command may already have executed. Reuse the same Actor and native ownership lease as the existing thread adapter. The new Windows binary originally accepted only --stdio-v1; now accepts only --stdio-v5; fixed stderr diagnostics, no secrets. Eight portable service tests and three real Windows subprocess tests cover the handshake, no backend access before List, approval/revision, replay, failure/EOF and malformed inputs. The subprocess tests deliberately never open a real media session. Host-side private handle inheritance, executable verification, resource/time limits, actual WinRT operation in the child, shutdown and NSIS delivery remain gated by 08e–08h.

## MUSIC-08e1 — portable host-side client

The host protocol client uses the dependency-free akula-music crate only; no WinRT or OS process APIs. It requires Hello/Ready before any request, monotonically increasing IDs, exact reply ID and response type, and one synchronous exchange on a background owner. Opaque revisions include a process-local connection owner; selecting, relisting or any stale/failed command revokes approval. The client sends Confirm only through its explicit confirmation API, and rejects unconfirmed controls locally. Changed source identity invalidates selection. Native failure, EOF, malformed or mismatched reply, and partial write/flush are terminal; never replay an uncertain command. Contract errors permit a fresh explicit List. Ten portable client tests and a real Windows helper handshake/EOF test are included. This is not a complete host integration: no launch, signed path/hash, OS guard, UI switch, hard deadline or process supervisor yet. Existing installed music preview and parallel MUSIC-09 work remain unchanged.

## MUSIC-08f3b2b / modern Windows beta candidate

The existing modern Windows NSIS candidate builds the helper first, embeds its
size and SHA-256 in the host via build-time environment inputs, and packages
one additional fixed executable. No runtime environment or sibling digest
manifest is trusted. The candidate launches only on explicit Music opening,
using the existing OS gate, pinned-image handoff, private pipes and job-owned
supervisor. It fails closed if a bound helper cannot start; unbound developer
preview builds retain their previous native adapter. A process-local admission
lease fences overlapping launch/cleanup. Existing SQLite and controller
behavior is reused. Installed smoke checks the bound bytes, observes the exact
child and its exit on host close, and verifies helper removal. Provenance records
helper and PDF hashes alongside the main binary and installer. The shared
legacy two-EXE config and signed Win7 workflow are unchanged. This candidate
is not signed or published; complete production inheritance/namespace custody,
static WinRT exclusion, real OS/version and Yandex operation still need proof.

## MUSIC-11d1 — reported media-item timing

Protocol v2 adds two signed little-endian 100-ns media-item timestamps immediately before the existing capability mask in Selected and Status replies. `(0,0)` means unavailable; valid intervals have `0 <= start < end < i64::MAX`. Malformed intervals and old v1 magic are rejected. The helper is launched with `--stdio-v2` and host/helper remain bound by the existing build digest. StartTime and EndTime are independently reported by GSMTC, not MinSeekTime/MaxSeekTime. The host displays elapsed/duration only if position is inside the reported interval; otherwise it explicitly shows unknown duration. Seeking still uses the separate legal seek window and current native validation. No database changes, provider API, artwork bytes or PCM measurement. Real clients may omit timing; live acceptance remains outstanding.

Microsoft timeline documentation: https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessiontimelineproperties

## MUSIC-11d2 — optional album artwork

IPC v3 appends width/height (u16 LE) and tightly packed straight-alpha RGBA bytes after the two media-item timestamps and before the capability mask. `(0,0)` is the only absent marker. Both edges are 1–128; at most 65,536 pixel bytes; existing 132 KiB frame limit unchanged. The helper uses only the explicitly selected session's thumbnail, rejects source streams above 4 MiB and source edges above 2048 pixels, preserves aspect ratio, and bounds the three optional asynchronous steps to a shared 400 ms budget with best-effort cancellation. The same label tuple is cached for 30 seconds, including absent artwork; clear the cache on relisting/reselection and never carry a previous tuple into the next reply. Identical metadata may temporarily retain earlier artwork; no provider identity is inferred. Synchronous WinRT/codec calls are still protected by the existing process deadline rather than a hard per-call cancellation guarantee. No host decoding, history writes, URL, credentials, cache files or added crates. Both EXEs must agree on v3. Real artwork retrieval and installed UI acceptance are not implied by synthetic codec tests.

## Protocol v4 — extended playback modes

Selected and Status include one mode byte after playback state, before timestamps: shuffle bits 0–1 (0 unknown, 1 off, 2 on, 3 invalid), repeat bits 2–3 (0 unknown, 1 off, 2 track, 3 list), capabilities bits 4–5, high bits reserved. Control tags 5–9 set absolute shuffle off/on or repeat off/track/list. The existing selection, consent, request correlation, no-replay, bounded payload and installed digest binding remain unchanged. Reject AKM3 in both directions. No release version or installer component change.

## Protocol v5 — independent audio-session mixer

Command tag 7 and reply tag 10 carry the mixer subprotocol. Bounded listing (64 rows), optional PID and status, strict level 0–100 and boolean mute; request IDs remain globally increasing across media and mixer actions. A list or selection uses the matching request revision. Mixer consent and revisions are independent from media. Helper resolves exact endpoint and session-instance identity before native read/write. Mixer unavailable revokes only mixer authorization; malformed transport remains terminal. No repeat after lost write reply. AKM4 peers and old stdio launch arguments are rejected. The same process, supervisor, deadlines and signed image binding are retained.
