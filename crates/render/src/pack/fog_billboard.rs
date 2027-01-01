use super::{push_tri_shade, GpuVertex};

pub(super) fn push_fog_billboard(out: &mut Vec<GpuVertex>, points: &[[f32; 3]], radius: f32, eye: [f32; 3]) {
    if points.is_empty() {
        return;
    }
    let mut center = [0.0; 3];
    for point in points {
        for axis in 0..3 {
            center[axis] += point[axis];
        }
    }
    let scale = 1.0 / points.len() as f32;
    for value in &mut center {
        *value *= scale;
    }
    let (right, up) = billboard_axes(eye, center);
    // The card has to be nearer than the flames or the depth test hides the fog.
    let mut toward = [eye[0] - center[0], eye[1] - center[1], eye[2] - center[2]];
    let reach = length3(toward).max(0.001);
    toward = scale3(toward, 1.2 / reach);
    let place = [
        center[0] + toward[0],
        center[1] + toward[1],
        center[2] + toward[2],
    ];
    let mut half_w = radius;
    let mut half_h = radius;
    for point in points {
        let dx = point[0] - center[0];
        let dy = point[1] - center[1];
        let dz = point[2] - center[2];
        let along_r = (dx * right[0] + dy * right[1] + dz * right[2]).abs() + radius;
        let along_u = (dx * up[0] + dy * up[1] + dz * up[2]).abs() + radius;
        half_w = half_w.max(along_r);
        half_h = half_h.max(along_u);
    }
    let corner = |rx: f32, uy: f32| {
        [
            place[0] + right[0] * rx + up[0] * uy,
            place[1] + right[1] * rx + up[1] * uy,
            place[2] + right[2] * rx + up[2] * uy,
        ]
    };
    let n = [eye[0] - place[0], eye[1] - place[1], eye[2] - place[2]];
    push_tri_shade(
        out,
        corner(-half_w, -half_h),
        corner(half_w, -half_h),
        corner(half_w, half_h),
        n,
        [0.0; 3],
        2.0,
    );
    push_tri_shade(
        out,
        corner(-half_w, -half_h),
        corner(half_w, half_h),
        corner(-half_w, half_h),
        n,
        [0.0; 3],
        2.0,
    );
}

fn billboard_axes(eye: [f32; 3], point: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let mut forward = [point[0] - eye[0], point[1] - eye[1], point[2] - eye[2]];
    let flen = length3(forward).max(1.0e-4);
    forward = scale3(forward, 1.0 / flen);
    let mut right = [-forward[2], 0.0, forward[0]];
    let rlen = length3(right);
    if rlen < 1.0e-4 {
        right = [1.0, 0.0, 0.0];
    } else {
        right = scale3(right, 1.0 / rlen);
    }
    let up = [
        forward[1] * right[2] - forward[2] * right[1],
        forward[2] * right[0] - forward[0] * right[2],
        forward[0] * right[1] - forward[1] * right[0],
    ];
    (right, up)
}

fn length3(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn scale3(v: [f32; 3], scale: f32) -> [f32; 3] {
    [v[0] * scale, v[1] * scale, v[2] * scale]
}
