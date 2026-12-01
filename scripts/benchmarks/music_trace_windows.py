"""Read-only process discovery and metrics for the explicit Akula host."""
from __future__ import annotations

import ctypes as c
from ctypes import wintypes as w
import ntpath
from contextlib import contextmanager
import native_windows_memory_pilot as pilot

PROCESS_NAMES = {"akula-music.exe": "music", "whisper-cli.exe": "speech",
                 "ffmpeg.exe": "media", "ffprobe.exe": "media"}
MAX_CHILDREN = 16


class Entry(c.Structure):
    _fields_ = [("size", w.DWORD), ("usage", w.DWORD), ("pid", w.DWORD),
                ("heap", c.c_size_t), ("module", w.DWORD), ("threads", w.DWORD),
                ("parent", w.DWORD), ("priority", w.LONG), ("flags", w.DWORD),
                ("image", w.WCHAR * 260)]


kernel = pilot.kernel
snapshot = kernel.CreateToolhelp32Snapshot
snapshot.argtypes = [w.DWORD, w.DWORD]
snapshot.restype = w.HANDLE
first = kernel.Process32FirstW
first.argtypes = [w.HANDLE, c.POINTER(Entry)]
first.restype = w.BOOL
next_entry = kernel.Process32NextW
next_entry.argtypes = first.argtypes
next_entry.restype = w.BOOL
image_path = kernel.QueryFullProcessImageNameW
image_path.argtypes = [w.HANDLE, w.DWORD, w.LPWSTR, c.POINTER(w.DWORD)]
image_path.restype = w.BOOL
wait = kernel.WaitForSingleObject
wait.argtypes = [w.HANDLE, w.DWORD]
wait.restype = w.DWORD


def children(host_pid):
    handle = snapshot(2, 0)
    if not handle or handle == c.c_void_p(-1).value:
        raise c.WinError(c.get_last_error())
    rows = []
    try:
        entry = Entry(size=c.sizeof(Entry))
        ok = first(handle, c.byref(entry))
        while ok:
            name = entry.image.lower()
            if entry.parent == host_pid and name in PROCESS_NAMES:
                rows.append((entry.pid, name, PROCESS_NAMES[name]))
                if len(rows) > MAX_CHILDREN:
                    raise RuntimeError("known child process budget exceeded")
            entry.size = c.sizeof(Entry)
            ok = next_entry(handle, c.byref(entry))
        if c.get_last_error() != 18:
            raise c.WinError(c.get_last_error())
    finally:
        pilot.close_handle(handle)
    return rows


@contextmanager
def process(pid):
    # Query, read counters, synchronize. No write, injection or termination rights.
    handle = pilot.open_process(0x00100000 | 0x0400 | 0x0010, False, pid)
    if not handle:
        raise c.WinError(c.get_last_error())
    try:
        yield handle
    finally:
        pilot.close_handle(handle)


def path(handle):
    buf = c.create_unicode_buffer(32768)
    length = w.DWORD(len(buf))
    if not image_path(handle, 0, buf, c.byref(length)):
        raise c.WinError(c.get_last_error())
    return ntpath.normcase(ntpath.normpath(buf.value))


def live(handle):
    state = wait(handle, 0)
    if state == 258:
        return True
    if state == 0:
        return False
    raise c.WinError(c.get_last_error())


def sample(pid, handle):
    # Retain this exact handle during the shared PSAPI sample; an exited
    # child is a missing sample, never a zero CPU/RAM reading.
    if not live(handle):
        raise RuntimeError("process exited before sample")
    values = pilot.sample(pid)
    if not live(handle):
        raise RuntimeError("process exited during sample")
    return values


def read_children(host_pid, host_path, host_created, elapsed):
    rows, missed = [], 0
    for pid, name, role in children(host_pid):
        try:
            with process(pid) as handle:
                actual = path(handle)
                if ntpath.basename(actual) != name:
                    missed += 1
                    continue
                if role == "music" and actual != ntpath.join(ntpath.dirname(host_path), name):
                    missed += 1
                    continue
                values = sample(pid, handle)
                if values["created_ticks"] < host_created:
                    missed += 1
                    continue
                rows.append({"role": role, "pid": pid, "elapsed_ms": elapsed(), **values})
        except (OSError, RuntimeError):
            # Child may finish one short recognition segment during collection.
            # Do not silently attribute its last counters to a replacement.
            missed += 1
    return rows, missed
