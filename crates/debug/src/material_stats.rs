//! The `get_material_stats` reply: the streamer counters, how many textures
//! it holds, the finest resident mip of the first, and the texture streaming
//! probe (each atlas's wanted, resident and shown mip, then each draw's own
//! wanted mip). Level 0 is full detail.

use genos_mcp::json::Value;
use genos_render::Renderer;

use crate::value::{list, num, obj, text};

pub(crate) fn value(renderer: &Renderer) -> Value {
    let stats = renderer.material_stats();
    let (textures, finest) = renderer.material_residency();
    let stream = renderer.stream_probe().lines().into_iter().map(text).collect();
    obj(vec![
        ("committed", num(u64_to_f64(stats.committed))),
        ("budget", num(u64_to_f64(stats.budget))),
        ("refused", num(f64::from(stats.refused))),
        ("evictions", num(f64::from(stats.evictions))),
        ("thrash", num(f64::from(stats.thrash))),
        ("holes", num(f64::from(stats.holes))),
        ("rate", num(u64_to_f64(stats.rate))),
        ("stream_ms", num(f64::from(stats.stream_ms))),
        ("text", text(stats.line())),
        ("textures", num(u64_to_f64(u64::try_from(textures).unwrap_or(u64::MAX)))),
        (
            "finest_resident",
            finest.map_or(Value::Null, |level| num(f64::from(level))),
        ),
        ("stream", list(stream)),
    ])
}

/// Byte counts and rates stay far below 2^53, where an f64 is exact.
fn u64_to_f64(value: u64) -> f64 {
    let high = u32::try_from(value >> 32).unwrap_or(u32::MAX);
    let low = u32::try_from(value & u64::from(u32::MAX)).unwrap_or(u32::MAX);
    f64::from(high) * 4_294_967_296.0 + f64::from(low)
}
