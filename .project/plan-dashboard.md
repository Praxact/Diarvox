---
goal: Dictation dashboard page (status/health, recent errors, quick actions; then local history)
version: 1.0
date_created: 2026-09-12
owner: transcribe
status: 'Planned'
tags: [feature]
---

# Introduction

![Status: Planned](https://img.shields.io/badge/status-Planned-blue)

Add a Dashboard page to the Settings window sidebar that answers "will my next hold actually work?" at a glance (provider, model, mic, key, CLI, hotkey), surfaces the most recent failure instead of failing silently, and offers quick actions (test dictation, jump to Models). Phase 2 adds on-disk utterance history with retention cap plus usage stats. No changes to the capture/transcribe/paste hot path behavior.

## 1. User Stories

| USR | User Story | Related Phase(s) | Completed | Date |
|-----|------------|------------------|-----------|------|
| USR-001 | As a user, I want one screen showing provider, model, mic, key, CLI, and hotkey status, so that I know dictation will work before I press the hotkey | Phase 1 | ⏳ | |
| USR-002 | As a user, I want the most recent error shown with its message, so that failures stop being silent | Phase 1 | ⏳ | |
| USR-003 | As a user, I want a test-dictation button (record 3s, show transcript, no paste), so that I can verify the pipeline safely | Phase 1 | ⏳ | |
| USR-004 | As a user, I want recent utterances with copy/re-paste, so that I can recover lost pastes | Phase 2 | ⏳ | |
| USR-005 | As a user, I want per-day counts, avg latency, and cloud minutes, so that I can watch cloud STT spend | Phase 2 | ⏳ | |

## 2. Requirements & Constraints

- **REQ-001**: Dashboard is read-mostly; it never blocks, slows, or alters the dictation hot path (capture → transcribe → paste).
- **REQ-002**: No new npm dependencies and no new Rust crates (reuse `Card`, `Badge`, `Button`, `Table`-style divs, existing Tauri commands).
- **REQ-003**: History (Phase 2) is local-only JSON next to `settings.json`, capped at 100 entries with auto-prune, plus a Clear-all button.
- **REQ-004**: All new Tauri commands return `Result<T, String>` and are registered in `generate_handler!`.
- **REQ-005**: State access uses the exact managed type `State<'_, Arc<AppState>>` (see prior `state not managed` bug).
- **SEC-001**: API keys are never returned, logged, or embedded in history entries (presence booleans only).
- **SEC-002**: History file contains transcripts (user data); document local-only posture in the page (one-line note) and never transmit it.
- **CON-001**: Windows 10/11 only; 8GB RAM machine — history list renders capped, no virtualization library needed at 100 rows.
- **CON-002**: Settings window is 900px wide; dashboard content must fit without horizontal scroll (`min-w-0`, `overflow-x-hidden` pattern).
- **GUD-001**: Follow existing page pattern: `src/ui/src/pages/<name>.tsx` controlled via `settings` + `onUpdate`, composed in `src/ui/src/layout.tsx` route switch with `titleFor` entry.
- **GUD-002**: Follow existing command pattern in `src/main.rs`: `#[tauri::command]`, `Result<_, String>` errors, `parking_lot::Mutex` state.
- **PAT-001**: Status/health values reuse existing commands where possible (`get_settings`, `list_whisper_models`, `get_api_key_status`, `get_devices`); one new `get_health` command aggregates the rest.

## 3. Implementation Steps

### Implementation Phase 1

- **GOAL-001**: Dashboard page showing live readiness, last error, and quick actions — Addresses USR-001, USR-002, USR-003
- **Depends on:** None
- **Blocked if:** Working tree is not clean (`git status --porcelain` must be empty before starting)

#### Context Requirements

Before starting this phase, read and understand:

- `src/main.rs` — `AppState` struct, `run_daemon` Start/Stop branches, `save_settings` command, `generate_handler!` list, `STATUS_EVENT` emit pattern
- `src/settings.rs` — `DictationSettings` fields and `load`/`save`
- `src/audio.rs` — `capture_until_stopped(stop, mic_device_id, on_level)` signature and stop-flag semantics
- `src/whisper.rs` — `provider_for(&provider, &model_file)` and `WhisperProvider::transcribe` signature
- `src/ui/src/layout.tsx` — route state, `titleFor`, page switch, `handleSave`/`update` patterns
- `src/ui/src/components/shared/app-sidebar.tsx` — nav item pattern (icon + route)
- `src/ui/src/lib/tauri.ts` — `invoke` wrappers, `isTauri` guard, `DictationSettings` types

#### Tasks

| Task | Description | Acceptance Criteria | Completed | Date |
|------|-------------|---------------------|-----------|------|
| TASK-001 | Add `last_error: parking_lot::Mutex<Option<LastError>>` to `AppState` in `src/main.rs`, with `struct LastError { message: String, at_unix_ms: i64 }` (both `Serialize`+`Clone`); init to `None` where `AppState` is constructed | `cargo check` passes | ⏳ | |
| TASK-002 | In `run_daemon` Stop branch (`src/main.rs`), set `last_error` on each early-`continue` failure path (capture failed, transcribe failed, empty transcript) with the same message sent to `eprintln!`; clear it (`None`) after a successful paste | Failure leaves a message; success clears it | ⏳ | |
| TASK-003 | Add `#[tauri::command] fn get_health(state: State<'_, Arc<AppState>>) -> HealthSnapshot` in `src/main.rs` returning `{ provider, model, model_downloaded, mic, key_present, cli_present, hotkey, hotkey_mode }` computed from settings + `get_api_key` + `find_whisper_cli_path` + `find_whisper_model_path_for_file`; register in `generate_handler!` | `invoke('get_health')` returns all fields in debug exe | ⏳ | |
| TASK-004 | Add `#[tauri::command] fn get_last_error(state: State<'_, Arc<AppState>>) -> Option<LastError>` in `src/main.rs`; register in `generate_handler!` | Returns `None` fresh, message after a forced failure | ⏳ | |
| TASK-005 | Add `#[tauri::command] async fn test_dictation() -> Result<TestDictationResult, String>` in `src/main.rs`: spawn 3s timed capture on the default mic (`capture_until_stopped` with a stop flag flipped by a 3s sleeper thread, `on_level` no-op), transcribe via current settings' `provider_for`, return `{ transcript, latency_ms }` WITHOUT paste, overlay, or tray changes | 3s utterance returns its own transcript; nothing is pasted | ⏳ | |
| TASK-006 | Create `src/ui/src/pages/dashboard.tsx`: controlled page fetching `get_health` + `get_last_error` on mount and on window focus; sections Readiness (badge grid), Last error (message or "None — all clear"), Quick actions (Test dictation with result display, buttons navigating to `/models`, `/general`) | Page renders in browser dev with fallbacks and in exe with live data | ⏳ | |
| TASK-007 | Wire page into shell: nav item in `app-sidebar.tsx` (LayoutDashboard icon), `titleFor` case, route switch case, default-route fallback unchanged in `src/ui/src/layout.tsx` | Sidebar shows Dashboard; navigation works; no existing route regresses | ⏳ | |

#### Commands to Run

```bash
cargo test
npm --prefix src/ui run build
cargo build
```

#### Phase 1 Testing

| Test | Description | Pass | Date |
|------|-------------|------|------|
| TEST-001 | `cargo test` — full suite still green after AppState/commands change | ⏳ | |
| TEST-002 | Debug exe: Dashboard shows provider/model/mic/key/cli/hotkey matching terminal startup log | ⏳ | |
| TEST-003 | Debug exe: force a failure (e.g., hold hotkey with mic unplugged), Dashboard Last error shows its message | ⏳ | |
| TEST-004 | Debug exe: Test dictation returns transcript, pastes nothing, tray/overlay untouched | ⏳ | |

#### Phase 1 Verification Checklist

- [ ] All TASK items in this phase marked ✅
- [ ] All TEST items in this phase passed
- [ ] Commands ran successfully with no errors
- [ ] No linting/type errors introduced
- [ ] No regressions in existing tests
- [ ] Plan file updated with completion dates

#### Phase 1 Rollback

If verification fails:

1. Revert changes: `git checkout -- src/main.rs src/ui/src/pages/dashboard.tsx src/ui/src/layout.tsx src/ui/src/components/shared/app-sidebar.tsx`
2. No data migration involved (in-memory only)
3. Document failure reason in plan file under Risks & Assumptions
4. Do NOT proceed to next phase until root cause is resolved

---

### Implementation Phase 2

- **GOAL-002**: Local utterance history with retention cap, copy/re-paste, and usage stats — Addresses USR-004, USR-005
- **Depends on:** Phase 1 (TASK-001 pattern for state, TASK-006 page pattern)
- **Blocked if:** Phase 1 verification checklist is incomplete

#### Context Requirements

Before starting this phase, read and understand:

- `src/settings.rs` — `path()` pattern for `%APPDATA%\LocalDictation` file layout; mirror for `history.json`
- `src/main.rs` — paste-success point in Stop branch (history write goes immediately after, best-effort)
- Phase 1 output: `src/ui/src/pages/dashboard.tsx` sections (history renders as new sections)
- Related spec: `.project/settings.md` (legacy settings reference, API key handling)

#### Tasks

| Task | Description | Acceptance Criteria | Completed | Date |
|------|-------------|---------------------|-----------|------|
| TASK-008 | Create `src/history.rs`: `HistoryEntry { at_unix_ms, provider, model, audio_secs_f32, latency_ms_u64, chars_usize, transcript, ok }`, `load()`/`append(entry)` with cap 100 (drop oldest) + atomic tmp-swap write mirroring `settings.save()`; all I/O errors swallowed to `eprintln!` (never fail the paste) | Unit test: append 105 entries keeps newest 100 | ⏳ | |
| TASK-009 | In `run_daemon` Stop branch, after successful paste call `history::append` (best-effort, ignore result); on transcribe failure append with `ok: false` and empty transcript | History file grows by one row per utterance, never breaks dictation | ⏳ | |
| TASK-010 | Add `#[tauri::command] fn list_history() -> Vec<HistoryEntry>` (newest first) and `fn clear_history() -> Result<(), String>` in `src/main.rs`; register both in `generate_handler!` | Round-trip works in debug exe | ⏳ | |
| TASK-011 | Extend `dashboard.tsx`: History section (time, provider/model, latency, transcript truncated, Copy + Re-paste via existing paste path invoke or clipboard write), Stats row (today count, avg latency, cloud minutes = sum audio_secs/60 for non-local), Clear-all button with confirm | All actions work; stats match file contents | ⏳ | |

#### Commands to Run

```bash
cargo test
npm --prefix src/ui run build
cargo build
```

#### Phase 2 Testing

| Test | Description | Pass | Date |
|------|-------------|------|------|
| TEST-005 | `cargo test history::` — cap/prune unit tests green | ⏳ | |
| TEST-006 | Debug exe: dictate 2 utterances → history shows both newest-first with correct provider/model | ⏳ | |
| TEST-007 | Debug exe: Copy and Re-paste put the transcript at the cursor | ⏳ | |
| TEST-008 | Debug exe: Clear-all empties list and file; stats reset | ⏳ | |
| TEST-009 | Kill exe mid-utterance (taskkill) → restart fine, `history.json` uncorrupted (atomic swap) | ⏳ | |

#### Phase 2 Verification Checklist

- [ ] All TASK items in this phase marked ✅
- [ ] All TEST items in this phase passed
- [ ] Commands ran successfully with no errors
- [ ] No linting/type errors introduced
- [ ] No regressions in existing tests
- [ ] Plan file updated with completion dates

#### Phase 2 Rollback

If verification fails:

1. Revert changes: `git checkout -- src/history.rs src/main.rs src/ui/src/pages/dashboard.tsx`
2. Delete `%APPDATA%\LocalDictation\history.json` if corrupt (regenerates empty)
3. Document failure reason in plan file under Risks & Assumptions
4. Do NOT proceed to release until root cause is resolved

## 4. Alternatives

- **ALT-001**: Tray-menu status entries instead of a page — rejected: tray menus fit 2–3 lines, not readiness grids, errors, or history.
- **ALT-002**: Phase 2 with SQLite (`rusqlite`) instead of JSON — rejected: 100-row cap needs no queries; JSON mirrors `settings.json` and adds zero crates.
- **ALT-003**: History including audio clips — rejected: disk growth unbounded, privacy surface larger, transcripts suffice for recovery.
- **ALT-004**: Charts library for stats — rejected: three computed numbers need no dependency.

## 5. Dependencies

- **DEP-001**: Existing commands `get_settings`, `list_whisper_models`, `get_api_key_status`, `get_devices` (read-only reuse, no changes).
- **DEP-002**: Tauri v2 `invoke`/`listen`/`emit`, `parking_lot::Mutex`, `serde_json` (all already in tree).
- **DEP-003**: shadcn `Card`/`Badge`/`Button`/`Switch`/`Input` present in `src/ui/src/components/ui/`; `LayoutDashboard` icon from installed `lucide-react`.
- **DEP-004**: `cpal` + `provider_for` for TASK-005 (reuse, no audio pipeline changes).

## 6. Files

- **FILE-001**: `src/main.rs` — `LastError`, `get_health`, `get_last_error`, `test_dictation`, `list_history`, `clear_history`, hook points in Stop branch
- **FILE-002**: `src/history.rs` — NEW (Phase 2): entry type, capped append, atomic write, unit tests
- **FILE-003**: `src/settings.rs` — reference only (file layout pattern, no changes expected)
- **FILE-004**: `src/ui/src/pages/dashboard.tsx` — NEW: page shell + Phase 1 sections + Phase 2 sections
- **FILE-005**: `src/ui/src/layout.tsx` — route, title, switch case (both phases)
- **FILE-006**: `src/ui/src/components/shared/app-sidebar.tsx` — nav item (Phase 1)
- **FILE-007**: `src/ui/src/lib/tauri.ts` — typed `invoke` wrappers for new commands (both phases)

## 7. Risks & Assumptions

- **RISK-001**: `test_dictation` holds the mic for 3s; if user holds the hotkey simultaneously, `cpal` device contention may fail one capture — acceptable (test reports the error string), document in page hint.
- **RISK-002**: History transcripts on shared machines are readable by local users — accepted as local-app norm; mitigated by Clear-all + 100-row cap; no encryption (would need key management, out of scope).
- **RISK-003**: Scope creep into charts/sync/streaks — explicitly out (see ALT-004); dashboard must stay a 3-second confidence check.
- **ASSUMPTION-001**: Single-instance daemon holds exclusive settings/history write ownership; no concurrent-writer handling beyond atomic tmp-swap.
- **ASSUMPTION-002**: `State<'_, Arc<AppState>>` is the correct managed-type pattern for all new commands (established by prior fix).

## 8. Related Specifications / Further Reading

- `.project/settings.md` — legacy monolith reference (settings shape, API key card, provider model lists)
- `.project/plan-whisper-provider.md` — provider trait, keychain helpers, cloud allow-lists
- `.project/plan-whisper-model-selection.md` — model inventory + download commands
- Tauri v2 commands reference: https://v2.tauri.app/develop/calling-rust/

## 9. Progress Update Instructions

After completing each phase, the AI agent MUST:

1. **Update task table:** Mark completed tasks with ✅ and add the date
2. **Update test table:** Mark passed tests with ✅ or failed tests with ❌ and document the reason
3. **Update user stories table:** Mark related user stories as complete if all their tasks are done
4. **Update front matter:** Set `last_updated` to current date (YYYY-MM-DD)
5. **Update status badge:** Change to `Completed` only when ALL phases are done
6. **Log failures:** If any task or test fails, add a note under Risks & Assumptions with:
   - Failed item identifier (TASK-XXX or TEST-XXX)
   - Error message or symptom
   - Root cause (if known)
   - Next action (retry, rollback, or escalate)

**Do NOT proceed to the next phase until the current phase's verification checklist is complete.**
