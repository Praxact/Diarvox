---
title: Models and offline use
order: 3
---

Diarvox supports local Whisper models and cloud speech-to-text providers. Select the provider in **Settings → Models → STT Model**. Local Whisper runs through whisper.cpp, using a Vulkan GPU when available and falling back to the CPU. The installer includes the base model; download other local models from the Models page in the app.

With **Local** selected and the required models installed, dictation, Workspace transcription, and Meeting capture can work offline. Cloud providers require an internet connection and send audio to the selected provider. Larger local models can improve accuracy, but they take longer. Start with the base model and try a larger one if your PC can keep up.

## Cleanup providers

LLM Cleanup uses its own provider list. In **Settings → Models → LLM Cleanup**, choose a provider and model. Diarvox routes each provider by wire format:

- **OpenAI-compatible** providers use the Chat Completions API. This includes OpenAI, Groq, DeepSeek, OpenRouter, and most catalog providers.
- **Anthropic-compatible** providers use the Messages API. This includes Anthropic and MiniMax.
- **Google Gemini** and **Azure OpenAI** use their native APIs.
- **Self-hosted** points at an OpenAI-compatible endpoint such as Ollama or LM Studio. Enter the base URL; loopback HTTP is allowed, but remote endpoints must use HTTPS.

API keys are stored in Windows Credential Manager or Linux Secret Service. Diarvox does not write keys to settings, logs, or the provider catalog. Providers that require OAuth, AWS SigV4, workload identity, or a companion app are not listed; use an OpenAI-compatible gateway, or a supported provider that serves the same model.

The app ships with a provider catalog generated from [Models.dev](https://models.dev). To update provider names, endpoints, and model lists, use **Refresh providers**. Diarvox downloads and validates the catalog, then uses it after the next restart. Refresh is optional: the bundled catalog works offline, and a failed refresh leaves the current catalog in place.
