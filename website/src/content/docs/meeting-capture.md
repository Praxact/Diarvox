---
title: Recording and transcribing a meeting
order: 6
---

Use Meeting capture to record both your microphone and your computer's audio, then combine them into one transcript.

1. In Settings, choose the speech-to-text provider for the meeting. Local Whisper processes audio on your PC. Groq, OpenAI, and OpenRouter send the captured audio to the provider you select when transcription begins.
2. Open **Meeting** in Diarvox.
3. Choose **Diarize speaker labels** to identify individual remote speakers, or **Single Participant label** to group remote voices together and skip diarization.
4. Make sure everyone knows the meeting will be transcribed, then check the acknowledgement box. Wear headphones to reduce remote audio leaking into your microphone and appearing twice.
5. Select **Start meeting capture**. Diarvox records system audio and microphone audio separately while the meeting is in progress.
6. Select **Stop and transcribe**. Diarvox transcribes both channels and merges the results. The transcript appears on the Meeting page and is added to History.

**Diarize speaker labels** needs the diarization model downloaded, plus a speech-to-text provider and model that return timestamps: Local Whisper, OpenAI `whisper-1`, or Groq `whisper-large-v3` / `whisper-large-v3-turbo`. OpenRouter returns text only, so **Diarize speaker labels** is unavailable there; use **Single Participant label**. Because OpenRouter has no timestamps, that meeting uses ordered **You** and **Participants** sections instead of a chronological timeline. The same ordered sections appear whenever either channel has no segment timestamps.

By default, captured audio is deleted after transcription and only the transcript is kept. To keep it, tick **Save meeting audio** before you start; Diarvox saves a stereo WAV in its data folder and lists it in History. If you cancel the recording, both audio channels are discarded without transcription.
