# Native-resolution SDK adapters

Genos loads optional Linux x86-64 Vulkan adapters from beside the executable.
Build the editor and each desired adapter before starting the process.
The engine uses Vulkan 1.2 when an adapter is installed. Keep the executable
directory trusted. Restart after installing or removing a library.

## FSR Native AA

Use [FidelityFX SDK v1.1.4](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/tree/v1.1.4)
with clang++, Python 3, glslangValidator, SPIR-V Tools, Vulkan headers and
the Vulkan loader. The last argument defaults to /usr/include.

```sh
bash tools/native-aa/fsr/build.sh /path/to/FidelityFX-SDK target/release /path/to/Vulkan-Headers/include
target/release/genos-editor --aa fsr
```

The adapter builds AMD's FSR 3.1.4 upscaler with equal input and output
dimensions. It uses FP32, normal depth, LDR colour, pixel motion and no
frame generation. The script builds in a temporary directory, corrects
Linux storage size and alignment for the SDK and emits the upstream license
alongside the library. Keep that license with any copy. The Vulkan device
must support subgroup quad operations and storage image extended formats
and writes without a format.

## Checking a build

Run the same camera path with `--aa fxaa`, `--aa taa` and the installed
adapter. Use `--gpu-times 1` to measure the AA span including format
conversion and copies. For visual checks use `--frames 96 --capture-frames`
in a separate run. Compare the moving frames as well as the settled view.
A requested missing adapter produces a load error on a temporal draw.

The adapters receive post-tonemap colour in RGBA16F, normalised device
depth in R32F and current-to-previous unjittered pixel displacements in
RG16F. The result is repacked with the input alpha. The camera accounts
for motion of static surfaces. Moving objects lack individual velocities.
Use the renderer record for the scope, debug and format exclusions.

## NVIDIA DLAA

Use the [NVIDIA DLSS v310.9.16 SDK](https://github.com/NVIDIA/DLSS/tree/v310.9.16)
with Vulkan headers, a C++17 compiler and the Vulkan loader on Linux x86-64.
Read the [SDK terms](https://github.com/NVIDIA/DLSS/blob/v310.9.16/LICENSE.txt)
before use. The bridge uses the release runtime from that checkout.
Keep it in place or supply a persistent runtime directory as the third argument. This recipe is for local development only.

```sh
CPLUS_INCLUDE_PATH=/path/to/Vulkan-Headers/include bash tools/native-aa/dlaa/build.sh /path/to/DLSS target/release/libgenos_dlaa.so
target/release/genos-editor --aa dlaa
```

The installer does not bundle any NVIDIA files in the source repository.
The renderer requests NVX binary import, NVX image view handles, KHR push
descriptors and buffer device address on devices listing all four extensions.
The SDK checks GPU availability on initialization. DLAA renders at the same
input and output extent and uses the same motion and depth inputs as FSR.
