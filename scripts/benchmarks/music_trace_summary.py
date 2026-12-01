"""Bounded streaming summaries; never join CPU counters across processes."""
from __future__ import annotations

MIB = 1024 * 1024
MAX_INSTANCES = 4096


class TraceStats:
    def __init__(self, required, logical_cpus, forbidden=()):
        if logical_cpus < 1:
            raise ValueError("invalid CPU count")
        self.required = set(required)
        self.forbidden = set(forbidden)
        if self.required & self.forbidden:
            raise ValueError("conflicting roles")
        self.logical_cpus = logical_cpus
        self.instances = {}
        self.rounds = 0
        self.concurrent_rounds = 0
        self.forbidden_rounds = 0

    def add_round(self, rows):
        keys = set()
        roles = set()
        for row in rows:
            key = (row["role"], row["pid"], row["created_ticks"])
            if key in keys:
                raise ValueError("duplicate process in sample round")
            keys.add(key)
            roles.add(row["role"])
            current = self.instances.get(key)
            if current is None:
                if len(self.instances) >= MAX_INSTANCES:
                    raise ValueError("process instance budget exhausted")
                self.instances[key] = {
                    "first": dict(row), "last": dict(row), "samples": 1,
                    "private_peak": row["private_bytes"],
                    "working_peak": row["peak_working_set_bytes"],
                    "handles_peak": row["handles"],
                }
                continue
            last = current["last"]
            if row["elapsed_ms"] <= last["elapsed_ms"] or row["cpu_ms"] < last["cpu_ms"]:
                raise ValueError("non-monotonic process counters")
            current["last"] = dict(row)
            current["samples"] += 1
            for field, metric in (("private_peak", "private_bytes"),
                                  ("working_peak", "peak_working_set_bytes"),
                                  ("handles_peak", "handles")):
                current[field] = max(current[field], row[metric])
        self.rounds += 1
        self.concurrent_rounds += int(self.required <= roles)
        self.forbidden_rounds += int(bool(self.forbidden & roles))

    def report(self):
        results = []
        for (role, pid, created), value in sorted(self.instances.items()):
            first, last = value["first"], value["last"]
            wall = last["elapsed_ms"] - first["elapsed_ms"]
            cpu = last["cpu_ms"] - first["cpu_ms"]
            one_core = round(100 * cpu / wall, 3) if wall > 0 else None
            results.append({
                "role": role, "pid": pid, "created_ticks": created,
                "samples": value["samples"], "observed_ms": wall,
                "cpu_ms_delta": cpu if wall > 0 else None,
                "cpu_percent_one_core": one_core,
                "cpu_percent_logical_machine": round(one_core / self.logical_cpus, 3)
                if one_core is not None else None,
                "private_mib_first": round(first["private_bytes"] / MIB, 3),
                "private_mib_last": round(last["private_bytes"] / MIB, 3),
                "private_mib_sampled_peak": round(value["private_peak"] / MIB, 3),
                "working_set_mib_os_peak": round(value["working_peak"] / MIB, 3),
                "handles_first": first["handles"], "handles_last": last["handles"],
                "handles_sampled_peak": value["handles_peak"],
            })
        return {
            "rounds": self.rounds,
            "required_roles": sorted(self.required),
            "concurrent_required_role_rounds": self.concurrent_rounds,
            "required_roles_observed_together": self.concurrent_rounds >= 2,
            "forbidden_roles": sorted(self.forbidden),
            "forbidden_role_rounds": self.forbidden_rounds,
            "scenario_roles_match": self.concurrent_rounds >= 2 and self.forbidden_rounds == 0,
            "instances": results,
        }
