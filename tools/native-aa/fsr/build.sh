#!/usr/bin/env bash
# Build from GPUOpen-LibrariesAndSDKs/FidelityFX-SDK v1.1.4 (c6efa6bf).
# Usage: bash build.sh PATH_TO_FIDELITYFX_SDK OUTPUT_DIR [VULKAN_INCLUDE_DIR]
set -euo pipefail
bridge=$(realpath "$(dirname "$0")")
sdk=$(realpath "${1:?expected FidelityFX-SDK v1.1.4 checkout}")
out=$(realpath -m "${2:?expected output directory}")
vk=$(realpath "${3:-/usr/include}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
cd "$sdk/sdk"
# Linux wchar_t occupies four bytes. Enlarge only the opaque storage of
# this private build. The SDK checks sizeof against its internal context.
header=FidelityFX/host/ffx_fsr3upscaler.h
mkdir -p "$work/FidelityFX/host"
sed 's/^#define FFX_FSR3UPSCALER_CONTEXT_SIZE (FFX_SDK_DEFAULT_CONTEXT_SIZE)/#define FFX_FSR3UPSCALER_CONTEXT_SIZE (2 * FFX_SDK_DEFAULT_CONTEXT_SIZE)/' \
    "include/$header" > "$work/$header"

# Build one FP32, LDR, normal-depth permutation per pipeline. Native AA
# uses pixel-space motion without jitter and no sharpening.
compile() {
    glslangValidator --target-env vulkan1.2 -S comp -Os \
        -DFFX_GPU=1 -DFFX_GLSL=1 -DFFX_HALF=0 \
        -Iinclude/FidelityFX/gpu -Iinclude/FidelityFX/gpu/fsr3upscaler \
        -DFFX_FSR3UPSCALER_OPTION_{UPSAMPLE,ACCUMULATE,POSTPROCESSLOCKSTATUS}_SAMPLERS_USE_DATA_HALF=0 \
        -DFFX_FSR3UPSCALER_OPTION_REPROJECT_SAMPLERS_USE_DATA_HALF=1 \
        -DFFX_FSR3UPSCALER_OPTION_{UPSAMPLE_USE_LANCZOS_TYPE=2,REPROJECT_USE_LANCZOS_TYPE=0} \
        -DFFX_FSR3UPSCALER_OPTION_{HDR_COLOR_INPUT=0,LOW_RESOLUTION_MOTION_VECTORS=1} \
        -DFFX_FSR3UPSCALER_OPTION_{JITTERED_MOTION_VECTORS=0,INVERTED_DEPTH=0} \
        -DFFX_FSR3UPSCALER_OPTION_APPLY_SHARPENING="$3" "$1" -o "$work/$2.spv"
    spirv-val --target-env vulkan1.2 "$work/$2.spv"
}
for shader in src/backends/vk/shaders/fsr3upscaler/*.glsl; do
    name=${shader##*/ffx_fsr3upscaler_}
    name=${name%_pass.glsl}
    compile "$shader" "$name" 0
    if [[ $name == accumulate ]]; then
        compile "$shader" accumulate_sharpen 1
    fi
done
rustc --edition=2021 "$bridge/generate.rs" -o "$work/generate"
(cd "$work"; ./generate > blobs.cpp)
# The SDK packs the Vulkan context after its resource array without
# accounting for EffectContext alignment. Reserve the padding in bridge.cpp.
sed '/backendContext->pEffectContexts = (BackendContext_VK::EffectContext\*)pMem;/i\
        pMem = (uint8_t*)FFX_ALIGN_UP((uintptr_t)pMem, alignof(BackendContext_VK::EffectContext));' \
    src/backends/vk/ffx_vk.cpp > "$work/vulkan.cpp"
clang++ -std=c++17 -fms-extensions -fPIC -O2 -I"$vk" -I"$work" -Iinclude \
    -Isrc/shared -Isrc/backends/shared -DFFX_FSR3UPSCALER \
    -include "$bridge/compat.h" -include FidelityFX/host/ffx_util.h \
    -shared -Wl,-z,defs -o "$work/libgenos_fsr.so" "$bridge/bridge.cpp" "$work/blobs.cpp" \
    src/shared/{ffx_message,ffx_object_management,ffx_breadcrumbs_list}.cpp \
    "$work/vulkan.cpp" src/components/fsr3upscaler/ffx_fsr3upscaler.cpp -lvulkan
cp "$work/libgenos_fsr.so" "$out/"
cp "$sdk/LICENSE.txt" "$out/FidelityFX-LICENSE.txt"
