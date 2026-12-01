import unittest
from music_trace_summary import MIB, TraceStats


def row(role, pid, created, elapsed, cpu, memory=10, handles=8):
    return {"role": role, "pid": pid, "created_ticks": created,
            "elapsed_ms": elapsed, "cpu_ms": cpu,
            "private_bytes": memory * MIB, "working_set_bytes": memory * MIB,
            "peak_working_set_bytes": (memory + 2) * MIB, "handles": handles}


class TraceTests(unittest.TestCase):
    def test_cpu_units_and_distinct_restarted_instances(self):
        stats = TraceStats({"host", "music"}, 8)
        stats.add_round([row("host", 1, 100, 100, 0), row("music", 2, 200, 100, 30)])
        stats.add_round([row("host", 1, 100, 1100, 1000), row("music", 2, 200, 1100, 130, 12, 9)])
        stats.add_round([row("host", 1, 100, 2100, 2000), row("music", 2, 300, 2100, 5)])
        report = stats.report()
        self.assertTrue(report["required_roles_observed_together"])
        host, old, new = report["instances"]
        self.assertEqual(host["cpu_percent_one_core"], 100)
        self.assertEqual(host["cpu_percent_logical_machine"], 12.5)
        self.assertEqual(old["cpu_percent_one_core"], 10)
        self.assertEqual(old["private_mib_sampled_peak"], 12)
        self.assertEqual(old["handles_sampled_peak"], 9)
        self.assertIsNone(new["cpu_ms_delta"])

    def test_roles_must_overlap_and_counters_must_not_regress(self):
        stats = TraceStats({"music", "speech"}, 4)
        stats.add_round([row("music", 2, 200, 0, 100)])
        stats.add_round([row("speech", 3, 300, 1000, 1000)])
        self.assertFalse(stats.report()["required_roles_observed_together"])
        with self.assertRaises(ValueError):
            stats.add_round([row("music", 2, 200, 2000, 99)])
        duplicate = row("music", 2, 200, 3000, 200)
        with self.assertRaises(ValueError):
            stats.add_round([duplicate, duplicate])

    def test_baseline_and_speech_only_cannot_hide_other_load(self):
        stats = TraceStats({"host", "speech"}, 8, {"music"})
        stats.add_round([row("host", 1, 100, 0, 0), row("speech", 2, 200, 0, 10)])
        stats.add_round([row("host", 1, 100, 1000, 100),
                         row("speech", 2, 200, 1000, 500),
                         row("music", 3, 300, 1000, 10)])
        report = stats.report()
        self.assertTrue(report["required_roles_observed_together"])
        self.assertEqual(report["forbidden_role_rounds"], 1)
        self.assertFalse(report["scenario_roles_match"])
        with self.assertRaises(ValueError):
            TraceStats({"host"}, 8, {"host"})

if __name__ == "__main__":
    unittest.main()
