# MUSIC-04d2 — local Media Foundation decode

Non-shipping Windows lab. Existing Windows dependency version and lock are
unchanged; enable its existing Media Foundation feature. Dedicated MTA
decoder owner balances COM and MFStartup/MFShutdown; no calls on UI/output
thread. Open explicitly selected absolute disk files through MFCreateFile
and MFCreateSourceReaderFromByteStream, not a URL. Reject UNC/device paths,
alternate streams, nonfiles and unsupported extensions. Initial allowlist
WAV/MP3/M4A/AAC/FLAC/WMA is not a codec support matrix; native support varies.
Trusted local files only: path checks are not a sandbox or proof against
mapped drives, filesystem races or malicious native codecs.

Negotiate PCM16 mono/stereo at native sample rate; verify actual format.
ReadSample at most once per step, refuse unexpected flags/type changes.
Differentiate no progress, pending decoded data and end of source, including
a final sample returned with EOF. Do not equate no sample with EOF.
A failed native operation poisons the decoder, no fabricated audio.

GetTotalLength is checked before contiguous conversion; at most 256 KiB
accepted decoded PCM payload. Native codec internal allocations and time
are not bounded by this Rust limit. Lock/copy/Unlock with explicit LE
conversion and frame alignment. DecodedBlock preallocates once; no new
sample while a suffix is pending, one partial feed per call, exact format
and ticket matching. Maximum owned PCM payload across this block/ring/
packet is 4 MiB + 256 KiB + 64 KiB, excluding native allocations.
Same-session pause retag only; actual source seek, threaded bounded handoff,
scheduler, device acceptance and SQLite integration are still required.

Six portable tests plus one Windows path test and a Windows WAV decode
witness (no audio endpoint needed). Existing CI runs portable tests and
cross-checks Windows targets. Actual WAV/MP3/AAC/FLAC decode is unverified
until native execution. No new dependencies, workflows or installed feature.

References: [Source Reader](https://learn.microsoft.com/en-us/windows/win32/medfound/processing-media-data-with-the-source-reader),
[ReadSample flags](https://learn.microsoft.com/en-us/windows/win32/api/mfreadwrite/ne-mfreadwrite-mf_source_reader_flag),
[MFCreateFile](https://microsoft.github.io/windows-docs-rs/doc/windows/Win32/Media/MediaFoundation/fn.MFCreateFile.html),
[MFCreateSourceReaderFromByteStream](https://microsoft.github.io/windows-docs-rs/doc/windows/Win32/Media/MediaFoundation/fn.MFCreateSourceReaderFromByteStream.html).
