#!/usr/bin/env python3
"""Finite PE import screen; not Windows 7 execution or complete API compatibility."""
import argparse
import hashlib
import json
from pathlib import Path

WINRT = set("""
RoInitialize RoUninitialize RoGetActivationFactory RoActivateInstance
RoRegisterActivationFactories RoRevokeActivationFactories RoGetAgileReference
RoOriginateError RoOriginateErrorW RoTransformError GetRestrictedErrorInfo
SetRestrictedErrorInfo WindowsCreateString WindowsCreateStringReference
WindowsDeleteString WindowsDuplicateString WindowsGetStringRawBuffer
WindowsGetStringLen WindowsIsStringEmpty WindowsCompareStringOrdinal
""".lower().split())
COM = {"CoCreateFreeThreadedMarshaler", "CoTaskMemFree"}


def modern(imports):
    found = []
    for dll, symbols in imports.items():
        name = dll.lower()
        if name.startswith(("api-ms-win-core-winrt-", "windows.media.")):
            found.append(name)
        found.extend(f"{name}!{symbol}" for symbol in symbols if symbol.lower() in WINRT)
    return sorted(set(found))


def check(report, path):
    with path.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    if report.get("binary_sha256", "").lower() != digest:
        raise ValueError(f"{path.name}: audited SHA-256 differs")
    if report.get("binary_bytes") != path.stat().st_size or report.get("runtime_tested") is not False:
        raise ValueError(f"{path.name}: invalid audit size or runtime claim")
    imports = report.get("imports")
    if not isinstance(imports, dict) or not imports or not all(
        isinstance(k, str) and isinstance(v, list) and all(isinstance(s, str) for s in v)
        for k, v in imports.items()
    ):
        raise ValueError("Missing or malformed import map")
    count = sum(map(len, imports.values()))
    if not count or report.get("imported_function_count") != count:
        raise ValueError("Empty or inconsistent imports")
    if report.get("external_crt_imported_dlls") != []:
        raise ValueError("External CRT dependency or missing evidence")
    return imports


def validate(host, helper, host_path, helper_path):
    h = check(host, host_path)
    m = check(helper, helper_path)
    forbidden = modern(h)
    if forbidden:
        raise ValueError("Host has known WinRT imports: " + ", ".join(forbidden))
    if host.get("known_post_win7_imports") != []:
        raise ValueError("Host has known post-Win7 imports or missing evidence")
    if "combase.dll" in h:
        if len(h["combase.dll"]) != 2 or set(h["combase.dll"]) != COM:
            raise ValueError("Unapproved COMBASE imports in host")
        com = "requires_existing_exact_two_export_remap"
    elif COM.issubset(set(h.get("ole32.dll", []))):
        com = "already_ole32"
    else:
        raise ValueError("Missing established Win7 COM evidence")
    modern_helper = modern(m)
    if not modern_helper:
        raise ValueError("Helper has no recognized modern WinRT import evidence")
    return {
        "host_sha256": host["binary_sha256"].lower(),
        "helper_sha256": helper["binary_sha256"].lower(),
        "host_bytes": host["binary_bytes"], "helper_bytes": helper["binary_bytes"],
        "host_known_winrt_imports": [], "host_known_post_win7_imports": [],
        "host_com_layout": com, "helper_known_winrt_imports": modern_helper,
        "win7_runtime_tested": False, "production_release": False,
    }


def main():
    p = argparse.ArgumentParser()
    for arg in ("host", "helper", "host-audit", "helper-audit", "out"):
        p.add_argument("--" + arg, type=Path, required=True)
    a = p.parse_args()
    evidence = validate(json.loads(a.host_audit.read_text(encoding="utf-8-sig")),
                        json.loads(a.helper_audit.read_text(encoding="utf-8-sig")),
                        a.host, a.helper)
    a.out.write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
    print("AKULA_WIN7_MUSIC_PE_BOUNDARY_PASS static_screen_only=1 win7_runtime_tested=0")


if __name__ == "__main__":
    main()
