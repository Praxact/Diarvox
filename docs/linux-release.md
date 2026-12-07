# Release Diarvox for Linux

This guide produces the Linux AppImage and Debian package, stages them for the
website, and verifies the native helpers before publishing. It assumes a clean
Ubuntu 22.04 checkout with the dependencies listed in the
[Linux build workflow](../.github/workflows/linux.yml). The draft release notes
and changelog text live in [`linux-release-notes.md`](linux-release-notes.md).

## 1. Bump the version

Edit `shared/app-version.json` only. Then sync every file that embeds the
version:

```bash
node scripts/sync-version.mjs
```

This updates `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, and the
Windows/Linux filenames in `website/src/site.ts`. Do not edit those version
strings by hand.

## 2. Build the native helpers

```bash
node scripts/build-linux-key-listener.mjs
node scripts/build-linux-system-audio.mjs
```

The second script needs `pkg-config`, `libpipewire-0.3-dev`, and
`libglib2.0-dev`. Both scripts honor `CFLAGS`; CI sets
`CFLAGS="-march=x86-64 -mtune=generic"` so the helpers run on older CPUs.

## 3. Fetch the bundled base model

The Linux bundle ships `models/ggml-base.bin` so first-run transcription works
offline. If it is not already present:

```bash
mkdir -p models
curl --fail --location --retry 3 \
  --output models/ggml-base.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin
echo "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe  models/ggml-base.bin" \
  | sha256sum --check --strict -
```

The checksum pins the multilingual base model (147,951,465 bytes). Update it
deliberately if the model is ever changed.

## 4. Build the bundles

```bash
npm ci
npx tauri build --bundles appimage,deb
```

Expected output:

- `src-tauri/target/release/bundle/appimage/Diarvox_<version>_amd64.AppImage`
- `src-tauri/target/release/bundle/deb/Diarvox_<version>_amd64.deb`

The Linux resources are declared in `src-tauri/tauri.linux.conf.json`. If the
helper or model paths are wrong, the build fails rather than silently shipping
an incomplete bundle.

## 5. Stage the website downloads

```bash
node scripts/stage-linux-installer.mjs
```

The script:

1. Requires exactly one AppImage and one `.deb` matching the synced version.
2. Copies them to `website/public/downloads/linux/`.
3. Removes stale bundles from previous versions.
4. Writes `SHA256SUMS` and verifies each staged copy against the build.

Verify independently:

```bash
cd website/public/downloads/linux
sha256sum --check SHA256SUMS
```

## 6. Verify the packaged helpers

Before uploading, confirm the helpers are present and executable inside each
bundle. The CI workflow does this automatically; for a manual check:

```bash
appimage=$(find src-tauri/target/release/bundle/appimage -maxdepth 1 -name '*.AppImage' | head -n 1)
chmod +x "$appimage"
"$appimage" --appimage-extract
find squashfs-root -type f \( -name linux-key-listener -o -name linux-system-audio-helper \)

deb=$(find src-tauri/target/release/bundle/deb -maxdepth 1 -name '*.deb' | head -n 1)
dpkg-deb --contents "$deb" | grep -E 'linux-(key-listener|system-audio-helper)'
```

Both helpers must have executable mode. A missing helper means the Tauri
resource list or the helper build step is wrong.

## 7. Use CI artifacts or publish manually

Open a pull request or run the **Linux build** workflow manually. It builds the
helpers and bundles, runs the checksum staging, and uploads
`diarvox-linux-x64` for 14 days. Pull-request builds do not publish anything.

To publish, download that artifact and copy its three files to
`website/public/downloads/linux/` on the website branch:

```text
Diarvox_<version>_amd64.AppImage
Diarvox_<version>_amd64.deb
SHA256SUMS
```

The website links in `website/src/site.ts` already point at those names. Keep
the Windows installer in `website/public/downloads/` as before.

Optional GPG signing:

```bash
cd website/public/downloads/linux
gpg --armor --detach-sign --output SHA256SUMS.asc SHA256SUMS
```

Publish `SHA256SUMS.asc` next to the bundles if you sign. Users verify with:

```bash
sha256sum --check SHA256SUMS
gpg --verify SHA256SUMS.asc SHA256SUMS
```

## 8. Roll back a bad release

1. Restore the previous AppImage, `.deb`, and `SHA256SUMS` from the website
   deployment history.
2. Revert `shared/app-version.json` and run `node scripts/sync-version.mjs`.
3. Rebuild or re-stage the previous bundles; do not hand-edit filenames.
4. Redeploy the website and confirm both Linux links download the restored
   files.

## Linux icons

`bundle.icon` ships 16–512 px PNGs in addition to the Windows and macOS icon
files. Tauri installs them into the hicolor theme for the `.deb` and includes
them in the AppImage; the generated desktop entry uses `Icon=Diarvox`.

- An installed `.deb` should show the logo in the app menu and dock. If an old
  generic icon is cached, log out and back in to refresh the desktop cache.
- A raw `.AppImage` file in GNOME Files commonly shows a generic executable
  icon even when the AppImage contains `.DirIcon` and a desktop entry. That is
  a file-manager integration limitation, not a bundle failure. AppImageLauncher
  or GearLever can add an integrated launcher with the icon.

## Release constraints

- Speaker labeling (diarization) is unavailable on Linux in this release. The
  UI reports it as unsupported instead of failing mid-download.
- Local Vulkan transcription requires a working Vulkan driver and the bundled
  `whisper-cli-vulkan`; without one, Diarvox falls back to the CPU binary.
- Cloud provider keys require a running Secret Service (GNOME Keyring or
  KWallet). Headless sessions cannot store keys.
- System-audio capture requires PipeWire at runtime; the helper is linked
  against the system PipeWire libraries rather than bundling them.
