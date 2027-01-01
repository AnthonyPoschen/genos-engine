use crate::{effects::Particle, World};
use genos_scene::{Camera, Vec3};

/// Replace this frame's world-space effects. Submit an empty slice to clear.
pub fn present(world: &mut World, particles: &[Particle]) {
    world.effect_stream = None;
    world.effects.clear();
    world.effects.extend_from_slice(particles);
}

pub(crate) fn pack(
    world: &World,
    camera: &Camera,
    aspect: f32,
    transport: bool,
    bytes: &mut Vec<u8>,
) {
    bytes.clear();
    if world.effects.is_empty() || camera.parallel_half > 0. {
        return;
    }
    let (right, up, forward) = camera.basis();
    let tan = camera.view_tan.max(0.0001);
    let mut visible = Vec::new();
    for p in &world.effects {
        let [cx, cy, cz] = p.center;
        let position = Vec3::new(cx, cy, cz);
        let d = position - camera.position;
        let v = [d.dot(right), d.dot(up), d.dot(forward)];
        let r = p.radius;
        if !(r > 0. && p.opacity > 0.) {
            continue;
        }
        let on_screen = v[2] + r > 0.
            && v[2] - r < camera.far
            && v[0].abs() <= (v[2] + r) * tan * aspect + r
            && v[1].abs() <= (v[2] + r) * tan + r;
        if !on_screen && (!transport || p.density <= 0. || d.length() > 56. + r) {
            continue;
        }
        // Negative radii mark lighting-only sources in a static draw.
        visible.push((v, p, if on_screen { r } else { -r }));
    }
    visible.sort_by(|a, b| b.0[2].total_cmp(&a.0[2]));
    for ([x, y, z], p, radius) in visible.into_iter().take(1_048_576) {
        let [red, green, blue] = p.color;
        for word in [
            x,
            y,
            z,
            radius,
            p.rotation,
            f32::from(u16::try_from(p.seed >> 16).unwrap_or_default()),
            p.density,
            p.emission,
            red,
            green,
            blue,
            p.opacity,
        ] {
            bytes.extend_from_slice(&word.to_ne_bytes());
        }
    }
}
