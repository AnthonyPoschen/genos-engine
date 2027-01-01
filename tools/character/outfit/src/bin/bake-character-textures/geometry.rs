use genos_character_outfit::tex::{Vec2, UV};
use genos_character_outfit::{edges, num, Body, Vec3};
use num_traits::ToPrimitive;

#[derive(Default, Clone, Copy)]
pub struct Sample {
    pub position: Vec3,
    pub normal: Vec3,
    pub ao: f64,
    pub curvature: f64,
    pub head: f64,
    pub lips: f64,
    pub rims: f64,
    pub gear: Vec3,
}
fn unit(v: Vec3) -> Vec3 {
    if v.length() > 1e-12 {
        v.normalize()
    } else {
        Vec3::Y
    }
}
fn attributes(body: &Body) -> Vec<Sample> {
    let mut sums = vec![(Vec3::ZERO, 0usize, 0.); body.pos.len()];
    let mut samples = vec![Sample::default(); body.pos.len()];
    for (_, face) in &body.faces {
        let normal = edges(face)
            .map(|(i, j)| body.pos[i].cross(body.pos[j]))
            .sum::<Vec3>();
        for (i, j) in edges(face) {
            samples[i].normal += normal;
            for (from, to) in [(i, j), (j, i)] {
                let (sum, count, length) = &mut sums[from];
                *sum += body.pos[to];
                *count += 1;
                *length += body.pos[from].distance(body.pos[to]);
            }
        }
    }
    for &i in &body.vertices {
        let (sum, count, length) = sums[i];
        let count = num(count.max(1));
        let sample = &mut samples[i];
        sample.normal = unit(sample.normal);
        sample.position = body.pos[i];
        let signed =
            (sample.position - sum / count).dot(sample.normal) / (length / count).max(1e-6);
        sample.curvature = (0.5 + signed * 1.15).clamp(0., 1.);
        sample.ao = (0.92 + signed * 0.55).clamp(0., 1.) * (0.93 + 0.07 * sample.normal.y);
        sample.head = f64::from(!body.parts.contains_key("head"));
    }
    for (name, ids) in &body.parts {
        let lower = name.to_lowercase();
        let matches = |tags: &[&str]| tags.iter().any(|tag| lower.contains(tag));
        let gear = if matches(&["optic", "scope", "lens", "visor", "goggle", "glass"]) {
            Vec3::Z
        } else if matches(&[
            "rifle", "gun", "metal", "barrel", "receiver", "mag", "buckle", "rail", "steel",
            "helmet", "nvg", "hardware", "clip", "zipper",
        ]) {
            Vec3::Y
        } else if matches(&[
            "cloth", "shirt", "pant", "trouser", "sleeve", "jacket", "vest", "pouch", "pack",
            "rig", "belt", "strap", "glove", "boot", "suede", "fabric", "uniform", "camo",
            "collar", "hat",
        ]) {
            Vec3::X
        } else {
            Vec3::ZERO
        };
        for &i in ids {
            let sample = &mut samples[i];
            sample.gear = sample.gear.max(gear);
            match name.as_str() {
                "head" => sample.head = 1.,
                "lips" => sample.lips = 1.,
                "eye_l_rim" | "eye_r_rim" => sample.rims += 1.,
                _ => {}
            }
        }
    }
    samples
}
fn interpolate(corners: &[Sample; 3], weights: [f64; 3]) -> Sample {
    let mut out = Sample::default();
    for (s, w) in corners.iter().zip(weights) {
        out.position += s.position * w;
        out.normal += s.normal * w;
        out.ao += s.ao * w;
        out.curvature += s.curvature * w;
        out.gear += s.gear * w;
        out.lips += s.lips * w;
        out.rims += s.rims * w;
        out.head += s.head * w;
    }
    out.position = out.position.as_vec3().as_dvec3();
    out.normal = unit(out.normal).as_vec3().as_dvec3();
    out
}
pub fn raster(body: &Body, uv: &UV, size: usize, mut write: impl FnMut(usize, Sample)) {
    let samples = attributes(body);
    for (fid, face) in &body.faces {
        if face.iter().any(|&id| !uv.contains_key(&(*fid, id))) {
            continue;
        }
        for pair in face[1..].windows(2) {
            let ids = [face[0], pair[0], pair[1]];
            let corners = ids.map(|i| samples[i]);
            let [first, second, last] = ids.map(|i| uv[&(*fid, i)] * num(size - 1));
            let area = (first - last).perp_dot(second - last);
            if area.abs() < 1e-10 {
                continue;
            }
            let lo = first.min(second).min(last).max(Vec2::ZERO).floor();
            let hi = first
                .max(second)
                .max(last)
                .min(Vec2::splat(num(size - 1)))
                .ceil();
            for y in lo.y.to_usize().unwrap_or(size)..=hi.y.to_usize().unwrap_or(0) {
                for x in lo.x.to_usize().unwrap_or(size)..=hi.x.to_usize().unwrap_or(0) {
                    let offset = Vec2::new(num(x), num(y)) - last;
                    let w0 = offset.perp_dot(second - last) / area;
                    let w1 = (first - last).perp_dot(offset) / area;
                    let weights = [w0, w1, 1. - w0 - w1];
                    if weights.iter().all(|&w| w >= -1e-4) {
                        write(y * size + x, interpolate(&corners, weights));
                    }
                }
            }
        }
    }
}
