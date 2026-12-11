//! Weapon optics on the one camera's frame (`docs/systems/scopes.md`, ADR 0051).
//!
//! A magnified optic zooms the one camera: [`ScopeView::render_tan`] is the
//! base view tangent over the magnification. The weapon keeps its 1x size
//! through [`viewmodel_pose`]. The lens is a hole in the weapon (the portal,
//! `scope_portal.glsl`) and a pass on the scene image (`scope_lens.glsl`,
//! inside the display pass). There is no second camera and no render target
//! for the lens.

use genos_scene::{look_direction, Camera, ScopeQuality, ScopeSettings, Vec3, CAMERA_NEAR};

use crate::gate::{guard, RETICLE_AT_INFINITY, SCOPE_TRUE_ZOOM};

/// Fragment push words of the portal (`scope_portal.glsl`): four vec4.
pub const PORTAL_WORDS: usize = 16;
/// Bytes of [`PORTAL_WORDS`].
pub const PORTAL_BYTES: u32 = 64;
/// Push words of the lens after the display pass's own 12 (`scope_lens.glsl`).
pub const LENS_WORDS: usize = 20;
/// Bytes of [`LENS_WORDS`].
pub const LENS_BYTES: u32 = 80;
/// The lighting layout's push range: the passes' 48 bytes, then the lens.
pub const DISPLAY_PUSH_BYTES: u32 = 48 + LENS_BYTES;

/// The eyepiece stays this far past the eye after the squeeze, past the
/// camera's near plane.
const NEAR_KEEP: f32 = CAMERA_NEAR * 1.25;
/// Radius of the eye's own pupil (metres): it softens the exit pupil's edge.
const EYE_PUPIL: f32 = 0.002;
/// Radians in one minute of angle.
const MOA: f32 = std::f32::consts::PI / 10_800.0;
/// A cut that reaches as far as the camera sees.
const FAR_CUT: f32 = 1.0e6;

/// What the optic does to the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeKind {
    /// A telescope: the image is magnified; it has an exit pupil and a field stop.
    Magnified,
    /// A reflex or holographic sight: 1x through a window, a reticle at its
    /// parallax-free distance.
    Reflex,
}

/// The reticle's shape, drawn in the image's angles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReticleShape {
    Dot,
    /// The ACOG's inverted V with its bullet-drop stem; the tip is the aim point.
    Chevron,
    /// A ring with a dot (a holographic sight).
    RingDot,
}

impl ReticleShape {
    fn code(self) -> f32 {
        match self {
            Self::Dot => 1.0,
            Self::Chevron => 2.0,
            Self::RingDot => 3.0,
        }
    }

    /// `dot`, `chevron` or `ring_dot`.
    ///
    /// # Errors
    /// Any other word.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "dot" => Ok(Self::Dot),
            "chevron" => Ok(Self::Chevron),
            "ring_dot" => Ok(Self::RingDot),
            _ => Err(format!("reticle shape is dot, chevron or ring_dot, got {name}")),
        }
    }
}

/// One optic as the lens needs it (metres, degrees, minutes of angle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LensOptic {
    pub kind: ScopeKind,
    pub magnification: f32,
    /// The eye's distance behind the lens for the full image.
    pub eye_relief: f32,
    /// Exit pupil diameter.
    pub exit_pupil: f32,
    /// True field of view (the whole cone, degrees).
    pub true_field_deg: f32,
    /// Half width and half height of the lens or window at the sight line.
    pub lens_half: [f32; 2],
    /// The weapon's surfaces cut between these depths along the axis from
    /// the lens: the optic's inside and glass.
    pub cut: [f32; 2],
    pub reticle: ReticleShape,
    /// Size of the reticle in minutes of angle (the chevron's width, the dot's
    /// diameter, the ring's diameter).
    pub reticle_moa: f32,
    pub reticle_color: [f32; 3],
    /// The optic's illumination, 0 to 1.
    pub illumination: f32,
    /// The reticle is etched in the glass: black where it is not lit.
    pub etched: bool,
    pub tint: [f32; 3],
    /// Edge distortion at the field stop (positive is pincushion).
    pub distortion: f32,
}

/// The optic against the eye, in the camera's frame: metres, x right, y up,
/// z forward. The camera looks along the optic's axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LensPose {
    /// The lens centre (the `sight_line` socket) from the eye.
    pub lens: [f32; 3],
    /// The point the reticle aims at, from the eye: the bore's point at the
    /// zero distance for a magnified optic, the parallax-free point for a
    /// reflex sight.
    pub aim: [f32; 3],
}

/// One frame's optic: what the renderer draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScopeView {
    pub optic: LensOptic,
    pub pose: LensPose,
    /// The camera's view tangent at 1x.
    pub base_tan: f32,
    pub settings: ScopeSettings,
}

impl ScopeView {
    /// The magnification the frame shows: 1 for a reflex sight, or when the
    /// settings turn the lens off.
    #[must_use]
    pub fn magnification(&self) -> f32 {
        if self.optic.kind == ScopeKind::Magnified && self.settings.enabled {
            self.optic.magnification.max(1.0)
        } else {
            1.0
        }
    }

    /// The camera's view tangent for this frame: the base tangent over the
    /// magnification. The whole frame is rasterized and lit at it.
    #[must_use]
    pub fn render_tan(&self) -> f32 {
        if guard(SCOPE_TRUE_ZOOM) {
            self.base_tan / self.magnification()
        } else {
            self.base_tan
        }
    }

    /// The weapon's squeeze for a camera at `camera_tan`: the lateral scale and
    /// the depth scale of [`viewmodel_pose`].
    #[must_use]
    pub fn squeeze(&self, camera_tan: f32) -> (f32, f32) {
        let depth = (NEAR_KEEP / self.pose.lens[2].max(1.0e-3)).max(1.0);
        (depth * camera_tan / self.base_tan.max(1.0e-6), depth)
    }

    /// The portal's push words for `camera` (`scope_portal.glsl`). All zero
    /// when there is no cut.
    #[must_use]
    pub fn portal_words(&self, camera: &Camera) -> [u32; PORTAL_WORDS] {
        let mut out = [0u32; PORTAL_WORDS];
        if !self.settings.enabled {
            return out;
        }
        let (lateral, depth) = self.squeeze(camera.view_tan);
        let (right, up, forward) = basis(camera);
        let l = self.pose.lens;
        let centre = camera.position + right * (l[0] * lateral) + up * (l[1] * lateral) + forward * (l[2] * depth);
        let words = [
            centre.x,
            centre.y,
            centre.z,
            self.optic.lens_half[0] * lateral,
            forward.x,
            forward.y,
            forward.z,
            self.optic.cut[0] * depth,
            camera.position.x,
            camera.position.y,
            camera.position.z,
            if self.optic.cut[1] >= FAR_CUT { FAR_CUT } else { self.optic.cut[1] * depth },
            right.x,
            right.y,
            right.z,
            self.optic.lens_half[1] * lateral,
        ];
        for (o, w) in out.iter_mut().zip(words) {
            *o = w.to_bits();
        }
        out
    }

    /// The reticle's centre in apparent tangents (x right, y up).
    #[must_use]
    pub fn reticle_at(&self) -> [f32; 2] {
        let p = self.pose;
        match self.optic.kind {
            ScopeKind::Magnified => {
                // The reticle is in the focal plane: a fixed direction from the
                // optic, seen magnified.
                let v = [p.aim[0] - p.lens[0], p.aim[1] - p.lens[1], p.aim[2] - p.lens[2]];
                let m = self.magnification();
                [m * v[0] / v[2].max(1.0e-6), m * v[1] / v[2].max(1.0e-6)]
            }
            ScopeKind::Reflex => {
                if guard(RETICLE_AT_INFINITY) {
                    [p.aim[0] / p.aim[2].max(1.0e-6), p.aim[1] / p.aim[2].max(1.0e-6)]
                } else {
                    // Knocked out: a dot painted on the glass.
                    [p.lens[0] / p.lens[2].max(1.0e-6), p.lens[1] / p.lens[2].max(1.0e-6)]
                }
            }
        }
    }

    /// The display pass's lens words for a camera at `camera_tan`.
    #[must_use]
    pub fn lens_words(&self, camera_tan: f32, aspect: f32) -> [u32; LENS_WORDS] {
        let mut out = [0u32; LENS_WORDS];
        if !self.settings.enabled {
            return out;
        }
        let optic = self.optic;
        let pose = self.pose;
        let set = self.settings;
        let mag = self.magnification();
        let depth = pose.lens[2].max(1.0e-3);
        let mode = match optic.kind {
            ScopeKind::Magnified => 1.0,
            ScopeKind::Reflex => 2.0,
        };
        // 1 when the camera is zoomed; mag when the frame must be magnified here.
        let residual = mag * camera_tan / self.base_tan.max(1.0e-6);
        let centre = [pose.lens[0] / depth, pose.lens[1] / depth];
        let (field, window) = match optic.kind {
            ScopeKind::Magnified => {
                let half = (optic.true_field_deg.to_radians() * 0.5).tan();
                ((mag * half), [optic.lens_half[0] / depth, optic.lens_half[1] / depth])
            }
            ScopeKind::Reflex => (0.0, [optic.lens_half[0] / depth, optic.lens_half[1] / depth]),
        };
        let ret = self.reticle_at();
        let size = optic.reticle_moa * MOA * if optic.kind == ScopeKind::Magnified { mag } else { 1.0 };
        let shape = optic.reticle.code() + if optic.etched { 16.0 } else { 0.0 };
        let lit = (optic.illumination * set.reticle_brightness).clamp(0.0, 1.0);
        let high = set.quality == ScopeQuality::High;
        let exit = if set.exit_pupil { optic.exit_pupil * 0.5 } else { 0.0 };
        let floats = [mode, residual, self.base_tan, aspect, centre[0], centre[1], window[0], window[1], ret[0], ret[1], size, shape];
        for (w, f) in out.iter_mut().zip(floats) {
            *w = f.to_bits();
        }
        let halves = [
            (optic.reticle_color[0] * lit, optic.reticle_color[1] * lit),
            (optic.reticle_color[2] * lit, set.periphery),
            (optic.tint[0], optic.tint[1]),
            (optic.tint[2], if high { set.fringe } else { 0.0 }),
            (-pose.lens[0], -pose.lens[1]),
            (pose.lens[2] - optic.eye_relief, exit),
            (EYE_PUPIL, if high { optic.distortion * set.distortion } else { 0.0 }),
            (field, if high { 1.0 } else { 0.0 }),
        ];
        for (w, (a, b)) in out[12..].iter_mut().zip(halves) {
            *w = pack_half2(a, b);
        }
        out
    }
}

/// `pose` (column-major model matrix) squeezed for a camera zoomed for an
/// optic: in the camera's frame `(x, y, z)` goes to `(x l, y l, z d)` with
/// `(l, d)` from [`ScopeView::squeeze`], so each point keeps its 1x screen
/// position.
#[must_use]
pub fn viewmodel_pose(pose: [f32; 16], camera: &Camera, squeeze: (f32, f32)) -> [f32; 16] {
    let (right, up, forward) = basis(camera);
    let eye = camera.position;
    let (l, d) = squeeze;
    // S = T(eye) R diag(l, l, d) R^T T(-eye), with R's columns right, up, forward.
    let axes = [right, up, forward];
    let scale = [l, l, d];
    let mut lin = [[0.0f32; 3]; 3];
    for (r, row) in lin.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| comp(axes[k], r) * scale[k] * comp(axes[k], c)).sum();
        }
    }
    let e = [eye.x, eye.y, eye.z];
    let shift: [f32; 3] = std::array::from_fn(|r| e[r] - (0..3).map(|c| lin[r][c] * e[c]).sum::<f32>());
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..3 {
            let mut v = (0..3).map(|k| lin[row][k] * pose[col * 4 + k]).sum::<f32>();
            if col == 3 {
                v += shift[row] * pose[15];
            } else {
                v += shift[row] * pose[col * 4 + 3];
            }
            out[col * 4 + row] = v;
        }
        out[col * 4 + 3] = pose[col * 4 + 3];
    }
    out
}

fn comp(v: Vec3, i: usize) -> f32 {
    match i {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    }
}

/// The camera's right, up and forward, as `view_proj` builds them.
#[must_use]
pub fn basis(camera: &Camera) -> (Vec3, Vec3, Vec3) {
    let forward = look_direction(camera.yaw, camera.pitch);
    let right = forward.cross(Vec3::Y);
    let right = right / right.length().max(1.0e-6);
    let up = right.cross(forward);
    (right, up, forward)
}

fn pack_half2(a: f32, b: f32) -> u32 {
    u32::from(half(a)) | (u32::from(half(b)) << 16)
}

/// IEEE binary16, rounded to nearest; enough for the lens's small numbers.
fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = u16::try_from((bits >> 16) & 0x8000).unwrap_or(0);
    let exp = i32::try_from((bits >> 23) & 0xff).unwrap_or(0) - 127 + 15;
    let mant = bits & 0x7f_ffff;
    if exp <= 0 {
        if exp < -10 {
            return sign;
        }
        let m = (mant | 0x80_0000) >> u32::try_from(1 - exp).unwrap_or(31);
        return sign | u16::try_from((m + 0x1000) >> 13).unwrap_or(0);
    }
    if exp >= 31 {
        return sign | 0x7c00;
    }
    let e = u32::try_from(exp).unwrap_or(0);
    let rounded = (e << 10) + ((mant + 0x1000) >> 13);
    sign | u16::try_from(rounded.min(0x7bff)).unwrap_or(0x7bff)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(pose: [f32; 16], camera: &Camera, tan: f32, p: [f32; 3]) -> [f32; 2] {
        let w: [f32; 3] = std::array::from_fn(|r| (0..3).map(|k| pose[k * 4 + r] * p[k]).sum::<f32>() + pose[12 + r]);
        let (right, up, forward) = basis(camera);
        let rel = Vec3::new(w[0], w[1], w[2]) - camera.position;
        let z = rel.dot(forward);
        [rel.dot(right) / (z * tan), rel.dot(up) / (z * tan)]
    }

    #[test]
    fn a_squeezed_weapon_keeps_its_screen_place_under_the_zoomed_camera() {
        let mut camera = Camera::new(0.3, -0.2, 0.7);
        camera.pitch = 0.2;
        let base = 0.577;
        let zoomed = base / 4.0;
        let pose = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.31, 1.62, -0.35, 1.0];
        let squeezed = viewmodel_pose(pose, &camera, (1.5 * zoomed / base, 1.5));
        for p in [[0.0, 0.0, 0.0], [0.02, -0.05, 0.3], [-0.01, 0.03, -0.1]] {
            let a = project(pose, &camera, base, p);
            let b = project(squeezed, &camera, zoomed, p);
            assert!((a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4, "{a:?} {b:?}");
        }
    }

    #[test]
    fn half_floats_round_trip_the_lens_numbers() {
        for v in [0.0f32, 0.004, -0.0031, 0.2446, 1.0, 0.97] {
            let h = half(v);
            let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
            let e = i32::from((h >> 10) & 0x1f);
            let m = f32::from(h & 0x3ff);
            let back = if e == 0 { sign * m * 2f32.powi(-24) } else { sign * (1.0 + m / 1024.0) * 2f32.powi(e - 15) };
            assert!((back - v).abs() <= v.abs() * 1e-3 + 1e-7, "{v} {back}");
        }
    }
}
