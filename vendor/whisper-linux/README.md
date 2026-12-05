# Linux whisper.cpp sidecars

Pinned build of [whisper.cpp](https://github.com/ggml-org/whisper.cpp) used by
the Linux app. Rebuild only when intentionally upgrading the pin; transcription
output must not change between releases without a diff.

- Tag: `v1.9.3` (commit `371b5a7561823ab2bb32142d2751e35e7534727b`)
- Host: Ubuntu 22.04, x86_64, glibc 2.35
- CMake: 3.22.1, GCC 11.4

| File | Backends | SHA-256 |
| --- | --- | --- |
| `whisper-cli` | CPU | `6708545f09e996121992dd830593f28fb80bcd62fba286dd66ac7b6e186ada93` |
| `whisper-cli-vulkan` | Vulkan + CPU | `27cc04f7b96630cd18b3903d54aa5226afe414ae8dc27b2db6d728e952bf6b89` |

Both are statically linked against whisper/ggml (only system C/C++/OpenMP
libraries remain). `whisper-cli-vulkan` additionally requires the Vulkan
loader (`libvulkan.so.1`) and an installed ICD. Without either, the app keeps
using the CPU binary.

## Build

```bash
git clone --depth 1 --branch v1.9.3 https://github.com/ggml-org/whisper.cpp.git
cd whisper.cpp

# CPU
cmake -S . -B build-cpu -DCMAKE_BUILD_TYPE=Release \
  -DBUILD_SHARED_LIBS=OFF -DWHISPER_BUILD_TESTS=OFF \
  -DWHISPER_BUILD_SERVER=OFF -DWHISPER_BUILD_EXAMPLES=ON \
  -DGGML_NATIVE=OFF -DGGML_VULKAN=OFF
cmake --build build-cpu --target whisper-cli -j"$(nproc)"

# Vulkan
cmake -S . -B build-vulkan -DCMAKE_BUILD_TYPE=Release \
  -DBUILD_SHARED_LIBS=OFF -DWHISPER_BUILD_TESTS=OFF \
  -DWHISPER_BUILD_SERVER=OFF -DWHISPER_BUILD_EXAMPLES=ON \
  -DGGML_NATIVE=OFF -DGGML_VULKAN=ON
cmake --build build-vulkan --target whisper-cli -j1
```

Vulkan build prerequisites: `libvulkan-dev`, `spirv-headers`, plus `glslc`
(from the LunarG Vulkan SDK; Ubuntu 22.04 has no `glslc` package). whisper
v1.9.3 needs Vulkan headers new enough for `VK_DRIVER_ID_MESA_DOZEN`; if the
distro headers are older, point `-DVulkan_INCLUDE_DIR` at a newer SDK include
directory. The Vulkan translation units are memory-hungry — use `-j1` and
several GB of swap on small machines.

Then strip and install both binaries here with mode `0755`:

```bash
strip -s build-cpu/bin/whisper-cli
strip -s build-vulkan/bin/whisper-cli
install -m 0755 build-cpu/bin/whisper-cli whisper-cli
install -m 0755 build-vulkan/bin/whisper-cli whisper-cli-vulkan
```

Commit both files with the executable bit set (`git add --chmod=+x`), or the
deb/AppImage will install non-executable sidecars.
