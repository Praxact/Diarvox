//! Shared `rig-core` runtime and error formatting.
//!
//! `rig` callers are synchronous in this app, so every provider call goes
//! through one owned tokio runtime. Keeping it here avoids a second runtime
//! when both transcription and cleanup are active.

use anyhow::{Context, Result};
use rig_core::ProviderError;
use std::future::Future;
use std::sync::OnceLock;

pub(crate) fn provider_error(provider: &str, error: &ProviderError) -> anyhow::Error {
    let Some(status) = error.provider_response_status() else {
        return anyhow::anyhow!("{provider} request failed: {error}");
    };
    let body = error.provider_response_body().unwrap_or_default();
    anyhow::anyhow!("{provider} {status}: {body}")
}

fn runtime() -> Result<&'static tokio::runtime::Runtime> {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    if let Some(runtime) = RUNTIME.get() {
        return Ok(runtime);
    }
    let built = tokio::runtime::Runtime::new().context("build rig runtime")?;
    let _ = RUNTIME.set(built);
    RUNTIME
        .get()
        .context("rig runtime missing after initialization")
}

pub(crate) fn block_on<F: Future>(future: F) -> Result<F::Output> {
    Ok(runtime()?.block_on(future))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_on_should_run_an_async_block_from_a_plain_thread() {
        let value = block_on(async { 42 }).expect("owned runtime should build");
        assert_eq!(value, 42);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn block_on_should_run_an_async_block_inside_spawn_blocking() {
        let value = tokio::task::spawn_blocking(|| block_on(async { 43 }))
            .await
            .expect("blocking task should join")
            .expect("owned runtime should build");
        assert_eq!(value, 43);
    }
}
