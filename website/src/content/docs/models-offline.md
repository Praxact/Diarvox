---
title: Models and offline use
order: 3
---

Diarvox supports local Whisper models and cloud speech-to-text providers. Select the provider in **Settings → Models → STT Model**. Local Whisper runs through whisper.cpp, using a Vulkan GPU when available and falling back to the CPU. The installer includes the base model; download other local models from the Models page in the app.

With **Local** selected and a model installed, dictation and Workspace transcription can work offline. Cloud providers require an internet connection and send audio to the selected provider. Larger local models can improve accuracy, but they take longer. Start with the base model and try a larger one if your PC can keep up.
