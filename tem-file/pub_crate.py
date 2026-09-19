"""Phase 2 fixups: make moved commands pub(crate) (generate_handler paths
require in-crate visibility, including macro-generated items) and add the
missed `Instant` import to commands/workspace.rs. Exact-string replacements
only; fails loudly if patterns are absent."""

from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CMDS = ROOT / "src-tauri" / "src" / "commands"

SYNC = "#[tauri::command]\nfn "
SYNC_PUB = "#[tauri::command]\npub(crate) fn "
ASYNC = "#[tauri::command]\nasync fn "
ASYNC_PUB = "#[tauri::command]\npub(crate) async fn "

total = 0
for path in sorted(CMDS.glob("*.rs")):
    if path.name == "mod.rs":
        continue
    text = path.read_text(encoding="utf-8")
    n_sync, n_async = text.count(SYNC), text.count(ASYNC)
    assert n_sync + n_async > 0, f"{path.name}: no command fns found"
    text = text.replace(SYNC, SYNC_PUB).replace(ASYNC, ASYNC_PUB)
    path.write_text(text, encoding="utf-8")
    total += n_sync + n_async
    print(f"{path.name}: {n_sync} sync + {n_async} async -> pub(crate)")
assert total == 17, f"expected 17 fns, got {total}"

ws = CMDS / "workspace.rs"
text = ws.read_text(encoding="utf-8")
anchor = "use std::sync::Arc;\n"
assert anchor in text and "use std::time::Instant;" not in text
ws.write_text(text.replace(anchor, anchor + "use std::time::Instant;\n", 1),
              encoding="utf-8")
print("workspace.rs: added Instant import")
print("OK")
