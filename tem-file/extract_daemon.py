"""Phase 3 mechanical move: slice the daemon loop out of src-tauri/src/lib.rs
into src-tauri/src/daemon.rs (byte-exact bodies + hand-authored import header),
and rewrite lib.rs minus the moved ranges.

Moves: STATUS_EVENT/VOLUME_EVENT consts, set_last_error, run_daemon
(as pub(crate)). Slicing is marker-based with asserts that fail loudly.
Run from the repo root:  python tem-file/extract_daemon.py
"""

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LIB = ROOT / "src-tauri" / "src" / "lib.rs"
DAEMON = ROOT / "src-tauri" / "src" / "daemon.rs"

HEADER = """\
use std::io;
use std::sync::{
    Arc, mpsc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use anyhow::Result;
use tauri::{AppHandle, Emitter, WebviewWindow};
use tauri::menu::MenuItem;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};
use crate::AppState;
use crate::LastError;
use crate::now_unix_ms;
use crate::audio::capture_until_stopped;
use crate::hotkey::{parse_combo, start_hotkey, HotkeyEvent, HotkeyMode};
use crate::paste::inject_text;
use crate::whisper;
use crate::history;
use crate::history::HistoryEntry;
"""


def find_unique(lines, marker):
    hits = [i for i, ln in enumerate(lines) if marker in ln]
    assert len(hits) == 1, f"marker {marker!r}: expected 1 hit, got {len(hits)}"
    return hits[0]


def Bounds(src, start_marker, end_marker):
    s = find_unique(src, start_marker)
    e = find_unique(src, end_marker)
    assert s < e, f"bad range {start_marker!r} -> {end_marker!r}"
    return s, e


def clean(block):
    while block and block[-1].strip() == "":
        block.pop()
    return block


def main():
    src = LIB.read_text(encoding="utf-8").splitlines()

    ranges = [
        ("Tauri event emitted to the frontend", "Tauri shell"),
        ("best-effort; never fails the caller", "The daemon: hotkey hook"),
        ("The daemon: hotkey hook", "Enforces single-instance"),
    ]
    parts = []
    for sm, em in ranges:
        s, e = Bounds(src, sm, em)
        parts.append(clean(src[s:e]))

    body = []
    for i, part in enumerate(parts):
        if i:
            body.append("")
        body.extend(part)
    text = HEADER.rstrip("\n") + "\n" + "\n".join(body).rstrip("\n") + "\n"
    assert "fn run_daemon" in text and "fn set_last_error" in text
    assert "STATUS_EVENT" in text and "VOLUME_EVENT" in text
    text = text.replace("fn run_daemon(", "pub(crate) fn run_daemon(", 1)
    assert "pub(crate) fn run_daemon(" in text
    DAEMON.write_text(text, encoding="utf-8")
    print(f"wrote daemon.rs: {len(text.splitlines())} lines")

    # Rewrite lib.rs minus the moved ranges (drop intervals, keep rest).
    drop = sorted((Bounds(src, sm, em) for sm, em in ranges))
    kept = []
    prev = 0
    for s, e in drop:
        kept.extend(src[prev:s])
        prev = e
    kept.extend(src[prev:])
    while kept and kept[-1].strip() == "":
        kept.pop()
    kept.append("")
    # Collapse runs of blank lines introduced at junctions to a single blank.
    out = []
    for ln in kept:
        if ln.strip() == "" and out and out[-1].strip() == "":
            continue
        out.append(ln)
    LIB.write_text("\n".join(out), encoding="utf-8")
    print(f"lib.rs: {len(src)} -> {len(out)} lines "
          f"(removed {len(src) - len(out)})")
    print("OK")


if __name__ == "__main__":
    sys.exit(main())
