#!/usr/bin/env python3
"""Synthetic reports test the classifier, not executable compatibility."""
import hashlib
from pathlib import Path
import runpy
import tempfile
import unittest

validate = runpy.run_path(str(Path(__file__).with_name("akula-win7-music-boundary.py")))["validate"]


class BoundaryTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.host = Path(tmp.name) / "host.exe"
        self.helper = Path(tmp.name) / "helper.exe"
        self.host.write_bytes(b"fixture host")
        self.helper.write_bytes(b"fixture helper")
        self.h = self.report(self.host, {"ole32.dll": ["CoTaskMemFree", "CoCreateFreeThreadedMarshaler"]})
        self.m = self.report(self.helper, {"combase.dll": ["RoGetActivationFactory"]})

    def report(self, path, imports):
        return {"binary_sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
                "binary_bytes": path.stat().st_size, "runtime_tested": False,
                "imports": imports, "imported_function_count": sum(map(len, imports.values())),
                "known_post_win7_imports": [], "external_crt_imported_dlls": []}

    def check(self):
        return validate(self.h, self.m, self.host, self.helper)

    def test_exact_pair(self):
        report = self.check()
        self.assertEqual(report["host_known_winrt_imports"], [])
        self.assertFalse(report["win7_runtime_tested"])
        self.assertFalse(report["production_release"])

    def test_host_winrt_symbol_or_dll_refused(self):
        for imports in [{"ole32.dll": ["RoInitialize"]},
                        {"api-ms-win-core-winrt-l1-1-0.dll": ["OrdinalFixture"]}]:
            self.h = self.report(self.host, imports)
            with self.assertRaisesRegex(ValueError, "Host has known WinRT"):
                self.check()

    def test_exact_legacy_com_remap_only(self):
        self.h = self.report(self.host, {"combase.dll": ["CoTaskMemFree", "CoCreateFreeThreadedMarshaler"]})
        self.assertEqual(self.check()["host_com_layout"], "requires_existing_exact_two_export_remap")
        self.h = self.report(self.host, {"combase.dll": ["CoTaskMemFree", "CoCreateFreeThreadedMarshaler", "Other"]})
        with self.assertRaisesRegex(ValueError, "Unapproved COMBASE"):
            self.check()

    def test_mismatched_hash_or_size_refused(self):
        self.helper.write_bytes(b"tampered")
        with self.assertRaisesRegex(ValueError, "SHA-256 differs"):
            self.check()
        self.helper.write_bytes(b"fixture helper")
        self.m["binary_bytes"] += 1
        with self.assertRaisesRegex(ValueError, "invalid audit size"):
            self.check()

    def test_missing_evidence_and_crt_refused(self):
        self.h["known_post_win7_imports"] = [{"symbol": "WaitOnAddress"}]
        with self.assertRaisesRegex(ValueError, "post-Win7"):
            self.check()
        self.h["known_post_win7_imports"] = []
        self.m["external_crt_imported_dlls"] = ["ucrtbase.dll"]
        with self.assertRaisesRegex(ValueError, "External CRT"):
            self.check()

    def test_missing_modern_helper_witness_refused(self):
        self.m = self.report(self.helper, {"kernel32.dll": ["CreateFileW"]})
        with self.assertRaisesRegex(ValueError, "no recognized modern"):
            self.check()


if __name__ == "__main__":
    unittest.main()
