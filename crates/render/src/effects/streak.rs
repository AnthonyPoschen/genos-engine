use genos_scene::{Camera, Vec3};

/// A short motion exposure in metres. Keep the displacement separate
/// from the centre so sub-centimetre detail survives at large map offsets.
#[derive(Clone, Copy, Debug)]
pub struct Streak {
    pub center: Vec3,
    pub half_motion: Vec3,
    pub radius: f32,
    /// Scene-linear reflected radiance, before display exposure.
    pub color: [f32; 3],
    pub opacity: f32,
}

/// Append after ordinary particle records. Cull before upload and use the
/// same view basis as the depth image, including camera roll.
pub(crate) fn pack_streaks(
    streaks: &[Streak],
    camera: &Camera,
    aspect: f32,
    bytes: &mut Vec<u8>,
) -> u32 {
    if camera.parallel_half > 0. || streaks.is_empty() {
        return 0;
    }
    let (right, up, forward) = camera.basis();
    let mut count = 0;
    for streak in streaks {
        let d = streak.center - camera.position;
        let v = streak.half_motion;
        let z = d.dot(forward);
        let x = d.dot(right);
        let y = d.dot(up);
        let bound = v.length() + streak.radius;
        let half = (z + bound) * camera.view_tan;
        if !(z > bound
            && z - bound < camera.far
            && x.abs() <= half * aspect + bound
            && y.abs() <= half + bound
            && streak.radius > 0.
            && streak.opacity > 0.)
        {
            continue;
        }
        let [r, g, b] = streak.color;
        for word in [
            x,
            y,
            z,
            streak.radius,
            v.dot(right),
            v.dot(up),
            v.dot(forward),
            0.,
            r,
            g,
            b,
            streak.opacity.min(1.),
        ] {
            bytes.extend_from_slice(&word.to_ne_bytes());
        }
        count += 1;
        if count == 65_536 {
            break;
        }
    }
    count
}
