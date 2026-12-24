/// Bare filename (no `models/` prefix) — every resolver joins it to [`models_dir`].
pub(crate) const WHISPER_MODEL_PATH: &str = "ggml-distil-medium.en.bin";

// ─────────────────────────────────────────────────────────────────────────────
// Submodules; see .project/plans/whisper-module-split-plan.md for the split.
// ─────────────────────────────────────────────────────────────────────────────

mod calibration;
mod capability;
mod catalog;
mod cloud;
mod discovery;
mod model_spec;
mod model_use;
mod output;
mod process;
mod provider;
#[cfg(test)]
mod testutil;

pub(crate) use calibration::{calibrate_host, record_host_cost_rate, CALIBRATION_REV};
pub(crate) use catalog::{
    find_whisper_cli_path, find_whisper_model_path_for_file, is_allowed_model,
    list_available_models, model_info_for, models_dir, resource_candidate, set_resource_dir,
    WhisperModelInfo,
};
pub(crate) use cloud::{cloud_model_allowed, remember_discovered_models};
pub(crate) use discovery::{discover_cloud_stt_models, CloudSttModel};
pub(crate) use model_spec::model_requirements;
pub(crate) use model_use::{delete_model_file, lease_model};
pub(crate) use output::{write_temp_wav_16k, WhisperSegment};
pub(crate) use process::{
    hidden_whisper_command, probe_samples, probe_text_matches, probed_gpu_mode, run_gpu_probe,
    seed_gpu_mode_from_cache, whisper_cli_version, GPU_PROBE_REV,
};
pub(crate) use provider::{
    cloud_provider_for, provider_for, supports_segment_timestamps, transcribe_if_speech,
    transcribe_segments_if_speech, WhisperProvider, SEGMENTS_REQUIRED_ERROR,
};
