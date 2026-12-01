# MUSIC-17b — live resource trace on the owner's Windows machine

Use the existing PSAPI sampling implementation to measure the already-running
installed Akula host and its direct music/recognition children. The trace
does not start, terminate, control or authenticate any player. It reads no
track titles, account identifiers, notes, command lines or media paths.
Process paths are inspected in memory for classification and never exported.
An explicit Akula host PID is required; the music image must be its sibling.
Known speech/media executable names are classification hints, not a new
signature or toolkit validation. The app's normal admission remains in force.

Find the PID of akula-app.exe in Task Manager. Run from repository root
with the standard Python 3 interpreter and a new output directory per trace:

```powershell
python scripts/benchmarks/native_windows_music_trace.py --host-pid 1234 --scenario baseline --seconds 60 --out music-baseline
python scripts/benchmarks/native_windows_music_trace.py --host-pid 1234 --scenario music_playback --seconds 60 --out music-playback
python scripts/benchmarks/native_windows_music_trace.py --host-pid 1234 --scenario speech_only --speech-mode balanced --seconds 60 --out speech-only
python scripts/benchmarks/native_windows_music_trace.py --host-pid 1234 --scenario speech_and_music --speech-mode balanced --seconds 60 --out speech-and-music
```

Replace 1234 with the real PID. Before each trace prepare the corresponding
state in Akula and the official Yandex player. Use the same video, model,
speech profile, output device and playback settings for comparison. Add
music_idle and repeat with quiet/fast if needed. The current speech CPU
profiles are Quiet/Balanced/Fast, with a hard maximum of eight threads
in core/src/background_jobs/speech/resources.rs. Do not treat 16 as an
available thread setting.

Each trace writes samples.csv and results.json; no overwrite. A process
is grouped by role, PID and creation ticks. CPU is reported relative to
one logical CPU and the logical machine, not a guessed percentage from
working-set size. Private bytes are private commit, not exclusive RAM.
OS peak working set and sampled private peak are distinct. Short-lived
or inaccessible child samples are counted as missed, never filled with
zero. Separate child instances have separate CPU deltas. A single
sample has no CPU-rate estimate. Require at least two rounds with all
expected roles observed together to claim overlap. Baseline/music-only/speech-only
traces also reject observed processes belonging to the other workload; this is not proof
of correct playback or completed ASR. A host exit or identity change
terminates the capture, with incomplete results retained.

For live functional acceptance, verify track changes, seeks, repeat,
shuffle, volume and collection actions against the official player;
test pause/cancel and recording history while recognition is active.
Capture before/after reconnect separately if investigating long-term
growth, and verify child cleanup in Task Manager after closing Akula.
No numeric ceiling is proposed by this instrument. It is not shipped
in the installer or invoked automatically. Actual live traces still
need to be collected on Windows.
