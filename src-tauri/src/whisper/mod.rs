pub(crate) const WHISPER_MODEL_PATH: &str = "models/ggml-distil-medium.en.bin";

// ─────────────────────────────────────────────────────────────────────────────
// Submodules; see .project/plans/whisper-module-split-plan.md for the split.
// ─────────────────────────────────────────────────────────────────────────────

mod calibration;
mod capability;
mod catalog;
mod cloud;
mod model_spec;
mod output;
mod process;
mod provider;
#[cfg(test)]
mod testutil;

pub(crate) use calibration::{calibrate_host, record_host_cost_rate, CALIBRATION_REV};
pub(crate) use catalog::{
    find_whisper_cli_path, find_whisper_model_path_for_file, get_api_key, is_allowed_model,
    list_available_models, resource_candidate, set_api_key, set_resource_dir, WhisperModelInfo,
};
pub(crate) use cloud::cloud_model_allowed;
pub(crate) use model_spec::model_requirements;
pub(crate) use output::{write_temp_wav_16k, WhisperSegment};
pub(crate) use process::{
    hidden_whisper_command, probed_gpu_mode, run_gpu_probe, seed_gpu_mode_from_cache,
    whisper_cli_version, GPU_PROBE_REV,
};
pub(crate) use provider::{
    provider_for, GroqProvider, OpenAIProvider, OpenRouterProvider, WhisperProvider,
};
