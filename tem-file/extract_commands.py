"""Phase 2 mechanical move: slice the 17 Tauri commands out of
src-tauri/src/lib.rs into src-tauri/src/commands/*.rs (byte-exact bodies
+ hand-authored import headers), and rewrite lib.rs minus the moved block.

Slicing is marker-based (doc-comment anchors), not line-number-based, with
asserts that fail loudly on any mismatch. No logic is altered.
Run from the repo root:  python tem-file/extract_commands.py
"""

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LIB = ROOT / "src-tauri" / "src" / "lib.rs"
CMDS = ROOT / "src-tauri" / "src" / "commands"


def find_unique(lines, marker):
    hits = [i for i, ln in enumerate(lines) if marker in ln]
    assert len(hits) == 1, f"marker {marker!r}: expected 1 hit, got {len(hits)}"
    return hits[0]


def Bounds(src, start_marker, end_marker):
    s = find_unique(src, start_marker)
    e = find_unique(src, end_marker)
    assert s < e, f"bad range {start_marker!r} -> {end_marker!r}"
    return s, e


def clean(block_lines):
    while block_lines and block_lines[-1].strip() == "":
        block_lines.pop()
    return block_lines


def make_file(name, header, parts):
    body = []
    for i, part in enumerate(parts):
        if i:
            body.append("")
        body.extend(part)
    text = header.rstrip("\n") + "\n" + "\n".join(body).rstrip("\n") + "\n"
    (CMDS / name).write_text(text, encoding="utf-8")
    return text


def main():
    src = LIB.read_text(encoding="utf-8").splitlines()
    assert src.count("#[tauri::command]") == 17, "expected 17 command attributes"

    # (filename, header, [(start_marker, end_marker)], [expected fn names])
    plan = [
        ("settings.rs",
         "use std::sync::Arc;\n"
         "use tauri::State;\n"
         "use crate::AppState;\n"
         "use crate::hotkey::{parse_combo, set_combo, set_mode, HotkeyMode};\n"
         "use crate::settings::{DictationSettings, OverlayPosition};\n"
         "use crate::startup;\n",
         [("/// Returns the current persisted settings",
            "/// Aggregated readiness snapshot")],
         ["fn get_settings", "fn save_settings", "fn save_overlay_position"]),
        ("status.rs",
         "use std::sync::Arc;\n"
         "use serde::Serialize;\n"
         "use tauri::State;\n"
         "use crate::AppState;\n"
         "use crate::LastError;\n"
         "use crate::whisper;\n"
         "use crate::whisper::find_whisper_cli_path;\n",
         [          ("/// Aggregated readiness snapshot",
            "/// Most recent daemon failure for the dashboard"),
          ("/// Most recent daemon failure for the dashboard",
            "/// Utterance history, newest first")],
         ["pub struct HealthSnapshot", "fn get_health", "fn get_last_error"]),
        ("history.rs",
         "use crate::history;\n"
         "use crate::history::HistoryEntry;\n",
         [("/// Utterance history, newest first",
            "/// Copies text to the OS clipboard")],
         ["fn list_history", "fn clear_history"]),
        ("system.rs",
         "use cpal::traits::{DeviceTrait, HostTrait};\n"
         "use tauri::AppHandle;\n",
         [("/// Lists cpal input devices",
            "/// Lists allow-listed Whisper models"),
          ("/// Copies text to the OS clipboard",
            "/// Result of a dashboard test dictation"),
          ("/// Quits the daemon from the Settings window",
            "/// Enforces single-instance")],
         ["fn get_devices", "fn copy_text", "fn quit_app"]),
        ("models.rs",
         "use std::io::Write;\n"
         "use futures_util::StreamExt;\n"
         "use tauri::Emitter;\n"
         "use crate::whisper;\n",
         [("/// Lists allow-listed Whisper models",
            "/// Downloads a Whisper model from HF"),
          ("/// Downloads a Whisper model from HF",
            "/// Returns whether a key is stored")],
         ["fn list_whisper_models", "fn download_whisper_model"]),
        ("keys.rs",
         "use std::sync::Arc;\n"
         "use tauri::{Emitter, State};\n"
         "use crate::AppState;\n"
         "use crate::whisper;\n",
         [("/// Returns whether a key is stored",
            "/// Stores or deletes an API key"),
          ("/// Stores or deletes an API key",
            "/// Probes the provider with a tiny silent WAV"),
          ("/// Probes the provider with a tiny silent WAV",
            "/// Quits the daemon from the Settings window")],
         ["fn get_api_key_status", "fn set_api_key", "fn test_whisper_key"]),
        ("dictation.rs",
         "use std::sync::{\n"
         "    Arc,\n"
         "    atomic::{AtomicBool, Ordering},\n"
         "};\n"
         "use std::time::{Duration, Instant};\n"
         "use serde::Serialize;\n"
         "use tauri::State;\n"
         "use crate::AppState;\n"
         "use crate::audio::capture_until_stopped;\n"
         "use crate::whisper;\n",
         [("/// Result of a dashboard test dictation",
            "/// Records ~3s on the configured mic"),
          ("/// Records ~3s on the configured mic",
            "/// Transcribes an audio file from disk")],
         ["pub struct TestDictationResult", "fn test_dictation"]),
        ("workspace.rs",
         "use std::sync::Arc;\n"
         "use tauri::{Emitter, State};\n"
         "use crate::AppState;\n"
         "use crate::now_unix_ms;\n"
         "use crate::audio_decode;\n"
         "use crate::history;\n"
         "use crate::history::HistoryEntry;\n"
         "use crate::whisper;\n"
         "use crate::workspace;\n"
         "use crate::workspace::{FileTranscriptionResult, TranscribeProgress};\n",
         [("/// Transcribes an audio file from disk",
            "/// Lists cpal input devices")],
         ["fn transcribe_audio_file"]),
    ]

    CMDS.mkdir(exist_ok=True)
    moved_attrs = 0
    for name, header, ranges, expected in plan:
        parts = []
        for sm, em in ranges:
            s, e = Bounds(src, sm, em)
            parts.append(clean(src[s:e]))
        text = make_file(name, header, parts)
        for fn_sig in expected:
            assert fn_sig in text, f"{name}: missing {fn_sig!r}"
        moved_attrs += text.count("#[tauri::command]")
        print(f"wrote {name}: {len(text.splitlines())} lines")
    assert moved_attrs == 17, f"moved {moved_attrs} attributes, expected 17"

    # Rewrite lib.rs minus the commands banner block.
    banner = find_unique(src, "Tauri commands — spec §7")
    # banner line is inside a // ─── comment block; back up to its first // line
    while banner > 0 and src[banner - 1].lstrip().startswith("//"):
        banner -= 1
    keep = find_unique(src, "Enforces single-instance")
    while src[keep - 1].strip() == "":
        keep -= 1
    head = src[:banner]
    while head and head[-1].strip() == "":
        head.pop()
    assert head[-1] == "}", f"unexpected head end: {head[-1]!r}"
    new_lib = head + [""] + src[keep:]
    LIB.write_text("\n".join(new_lib) + "\n", encoding="utf-8")
    print(f"lib.rs: {len(src)} -> {len(new_lib)} lines "
          f"(removed {len(src) - len(new_lib)})")
    print("OK: 17 commands moved, lib.rs rewritten")


if __name__ == "__main__":
    sys.exit(main())
