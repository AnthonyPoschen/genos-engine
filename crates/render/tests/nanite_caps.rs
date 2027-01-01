use genos_render::nanite_raster::{ActiveRasterTier, DeviceRasterCaps};
use genos_render::Renderer;
use genos_scene::RasterPath;

#[test]
fn probes_and_enables_nanite_device_caps() -> Result<(), String> {
    let renderer = Renderer::open_offscreen(128, 128)?;
    let device_name = renderer.device_name();
    let caps: DeviceRasterCaps = renderer.nanite_raster_caps();
    let draw_indirect_count = renderer.draw_indirect_count_supported();
    let auto_tier = renderer.nanite_active_tier(RasterPath::Auto);

    println!("device_name={device_name:?}");
    println!("nanite_raster_caps={caps:?}");
    println!("draw_indirect_count_supported={draw_indirect_count}");
    println!("nanite_active_tier(Auto)={auto_tier:?}");

    assert!(
        caps.subgroup_size >= 4,
        "subgroup_size must be >= 4, got {}",
        caps.subgroup_size
    );
    assert!(
        caps.supports_tier(auto_tier),
        "selected auto tier {auto_tier:?} must be supported by {caps:?}"
    );

    if device_name.contains("RTX 4070") {
        assert!(caps.vulkan_1_3, "RTX 4070 must report Vulkan 1.3+");
        assert!(caps.shader_int64, "RTX 4070 must enable shaderInt64");
        assert!(
            caps.atomic_int64_buffer,
            "RTX 4070 must enable 64-bit buffer atomics"
        );
        assert!(caps.mesh_shader, "RTX 4070 must enable VK_EXT_mesh_shader");
        assert_eq!(
            auto_tier,
            ActiveRasterTier::Tier3SwComputeAndVoxels,
            "RTX 4070 must select Tier 3 under RasterPath::Auto"
        );
    }

    if device_name.to_ascii_lowercase().contains("llvmpipe") {
        assert!(
            caps.vulkan_1_3,
            "lavapipe (Mesa) is expected to report Vulkan 1.3+"
        );
    }

    Ok(())
}
