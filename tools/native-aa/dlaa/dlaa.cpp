// Optional local Linux NGX bridge. The renderer owns the command buffer and
// images, and retires both flights before destroying this context or its views.
#include <vulkan/vulkan.h>
#include <nvsdk_ngx_helpers_vk.h>
#include <cstdio>
#include <new>

namespace {
constexpr const char *project = "7081824c-3b64-4366-972d-7b9009881610";
constexpr const wchar_t *path = NGX_PATH;
constexpr VkFormat formats[] = {VK_FORMAT_R16G16B16A16_SFLOAT, VK_FORMAT_R32_SFLOAT,
    VK_FORMAT_R16G16_SFLOAT, VK_FORMAT_R16G16B16A16_SFLOAT};
constexpr VkImageSubresourceRange range{VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};

struct Context {
    VkDevice device;
    uint32_t width, height;
    NVSDK_NGX_FeatureCommonInfo info{};
    NVSDK_NGX_Parameter *params{};
    NVSDK_NGX_Handle *feature{};
    bool initialized{};
    // One set of images per in-flight frame at most. The image set must
    // remain alive until destruction, even if a given frame isn't displayed.
    struct Entry { VkImage image; VkImageView view; };
    Entry views[4][2]{};

    ~Context() {
        if (feature) NVSDK_NGX_VULKAN_ReleaseFeature(feature);
        if (params) NVSDK_NGX_VULKAN_DestroyParameters(params);
        if (initialized) NVSDK_NGX_VULKAN_Shutdown1(device);
        for (auto &pair : views) for (auto &entry : pair)
            if (entry.view) vkDestroyImageView(device, entry.view, nullptr);
    }

    VkImageView view(int binding, VkImage image) {
        for (auto &entry : views[binding]) {
            if (entry.image == image) return entry.view;
            if (entry.image) continue;
            VkImageViewCreateInfo desc{};
            desc.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
            desc.image = image;
            desc.viewType = VK_IMAGE_VIEW_TYPE_2D;
            desc.format = formats[binding];
            desc.subresourceRange = range;
            VkImageView result{};
            if (vkCreateImageView(device, &desc, nullptr, &result) != VK_SUCCESS) break;
            entry = {image, result};
            return result;
        }
        return VK_NULL_HANDLE;
    }
};
int failure(const char *stage, NVSDK_NGX_Result status) {
    std::fprintf(stderr, "genos DLAA %s failed (NGX 0x%x)\n", stage, unsigned(status));
    return NVSDK_NGX_FAILED(status) ? int(status) : -1;
}
}

extern "C" int genos_dlaa_create(void **out, VkInstance instance, VkPhysicalDevice physical,
                                VkDevice device, uint32_t width, uint32_t height) {
    *out = nullptr;
    auto *ctx = new (std::nothrow) Context{device, width, height};
    if (!ctx) return -1;
    ctx->info.PathListInfo = {&path, 1};
    auto status = NVSDK_NGX_VULKAN_Init_with_ProjectID(project, NVSDK_NGX_ENGINE_TYPE_CUSTOM,
        "1.0", L".", instance, physical, device, vkGetInstanceProcAddr, vkGetDeviceProcAddr, &ctx->info);
    if (NVSDK_NGX_FAILED(status)) {
        delete ctx;
        return failure("init", status);
    }
    ctx->initialized = true;
    status = NVSDK_NGX_VULKAN_GetCapabilityParameters(&ctx->params);
    int available = 0;
    if (NVSDK_NGX_SUCCEED(status))
        status = ctx->params->Get(NVSDK_NGX_Parameter_SuperSampling_Available, &available);
    if (NVSDK_NGX_FAILED(status) || !available) {
        delete ctx;
        return failure("capability", status);
    }
    *out = ctx;
    return 0;
}

extern "C" int genos_dlaa_eval(void *opaque, VkCommandBuffer cmd, VkImage color, VkImage depth,
        VkImage motion, VkImage output, float jitterX, float jitterY, float deltaMs,
        float, float, float, uint32_t reset) {
    auto &ctx = *static_cast<Context *>(opaque);
    if (!ctx.feature) {
        NVSDK_NGX_DLSS_Create_Params p{};
        p.Feature.InWidth = p.Feature.InTargetWidth = ctx.width;
        p.Feature.InHeight = p.Feature.InTargetHeight = ctx.height;
        p.Feature.InPerfQualityValue = NVSDK_NGX_PerfQuality_Value_DLAA;
        p.InFeatureCreateFlags = NVSDK_NGX_DLSS_Feature_Flags_MVLowRes |
                                  NVSDK_NGX_DLSS_Feature_Flags_AutoExposure;
        auto status = NGX_VULKAN_CREATE_DLSS_EXT1(ctx.device, cmd, 1, 1, &ctx.feature, ctx.params, &p);
        if (NVSDK_NGX_FAILED(status)) return failure("create", status);
        reset = 1;
    }
    VkImage images[] = {color, depth, motion, output};
    NVSDK_NGX_Resource_VK resources[4]{};
    for (int i = 0; i < 4; ++i) {
        VkImageView view = ctx.view(i, images[i]);
        if (!view) return -2;
        resources[i] = NVSDK_NGX_Create_ImageView_Resource_VK(view, images[i], range, formats[i],
                                                                ctx.width, ctx.height, i == 3);
    }
    NVSDK_NGX_VK_DLSS_Eval_Params params{};
    params.Feature.pInColor = &resources[0];
    params.pInDepth = &resources[1];
    params.pInMotionVectors = &resources[2];
    params.Feature.pInOutput = &resources[3];
    params.InJitterOffsetX = jitterX;
    params.InJitterOffsetY = jitterY;
    params.InMVScaleX = params.InMVScaleY = 1.0f;
    params.InReset = reset;
    params.InRenderSubrectDimensions = {ctx.width, ctx.height};
    params.InFrameTimeDeltaInMsec = deltaMs;
    auto status = NGX_VULKAN_EVALUATE_DLSS_EXT(cmd, ctx.feature, ctx.params, &params);
    return NVSDK_NGX_FAILED(status) ? failure("evaluate", status) : 0;
}

extern "C" void genos_dlaa_destroy(void *opaque) {
    delete static_cast<Context *>(opaque);
}
