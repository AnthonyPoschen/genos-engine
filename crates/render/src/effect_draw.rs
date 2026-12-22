use crate::{effects::Particle, World};
use genos_scene::{Camera, Scene, Vec3};

/// Replace this frame's world-space effects. Submit an empty slice to clear.
pub fn present(world: &mut World, particles: &[Particle]) {
    world.effects.clear();
    world.effects.extend_from_slice(particles);
}

fn radiance(scene: &Scene, p: &Particle, position: Vec3, view: Vec3) -> [f32; 3] {
    let mut light = scene
        .sky
        .as_ref()
        .map_or([0.08; 3], |sky| sky.color.map(|c| c.max(0.) * 0.35));
    for source in scene.lights() {
        let gain = if genos_scene::is_sun(source) {
            let sun = -source.direction.normalize();
            let forward = view.dot(sun).max(0.);
            sun.y.max(0.).sqrt() * (0.28 + 0.55 * forward.powi(4))
        } else {
            0.25 / (source.position - position).length_squared().max(0.1)
        };
        for (channel, power) in light.iter_mut().zip(source.color) {
            *channel += power.max(0.) * gain;
        }
    }
    std::array::from_fn(|i| (light[i] + p.emission).max(0.) * p.color[i])
}

pub(crate) fn pack(world: &World, camera: &Camera, aspect: f32, bytes: &mut Vec<u8>) {
    bytes.clear();
    if world.effects.is_empty() || camera.parallel_half > 0. {
        return;
    }
    let (right, up, forward) = camera.basis();
    let tan = camera.view_tan.max(0.0001);
    let mut visible = Vec::new();
    for p in &world.effects {
        let [x, y, z] = p.center;
        let position = Vec3::new(x, y, z);
        let d = position - camera.position;
        let v = [d.dot(right), d.dot(up), d.dot(forward)];
        let r = p.radius;
        if !(r > 0. && p.opacity > 0. && v[2] + r > 0. && v[2] - r < camera.far)
            || v[0].abs() > (v[2] + r) * tan * aspect + r
            || v[1].abs() > (v[2] + r) * tan + r
        {
            continue;
        }
        visible.push((v, p, position, d));
    }
    visible.sort_by(|a, b| b.0[2].total_cmp(&a.0[2]));
    for ([x, y, z], p, pos, d) in visible.into_iter().take(1_048_576) {
        let [red, green, blue] = radiance(&world.scene, p, pos, d / d.length().max(0.0001));
        for word in [
            x,
            y,
            z,
            p.radius,
            p.rotation,
            f32::from(u16::try_from(p.seed >> 16).unwrap_or_default()),
            p.density,
            0.,
            red,
            green,
            blue,
            p.opacity,
        ] {
            bytes.extend_from_slice(&word.to_ne_bytes());
        }
    }
}
