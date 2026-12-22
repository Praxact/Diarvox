# Linux NeMo-Speech.cpp sidecar

Pinned NeMo-Speech.cpp CPU runtime for the Linux x86_64 speaker-labeling
feature. The upstream archive targets Ubuntu 22.04+ (glibc 2.35 or compatible)
x86_64 systems.

- Tag: `v0.3.1`
- Asset: `nemo-speech-0.3.1-linux-x86_64-cpu.tar.gz`
- Source: `https://github.com/NVIDIA/NeMo-Speech.cpp/releases/download/v0.3.1/nemo-speech-0.3.1-linux-x86_64-cpu.tar.gz`
- Size: `9,620,111` bytes
- Archive SHA-256: `3613e32436ed8a760b6faafdb70121c53fe2a39341df33182fd946685d712e68`

## Layout

- `bin/nemo-speech` (executable, mode `0755`)
- `lib/` — 29 shared-library files
- `LICENSE.apache-2.0`, `NOTICE`, `THIRD_PARTY_NOTICES.md`,
  `LICENSE.openmdw-1.1`
- `third_party/`

Do not copy `include/`, `share/doc/`, `share/nemo-speech/`, or `lib/cmake/` from
the archive.

The upstream archive uses relative symlinks in `lib/`. They are materialized as
regular files in this repository so checkouts and packaging do not depend on
symlink support:

- Real files (16): `libatomic.so.1`, `libgcc_s.so.1`, `libggml-base.so.0.25.1`,
  `libggml-cpu.so.0.25.1`, `libggml.so.0.25.1`, `libgomp.so.1`,
  `libllama-common.so.0.5.0`, `libllama.so.0.5.0`, `libnemo_speech_asr.so`,
  `libnemo_speech_asr_c.so.2`, `libnemo_speech_nmt.so`,
  `libnemo_speech_nmt_c.so.1`, `libnemo_speech_speechlm.so`,
  `libnemo_speech_text_normalization.so`, `libnemo_speech_tts.so.1`,
  `libstdc++.so.6`
- Materialized aliases (13): `libggml.so`, `libggml.so.0`,
  `libggml-base.so`, `libggml-base.so.0`, `libggml-cpu.so`,
  `libggml-cpu.so.0`, `libllama.so`, `libllama.so.0`, `libllama-common.so`,
  `libllama-common.so.0`, `libnemo_speech_asr_c.so`,
  `libnemo_speech_nmt_c.so`, `libnemo_speech_tts.so`

Keep `bin/` and `lib/` as siblings. `nemo-speech` uses the upstream
`RPATH=$ORIGIN/../lib` to resolve every bundled library; do not set
`LD_LIBRARY_PATH` or move the libraries into another directory.

## Licenses

Upstream `share/licenses/nemo-speech/` files are stored at stable paths:

- `LICENSE` -> `LICENSE.apache-2.0`
- `NOTICE` -> `NOTICE`
- `THIRD_PARTY_NOTICES.md` -> `THIRD_PARTY_NOTICES.md`
- `third_party/` -> `third_party/`

`LICENSE.openmdw-1.1` is copied unchanged from `vendor/nemo/` for the separately
downloaded `Nemotron-3-Diarization.q8_0.gguf` model. It is not part of the
sidecar release archive.

## Verification

Run from the repository root in a Linux checkout with the pinned GGUF model:

```bash
# Run from the directory containing the downloaded archive.
stat -c '%s' nemo-speech-0.3.1-linux-x86_64-cpu.tar.gz
sha256sum nemo-speech-0.3.1-linux-x86_64-cpu.tar.gz

test -x vendor/nemo-linux/bin/nemo-speech
vendor/nemo-linux/bin/nemo-speech --version
readelf -d vendor/nemo-linux/bin/nemo-speech | grep -E 'RPATH|RUNPATH'
if ldd vendor/nemo-linux/bin/nemo-speech | grep -q 'not found'; then
  ldd vendor/nemo-linux/bin/nemo-speech
  exit 1
fi
vendor/nemo-linux/bin/nemo-speech diarize src-tauri/assets/probes/speech_test.wav --model models/Nemotron-3-Diarization.q8_0.gguf --format json
```

The version command must report `nemo-speech 0.3.1`, `readelf` must report an
`$ORIGIN/../lib` RPATH, `ldd` must report no missing libraries, and the fixture
must return two segments: `0.000-2.719` and `3.341-5.829`, both speaker `1`.

## Updating

Download the new release archive, verify its exact size and SHA-256 before
copying anything, replace the runtime files and license paths above, materialize
any new symlinks as regular files, update the README pin and executable bit
(`git add --chmod=+x vendor/nemo-linux/bin/nemo-speech`), and run the verification
commands plus the sidecar tests.
