use genos_character_outfit::Vec3;
use serde::Deserialize;
use std::f64::consts::FRAC_PI_2;
#[derive(Deserialize)]
pub struct Layers {
    pub webbing: Option<Webbing>,
    pub stitch: Stitch,
    pub ground_dirt: Dirt,
    pub face: Face,
    pub iris: Iris,
    pub normal_v_sign: Option<f64>,
}
#[derive(Deserialize)]
pub struct Webbing {
    color: Vec3,
    row_pitch_mm: f64,
    row_width_mm: f64,
    loop_pitch_mm: f64,
    strap_width_mm: f64,
    relief_mm: f64,
}
#[derive(Deserialize)]
pub struct Stitch {
    pub atlases: Vec<String>,
    inset_mm: f64,
    pub pitch_mm: f64,
    groove_mm: f64,
    thread_mm: f64,
    groove_depth_mm: f64,
    thread_height_mm: f64,
    groove_darken: f64,
    thread_lighten: f64,
}
#[derive(Deserialize)]
pub struct Dirt {
    pub atlases: Vec<String>,
    height_m: f64,
    knee_y: f64,
    knee_r_m: f64,
    knee: f64,
    amount: f64,
    blotch_m: f64,
    color: Vec3,
}
#[derive(Deserialize)]
pub struct Face {
    pub lips_soften_px: f64,
    lips_mult: Vec3,
    lips_roughness_drop: f64,
    brow_lift_m: f64,
    brow_half_m: f64,
    brow_strength: f64,
    brow_color: Vec3,
    stubble: f64,
    stubble_color: Vec3,
    flush: f64,
    flush_mult: Vec3,
}
#[derive(Deserialize)]
pub struct Iris {
    #[serde(rename = "iris_r")]
    radius: f64,
    pupil_r: f64,
    color: Vec3,
}
fn smooth(lo: f64, hi: f64, x: f64) -> f64 {
    let t = ((x - lo) / (hi - lo)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn noise(p: Vec3, seed: f64) -> f64 {
    let cell = p.floor();
    let f = p - cell;
    let blend = f * f * (3. - 2. * f);
    let mut sum = 0.;
    for dx in [0., 1.] {
        for dy in [0., 1.] {
            for dz in [0., 1.] {
                let delta = Vec3::new(dx, dy, dz);
                let weight = (Vec3::ONE - (delta - blend).abs()).element_product();
                let n = ((cell + delta).dot(Vec3::new(127.1, 311.7, 74.7)) + seed * 17.3).sin()
                    * 43_758.545_3;
                sum += weight * ((n - n.floor()) * 2. - 1.);
            }
        }
    }
    sum
}
pub struct Pixel {
    pub color: Vec3,
    pub height: f64,
    pub rough: f64,
}
fn bump(x: f64) -> f64 {
    (-x * x).exp()
}
impl Webbing {
    pub fn apply(&self, p: Vec3, belt: bool, pixel: &mut Pixel) {
        let [x, y, z] = (p * 1000.).to_array();
        let x = x.abs();
        let axis = 89. - 12. * smooth(1400., 1490., y);
        let strap = (self.strap_width_mm / 2. - (x - axis).abs()).min(y - 1342.);
        let pitch = self.row_pitch_mm;
        let row = self.row_width_mm / 2. - ((y - 1100.).rem_euclid(pitch) - pitch / 2.).abs();
        let panel = (139. - x).min(y - 1100.).min(1400. - y);
        let keeper = (12. - (x - 87.).abs()).min(39. - (y - 1017.).abs());
        let distance = if belt {
            keeper.max(24. - (y - 1017.).abs())
        } else {
            row.min(panel).max(strap)
        };
        let tape = smooth(-1., 1., distance);
        let edge = bump((distance + 1.) / 1.6);
        let seam = bump((distance - 3.) / 0.85);
        let tack = bump((x % self.loop_pitch_mm - self.loop_pitch_mm / 2.) / 1.6);
        let tack = if !belt && strap < 0. && row.min(panel) > 0. {
            tack
        } else {
            0.
        };
        let binding = smooth(-1., 1., if belt { keeper } else { strap });
        let thread = 0.5 + 0.5 * ((if binding > 0. { y + z } else { x }) * FRAC_PI_2).sin();
        let fabric = self.color * (0.95 + 0.10 * thread);
        let backing = pixel.color * if belt { 0.46 } else { 0.84 };
        pixel.color = (backing + (fabric - backing) * (0.83 * tape))
            * (1. - 0.48 * edge - 0.34 * tack + 0.26 * seam * thread - 0.20 * binding);
        pixel.height =
            (tape * (1. - 0.7 * tack) + 0.48 * binding - 0.2 * seam) * self.relief_mm / 1000.;
    }
}
impl Stitch {
    pub fn apply(&self, distance: f64, phase: f64, pixel: &mut Pixel) {
        let groove = 1. - smooth(0., self.groove_mm, distance);
        let band = 1.
            - smooth(
                self.thread_mm * 0.3,
                self.thread_mm * 0.6,
                (distance - self.inset_mm).abs(),
            );
        let f = phase.rem_euclid(1.);
        let thread = band * smooth(0., 0.12, f) * (1. - smooth(0.62, 0.74, f));
        pixel.height += (-self.groove_depth_mm * groove + self.thread_height_mm * thread) / 1000.;
        pixel.color *= (1. - self.groove_darken * groove) * (1. + self.thread_lighten * thread);
    }
}
impl Dirt {
    pub fn apply(&self, p: Vec3, n: Vec3, pixel: &mut Pixel) {
        let n1 = noise(p / self.blotch_m, 3.);
        let n2 = noise(p / (self.blotch_m * 0.3), 5.);
        let low = smooth(self.height_m, self.height_m * 0.25, p.y);
        let delta = p - Vec3::new(p.x.signum() * 0.103, self.knee_y, 0.06);
        let knee = if n.z > 0.2 {
            (-(delta * delta).dot(Vec3::new(1., 1.4, 0.6)) / self.knee_r_m.powi(2)).exp()
        } else {
            0.
        };
        let amount =
            ((low + self.knee * knee) * self.amount * (0.7 + 0.5 * n1 + 0.25 * n2)).clamp(0., 1.);
        pixel.color = pixel.color.lerp(self.color, amount * 0.85);
        pixel.rough = (pixel.rough + 0.25 * amount).min(1.);
    }
}
impl Face {
    pub fn apply(
        &self,
        p: Vec3,
        part: &str,
        eyes: [Vec3; 2],
        lips: f64,
        mouth_y: f64,
        pixel: &mut Pixel,
    ) {
        if !matches!(
            part,
            "head" | "jaw" | "nose" | "lips" | "scalp" | "eye_l_rim" | "eye_r_rim"
        ) && !part.starts_with("ear")
        {
            return;
        }
        pixel.color = pixel.color.lerp(pixel.color * self.lips_mult, lips);
        pixel.rough -= self.lips_roughness_drop * lips;
        let mut brow = 0_f64;
        let mut flush = if part == "nose" || part.starts_with("ear") {
            1_f64
        } else {
            0.
        };
        for (eye, side) in eyes.into_iter().zip([1., -1.]) {
            let dx = (p.x - eye.x) * side;
            let arch =
                eye.y + self.brow_lift_m + 0.004 * (dx / 0.03).clamp(-1.5, 1.5).cos() - 0.004;
            let inside = smooth(-0.026, -0.018, dx) * (1. - smooth(0.022, 0.03, dx));
            let vertical = 1.
                - smooth(
                    self.brow_half_m * 0.6,
                    self.brow_half_m,
                    (p.y - arch + 0.0015 * dx / 0.02).abs(),
                );
            if p.z > eye.z - 0.01 {
                brow = brow.max(inside * vertical);
            }
            let cheek = eye + Vec3::new(0.012 * side, -0.03, 0.);
            if p.z > eye.z - 0.02 {
                flush = flush.max((-p.distance_squared(cheek) / 0.018_f64.powi(2)).exp());
            }
        }
        let strands = 0.5 + 0.5 * noise(p * Vec3::new(300., 3000., 3000.), 7.);
        let intensity = (brow * (0.55 + 0.6 * strands)).clamp(0., 1.) * self.brow_strength;
        pixel.color = pixel.color.lerp(self.brow_color, intensity);
        pixel.height += 0.00012 * intensity * strands;
        if p.x.abs() < 0.075 {
            let band = smooth(mouth_y + 0.03, mouth_y + 0.012, p.y)
                * smooth(mouth_y - 0.075, mouth_y - 0.04, p.y);
            let dots = 0.5 + 0.5 * noise(p * 2500., 9.);
            pixel.color = pixel.color.lerp(
                self.stubble_color,
                band * smooth(-0.02, 0.04, p.z) * self.stubble * (0.6 + 0.4 * dots) * (1. - lips),
            );
        }
        pixel.color = pixel
            .color
            .lerp(pixel.color * self.flush_mult, flush * self.flush);
    }
}
impl Iris {
    pub fn apply(&self, delta: Vec3, pixel: &mut Pixel) {
        let d = delta.normalize_or_zero();
        let radius = if d.z > 0. {
            (1. - d.z * d.z).max(0.).sqrt()
        } else {
            2.
        };
        let iris = 1. - smooth(self.radius - 0.02, self.radius, radius);
        let limbal = iris * smooth(self.radius - 0.09, self.radius - 0.01, radius);
        let pupil = 1. - smooth(self.pupil_r - 0.015, self.pupil_r, radius);
        let fibers = 0.5 + 0.5 * noise(Vec3::new(d.y.atan2(d.x) * 12., radius * 30., 0.), 11.);
        let color = self.color * (0.7 + 0.6 * fibers);
        pixel.color = (pixel.color.lerp(color, iris) * (1. - 0.6 * limbal))
            .lerp(Vec3::new(0.01, 0.01, 0.012), pupil);
        pixel.rough = pixel.rough.min(0.12);
    }
}
