use super::*;

/// The low-spec SH storage knob is one value in two places: the shader's
/// layout and the buffer Rust allocates for it must agree.
#[test]
fn sh_storage_knob_matches_the_shader_and_sizes_the_cache() {
    let glsl = include_str!("../shaders/lighting_cache_slots.glsl");
    let line = glsl
        .lines()
        .find(|l| l.starts_with("const bool LIGHTING_SH_HALF"))
        .expect("LIGHTING_SH_HALF in lighting_cache_slots.glsl");
    assert_eq!(line.contains("true"), LIGHTING_SH_HALF, "{line}");
    let tail = LIGHTING_CACHE_SLOT_BYTES - 23 * 16;
    let sh_bytes = if LIGHTING_SH_HALF { 24 } else { 48 };
    let pad = if LIGHTING_SH_HALF { 24 } else { 0 };
    assert_eq!(tail, sh_bytes + pad + 16 + CASCADE_BIN_BYTES);
    let rays = glsl
        .lines()
        .find(|l| l.starts_with("const uint LIGHTING_CACHE_RAYS"))
        .expect("LIGHTING_CACHE_RAYS in lighting_cache_slots.glsl");
    assert!(rays.contains(&format!("= {LIGHTING_CACHE_RAYS}u;")), "{rays}");
    assert_eq!(u64::from(crate::cache_probe::SLOTS), LIGHTING_CACHE_SLOTS);
}
