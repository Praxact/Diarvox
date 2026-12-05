---
title: Local and cloud transcription
order: 4
---

Choose how Diarvox transcribes audio in **Settings → Models → STT Model**.

- **Local** runs Whisper on your PC. Download a model first. After setup, local transcription can work offline, and audio is not sent to a speech provider.
- **Groq, OpenAI, or OpenRouter** transcribes audio using the cloud model you select. Add your API key in Settings and keep an internet connection available. Audio is sent to the selected provider for processing; review that provider’s privacy and retention terms.

The choice applies to dictation and Workspace transcription. Cloud providers return text without timestamps, so some transcript features that depend on segment timing may be unavailable.

Speaker labeling is a separate optional step that runs on your PC with its own downloaded model. Optional LLM Cleanup is also separate from speech recognition; it may send transcript text to the configured cleanup provider when enabled.

To use local processing, select **Local** as the Whisper provider and install a local model. Diarvox does not require an account. Your API keys are stored in Windows Credential Manager or Linux Secret Service.
