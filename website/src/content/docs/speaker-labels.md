---
title: Speaker labels in Workspace and meetings
order: 7
---

In the Workspace, each file or link starts with its **Speaker labels** switch off; turn it on before the item starts. Meeting capture saves its own label choice, which defaults to **Diarize speaker labels**. With **Diarize speaker labels** selected, Diarvox separates remote voices with on-device diarization.

Speaker labels need Windows x64 or Linux x86_64, the diarization model downloaded once from the Models page, and a speech-to-text provider that returns timestamps. The supported choices are Local Whisper, OpenAI `whisper-1`, and Groq `whisper-large-v3` and `whisper-large-v3-turbo`. OpenRouter returns text only, so labels are unavailable there. With a cloud provider, the audio still goes to that provider for transcription; only the speaker separation runs on your PC.

If label processing fails for a local file, **Retry labels** reuses the existing transcript and reruns only the labeling pass, as long as the original file is still available. For a link, the same button downloads and transcribes the item again. Meetings keep their transcript and show the label error, but have no labels-only retry. A completed transcript created without labels cannot be relabeled afterward.
