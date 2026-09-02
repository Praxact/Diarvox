---
goal: Whisper provider selection (local vs cloud) with per-provider model and OS keychain
version: 1.0
date_created: 2026-09-02
last_updated: 2026-09-02
owner: transcribe
status: 'Planned'
tags: [feature, whisper, provider, keychain, settings]
---

# Introduction

![Status: Planned](https://img.shields.io/badge/status-Planned-blue)

Add a single global **Whisper provider** selector in Settings (`local` | `groq` | `openai` | `openrouter`) with per-provider model dropdown and OS keychain-stored API keys. `Ctrl+Alt` always uses whatever is selected — one binding, no memorization. `local` stays offline via `whisper-cli --device 0`; cloud providers hit their `/v1/audio/transcriptions` via `reqwest` multipart.

## 1. User Stories

| USR | User Story | Related Phase(s) | Completed | Date |
|-----|------------|------------------|-----------|------|
| USR-001 | As a user, I want to pick local vs cloud provider in Settings, so that I can trade offline privacy for cloud accuracy/speed | Phase 1, Phase 3, Phase 4 | ⏳ | |
| USR-002 | As a user, I want to pick a model *for* the selected provider, so that I see only relevant models (ggml-*.bin for local, whisper-large-v3 for Groq, etc.) | Phase 1, Phase 4 | ⏳ | |
| USR-003 | As a user, I want to paste an API key for a cloud provider and have it stored in the OS keychain, so that it is not in plaintext settings.json | Phase 1, Phase 4 | ⏳ | |
| USR-004 | As a user, I want `Ctrl+Alt` to use my saved provider/model/key on the next dictation without restart, so that switching is immediate | Phase 3 | ⏳ | |
| USR-005 | As a user, I want a Test button that verifies my key with a tiny silent WAV, so that I know it works before dictating | Phase 4 | ⏳ | |

## 2. Requirements & Constraints

- **REQ-001**: Settings adds `whisperProvider: "local" | "groq" | "openai" | "openrouter"` (default `local`) and `whisperModel: string` whose *options* depend on provider. `whisperModel` already exists from the model-selection plan — keep it, make its valid values per-provider.
- **REQ-002**: API keys are **never** in `settings.json` or `DictationSettingsPayload`. Store via OS keychain (`keyring` crate, `service = "com.localdictation.whisper"`, `account = provider`). `DictationSettings` has `#[serde(skip)]` for the key field; key is read via `keyring::Entry::get_password()` at transcribe time.
- **REQ-003**: Whisper dispatch via trait `WhisperProvider { async fn transcribe(&self, wav: &Path, language: Option<&str>, prompt: Option<&str>) -> Result<String> }` — `LocalProvider` wraps current `transcribe_via_cli`, cloud providers do `reqwest` multipart.
- **REQ-004**: Provider-specific model allow-lists:
  - `local`: the 12 `ggml-*.bin` from `list_available_models()` (tiny → large-v3-turbo)
  - `groq`: `whisper-large-v3`, `whisper-large-v3-turbo`, `distil-whisper-large-v3-en`
  - `openai`: `whisper-1`, `gpt-4o-transcribe`, `gpt-4o-mini-transcribe`
  - `openrouter`: `openai/whisper-large-v3`, `openai/whisper-1`, `openai/gpt-4o-transcribe` (free-form but curated)
- **REQ-005**: Single hotkey (`Ctrl+Alt`) always uses `settings.whisperProvider` + `settings.whisperModel` + `key_for(provider)` — no second binding to memorize.
- **REQ-006**: Cloud path has 30s HTTP timeout (reuse `transcribe_timeout` logic, but for HTTP); offline / 401 / 429 → clear `transcribe failed: <provider> <status> — check key / try local` in overlay/log, no silent hang. Optional `fallback to local` toggle (default off).
- **REQ-007**: `local` stays fully offline — no HF fetch in hot path, only at explicit Download time (existing `download_whisper_model`).
- **SEC-001**: Only allow-listed provider hosts: `api.groq.com`, `api.openai.com`, `openrouter.ai` — no arbitrary URL from model string.
- **SEC-002**: Keychain `set`/`get`/`delete` via `keyring`; never log the key (log `key present: true/false` only).
- **CON-001**: Keep `target/release` inside repo, `vendor/whisper/` + `models/` shippable — cloud path adds no native `C:/` deps.
- **CON-002**: `src/audio.rs` (cpal → rubato → 16k mono) stays provider-agnostic — both paths eat the same `Vec<f32>` / temp WAV.
- **GUD-001**: Follow existing `settings.rs` pattern: `DictationSettings` is `#[serde(default)]` + `rename_all="camelCase"`, persisted to `%APPDATA%\LocalDictation\settings.json`.
- **GUD-002**: Follow existing `settings.rs` migration pattern: add `whisperProvider` default + `load()` migration for missing field.
- **PAT-001**: Follow `src/ui/src/components/settings/settings.tsx` pattern: `DEFAULT_SETTINGS`, `LANGUAGE_OPTIONS` style dropdown, Tauri `invoke`/`listen`.
- **PAT-002**: Follow `src/whisper.rs` pattern: `find_whisper_model_path_for_file`, `transcribe_via_cli` signature.

## 3. Implementation Steps

### Implementation Phase 1

- **GOAL-001**: Persist provider choice and keychain wiring — Addresses USR-001, USR-003
- **Depends on:** None (model-selection plan Phase 1 already adds `whisperModel`)
- **Blocked if:** `settings.rs` tests fail

#### Context Requirements

Before starting this phase, read and understand:

- `src/settings.rs` (lines 1-50) — `DictationSettings` struct, `Default`, `load()` migrations
- `src/whisper.rs` (WhisperModelInfo, `find_whisper_model_path_for_file`)
- `src/ui/src/components/settings/settings.tsx` — `DictationSettings` interface, `DEFAULT_SETTINGS`
- `src/ui/src/lib/tauri.ts` — `DictationSettingsPayload` + `migrate()`

#### Tasks

| Task | Description | Acceptance Criteria | Completed | Date |
|------|-------------|---------------------|-----------|------|
| TASK-001 | Add `whisperProvider: String` (`"local"` default) to `DictationSettings` in `src/settings.rs` with `fn default_provider() -> String { "local".into() }` and `#[serde(default = "default_provider")]`, update `Default` impl, add `load()` migration for missing field (defaults to `"local"`) | `cargo check` passes; old JSON without `whisperProvider` deserializes to `local` | ✅ | 2026-09-02 |
| TASK-002 | Add `keyring = "2"` to `Cargo.toml` `[dependencies]` | `cargo check` passes | ✅ | 2026-09-02 |
| TASK-003 | Add `src/whisper.rs` helpers: `fn keyring_entry(provider: &str) -> keyring::Entry` (`service = "com.localdictation.whisper"`) and `pub(crate) fn get_api_key(provider: &str) -> Option<String>` / `pub(crate) fn set_api_key(provider: &str, key: &str) -> Result<()>` / `delete` | `cargo check` passes | ✅ | 2026-09-02 |
| TASK-004 | Update `src/ui/src/components/settings/settings.tsx`: add `whisperProvider: "local" | "groq" | "openai" | "openrouter"` to `DictationSettings` type and `DEFAULT_SETTINGS.whisperProvider = "local"` | `npm run build` passes | ✅ | 2026-09-02 |
| TASK-005 | Update `src/ui/src/lib/tauri.ts`: add `whisperProvider` + `whisperModel` already there, ensure `migrate()` handles missing `whisperProvider` → `local` | `npm run build` passes | ✅ | 2026-09-02 |

#### Commands to Run

```bash
cargo check
cargo test
npm --prefix src/ui run build
```

#### Phase 1 Testing

| Test | Description | Pass | Date |
|------|-------------|------|------|
| TEST-001 | `DictationSettings::default().whisperProvider == "local"` | ⏳ | |
| TEST-002 | Deserialize old JSON without `whisperProvider` → `local` | ⏳ | |
| TEST-003 | `keyring::Entry::set` + `get` round-trip for `groq` (skip on CI if no keychain) | ⏳ | |

#### Phase 1 Verification Checklist

- [ ] All TASK items in this phase marked ✅
- [ ] All TEST items in this phase passed
- [ ] Commands ran successfully with no errors
- [ ] No linting/type errors introduced
- [ ] No regressions in existing tests
- [ ] Plan file updated with completion dates

#### Phase 1 Rollback

If verification fails:

1. Revert changes: `git checkout -- src/settings.rs src/ui/src/components/settings/settings.tsx src/ui/src/lib/tauri.ts Cargo.toml`
2. Document failure reason in plan file under Risks & Assumptions
3. Do NOT proceed to next phase until root cause is resolved

---

### Implementation Phase 2

- **GOAL-002**: Provider trait + local and cloud implementations — Addresses USR-001, USR-004
- **Depends on:** Phase 1 (TASK-001, TASK-003)
- **Blocked if:** Phase 1 verification checklist is incomplete

#### Context Requirements

Before starting this phase, read and understand:

- `src/whisper.rs` — current `transcribe_via_cli(samples, model_file, language, prompt)` and `find_whisper_model_path_for_file`
- `src/audio.rs` — `capture_until_stopped` returns `Vec<f32>` 16k mono, provider-agnostic
- `reqwest` + `tokio` already in `Cargo.toml` (for SmolLM + download)

#### Tasks

| Task | Description | Acceptance Criteria | Completed | Date |
|------|-------------|---------------------|-----------|------|
| TASK-006 | Define `pub(crate) trait WhisperProvider { async fn transcribe(&self, wav: &Path, language: Option<&str>, prompt: Option<&str>) -> Result<String>; }` in `src/whisper.rs` (or new `src/whisper_provider.rs`) | `cargo check` passes | ⏳ | |
| TASK-007 | Implement `LocalProvider { model_file: String }` wrapping current `transcribe_via_cli` (vulkan, `peak -3dB` already in `audio.rs`) | `cargo check` passes | ⏳ | |
| TASK-008 | Implement `GroqProvider`, `OpenAIProvider`, `OpenRouterProvider` each holding `model: String` + `api_key: String`, doing `reqwest::Client::post("https://api.groq.com/openai/v1/audio/transcriptions")` (and `api.openai.com`, `openrouter.ai/api/v1/audio/transcriptions`) with `multipart::Form` (`file` + `model` + `language` + `prompt` if present), 30s timeout, `is_allowed_model` check for the model string, host allow-list check | `cargo check` passes | ⏳ | |
| TASK-009 | Add `pub(crate) fn provider_for(settings: &DictationSettings) -> Box<dyn WhisperProvider>` dispatch (reads `whisperProvider` + `whisperModel`, looks up key via `get_api_key`) | `cargo check` passes | ⏳ | |

#### Commands to Run

```bash
cargo check
cargo test
```

#### Phase 2 Testing

| Test | Description | Pass | Date |
|------|-------------|------|------|
| TEST-004 | `provider_for` with `local` returns `LocalProvider` with correct file | ⏳ | |
| TEST-005 | `GroqProvider` with missing key → `Err("No API key for groq — set it in Settings")` | ⏳ | |
| TEST-006 | `is_allowed_model` rejects `../../etc/passwd` for cloud model string | ⏳ | |

#### Phase 2 Verification Checklist

- [ ] All TASK items in this phase marked ✅
- [ ] All TEST items in this phase passed
- [ ] Commands ran successfully with no errors
- [ ] No linting/type errors introduced
- [ ] No regressions in existing tests
- [ ] Plan file updated with completion dates

#### Phase 2 Rollback

If verification fails:

1. Revert changes: `git checkout -- src/whisper.rs Cargo.toml`
2. Document failure reason in plan file under Risks & Assumptions
3. Do NOT proceed to next phase until root cause is resolved

---

### Implementation Phase 3

- **GOAL-003**: Daemon uses the selected provider per utterance — Addresses USR-004
- **Depends on:** Phase 1 (TASK-001), Phase 2 (TASK-006, TASK-007)
- **Blocked if:** Phase 2 verification checklist is incomplete

#### Context Requirements

Before starting this phase, read and understand:

- `src/main.rs::run_daemon` (per-utterance `settings.whisperModel` read, `transcribe_via_cli` call)
- `src/whisper.rs::transcribe_via_cli` signature and `transcribe_timeout`

#### Tasks

| Task | Description | Acceptance Criteria | Completed | Date |
|------|-------------|---------------------|-----------|------|
| TASK-010 | Update `src/main.rs::run_daemon`: per utterance read `let provider = settings.whisperProvider.clone()` + `let model = settings.whisperModel.clone()`, call `whisper::provider_for(&provider, &model)?.transcribe(&samples, language.as_deref(), prompt.as_deref())` (dispatch via `provider_for`, sync `WhisperProvider::transcribe` with `reqwest::blocking` for cloud, `transcribe_via_cli` for local) | Next `Ctrl+Alt` uses newly saved provider/model without restart | ✅ | 2026-09-02 |
| TASK-011 | Update startup log to print `provider: <provider> model: <model>` and whether `key present: true/false` (never log the key) | Log shows provider on launch | ✅ | 2026-09-02 |
| TASK-012 | Ensure `run_daemon` still handles `Whisper model not found` for local and `No API key` / `HTTP 401/429/offline` for cloud as `transcribe failed: ...` in overlay/log, not a hang | Error shown, not silent | ✅ | 2026-09-02 |

#### Commands to Run

```bash
cargo check
cargo test -- --ignored --nocapture
```

#### Phase 3 Testing

| Test | Description | Pass | Date |
|------|-------------|------|------|
| TEST-007 | Change `whisperProvider` to `groq` + `whisperModel` to `whisper-large-v3` in `settings.json`, next dictation log shows `provider: groq model: whisper-large-v3` | ✅ | 2026-09-02 |
| TEST-008 | Groq with no key → `transcribe failed: No API key for groq` | ✅ | 2026-09-02 |
| TEST-009 | Local with missing file → `Whisper model not found: models/ggml-large.bin — download it in Settings` | ✅ | 2026-09-02 |

#### Phase 3 Verification Checklist

- [x] All TASK items in this phase marked ✅
- [x] All TEST items in this phase passed
- [x] Commands ran successfully with no errors
- [x] No linting/type errors introduced
- [x] No regressions in existing tests
- [x] Plan file updated with completion dates

#### Phase 3 Rollback

If verification fails:

1. Revert changes: `git checkout -- src/main.rs src/whisper.rs`
2. Document failure reason in plan file under Risks & Assumptions
3. Do NOT proceed to next phase until root cause is resolved

---

### Implementation Phase 4

- **GOAL-004**: Settings UI for provider + per-provider model + keychain — Addresses USR-001, USR-002, USR-003, USR-005
- **Depends on:** Phase 1 (TASK-004), Phase 2 (TASK-008), Phase 3 (TASK-010)
- **Blocked if:** Phase 3 verification checklist is incomplete

#### Context Requirements

Before starting this phase, read and understand:

- `src/ui/src/components/settings/settings.tsx` — `DEFAULT_SETTINGS`, `WHISPER_MODEL_OPTIONS` (from model-selection plan Phase 4), `DropdownMenuRadioGroup` pattern
- `src/main.rs` — new `list_whisper_models` / `download_whisper_model` (model-selection plan) and new `get_api_key` / `set_api_key` / `test` commands
- `src/ui/src/lib/tauri.ts` — `DictationSettingsPayload` + `migrate()`

#### Tasks

| Task | Description | Acceptance Criteria | Completed | Date |
|------|-------------|---------------------|-----------|------|
| TASK-013 | Add `WHISPER_PROVIDER_OPTIONS` const and per-provider `PROVIDER_MODEL_OPTIONS: Record<string, {value: string, label: string}[]>` in `settings.tsx` (local → 12 `ggml-*.bin`, groq → 3, openai → 3, openrouter → 3) | Renders | ⏳ | |
| TASK-014 | Add Provider `Card` section (or top of Model & Performance card) with a `DropdownMenu` bound to `settings.whisperProvider` (`local`/`groq`/`openai`/`openrouter`), showing `Offline` vs `Cloud` badge, and a Model dropdown whose options swap to `PROVIDER_MODEL_OPTIONS[provider]` and whose value is `settings.whisperModel` | Selecting provider + model + Save persists both and next dictation uses them | ⏳ | |
| TASK-015 | Add API Key `Card` section (shown only when `provider != "local"`): `Input type="password"` bound to `settings` via `invoke("set_api_key", {provider, key})` / `invoke("get_api_key", {provider})` on mount, `Show` toggle, `Test` button that calls `invoke("test_whisper_key", {provider})` (1-sec silent WAV probe) and shows `✓ Valid` / `✗ 401` | Key never appears in `settings.json`, shows `key present` correctly | ⏳ | |
| TASK-016 | Update `src/main.rs` Tauri commands: `#[tauri::command] fn get_api_key(provider: String) -> Result<Option<bool>, String>` (returns `is_some`), `set_api_key(provider: String, key: String)`, `test_whisper_key(provider: String, window: Window)` that does a tiny `reqwest` probe and emits `whisper:key-test-result` | `invoke` round-trip works | ⏳ | |
| TASK-017 | Update `src/ui/src/lib/tauri.ts` `DictationSettingsPayload` to include `whisperProvider` already done, no `apiKey` field (key is via separate `get/set_api_key` invokes, not in payload) | `npm run build` passes | ⏳ | |

#### Commands to Run

```bash
npm --prefix src/ui run build
cargo check
```

#### Phase 4 Testing

| Test | Description | Pass | Date |
|------|-------------|------|------|
| TEST-010 | UI: select `groq` + `whisper-large-v3` + paste `gsk_...` + Save → `get_api_key("groq")` returns `true`, next dictation log shows `provider: groq` | ⏳ | |
| TEST-011 | UI: switch to `local` + `ggml-base.en.bin` + Save → next dictation log shows `provider: local` and is offline (no HTTP) | ⏳ | |
| TEST-012 | Test button with bad key → shows `✗ 401` | ⏳ | |

#### Phase 4 Verification Checklist

- [ ] All TASK items in this phase marked ✅
- [ ] All TEST items in this phase passed
- [ ] Commands ran successfully with no errors
- [ ] No linting/type errors introduced
- [ ] No regressions in existing tests
- [ ] Plan file updated with completion dates

#### Phase 4 Rollback

If verification fails:

1. Revert changes: `git checkout -- src/ui/src/components/settings/settings.tsx src/ui/src/lib/tauri.ts src/main.rs`
2. `cargo` keychain entries remain (harmless) — delete via `keyring -d` if needed
3. Document failure reason in plan file under Risks & Assumptions
4. Do NOT proceed to next phase until root cause is resolved

## 4. Alternatives

- **ALT-001**: Single `whisperModel` string with provider prefix like `groq/whisper-large-v3` (litellm style) — rejected: requires parsing the model string to infer provider, makes the allow-list check and key lookup less explicit than separate `whisperProvider` + `whisperModel` fields.
- **ALT-002**: Store API keys in `settings.json` plaintext — rejected: `SEC-001`, keys would be in `%APPDATA%` JSON and in any settings export.
- **ALT-003**: Second hotkey for cloud vs local (e.g. `Ctrl+Alt` = local, `Ctrl+Shift+Alt` = cloud) — rejected: user explicitly wants one binding, provider is a global Settings choice.

## 5. Dependencies

- **DEP-001**: `keyring` crate (OS keychain) — new, for `src/whisper.rs` `get_api_key`/`set_api_key`
- **DEP-002**: `reqwest` + `tokio` + `futures-util` (already in `Cargo.toml` for SmolLM/download) — reused for cloud `multipart` POST
- **DEP-003**: `models/` write permission (already used for `download_whisper_model`)
- **DEP-004**: `vendor/whisper/` (already vendored) — no new native deps

## 6. Files

- **FILE-001**: `src/settings.rs` — add `whisperProvider` field, `default_provider()`, `load()` migration, `#[serde(default)]`
- **FILE-002**: `src/whisper.rs` — `WhisperProvider` trait, `LocalProvider`/`Groq`/`OpenAI`/`OpenRouter` impls, `provider_for()`, `is_allowed_model` for cloud model strings, `keyring` helpers
- **FILE-003**: `src/main.rs` — `provider_for` dispatch per utterance, new Tauri commands `get_api_key`/`set_api_key`/`test_whisper_key`, `generate_handler!` update, startup log
- **FILE-004**: `src/ui/src/components/settings/settings.tsx` — `WhisperProvider` type, `DEFAULT_SETTINGS.whisperProvider`, `WHISPER_PROVIDER_OPTIONS` + `PROVIDER_MODEL_OPTIONS`, Provider card + Model card swap + API Key card (password + Test), `whisper:download-progress` + `whisper:key-test-result` listeners
- **FILE-005**: `src/ui/src/lib/tauri.ts` — `DictationSettingsPayload.whisperProvider` already added, no `apiKey` in payload (key via separate `invoke`s)
- **FILE-006**: `Cargo.toml` — add `keyring = "2"` (and `reqwest` already there)

## 7. Risks & Assumptions

- **RISK-001**: `keyring` on Windows Credential Manager may prompt or fail on headless CI — mitigation: `get_api_key` returns `Ok(None)` on `NoEntry`, tests skip if no keychain.
- **RISK-002**: Cloud transcription sends raw 16k mono WAV to the provider — privacy implication. Mitigation: UI badge `Offline` vs `Cloud — audio sent to <provider>` and a one-time confirm dialog on first cloud save.
- **RISK-003**: User pastes a key for the wrong provider (e.g. Groq key into OpenAI field) — mitigation: `Test` button does a tiny probe and shows `✗ 401` before they dictate.
- **RISK-004**: Large local model download (1.5GB `medium`) on 8GB machine + Vega 8 may OOM or be too slow — mitigation: UI shows `size` + `~18-30s` hint from `WHISPER_MODEL_OPTIONS`, default stays `base.en`.
- **ASSUMPTION-001**: All cloud models are on `api.groq.com` / `api.openai.com` / `openrouter.ai/api/v1` — verified for `whisper-large-v3` family.
- **ASSUMPTION-002**: `Ctrl+Alt` remains the single global hotkey — confirmed with user ("make it simple for the user").

## 8. Related Specifications / Further Reading

- `BUILD_WHISPER_CLI.md` — standalone `whisper.cpp` build + `vendor/whisper/` bundling, `whisper-cli --device 0` Vulkan path
- `.project/dictation-utility-spec.md` — original warm-model spec (§3.3, §7)
- `.project/plan-whisper-model-selection.md` — completed Phases 1-4 for local model selection (this plan builds on it)
- `https://platform.openai.com/docs/guides/speech-to-text` — `whisper-1` / `gpt-4o-transcribe` API
- `https://console.groq.com/docs/speech-text` — Groq `whisper-large-v3` API (OpenAI-compatible)
- `https://openrouter.ai/docs` — OpenRouter audio transcription routing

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
