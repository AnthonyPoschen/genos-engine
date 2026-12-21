//! Weapon optics as a screen-space lens (`docs/systems/scopes.md`, ADR 0052).
//!
//! By default the world is rendered once at 1x. A magnified optic's lens magnifies that
//! frame in the display pass (`scope_lens.glsl`): each lens pixel traces the
//! eye's ray through a model of the optic and reads the frame's colour and
//! depth in the refracted direction. The lens is a hole in the weapon (the
//! portal, `scope_portal.glsl`), so the world behind the optic is in the frame.
//! [`LensHistory`] jitters the frame by a sub-pixel step and keeps a lens
//! history (a storage buffer) while the view is steady. There is no second
//! camera and no render image for the lens.

use genos_math::f32_from_f64;
use genos_scene::{Camera, ScopeQuality, ScopeSettings, Vec3, CAMERA_NEAR};

use crate::gate::{guard, RETICLE_AT_INFINITY, SCOPE_EXIT_PUPIL, SCOPE_LENS_ACCUMULATES, SCOPE_SCREEN_LENS};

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
    /// A lit horseshoe and chevron, with an etched crosshair and graduations.
    Horseshoe,
    Dot,
    /// The ACOG's inverted V with its bullet-drop stem; the tip is the aim point.
    Chevron,
    /// A ring with a dot (a holographic sight).
    RingDot,
}

impl ReticleShape {
    fn code(self) -> u32 {
        match self {
            Self::Horseshoe => 0,
            Self::Dot => 1,
            Self::Chevron => 2,
            Self::RingDot => 3,
        }
    }

    /// `horseshoe`, `dot`, `chevron` or `ring_dot`.
    ///
    /// # Errors
    /// Any other word.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "horseshoe" => Ok(Self::Horseshoe),
            "dot" => Ok(Self::Dot),
            "chevron" => Ok(Self::Chevron),
            "ring_dot" => Ok(Self::RingDot),
            _ => Err(format!("reticle shape is horseshoe, dot, chevron or ring_dot, got {name}")),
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
    /// True field of view in degrees. Zero on a telescope shows only glass.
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
    /// Edge distortion at the field stop (positive is pincushion); a reflex
    /// window's bend at its edge.
    pub distortion: f32,
    /// The distance (m) at which the reticle has no parallax against the
    /// target (a magnified optic's focus); 0 turns the parallax off.
    pub parallax_free: f32,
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

pub(crate) const NATIVE: u32 = 4096;

/// Scale only clip X and Y. Both projections share the eye and depth range.
pub(crate) fn magnify(mut matrix: [f32; 16], zoom: f32) -> [f32; 16] {
    for column in matrix.as_chunks_mut::<4>().0 {
        column[0] *= zoom;
        column[1] *= zoom;
    }
    matrix
}

#[derive(Clone, Copy)]
pub(crate) struct ScopeMask {
    pub aspect: f32,
    pub radius: f32,
    pub centre: [f32; 2],
    pub shift_px: [f32; 2],
    pub offset: [f32; 2],
    pub zoom: f32,
}

impl ScopeMask {
    pub fn lighting_words(self) -> [f32; 8] {
        let [cx, cy] = self.centre;
        let [dx, dy] = self.offset;
        [cx, cy, self.radius, self.zoom, dx, dy, 0., 0.]
    }

    pub fn project(self, matrix: [f32; 16]) -> [f32; 16] {
        let mut zoom = magnify(matrix, self.zoom);
        let [dx, dy] = self.offset;
        for column in zoom.as_chunks_mut::<4>().0 {
            column[0] += dx * column[3];
            column[1] += dy * column[3];
        }
        zoom
    }
}

impl ScopeView {
    pub(crate) fn native_mask(&self, camera: &Camera, height: u32, aspect: f32) -> Option<ScopeMask> {
        let mag = self.magnification();
        let [x, y, z] = self.pose.lens;
        if mag <= 1. || z <= 0. || camera.parallel_half > 0.
            || camera.view_tan.to_bits() != self.base_tan.to_bits() || !guard(SCOPE_SCREEN_LENS)
            || !guard(crate::gate::NATIVE_SCOPE) {
            return None;
        }
        let field = mag * (self.optic.true_field_deg.to_radians() * 0.5).tan() / self.base_tan;
        let glass = self.optic.lens_half[0].min(self.optic.lens_half[1]) / (z * self.base_tan);
        let distortion = (self.optic.distortion * self.settings.distortion).abs();
        let filter = 6. / fu(height.max(1));
        let radius = field * (1. + distortion) * (1. + 0.004 * self.settings.fringe) + filter;
        let cx = x / (z * self.base_tan * aspect);
        let cy = -y / (z * self.base_tan);
        let visible = cx.abs() + radius / aspect <= 1. && cy.abs() + radius <= 1.;
        if !(field > 0. && radius < glass && visible && (cx * aspect).hypot(cy) < glass) {
            return None;
        }
        // A whole-pixel shift keeps the undistorted image on the display grid.
        let px = 2. * self.base_tan / fu(height.max(1));
        let [rx, ry] = self.reticle_at();
        let axis = [rx / mag, ry / mag];
        let shift_px = [x / z - axis[0], y / z - axis[1]].map(|v| (v / px).round());
        let offset = [
            (axis[0] + shift_px[0] * px - rx) / (self.base_tan * aspect),
            (ry - axis[1] - shift_px[1] * px) / self.base_tan,
        ];
        Some(ScopeMask { aspect, radius, centre: [cx, cy], shift_px, offset, zoom: mag })
    }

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

    /// The camera's view tangent for this frame: the base tangent. The
    /// frame is rendered at 1x and the lens magnifies it (ADR 0052).
    #[must_use]
    pub fn render_tan(&self) -> f32 {
        if guard(SCOPE_SCREEN_LENS) {
            self.base_tan
        } else {
            // Knocked out: the whole camera zooms (ADR 0051).
            self.base_tan / self.magnification()
        }
    }

    fn closed(&self) -> bool {
        self.optic.kind == ScopeKind::Magnified && self.optic.true_field_deg <= 0.0
    }

    /// The lens keeps a history this frame: a magnified optic at high
    /// quality with `temporal` on.
    #[must_use]
    pub fn temporal(&self) -> bool {
        let s = self.settings;
        // The camera zoom (the `scope_screen_lens` knockout) has no lens history.
        s.enabled && !self.closed() && s.temporal && s.quality == ScopeQuality::High && self.magnification() > 1.0 && guard(SCOPE_LENS_ACCUMULATES) && guard(SCOPE_SCREEN_LENS)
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
        if !self.settings.enabled || self.closed() {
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

    /// The display pass's lens words for a camera at `camera_tan` and this
    /// frame's lens history step (`scope_lens.glsl` has the layout).
    #[must_use]
    pub fn lens_words(&self, camera_tan: f32, aspect: f32, frame: &LensFrame) -> [u32; LENS_WORDS] {
        let mut out = [0u32; LENS_WORDS];
        if !self.settings.enabled {
            return out;
        }
        let optic = self.optic;
        let pose = self.pose;
        let set = self.settings;
        let mag = self.magnification();
        let depth = pose.lens[2].max(1.0e-3);
        let high = set.quality == ScopeQuality::High;
        let field = match optic.kind {
            ScopeKind::Magnified => mag * (optic.true_field_deg.to_radians() * 0.5).tan(),
            ScopeKind::Reflex => 0.0,
        };
        let ret = self.reticle_at();
        let size = optic.reticle_moa * MOA * if optic.kind == ScopeKind::Magnified { mag } else { 1.0 };
        let lit = (optic.illumination * set.reticle_brightness).clamp(0.0, 1.0);
        let exit = if set.exit_pupil && guard(SCOPE_EXIT_PUPIL) { optic.exit_pupil * 0.5 } else { 0.0 };
        let mut flags = match optic.kind {
            ScopeKind::Magnified => 1u32,
            ScopeKind::Reflex => 2,
        };
        flags |= optic.reticle.code() << 2;
        let bits = [
            (optic.etched, 16u32),
            (high, 32),
            (frame.temporal, 64),
            (frame.valid, 128),
            (frame.parity, 256),
            (set.parallax, 512),
            (frame.jitter != [0.0, 0.0], 1024),
            (frame.steady, 2048),
        ];
        for (on, bit) in bits {
            if on {
                flags |= bit;
            }
        }
        flags |= (byte(set.periphery) << 16) | (byte(set.dirt) << 24);
        let floats = [self.base_tan, aspect, mag, camera_tan, ret[0], ret[1], size];
        for (w, f) in out.iter_mut().zip(floats) {
            *w = f.to_bits();
        }
        out[7] = flags;
        let halves = [
            (pose.lens[0] / depth, pose.lens[1] / depth),
            (optic.lens_half[0] / depth, optic.lens_half[1] / depth),
            (field, optic.distortion * set.distortion),
            (-pose.lens[0], -pose.lens[1]),
            (pose.lens[2] - optic.eye_relief, exit),
            (if high { set.fringe } else { 0.0 }, optic.parallax_free),
            (optic.reticle_color[0] * lit, optic.reticle_color[1] * lit),
            (optic.reticle_color[2] * lit, optic.tint[0]),
            (optic.tint[1], optic.tint[2]),
            (set.coating, frame.keep),
            (frame.jitter[0], frame.jitter[1]),
            (frame.shift[0], frame.shift[1]),
        ];
        for (w, (a, b)) in out[8..].iter_mut().zip(halves) {
            *w = pack_half2(a, b);
        }
        out
    }
}

/// A 0 to 1 setting as a byte of the lens flags.
fn byte(v: f32) -> u32 {
    let scaled = (v.clamp(0.0, 1.0) * 255.0).round();
    (0..=255u32).find(|&b| f32::from(u8::try_from(b).unwrap_or(u8::MAX)) >= scaled).unwrap_or(255)
}

/// A pixel count as f32.
fn fu(n: u32) -> f32 {
    f32_from_f64(f64::from(n))
}

/// The lens history's steps for one frame (`scope_lens.glsl`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "independent per-frame flags the lens push words carry")]
pub struct LensFrame {
    /// The raster's sub-pixel jitter this frame, pixels (x right, y down).
    pub jitter: [f32; 2],
    /// History displacement in pixels, or the native raster shift from the optic axis in pixels.
    pub shift: [f32; 2],
    /// The history's weight cap: high when steady, low when moving.
    pub keep: f32,
    /// The lens history is read and written this frame.
    pub temporal: bool,
    /// The history holds an earlier frame of the same view.
    pub valid: bool,
    /// Which half of the history this frame writes.
    pub parity: bool,
    /// The view did not move since the last frame: the history is clamped
    /// to this frame's samples only a little.
    pub steady: bool,
}

/// The history's weight cap while the view is steady and while it moves.
const KEEP_STEADY: f32 = 32.0;
const KEEP_MOVING: f32 = 0.3;
/// A turn larger than this (lens pixels) or a step larger than this (m)
/// starts the history again.
const RESET_SHIFT_PX: f32 = 48.0;
const RESET_STEP_M: f32 = 0.05;
/// Below these the view is steady.
const STEADY_SHIFT_PX: f32 = 0.02;
const STEADY_STEP_M: f32 = 1.0e-4;
/// Jitter steps in one cycle (Halton 2, 3).
const JITTER_CYCLE: u32 = 64;

#[derive(Clone, Copy, Debug)]
struct Look {
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    position: Vec3,
    mag: f32,
    dims: (u32, u32),
}

/// The lens history's state on the host: the jitter step, the last frame's
/// camera, and the parity of the history buffer's halves.
#[derive(Clone, Debug, Default)]
pub struct LensHistory {
    step: u32,
    last: Option<Look>,
    parity: bool,
}

impl LensHistory {
    /// This frame's step. `fresh` is true when the history buffer was just
    /// made (its content is not a frame).
    pub fn advance(&mut self, view: Option<&ScopeView>, camera: &Camera, dims: (u32, u32), fresh: bool) -> LensFrame {
        let Some(view) = view.filter(|v| v.temporal()) else {
            self.last = None;
            return LensFrame::default();
        };
        let (right, up, forward) = basis(camera);
        let mag = view.magnification();
        let now = Look { right, up, forward, position: camera.position, mag, dims };
        let px_tan = 2.0 * view.base_tan / fu(dims.1.max(1));
        let mut shift = [0.0f32; 2];
        let mut valid = !fresh;
        let mut steady = false;
        match self.last {
            Some(last) if last.dims == dims && (last.mag - mag).abs() < 1.0e-4 => {
                let along = forward.dot(last.forward).max(1.0e-6);
                let q = [mag * forward.dot(last.right) / along, mag * forward.dot(last.up) / along];
                shift = [q[0] / px_tan, -q[1] / px_tan];
                let step = (camera.position - last.position).length();
                let turn = shift[0].hypot(shift[1]);
                valid &= turn < RESET_SHIFT_PX && step < RESET_STEP_M;
                steady = turn < STEADY_SHIFT_PX && step < STEADY_STEP_M;
            }
            _ => valid = false,
        }
        if !valid {
            shift = [0.0; 2];
        }
        self.last = Some(now);
        self.step = (self.step + 1) % JITTER_CYCLE;
        self.parity = !self.parity;
        let jitter = [halton(self.step + 1, 2) - 0.5, halton(self.step + 1, 3) - 0.5];
        LensFrame { jitter, shift, keep: if steady { KEEP_STEADY } else { KEEP_MOVING }, temporal: true, valid, parity: self.parity, steady }
    }
}

fn halton(mut i: u32, base: u32) -> f32 {
    let mut f = 1.0f32;
    let mut r = 0.0f32;
    while i > 0 {
        f /= fu(base);
        r += f * fu(i % base);
        i /= base;
    }
    r
}

/// `matrix` (column-major view-projection) moved by `jitter` pixels on a
/// `width` x `height` frame, x right and y down on the screen.
#[must_use]
pub fn jitter_view_proj(matrix: [f32; 16], camera: &Camera, jitter: [f32; 2], width: u32, height: u32) -> [f32; 16] {
    if jitter == [0.0, 0.0] {
        return matrix;
    }
    // Which way NDC y runs on the screen: project a point above the axis.
    let (_, up, forward) = basis(camera);
    let ndc_y = |p: Vec3| {
        let c: [f32; 4] = std::array::from_fn(|r| matrix[r] * p.x + matrix[4 + r] * p.y + matrix[8 + r] * p.z + matrix[12 + r]);
        c[1] / c[3]
    };
    let ahead = camera.position + forward;
    let down = ndc_y(ahead + up * 0.1) < ndc_y(ahead);
    let ox = 2.0 * jitter[0] / fu(width.max(1));
    let oy = 2.0 * jitter[1] / fu(height.max(1)) * if down { 1.0 } else { -1.0 };
    let mut out = matrix;
    for c in 0..4 {
        out[c * 4] += ox * matrix[c * 4 + 3];
        out[c * 4 + 1] += oy * matrix[c * 4 + 3];
    }
    out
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
    camera.basis()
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
