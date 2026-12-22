"""Reflect the fixed Native AA shaders into FidelityFX host descriptors."""
import re
import subprocess
from pathlib import Path

print("""
#include <ffx_shader_blobs.h>
#include <FidelityFX/host/ffx_fsr3upscaler.h>
#include <FidelityFX/host/backends/vk/ffx_vk.h>

// This build has no frame-generation swapchain or wave-size override.
FfxErrorCode ffxSetFrameGenerationConfigToSwapchainVK(FfxFrameGenerationConfig const*) {
    return FFX_ERROR_INVALID_ARGUMENT;
}
FfxErrorCode ffxIsWave64(FfxEffect, uint32_t, bool& wave) {
    wave = false;
    return FFX_OK;
}
FfxErrorCode ffxGetPermutationBlobByIndex(FfxEffect effect, FfxPass pass, FfxBindStage,
                                          uint32_t, FfxShaderBlob* out) {
    if (effect != FFX_EFFECT_FSR3UPSCALER) return FFX_ERROR_INVALID_ARGUMENT;
    switch(pass) {
""")
for path in sorted(Path().glob("*.spv")):
    name = path.stem.replace("autogen_reactive", "generate_reactive").upper()
    print("case FFX_FSR3UPSCALER_PASS_" + name + ": {")
    spirv = subprocess.check_output(["spirv-dis", "--raw-id", path], text=True)
    names = dict(re.findall(r'OpName (%\d+) "(.*?)"', spirv))
    bindings = re.findall(r"OpDecorate (%\d+) Binding (\d+)", spirv)
    binary = ",".join(map(str, path.read_bytes()))
    print("alignas(4) static const uint8_t bytes[]={" + binary + "};")
    counts = []
    pointers = []
    # Samplers use SDK-owned immutable bindings. The remaining resources
    # are scalars in descriptor set zero, in FfxShaderBlob field order.
    for prefix in ["cb", "r_", "rw_"]:
        rows = [(names[key], slot) for key, slot in bindings if names[key].startswith(prefix)]
        if not rows:
            raise ValueError(f"{path} has no {prefix} resources")
        counts.append(str(len(rows)))
        for field, kind, values in [
            ("names", "char*", [f'"{n}"' for n, _ in rows]),
            ("slots", "uint32_t", [s for _, s in rows]),
            ("counts", "uint32_t", ["1"] * len(rows)),
            ("spaces", "uint32_t", ["0"] * len(rows)),
        ]:
            pointers.append(prefix + field)
            print(f"static const {kind} {prefix}{field}[]={{" + ",".join(values) + "};")
    fields = ",".join(counts + ["0"] * 4 + pointers)
    print("static const FfxShaderBlob blob={bytes,sizeof(bytes)," + fields + "};")
    print("memcpy(out,&blob,sizeof(blob));return FFX_OK;}")
print("default:return FFX_ERROR_INVALID_ARGUMENT;}}")
