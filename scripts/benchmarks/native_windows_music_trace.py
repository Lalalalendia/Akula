#!/usr/bin/env python3
"""Measure an already-running Akula, its music helper and local speech children.

Read-only. No playback actions, process launches, credential reads or kills.
"""
from __future__ import annotations

import argparse
import csv
import json
import os
from pathlib import Path
import time
from music_trace_summary import TraceStats

SCENARIOS = {
    "baseline": {"host"},
    "music_idle": {"host", "music"},
    "music_playback": {"host", "music"},
    "speech_only": {"host", "speech"},
    "speech_and_music": {"host", "music", "speech"},
}
FORBIDDEN = {
    "baseline": {"music", "speech", "media"},
    "music_idle": {"speech", "media"},
    "music_playback": {"speech", "media"},
    "speech_only": {"music"},
    "speech_and_music": set(),
}
FIELDS = ["round", "elapsed_ms", "role", "pid", "created_ticks", "cpu_ms",
          "private_bytes", "working_set_bytes", "peak_working_set_bytes", "handles"]


def bounded(low, high):
    def convert(value):
        number = int(value)
        if not low <= number <= high:
            raise argparse.ArgumentTypeError(f"expected {low}..{high}")
        return number
    return convert


def run(args):
    if os.name != "nt":
        raise RuntimeError("requires Windows")
    import music_trace_windows as native
    import ntpath

    logical_cpus = os.cpu_count() or 1
    stats = TraceStats(SCENARIOS[args.scenario], logical_cpus, FORBIDDEN[args.scenario])
    args.out.mkdir(parents=True, exist_ok=False)
    started = time.monotonic()
    elapsed = lambda: int((time.monotonic() - started) * 1000)
    missed = 0
    complete = False
    try:
        with native.process(args.host_pid) as host, (args.out / "samples.csv").open(
                "x", encoding="utf-8", newline="") as stream:
            host_path = native.path(host)
            if ntpath.basename(host_path) != "akula-app.exe":
                raise RuntimeError("host PID is not akula-app.exe")
            identity = native.sample(args.host_pid, host)["created_ticks"]
            writer = csv.DictWriter(stream, FIELDS)
            writer.writeheader()
            while elapsed() < args.seconds * 1000:
                round_start = elapsed()
                values = native.sample(args.host_pid, host)
                if values["created_ticks"] != identity:
                    raise RuntimeError("host process identity changed")
                rows = [{"role": "host", "pid": args.host_pid,
                         "elapsed_ms": elapsed(), **values}]
                child_rows, skipped = native.read_children(args.host_pid, host_path, identity, elapsed)
                missed += skipped
                rows.extend(child_rows)
                stats.add_round(rows)
                writer.writerows({"round": stats.rounds, **row} for row in rows)
                stream.flush()
                remaining = args.interval_ms - (elapsed() - round_start)
                if remaining > 0:
                    time.sleep(min(remaining, max(0, args.seconds * 1000 - elapsed())) / 1000)
            if not native.live(host):
                raise RuntimeError("host exited before trace completion")
            complete = True
    finally:
        report = {"scenario": args.scenario, "speech_mode": args.speech_mode,
                  "requested_seconds": args.seconds, "elapsed_ms": elapsed(),
                  "interval_ms": args.interval_ms, "logical_cpus": logical_cpus,
                  "capture_complete": complete, "missed_child_samples": missed,
                  **stats.report()}
        (args.out / "results.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(json.dumps(report, indent=2))
    if not report["scenario_roles_match"]:
        raise RuntimeError("expected roles missing or unexpected concurrent workload observed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host-pid", type=bounded(1, 2**32-1), required=True)
    parser.add_argument("--scenario", choices=SCENARIOS, required=True)
    parser.add_argument("--speech-mode", choices=("quiet", "balanced", "fast"))
    parser.add_argument("--seconds", type=bounded(5, 3600), default=60)
    parser.add_argument("--interval-ms", type=bounded(250, 5000), default=1000)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if (args.speech_mode is not None) != ("speech" in SCENARIOS[args.scenario]):
        parser.error("--speech-mode is required only for speech scenarios")
    run(args)


if __name__ == "__main__":
    main()
