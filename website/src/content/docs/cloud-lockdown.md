---
title: Local and cloud transcription
order: 4
---

Choose how Diarvox transcribes audio in **Settings → Models → STT Model**.

- **Local** runs Whisper on your PC. Download a model first. After setup, local transcription can work offline, and audio is not sent to a speech provider.
- **Groq, OpenAI, or OpenRouter** transcribes audio using the cloud model you select. Add your API key in Settings and keep an internet connection available. Audio is sent to the selected provider for processing; review that provider’s privacy and retention terms.

The choice applies to dictation, Workspace transcription, and Meeting capture. Speaker labels and the chronological meeting timeline need timestamped segments: Local Whisper, OpenAI `whisper-1`, and Groq `whisper-large-v3` / `whisper-large-v3-turbo` return timestamps. OpenRouter returns text only, so it cannot produce speaker labels and its meeting transcripts use ordered sections.

Speaker labeling is a separate optional step that runs on your PC with its own downloaded model. Optional LLM Cleanup is also separate from speech recognition; it may send transcript text to the configured cleanup provider when enabled.

To use local processing, select **Local** as the Whisper provider and install a local model. Diarvox does not require an account. Your API keys are stored in Windows Credential Manager or Linux Secret Service.

## Keys and cost

Diarvox is open source under the MIT License and needs no account or subscription. Local Whisper transcription runs on your PC and has no API charges. When you use Groq, OpenAI, OpenRouter, or a cloud LLM Cleanup provider, requests go to that provider using your key, and the provider bills your account at its current rates. Diarvox does not include pricing tables or billing; check the provider's pricing page before you enable cloud transcription or cloud cleanup.

On Linux, saving or reading a cloud API key needs a running Secret Service (GNOME Keyring or KWallet). You can remove a saved key in **Settings → Models** with **Remove key**, or from Windows Credential Manager or your Linux keyring.
