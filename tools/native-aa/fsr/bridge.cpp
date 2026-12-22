// Native AA only. FSR 3.1.4 upscaler, single Vulkan device, no frame interpolation.
#include <FidelityFX/host/backends/vk/ffx_vk.h>
#include <FidelityFX/host/ffx_fsr3upscaler.h>
#include <cstdlib>
#include <cstddef>
#include <memory>

namespace {
PFN_vkVoidFunction VKAPI_CALL resolve(VkDevice device, const char *name) {
    auto fn = vkGetDeviceProcAddr(device, name);
    if (!fn && std::strcmp(name, "vkGetBufferMemoryRequirements2KHR") == 0)
        return vkGetDeviceProcAddr(device, "vkGetBufferMemoryRequirements2");
    return fn;
}
struct Context {
    FfxFsr3UpscalerContext upscaler{};
    FfxInterface backend{};
    FfxResourceInternal shared[3]{};
    FfxDimensions2D size{};
    void *scratch = nullptr;
    bool ready = false;
    unsigned allocated = 0;

    ~Context() {
        while (allocated)
            backend.fpDestroyResource(&backend, shared[--allocated], 0);
        if (ready)
            ffxFsr3UpscalerContextDestroy(&upscaler);
        free(scratch);
    }
    FfxResource image(VkImage handle, FfxSurfaceFormat format, bool output = false) const {
        FfxResourceDescription desc{FFX_RESOURCE_TYPE_TEXTURE2D,
                                    format,
                                    size.width,
                                    size.height,
                                    1,
                                    1,
                                    FFX_RESOURCE_FLAGS_NONE,
                                    output ? FFX_RESOURCE_USAGE_UAV : FFX_RESOURCE_USAGE_READ_ONLY};
        return ffxGetResourceVK(handle, desc, nullptr,
                                output ? FFX_RESOURCE_STATE_UNORDERED_ACCESS
                                       : FFX_RESOURCE_STATE_COMPUTE_READ);
    }
};
} // namespace
extern "C" int genos_fsr_create(void **out, VkInstance, VkPhysicalDevice physical, VkDevice device, uint32_t width,
                                uint32_t height) {
    if (!out || !physical || !device || !width || !height)
        return FFX_ERROR_INVALID_ARGUMENT;
    *out = nullptr;
    std::unique_ptr<Context> c(new (std::nothrow) Context);
    if (!c)
        return FFX_ERROR_OUT_OF_MEMORY;
    VkDeviceContext vk{device, physical, resolve};
    // EffectContext is alignas(32), stricter than Linux max_align_t.
    constexpr size_t contextAlignment = 32;
    const size_t bytes = ffxGetScratchMemorySizeVK(physical, 1) + contextAlignment - 1;
    c->scratch = calloc(1, bytes);
    if (!c->scratch)
        return FFX_ERROR_OUT_OF_MEMORY;
    auto status = ffxGetInterfaceVK(&c->backend, ffxGetDeviceVK(&vk), c->scratch, bytes, 1);
    if (status != FFX_OK)
        return status;
    FfxFsr3UpscalerContextDescription desc{};
    desc.backendInterface = c->backend;
    desc.maxUpscaleSize = desc.maxRenderSize = c->size = {width, height};
    status = ffxFsr3UpscalerContextCreate(&c->upscaler, &desc);
    if (status != FFX_OK)
        return status;
    c->ready = true;
    FfxFsr3UpscalerSharedResourceDescriptions shared{};
    status = ffxFsr3UpscalerGetSharedResourceDescriptions(&c->upscaler, &shared);
    if (status != FFX_OK)
        return status;
    for (auto resource :
         {shared.dilatedDepth, shared.dilatedMotionVectors, shared.reconstructedPrevNearestDepth}) {
        status = c->backend.fpCreateResource(&c->backend, &resource, 0, &c->shared[c->allocated]);
        if (status != FFX_OK)
            return status;
        ++c->allocated;
    }
    *out = c.release();
    return FFX_OK;
}

extern "C" int genos_fsr_eval(void *handle, VkCommandBuffer cmd, VkImage color, VkImage depth, VkImage motion,
                              VkImage output, float jitterX, float jitterY, float deltaMs, float nearPlane,
                              float farPlane, float fovYRadians, uint32_t reset) {
    if (!handle || !cmd || !color || !depth || !motion || !output)
        return FFX_ERROR_INVALID_ARGUMENT;
    auto &c = *static_cast<Context *>(handle);
    FfxFsr3UpscalerDispatchDescription d{};
    d.commandList = ffxGetCommandListVK(cmd);
    d.color = c.image(color, FFX_SURFACE_FORMAT_R16G16B16A16_FLOAT);
    d.depth = c.image(depth, FFX_SURFACE_FORMAT_R32_FLOAT);
    d.motionVectors = c.image(motion, FFX_SURFACE_FORMAT_R16G16_FLOAT);
    d.output = c.image(output, FFX_SURFACE_FORMAT_R16G16B16A16_FLOAT, true);
    d.dilatedDepth = c.backend.fpGetResource(&c.backend, c.shared[0]);
    d.dilatedMotionVectors = c.backend.fpGetResource(&c.backend, c.shared[1]);
    d.reconstructedPrevNearestDepth = c.backend.fpGetResource(&c.backend, c.shared[2]);
    d.renderSize = d.upscaleSize = c.size;
    d.jitterOffset = {jitterX, jitterY};
    d.motionVectorScale = {1.f, 1.f};
    d.frameTimeDelta = deltaMs;
    d.preExposure = 1.f;
    d.reset = reset != 0;
    d.cameraNear = nearPlane;
    d.cameraFar = farPlane;
    d.cameraFovAngleVertical = fovYRadians;
    d.viewSpaceToMetersFactor = 1.f;
    return ffxFsr3UpscalerContextDispatch(&c.upscaler, &d);
}

extern "C" void genos_fsr_destroy(void *handle) { delete static_cast<Context *>(handle); }
