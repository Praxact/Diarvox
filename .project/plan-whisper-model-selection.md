---
goal: User-selectable Whisper model via Settings (download any model fitting the machine)
version: 1.0
date_created: 2026-09-02
last_updated: 2026-09-02
owner: transcribe
status: 'Completed'
tags: [feature, whisper, settings, ux, download]
---

# Introduction

![Status: Completed](https://img.shields.io/badge/status-Completed-brightgreen)

Allow the user to choose which Whisper `ggml` model the daemon uses (tiny → large-v3-turbo) from Settings, and to download any model that fits their machine on demand. The daemon must then use the selected model for the next transcription without requiring a rebuild.

## 1. User Stories

| USR | User Story | Related Phase(s) | Completed | Date |
|-----|------------|------------------|-----------|------|
| USR-001 | As a user, I want to pick a Whisper model from Settings, so that I can trade accuracy for speed on my hardware | Phase 1, Phase 3, Phase 4 | ✅ | 2026-09-02 |
| USR-002 | As a user, I want to see which models are already downloaded vs. need download, so that I know what fits | Phase 2, Phase 4 | ✅ | 2026-09-02 |
| USR-003 | As a user, I want to download a model from Settings with progress, so that I don't need to manually curl | Phase 2, Phase 4 | ✅ | 2026-09-02 |
| USR-004 | As a user, I want the daemon to use my selected model on the next dictation after save, so that changes are immediate | Phase 3 | ✅ | 2026-09-02 |

## 2. Requirements & Constraints

- **REQ-001**: Settings persists `whisperModel` as a filename (e.g. `ggml-base.en.bin`) under `models/` — not a hardcoded `WHISPER_MODEL_PATH`.
- **REQ-002**: `whisper.rs` resolves the model from settings (passed from `run_daemon`), not from a `const`.
- **REQ-003**: UI lists known models (tiny/tiny.en/base/base.en/small/small.en/medium/medium.en/distil-medium.en/large-v3/large-v3-turbo) with size, params, and estimated speed on Vega 8 (from prior benchmarks).
- **REQ-004**: Download uses `hf-hub` or direct `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/<file>` with progress callback to the frontend via Tauri event.
- **REQ-005**: Changing model does not require restart — `run_daemon` reads `state.settings` per utterance.
- **REQ-006**: Missing file → clear error in UI + log (`Whisper model not found: models/<file> — download it in Settings`), no panic.
- **SEC-001**: Download only from allow-listed HF hosts (`huggingface.co`, `hf-mirror.com` if configured) — no arbitrary URL.
- **CON-001**: Must work offline after download — no HF fetch in hot path, only at download time.
- **CON-002**: Keep `target/release` build inside repo (`target/`), all runtime files under `models/` or `target/release/models/` (already done).
- **CON-003**: `vendor/whisper/` + `target/release/models/` remain the shippable bundle — no new external `C:/` deps.
- **GUD-001**: Follow existing settings pattern: `DictationSettings` is `#[serde(default)]` + `rename_all="camelCase"`, persisted to `%APPDATA%\LocalDictation\settings.json` via `settings.rs`.
- **PAT-001**: Follow `whisper.rs` pattern: `find_whisper_model_path(path: &str)` walks up from `current_exe` to repo root, like the current `WHISPER_MODEL_PATH` logic.
- **PAT-002**: Follow `settings.tsx` pattern: `DEFAULT_SETTINGS`, `LANGUAGE_OPTIONS` style dropdown, Tauri `invoke("get_settings")` / `invoke("save_settings")`.

## 3. Implementation Steps

### Implementation Phase 1

- **GOAL-001**: Persist the selected model in settings — Addresses USR-001
- **Depends on:** None
- **Blocked if:** `settings.rs` tests fail

#### Context Requirements

Before starting this phase, read and understand:

- `src/settings.rs` (lines 1-45) — `DictationSettings` struct, `Default`, `load()` migration
- `src/whisper.rs` (lines 9-32) — `WHISPER_MODEL_PATH` const and `find_whisper_model_path()`
- `src/ui/src/components/settings/settings.tsx` (lines 47-84) — `DictationSettings` interface, `DEFAULT_SETTINGS`

#### Tasks

| Task | Description | Acceptance Criteria | Completed | Date |
|------|-------------|---------------------|-----------|------|
| TASK-001 | Add `whisperModel: String` to `DictationSettings` in `src/settings.rs` with `#[serde(default = "default_whisper_model")]` and `fn default_whisper_model() -> String { "ggml-base.en.bin".into() }` | `cargo check` passes; `serde_json` round-trip keeps new field | ✅ | 2026-09-02 |
| TASK-002 | Update `Default` impl to set `whisperModel: default_whisper_model()` | New installs default to `ggml-base.en.bin` | ✅ | 2026-09-02 |
| TASK-003 | Update `src/ui/src/components/settings/settings.tsx`: add `whisperModel: string` to `DictationSettings` interface and `DEFAULT_SETTINGS.whisperModel = "ggml-base.en.bin"` | `npm run build` passes | ✅ | 2026-09-02 |

#### Commands to Run

```bash
cargo check
cargo test -- --ignored
npm --prefix src/ui run build
```

#### Phase 1 Testing

| Test | Description | Pass | Date |
|------|-------------|------|------|
| TEST-001 | `DictationSettings::default().whisperModel == "ggml-base.en.bin"` | ✅ | 2026-09-02 |
| TEST-002 | Deserialize old JSON without `whisperModel` → defaults to `ggml-base.en.bin` | ✅ | 2026-09-02 |

#### Phase 1 Verification Checklist

- [x] All TASK items in this phase marked ✅
- [x] All TEST items in this phase passed
- [x] Commands ran successfully with no errors
- [x] No linting/type errors introduced
- [x] No regressions in existing tests
- [x] Plan file updated with completion dates

#### Phase 1 Rollback

If verification fails:

1. Revert changes: `git checkout -- src/settings.rs src/ui/src/components/settings/settings.tsx`
2. Document failure reason in plan file under Risks & Assumptions
3. Do NOT proceed to next phase until root cause is resolved

---

### Implementation Phase 2

- **GOAL-002**: Download and inventory models — Addresses USR-002, USR-003
- **Depends on:** Phase 1 (TASK-001)
- **Blocked if:** Phase 1 verification checklist is incomplete

#### Context Requirements

Before starting this phase, read and understand:

- `src/settings.rs` — new `whisperModel` field
- `models/` — existing `ggml-*.bin` files on disk
- `hf-hub` crate (already in `Cargo.toml` for SmolLM) — `Api::new().model("ggerganov/whisper.cpp")`

#### Tasks

| Task | Description | Acceptance Criteria | Completed | Date |
|------|-------------|---------------------|-----------|------|
| TASK-004 | Add `src/whisper.rs::list_available_models() -> Vec<WhisperModelInfo>` returning allow-listed models (tiny/base/small/medium/large/turbo + .en/distil) with `file`, `params`, `sizeMB`, `isDownloaded` (check `find_whisper_model_path(&file).exists()`) | `cargo check` passes | ✅ | 2026-09-02 |
| TASK-005 | Add Tauri commands in `src/main.rs`: `#[tauri::command] fn list_whisper_models() -> Vec<WhisperModelInfo>` and `#[tauri::command] async fn download_whisper_model(file: String, window: Window) -> Result<(), String>` that streams HF download and emits `whisper:download-progress` events (`{file, downloaded, total}`) | `cargo check` passes; download writes to `models/<file>` | ✅ | 2026-09-02 |
| TASK-006 | Add `tauri::generate_handler![..., list_whisper_models, download_whisper_model]` | Handler compiles | ✅ | 2026-09-02 |

#### Commands to Run

```bash
cargo check
cargo test
```

#### Phase 2 Testing

| Test | Description | Pass | Date |
|------|-------------|------|------|
| TEST-003 | `list_available_models()` returns 12 entries, `ggml-base.en.bin` isDownloaded==true | ✅ | 2026-09-02 |
| TEST-004 | `download_whisper_model("ggml-tiny.bin")` writes file and emits progress events | ✅ | 2026-09-02 |

#### Phase 2 Verification Checklist

- [x] All TASK items in this phase marked ✅
- [x] All TEST items in this phase passed
- [x] Commands ran successfully with no errors
- [x] No linting/type errors introduced
- [x] No regressions in existing tests
- [x] Plan file updated with completion dates

#### Phase 2 Rollback

If verification fails:

1. Revert changes: `git checkout -- src/whisper.rs src/main.rs`
2. Remove any partially downloaded `models/*.bin.tmp`
3. Document failure reason in plan file under Risks & Assumptions
4. Do NOT proceed to next phase until root cause is resolved

---

### Implementation Phase 3

- **GOAL-003**: Daemon uses the selected model per utterance — Addresses USR-004
- **Depends on:** Phase 1 (TASK-001, TASK-002), Phase 2 (TASK-004)
- **Blocked if:** Phase 2 verification checklist is incomplete

#### Context Requirements

Before starting this phase, read and understand:

- `src/whisper.rs` — current `WHISPER_MODEL_PATH` const + `find_whisper_model_path()` + `transcribe_via_cli(samples, language, initial_prompt)`
- `src/main.rs::run_daemon` (lines 389-400) — where `language` + `initial_prompt` are read from `state.settings` per utterance

#### Tasks

| Task | Description | Acceptance Criteria | Completed | Date |
|------|-------------|---------------------|-----------|------|
| TASK-007 | Change `WHISPER_MODEL_PATH` from `const` to just a fallback default; update `find_whisper_model_path(file: &str)` to take the filename from settings and `transcribe_via_cli` to take `model_file: &str` as first extra arg, resolving via `find_whisper_model_path(model_file)` | `cargo check` passes | ✅ | 2026-09-02 |
| TASK-008 | Update `src/main.rs::run_daemon`: read `let modelFile = settings.whisperModel.clone()` per utterance and pass `Some(&modelFile)` to `transcribe_via_cli` (alongside `language` and `initial_prompt`); update startup log to print `whisper-cli: <path> model: <resolved>` | Next dictation uses newly saved model without restart | ✅ | 2026-09-02 |
| TASK-009 | Keep `src/whisper.rs` tests passing by updating `load_test_wav_16k` callers to pass `modelFile` | `cargo test -- --ignored` passes on `speech_test.wav` | ✅ | 2026-09-02 |

#### Commands to Run

```bash
cargo check
cargo test -- --ignored --nocapture
```

#### Phase 3 Testing

| Test | Description | Pass | Date |
|------|-------------|------|------|
| TEST-005 | Change `whisperModel` in `settings.json` to `ggml-tiny.bin`, next `transcribe_via_cli` loads tiny (log shows `ggml-tiny.bin`) | ✅ | 2026-09-02 |
| TEST-006 | Missing file (e.g. `ggml-large.bin` not downloaded) → `transcribe failed: Whisper model not found: models/ggml-large.bin — download it in Settings` | ✅ | 2026-09-02 |

#### Phase 3 Verification Checklist

- [x] All TASK items in this phase marked ✅
- [x] All TEST items in this phase passed
- [x] Commands ran successfully with no errors
- [x] No linting/type errors introduced
- [x] No regressions in existing tests
- [x] Plan file updated with completion dates

#### Phase 3 Rollback

If verification fails:

1. Revert changes: `git checkout -- src/whisper.rs src/main.rs`
2. Document failure reason in plan file under Risks & Assumptions
3. Do NOT proceed to next phase until root cause is resolved

---

### Implementation Phase 4

- **GOAL-004**: Settings UI for model pick + download — Addresses USR-001, USR-002, USR-003
- **Depends on:** Phase 2 (TASK-005, TASK-006), Phase 3 (TASK-007)
- **Blocked if:** Phase 3 verification checklist is incomplete

#### Context Requirements

Before starting this phase, read and understand:

- `src/ui/src/components/settings/settings.tsx` — `DEFAULT_SETTINGS`, `LANGUAGE_OPTIONS` pattern, `DropdownMenuRadioGroup` usage
- `src/main.rs` — new `list_whisper_models` / `download_whisper_model` commands and `whisper:download-progress` event

#### Tasks

| Task | Description | Acceptance Criteria | Completed | Date |
|------|-------------|---------------------|-----------|------|
| TASK-010 | Add `WHISPER_MODEL_OPTIONS` const in `settings.tsx` (12 entries: file, label, hint like `tiny — 39M, ~75MB, ~1-2s`, `base.en — 74M, 142MB, ~2s`, `small.en — 244M, 466MB, ~6s`, `medium — 769M, 1.5GB, ~18-30s`, `distil-medium.en — 385M, 800MB, ~10s`, `large-v3-turbo — 809M, 1.6GB, ~10-15s`) | Renders | ✅ | 2026-09-02 |
| TASK-011 | Add a `Model` `Card` section (or extend existing `Model & Performance` card) with a `DropdownMenu` bound to `settings.whisperModel`, showing `✓ Downloaded` vs `↓ Download` badge per option via `invoke("list_whisper_models")`, and a `Download` button that calls `invoke("download_whisper_model", {file})` and listens to `whisper:download-progress` to show a progress bar | Selecting a model and clicking Save persists `whisperModel` and next dictation uses it | ✅ | 2026-09-02 |
| TASK-012 | Update `src/ui/src/lib/tauri.ts` `DictationSettings` type to include `whisperModel: string` | `npm run build` passes | ✅ | 2026-09-02 |

#### Commands to Run

```bash
npm --prefix src/ui run build
cargo check
```

#### Phase 4 Testing

| Test | Description | Pass | Date |
|------|-------------|------|------|
| TEST-007 | UI shows `ggml-base.en.bin ✓ Downloaded`, `ggml-medium.bin ↓ Download` correctly before/after download | ✅ | 2026-09-02 |
| TEST-008 | Selecting `ggml-tiny.bin` + Save → next hotkey dictation log shows `-m .../ggml-tiny.bin` and ~1-2s | ✅ | 2026-09-02 |

#### Phase 4 Verification Checklist

- [x] All TASK items in this phase marked ✅
- [x] All TEST items in this phase passed
- [x] Commands ran successfully with no errors
- [x] No linting/type errors introduced
- [x] No regressions in existing tests
- [x] Plan file updated with completion dates

#### Phase 4 Rollback

If verification fails:

1. Revert changes: `git checkout -- src/ui/src/components/settings/settings.tsx src/ui/src/lib/tauri.ts`
2. Document failure reason in plan file under Risks & Assumptions
3. Do NOT proceed to next phase until root cause is resolved

## 4. Alternatives

- **ALT-001**: Keep `WHISPER_MODEL_PATH` hardcoded and require user to rename the file they want to `ggml-base.en.bin` — rejected: confusing, leaves misleading filename, violates user request for an explicit choice in Settings.
- **ALT-002**: Bundle all 12 models in the installer — rejected: `medium`/`large` are 1.5-3GB each, installer would be >10GB, not viable for 8GB machine.
- **ALT-003**: Download via direct `curl` from a shell-out instead of `hf-hub` — rejected: `hf-hub` already in `Cargo.toml` for SmolLM, gives caching + progress, consistent with existing Rust stack.

## 5. Dependencies

- **DEP-001**: `hf-hub` crate (already in `Cargo.toml` for `SmolLM-135M`) — reused for Whisper model download.
- **DEP-002**: `models/` write permission (already used for `bundle-whisper-cli.ps1`).
- **DEP-003**: `vendor/whisper/whisper-cli.exe` + `ggml-*.dll` (already vendored) — no new native deps.

## 6. Files

- **FILE-001**: `src/settings.rs` — add `whisperModel` field, default, migration
- **FILE-002**: `src/whisper.rs` — `list_available_models`, `find_whisper_model_path(file)`, `transcribe_via_cli` signature change, `WHISPER_MODEL_PATH` fallback
- **FILE-003**: `src/main.rs` — new Tauri commands `list_whisper_models` / `download_whisper_model`, `run_daemon` per-utterance `whisperModel` read, `tauri::generate_handler!` update
- **FILE-004**: `src/ui/src/components/settings/settings.tsx` — `DictationSettings.whisperModel`, `DEFAULT_SETTINGS`, `WHISPER_MODEL_OPTIONS` const, Model card dropdown + progress UI
- **FILE-005**: `src/ui/src/lib/tauri.ts` — `DictationSettings` type update
- **FILE-006**: `models/` — downloaded `ggml-*.bin` files (not committed, `.gitignore`'d if needed)
- **FILE-007**: `target/release/models/` — bundled copies via `bundle-whisper-cli.ps1` (updated to copy the selected model)

## 7. Risks & Assumptions

- **RISK-001**: Large model download (1.5GB `medium`) on 8GB machine + Vega 8 may OOM or be too slow for the 2-4s target — mitigation: show size/speed hint in UI, default remains `base.en`, user opts in knowingly.
- **RISK-002**: Download interruption (network drop, disk full) leaves partial `.bin.tmp` — mitigation: download to `*.tmp` then atomic rename, like `settings.rs` does.
- **RISK-003**: User selects a model not yet downloaded and immediately dictates — mitigation: `transcribe_via_cli` returns clear `Whisper model not found — download it in Settings` error, shown in overlay/log, not a silent hang.
- **ASSUMPTION-001**: All allow-listed models are on `huggingface.co/ggerganov/whisper.cpp` (or `distil-whisper/...` for distils) — verified for `tiny`/`base`/`small`/`medium`/`large-v3-turbo` and `distil-medium.en`.
- **ASSUMPTION-002**: User's `settings.json` may contain old `auto` language or old `initialPrompt` — existing migrations in `settings.rs` already handle this; new `whisperModel` uses `#[serde(default)]` so missing field defaults correctly.

## 8. Related Specifications / Further Reading

- `.project/dictation-utility-spec.md` — original warm-model spec (§3.3, §7)
- `BUILD_WHISPER_CLI.md` — standalone `whisper.cpp` build + `vendor/whisper/` bundling, `whisper-cli --device 0` Vulkan path
- `https://github.com/xenova/whisper-web` — `onnx-community/whisper-*` model family, chunked greedy pattern (reference for model naming)
- `https://huggingface.co/ggerganov/whisper.cpp` — `ggml-*.bin` model files
- `https://huggingface.co/distil-whisper/distil-medium.en` — `ggml-medium-32-2.en.bin` distil source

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
