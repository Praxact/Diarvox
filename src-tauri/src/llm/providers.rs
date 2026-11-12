//! Supported cleanup providers and their Rig catalog model listings.
//!
//! Provider ids are Rig vendor names. The cloud list is explicit so a new Rig
//! dialect cannot become selectable without a deliberate product decision.

use rig_core::catalog::{Catalog, ModelSpec};
use rig_core::providers::registry::ProviderId;
use serde::Serialize;

pub(crate) const LOCAL_PROVIDER: &str = "local";
pub(crate) const AZURE_PROVIDER: &str = "azure";

/// Rig names the Azure OpenAI dialect `azure.openai`; settings and the keyring
/// use the shorter product name.
const AZURE_RIG_VENDOR: &str = "azure.openai";

/// Cloud providers exposed by cleanup. Keep in sync with `LLM_PROVIDER_IDS`
/// in `src/lib/tauri.ts`.
const CLOUD_PROVIDERS: &[&str] = &[
    "openai",
    "azure",
    "anthropic",
    "deepseek",
    "groq",
    "hyperbolic",
    "mira",
    "perplexity",
    "together",
    "huggingface",
    "mistral",
    "openrouter",
    "venice",
    "doubleword",
    "zai",
    "minimax",
    "moonshot",
    "xiaomimimo",
    "cohere",
    "xai",
    "gcp.gemini",
];

/// The self-hosted option speaks the OpenAI wire. These Rig vendors provide
/// useful model suggestions without requiring users to type every id.
const LOCAL_MODEL_VENDORS: &[&str] = &["ollama", "llamacpp"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LlmModelOption {
    pub id: String,
    pub label: String,
    pub context_window: Option<u32>,
    pub max_output_tokens: Option<u32>,
}

#[cfg(test)]
pub(crate) fn cloud_provider_ids() -> impl Iterator<Item = &'static str> {
    CLOUD_PROVIDERS.iter().copied()
}

#[cfg(test)]
pub(crate) fn provider_ids() -> impl Iterator<Item = &'static str> {
    std::iter::once(LOCAL_PROVIDER).chain(cloud_provider_ids())
}

pub(crate) fn canonical_provider(value: &str) -> Option<&'static str> {
    if value == LOCAL_PROVIDER {
        Some(LOCAL_PROVIDER)
    } else {
        CLOUD_PROVIDERS
            .iter()
            .copied()
            .find(|provider| *provider == value)
    }
}

pub(crate) fn is_supported_provider(value: &str) -> bool {
    canonical_provider(value).is_some()
}

fn rig_vendor(provider: &str) -> Option<&'static str> {
    if provider == AZURE_PROVIDER {
        Some(AZURE_RIG_VENDOR)
    } else {
        canonical_provider(provider).filter(|id| *id != LOCAL_PROVIDER)
    }
}

/// Builds the facts used to connect one model. Catalog rows supply limits,
/// sampling rules, and wire compatibility; a model the catalog does not list
/// still connects on its provider with default facts. The id is always the
/// exact id the user entered so dated snapshots are sent verbatim.
pub(crate) fn model_spec(provider: &str, model: &str) -> Result<ModelSpec, String> {
    let vendor = rig_vendor(provider).ok_or_else(|| format!("Unknown LLM provider: {provider}"))?;
    let provider_id =
        ProviderId::catalog(vendor).ok_or_else(|| format!("Unknown LLM provider: {provider}"))?;
    let catalog = Catalog::builtin();
    let mut spec = catalog
        .get(provider_id, model)
        .map(|resolved| resolved.spec.clone())
        .unwrap_or_else(|| ModelSpec::new(provider_id, model));
    spec.id = model.to_string();
    Ok(spec)
}

pub(crate) fn models_for(provider: &str) -> Result<Vec<LlmModelOption>, String> {
    if provider == LOCAL_PROVIDER {
        return Ok(catalog_models(LOCAL_MODEL_VENDORS));
    }
    let vendor = rig_vendor(provider).ok_or_else(|| format!("Unknown LLM provider: {provider}"))?;
    Ok(catalog_models(&[vendor]))
}

/// Families the catalog lists that cannot answer a chat completion. The id is
/// checked because many providers leave `ModelSpec::details.kind` unset.
const NON_CHAT_MODEL_MARKERS: &[&str] = &[
    "audio",
    "bert",
    "bge",
    "dall-e",
    "diffusion",
    "embed",
    "flux",
    "guard",
    "image",
    "imagen",
    "moderation",
    "realtime",
    "rerank",
    "sora",
    "transcrib",
    "tts",
    "veo",
    "whisper",
];

fn is_chat_model(spec: &ModelSpec) -> bool {
    if spec
        .details
        .kind
        .as_deref()
        .is_some_and(|kind| kind != "chat")
    {
        return false;
    }
    let id = spec.id.to_ascii_lowercase();
    !NON_CHAT_MODEL_MARKERS
        .iter()
        .any(|marker| id.contains(marker))
}

fn catalog_models(vendors: &[&str]) -> Vec<LlmModelOption> {
    let mut models: Vec<_> = Catalog::builtin()
        .iter()
        .filter(|spec| vendors.contains(&spec.provider.vendor()))
        .filter(|spec| spec.input.text && !spec.deprecated && is_chat_model(spec))
        .map(|spec| LlmModelOption {
            id: spec.id.clone(),
            label: if spec.display_name.trim().is_empty() {
                spec.id.clone()
            } else {
                spec.display_name.clone()
            },
            context_window: spec.context_window,
            max_output_tokens: spec.max_output_tokens,
        })
        .collect();

    models.sort_by(|left, right| left.id.cmp(&right.id));
    models.dedup_by(|left, right| left.id == right.id);
    models.sort_by(|left, right| {
        left.label
            .to_lowercase()
            .cmp(&right.label.to_lowercase())
            .then_with(|| left.id.cmp(&right.id))
    });
    models
}

#[cfg(test)]
mod tests {
    use super::*;
    use rig_core::providers::registry::ConnectOptions;

    fn model_ids(provider: &str) -> Vec<String> {
        models_for(provider)
            .expect("provider is supported")
            .into_iter()
            .map(|model| model.id)
            .collect()
    }

    #[test]
    fn provider_ids_should_cover_twenty_one_cloud_providers_and_local() {
        assert_eq!(cloud_provider_ids().count(), 21);
        assert_eq!(provider_ids().count(), 22);
    }

    #[test]
    fn every_supported_cloud_provider_should_connect_with_an_explicit_key() {
        for provider in cloud_provider_ids() {
            let spec = model_spec(provider, "model").expect("supported provider has an id");
            let result =
                Catalog::builtin().connect_with(&spec, ConnectOptions::new().api_key("test-key"));

            assert!(
                result.is_ok(),
                "{provider} should be registered: {}",
                result
                    .err()
                    .map(|error| error.to_string())
                    .unwrap_or_default()
            );
        }
    }

    #[test]
    fn models_for_should_return_active_text_models_for_a_catalog_provider() {
        let models = models_for("openai").expect("openai is supported");

        assert!(!models.is_empty());
        assert!(models.iter().all(|model| !model.id.is_empty()));
        assert!(models.iter().all(|model| !model.label.is_empty()));
    }

    #[test]
    fn models_for_should_keep_chat_models() {
        assert!(model_ids("openai").iter().any(|id| id == "gpt-4o"));
    }

    #[test]
    fn models_for_should_hide_name_marked_non_chat_models() {
        let ids = model_ids("openai");

        assert!(!ids.iter().any(|id| id == "text-embedding-3-small"));
        assert!(!ids.iter().any(|id| id == "tts-1"));
        assert!(!ids.iter().any(|id| id == "dall-e-3"));
    }

    #[test]
    fn models_for_should_hide_typed_non_chat_models() {
        assert!(!model_ids("xai").iter().any(|id| id == "grok-imagine-video"));
        assert!(!model_ids("groq")
            .iter()
            .any(|id| id == "canopylabs/orpheus-v1-english"));
    }

    #[test]
    fn models_for_should_match_markers_case_insensitively() {
        assert!(!model_ids("together")
            .iter()
            .any(|id| id == "hazyresearch/M2-BERT-2k-Retrieval-Encoder-V1"));
    }

    #[test]
    fn models_for_should_return_local_model_suggestions() {
        let models = models_for(LOCAL_PROVIDER).expect("local is supported");

        assert!(!models.is_empty());
    }

    #[test]
    fn models_for_should_map_azure_to_its_rig_vendor() {
        let models = models_for(AZURE_PROVIDER).expect("azure is supported");

        assert!(!models.is_empty());
    }

    #[test]
    fn model_spec_should_keep_the_exact_requested_id() {
        let model = "gpt-4o-mini-2024-07-18";
        let spec = model_spec("openai", model).expect("openai is supported");

        assert_eq!(spec.id, model);
        assert_eq!(spec.provider.vendor(), "openai");
    }

    #[test]
    fn model_spec_should_use_the_azure_rig_vendor() {
        let spec = model_spec(AZURE_PROVIDER, "deployment").expect("azure is supported");

        assert_eq!(spec.provider.vendor(), AZURE_RIG_VENDOR);
    }

    #[test]
    fn models_for_should_allow_a_cloud_provider_without_catalog_rows() {
        let models = models_for("mira").expect("mira is supported");

        assert!(models.is_empty());
    }

    #[test]
    fn models_for_should_reject_an_unknown_provider() {
        let error = models_for("bedrock").unwrap_err();

        assert!(error.contains("Unknown LLM provider"), "got: {error}");
    }
}
