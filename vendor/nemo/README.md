# Windows NeMo-Speech.cpp sidecar

Pinned NeMo-Speech.cpp CPU runtime for the Windows x64 speaker-labeling feature.

- Tag: `v0.3.1`
- Asset: `nemo-speech-0.3.1-windows-x86_64-cpu.zip`
- Source: `https://github.com/NVIDIA/NeMo-Speech.cpp/releases/download/v0.3.1/nemo-speech-0.3.1-windows-x86_64-cpu.zip`
- Size: `8,704,456` bytes
- Archive SHA-256: `18b422adc6866fcc0778c6505a5ea0bd5d4e10e4916cde6b8687b63ac25ae3c8`

## Layout

The vendor directory contains the archive's `bin/` runtime files only. Do not
copy headers, libraries, configuration files, or docs from the archive.

- `nemo-speech.exe`
- `concrt140.dll`, `ggml.dll`, `ggml-base.dll`, `ggml-cpu.dll`, `llama.dll`,
  `llama-common.dll`
- `msvcp140.dll`, `msvcp140_1.dll`, `msvcp140_2.dll`,
  `msvcp140_atomic_wait.dll`, `msvcp140_codecvt_ids.dll`
- `nemo_speech_asr.dll`, `nemo_speech_asr_c.dll`, `nemo_speech_nmt.dll`,
  `nemo_speech_nmt_c.dll`, `nemo_speech_speechlm.dll`, `nemo_speech_tts.dll`
- `vcomp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll`

All 20 DLLs are required; several are MSVC runtime libraries and recent
NeMo-Speech.cpp libraries such as `llama-common.dll` and
`nemo_speech_speechlm.dll`.

## Licenses

Upstream `share/licenses/nemo-speech/` files are stored at stable paths:

- `LICENSE` -> `LICENSE.apache-2.0`
- `NOTICE` -> `NOTICE`
- `THIRD_PARTY_NOTICES.md` -> `THIRD_PARTY_NOTICES.md`
- `third_party/` -> `third_party/`

`LICENSE.openmdw-1.1` is the license for the separately downloaded
`Nemotron-3-Diarization.q8_0.gguf` model and is not part of the sidecar release
archive.

## Verification

Run from the repository root after downloading the pinned GGUF model:

```powershell
Get-Item -LiteralPath "$env:TEMP\nemo-speech-0.3.1-windows-x86_64-cpu.zip" |
  Select-Object Name, Length
(Get-FileHash -LiteralPath "$env:TEMP\nemo-speech-0.3.1-windows-x86_64-cpu.zip" -Algorithm SHA256).Hash.ToLower()
& ".\vendor\nemo\nemo-speech.exe" --version
& ".\vendor\nemo\nemo-speech.exe" diarize src-tauri/assets/probes/speech_test.wav --model models/Nemotron-3-Diarization.q8_0.gguf --format json
```

The version command must report `nemo-speech 0.3.1`, and the fixture must return
two segments: `0.000-2.719` and `3.341-5.829`, both speaker `1`.

## Updating

Download the new release archive, verify its exact size and SHA-256 before
copying anything, replace all runtime files and the license paths above, update
the README pin, and run the verification commands plus the sidecar tests.
