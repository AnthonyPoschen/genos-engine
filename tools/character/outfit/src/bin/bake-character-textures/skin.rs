use super::geometry::Sample;
use genos_character_outfit::sheet::Sheet;
use genos_character_outfit::{bounds, centre, num, Body, Vec3};
use glam::Vec4;
use num_traits::ToPrimitive;
use Vec3 as Color;

fn hash([x, y, z]: [u32; 3], seed: u32) -> f64 {
    let n = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(z.wrapping_mul(2_147_483_647))
        .wrapping_add(seed.wrapping_mul(1_274_126_177));
    let n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    f64::from((n ^ (n >> 16)) & 0x00ff_ffff) / 16_777_216.
}
fn noise(position: Vec3, freq: f64, seed: u32) -> f64 {
    let point = (position.as_vec3() * freq.to_f32().unwrap_or_default()).as_dvec3();
    let base = point.floor();
    let delta = point - base;
    let blend = delta * delta * (3. - 2. * delta);
    let [ix, iy, iz] = base
        .to_array()
        .map(|n| n.to_i32().unwrap_or_default().cast_unsigned());
    let row = |y, z| {
        hash([ix, y, z], seed) * (1. - blend.x) + hash([ix.wrapping_add(1), y, z], seed) * blend.x
    };
    let plane = |z| row(iy, z) * (1. - blend.y) + row(iy.wrapping_add(1), z) * blend.y;
    plane(iz) * (1. - blend.z) + plane(iz.wrapping_add(1)) * blend.z
}
fn clip(x: f64) -> f64 {
    x.clamp(0., 1.)
}
fn step(a: f64, b: f64, x: f64) -> f64 {
    if (b - a).abs() < 1e-8 {
        return f64::from(x >= b);
    }
    let t = clip((x - a) / (b - a));
    t * t * (3. - 2. * t)
}
fn bell(x: f64) -> f64 {
    (-x * x).exp()
}
fn sample(image: &Sheet, u: f64, v: f64) -> Vec3 {
    let x = clip(u) * num(image.width - 1);
    let y = clip(v) * num(image.height - 1);
    let (col, row) = (
        x.to_usize().unwrap_or_default(),
        y.to_usize().unwrap_or_default(),
    );
    let pixel = |i: usize, j: usize| {
        Vec3::from_array(image.rgb.as_chunks::<3>().0[j * image.width + i].map(f64::from)) / 255.
    };
    let line = |j| pixel(col, j).lerp(pixel((col + 1).min(image.width - 1), j), x.fract());
    line(row).lerp(line((row + 1).min(image.height - 1)), y.fract())
}
pub struct Skin {
    pub tone: Vec3,
    pub stubble: f64,
    pub strength: f64,
    pub front: Option<Sheet>,
    pub side: Option<Sheet>,
}
pub struct Anatomy {
    pub low: Vec3,
    pub size: Vec3,
    pub landmarks: Option<(Vec3, f64, f64)>,
}
impl Anatomy {
    pub fn new(body: &Body) -> Self {
        let head = body
            .parts
            .get("head")
            .filter(|v| !v.is_empty())
            .unwrap_or(&body.vertices);
        let (low, high) = bounds(&head.iter().map(|&i| body.pos[i]).collect::<Vec<_>>());
        let point = |name: &str| {
            body.parts
                .get(name)
                .filter(|v| !v.is_empty())
                .map(|v| centre(v.iter().map(|&i| body.pos[i])))
        };
        let landmarks = (|| {
            let left = point("eye_l_rim")?;
            let right = point("eye_r_rim")?;
            let lip = point("lips")?;
            let eye = Vec3::new((left.x - right.x).abs(), left.y + right.y, left.z + right.z) * 0.5;
            Some((
                eye,
                lip.y,
                point("nose").map_or(f64::midpoint(eye.y, lip.y), |p| p.y),
            ))
        })();
        Self {
            low,
            size: (high - low).max(Vec3::splat(1e-4)),
            landmarks,
        }
    }
}
struct Surface {
    color: Color,
    rough: f64,
}
impl Surface {
    fn blend(&mut self, color: Color, rough: f64, weight: f64) {
        self.color = self.color.lerp(color, weight);
        self.rough += (rough - self.rough) * weight;
    }
    fn eye(&mut self, dx: f64, dy: f64, sign: f64, rim: f64, front: f64, depth: f64) {
        let mask = step(1.05, 0.78, (dx / 0.044).hypot(dy / 0.020))
            * step(0.65, 0.10, rim)
            * step(-0.03, -0.002, depth)
            * front;
        let radius = dx.hypot(dy) / 0.022;
        let angle = dy.atan2(dx);
        let white = Color::new(0.90, 0.87, 0.85).lerp(
            Color::new(0.82, 0.54, 0.52),
            0.28 * step(0.022, 0.042, -sign * dx),
        );
        let fibers = 0.5 + 0.25 * (angle * 28. + radius * 6.).sin() + 0.25 * (angle * 47.).cos();
        let iris = Color::new(0.38, 0.34, 0.22)
            .lerp(Color::new(0.14, 0.21, 0.23), clip((radius - 0.36) / 0.58))
            * (0.82 + 0.28 * fibers)
            * (1. - 0.55 * bell((radius - 0.96) / 0.12));
        let color = white
            .lerp(iris, step(1.04, 0.92, radius))
            .lerp(Color::new(0.03, 0.03, 0.035), step(0.42, 0.30, radius))
            * (1. - 0.42 * step(-0.002, 0.018, dy));
        let light = bell((dx + 0.006).hypot(dy - 0.006) / 0.0055);
        self.blend(
            (color + light * 0.85).clamp(Vec3::ZERO, Vec3::ONE),
            0.12,
            mask,
        );
        let lash = bell(((dx / 0.056).hypot((dy - 0.016) / 0.012) - 0.85) / 0.25)
            * step(0., 0.012, dy)
            * rim
            * front;
        self.color *= 1. - 0.52 * lash;
    }
    fn gear(&mut self, s: Sample) {
        let wear = step(0.55, 0.85, s.curvature);
        if s.gear.x > 0. {
            let weave =
                noise(s.position, 320., 503) * 0.6 + noise(s.position, 120., 509) * 0.4 - 0.5;
            self.blend(
                Color::new(0.36, 0.35, 0.30) + weave * 0.07 + wear * 0.05,
                0.84 + weave * 0.08 - wear * 0.06,
                clip(s.gear.x),
            );
        }
        if s.gear.y > 0. {
            let scratches = noise(s.position, 240., 607) - 0.5;
            let edge = step(0.57, 0.86, s.curvature);
            self.blend(
                Color::new(0.16, 0.17, 0.19).lerp(Color::new(0.48, 0.50, 0.53), edge * 0.72)
                    + scratches * 0.03,
                0.39 - edge * 0.14 + (1. - s.ao) * 0.18 + scratches * 0.06,
                clip(s.gear.y),
            );
        }
        self.blend(Color::new(0.05, 0.10, 0.09), 0.12, clip(s.gear.z));
    }
}
impl Skin {
    fn project(&self, s: Sample, head: &Anatomy, out: &mut Surface) {
        let uvw = (s.position - head.low) / head.size;
        let mut total = 0.;
        let mut rgb = Vec3::ZERO;
        for (image, u, weight) in [
            (&self.front, uvw.x, clip(s.normal.z)),
            (&self.side, 1. - uvw.z, clip(s.normal.x.abs())),
        ] {
            if let Some(image) = image {
                let amount = weight * weight * s.head;
                total += amount;
                rgb += sample(image, u, 1. - uvw.y) * amount;
            }
        }
        let blend = step(0.05, 0.35, total) * clip(self.strength) * step(0.18, 0.30, out.rough);
        out.color = out.color.lerp(rgb / total.max(1e-5), blend);
    }
    fn face(&self, s: Sample, head: &Anatomy, out: &mut Surface) {
        let Some((eye, lip, nose)) = head.landmarks else {
            return;
        };
        let scale = head.size.y;
        let pos = s.position;
        let normal = s.normal;
        let x = pos.x.abs() / scale;
        let eye_x = eye.x / scale;
        let eye_y = (pos.y - eye.y) / scale;
        let lip_y = (pos.y - lip) / scale;
        let front = step(-0.15, 0.35, normal.z) * s.head;
        let cheek = bell(((x - eye_x * 1.25) / 0.14).hypot((eye_y + 0.10) / 0.11)) * front;
        let nose = bell((x / 0.075).hypot((pos.y - nose) / (0.11 * scale)))
            * step(0.1, 0.6, normal.z)
            * s.head;
        let ear = step(0.28, 0.34, x) * step(lip, eye.y, pos.y) * step(0.14, 0.04, eye_y) * s.head;
        let forehead = step(0.06, 0.16, eye_y) * step(0., 0.5, normal.z) * s.head;
        let socket = |offset: f64| bell((offset / 0.085).hypot(eye_y / 0.055)) * front;
        let sockets = socket(x - eye_x) + socket(x + eye_x);
        let temple = step(eye_x * 1.35, eye_x * 2.1, x)
            * step(-0.02, 0.08, eye_y)
            * step(0.24, 0.14, eye_y)
            * s.head;
        let jaw = step(-0.04, -0.18, lip_y) * step(0.15, -0.55, normal.y) * s.head;
        out.color = out
            .color
            .lerp(
                Color::new(0.86, 0.46, 0.40),
                clip(cheek * 0.24 + nose * 0.22 + ear * 0.18),
            )
            .lerp(Color::new(0.86, 0.72, 0.56), clip(forehead * 0.12))
            .lerp(
                Color::new(0.52, 0.49, 0.46),
                clip(sockets * 0.2 + temple * 0.16 + jaw * 0.24),
            );
        out.rough -= 0.13 * clip(nose * 0.85 + forehead * 0.45 + cheek * 0.35);
        let delta = x - eye_x;
        let arch = 0.072 + 0.012 * bell((delta - 0.015) / 0.055)
            - 0.016 * clip((delta - 0.04) / 0.06).powf(1.4);
        let height = (0.016 * (1. - 0.45 * clip(delta.abs() / 0.085))).max(1e-4 / scale);
        let fibers = Vec3::new(
            pos.x * 2.2 + pos.y * pos.x.signum() * 0.9,
            pos.y * 0.35,
            pos.z * 1.5,
        );
        let hairs = step(0.28, 0.78, noise(fibers, 260. / scale, 409));
        let brow = clip(
            step(0.095, 0.055, delta.abs())
                * step(0.025, 0.048, x)
                * bell((eye_y - arch) / height)
                * (0.45 + 0.55 * hairs)
                * front,
        );
        out.color = out.color.lerp(Color::new(0.16, 0.12, 0.09), brow * 0.85);
        out.rough += (0.72 - out.rough) * brow;
        let lips = clip(s.lips * step(0.13, 0.09, x) * step(0.055, 0.018, lip_y.abs()));
        let line = lips * bell(lip_y / 0.0085) * step(0.65, 0.25, s.curvature);
        out.color = out.color.lerp(Color::new(0.66, 0.36, 0.34), lips * 0.52) * (1. - 0.55 * line);
        out.rough += (0.38 - out.rough) * lips;
        for sign in [1., -1.] {
            out.eye(
                pos.x / scale - sign * eye_x,
                eye_y,
                sign,
                clip(s.rims),
                front,
                (pos.z - eye.z) / scale,
            );
        }
        if self.stubble > 1e-4 {
            let region = step(0.045, -0.01, lip_y)
                * step(-0.24, -0.13, lip_y)
                * step(0.27, 0.14, x)
                * step(-0.1, 0.4, normal.z)
                * (1. - lips)
                * s.head;
            let follicle = step(0.52, 0.88, noise(pos, 420. / scale, 911));
            let amount = clip(region * self.stubble * (0.35 + 0.65 * follicle));
            out.color = out.color.lerp(Color::new(0.24, 0.22, 0.20), amount * 0.42);
            out.rough += (0.72 - out.rough) * amount * 0.5;
        }
        if self.strength > 1e-4 && (self.front.is_some() || self.side.is_some()) {
            self.project(s, head, out);
        }
    }
    pub fn shade(&self, s: Sample, head: &Anatomy) -> Vec4 {
        let scale = head.size.y.max(0.05);
        let variation = |freq, seed| noise(s.position, freq / scale, seed) - 0.5;
        let pore = variation(280., 73);
        let micro = variation(28., 11) * 0.045 + variation(95., 29) * 0.025 + pore * 0.018;
        let mut out = Surface {
            color: self.tone + Color::new(1.15, 0.90, 0.78) * micro,
            rough: 0.56 + pore * 0.06,
        };
        self.face(s, head, &mut out);
        out.gear(s);
        let ao = clip(s.ao);
        let tint = Color::new(
            0.30 + 0.70 * ao,
            0.22 + 0.78 * ao.powf(1.12),
            0.20 + 0.80 * ao.powf(1.18),
        )
        .lerp(Color::splat(0.25 + 0.75 * ao), clip(s.gear.element_sum()));
        (out.color * tint * (0.93 + 0.14 * clip(s.curvature)))
            .clamp(Vec3::ZERO, Vec3::ONE)
            .extend(clip(out.rough))
            .as_vec4()
    }
}
