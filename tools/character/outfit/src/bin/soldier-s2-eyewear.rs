use genos_character_outfit::doc::{grid, orient, Doc};
use genos_character_outfit::{
    args, bounds, centre, closest, hit, interp, linspace, option, points, resample, tangent, tris,
    Body, Faces, Result, Triangle, Vec3,
};
struct Lens {
    axis: f64,
    wrap: f64,
    brow: f64,
    face: f64,
    eye: f64,
    ky: f64,
    tilt: f64,
}
fn direction(t: f64) -> Vec3 {
    Vec3::new(t.sin(), 0., t.cos())
}
fn mirror(radius: &mut [f64]) {
    for i in 0..12 {
        let value = f64::midpoint(radius[i], radius[24 - i]);
        radius[i] = value;
        radius[24 - i] = value;
    }
}
fn grid_faces(pts: &[Vec3], nu: usize, nv: usize, axis: f64) -> Faces {
    let mut f = grid(nu, nv);
    orient(pts, &mut f, |q| {
        centre(q.iter().map(|&i| pts[i])) - Vec3::new(0., pts[q[0]].y, axis)
    });
    f
}
impl Lens {
    fn top(&self, t: f64) -> f64 {
        1.694 - 0.008 * (t / self.wrap).powi(2)
    }
    fn bottom(&self, t: f64) -> f64 {
        let x = 0.1 * t.sin();
        let end = 0.018 * ((t.abs() / self.wrap - 0.5) / 0.5).max(0.).powi(2);
        1.651 + 0.017 * (-(x / 0.0105).powi(2)).exp()
            - 0.003 * (-((x.abs() - 0.034) / 0.016).powi(2)).exp()
            + end
    }
    fn curve(&self, t: f64, y: f64) -> f64 {
        self.ky * (y - 1.672).powi(2) + self.tilt * (self.top(t) - y)
    }
    fn origin(&self, y: f64) -> Vec3 {
        Vec3::new(0., y, self.axis)
    }
    fn build(&self, body: &[Triangle], eyes: &[Vec3]) -> Vec<Vec3> {
        let angles = linspace(-self.wrap, self.wrap, 25);
        let mut need = vec![0_f64; 25];
        let rows: Vec<_> = angles
            .iter()
            .map(|&t| linspace(self.bottom(t), self.top(t), 8))
            .collect();
        for (i, &t) in angles.iter().enumerate() {
            let dir = direction(t);
            for (j, &y) in rows[i].iter().enumerate() {
                let origin = self.origin(y);
                let skin = 0.3 - hit(body, origin + dir * 0.3, -dir, 0.4);
                let offset = if j == 7 {
                    self.face.max(self.brow)
                } else {
                    self.face
                };
                let curve = self.curve(t, y);
                need[i] = need[i].max(skin + offset + curve);
                for &p in eyes {
                    let d = p - origin;
                    let r = d.dot(dir);
                    if (d - dir * r).length() < 0.004 {
                        need[i] = need[i].max(r + self.eye + curve);
                    }
                }
            }
        }
        let mut radius = need.clone();
        for _ in 0..8 {
            radius = (0usize..25)
                .map(|i| {
                    need[i].max(
                        (radius[i.saturating_sub(1)] + radius[i] + radius[(i + 1).min(24)]) / 3.,
                    )
                })
                .collect();
        }
        mirror(&mut radius);
        let surface = |r: &[f64]| {
            let mut pts = vec![];
            for (j, _) in rows[0].iter().enumerate() {
                for (i, &t) in angles.iter().enumerate() {
                    let y = rows[i][j];
                    pts.push(self.origin(y) + direction(t) * (r[i] - self.curve(t, y)));
                }
            }
            pts
        };
        for _ in 0..6 {
            let mut short = [0_f64; 25];
            for (k, p) in surface(&radius).into_iter().enumerate() {
                let i = k % 25;
                let dist = closest(p - direction(angles[i]) * 0.0025, body, 0.05)
                    .0
                    .abs();
                short[i] = short[i].max(0.006 - dist);
            }
            if short.iter().all(|&s| s < 1e-4) {
                break;
            }
            for (r, s) in radius.iter_mut().zip(short) {
                *r += s * 1.1;
            }
            mirror(&mut radius);
        }
        surface(&radius)
    }
    fn pads(&self, lens: &[Triangle], body: &[Triangle], pad: f64) -> Vec<Vec3> {
        let mut rows = vec![Vec3::ZERO; 33];
        for (i, x) in linspace(-0.0125, 0.0125, 11).into_iter().enumerate() {
            let y = self.bottom((x / 0.10).asin()) + 0.002;
            let origin = Vec3::new(x, y, 0.4);
            let zl = 0.4 - hit(lens, origin, -Vec3::Z, 0.4) - 0.0027;
            let cast = |p| hit(body, p, -Vec3::Z, 0.4);
            let skin = origin - Vec3::Z * cast(origin);
            let derivative =
                |axis: Vec3| (cast(origin + axis * 0.0015) - cast(origin - axis * 0.0015)) / 0.003;
            let n = Vec3::new(derivative(Vec3::X), derivative(Vec3::Y), 1.).normalize();
            let front = skin + n * pad;
            let tangent = (-Vec3::Z + n * n.z).normalize();
            let mut q = skin + tangent * (0.003 + 0.003 * (x.abs() / 0.008).min(1.));
            let h = hit(body, q + n * 0.02, -n, 0.4);
            if h.is_finite() {
                q += n * (0.02 - h);
            }
            rows[i] = Vec3::new(x, y, zl.max(front.z + 0.001));
            rows[i + 11] = front;
            rows[i + 22] = q + n * pad;
        }
        rows
    }
}
fn arm(
    head: &[Triangle],
    hair: &[Triangle],
    side: f64,
    end: Vec3,
    height: f64,
    gap: f64,
) -> Vec<Vec3> {
    let guide = [
        (end.y, end.z),
        (1.691, 0.060),
        (1.696, 0.035),
        (1.699, 0.014),
        (1.695, 0.),
        (1.683, -0.008),
        (1.668, -0.012),
    ]
    .map(|(y, z)| Vec3::new(0., y, z));
    let path = resample(&guide, 13);
    let mut pts = vec![];
    for off in [-height * 0.5, height * 0.5] {
        for (i, &center) in path.iter().enumerate() {
            let mut across = tangent(&path, i).cross(Vec3::X);
            if across.y < 0. {
                across = -across;
            }
            let p = center + off * across;
            let axis = side * Vec3::X;
            let skin = hit(head, p, axis, 0.4);
            let hair = 0.3 - hit(hair, p + axis * 0.3, -axis, 0.4);
            let surface = if skin.is_finite() {
                skin.max(hair)
            } else if hair.is_finite() {
                hair
            } else {
                0.072
            };
            let extra = if p.z > 0.05 {
                0.0012
            } else if p.z > 0.025 {
                0.0006
            } else {
                0.
            };
            pts.push(p + axis * (surface + gap + extra));
        }
    }
    let table: Vec<_> = pts[..13].iter().rev().map(|p| (p.z, side * p.x)).collect();
    let xb = interp(0.05, &table);
    let both = [head, hair].concat();
    for p in &mut pts {
        if p.z > 0.05 {
            let line = end.x.abs() + (xb - end.x.abs()) * (end.z - p.z) / (end.z - 0.05);
            p.x = side * (side * p.x).max(line);
        }
        for _ in 0..6 {
            let distance = closest(*p, &both, 0.05).0.abs();
            if distance >= gap {
                break;
            }
            p.x += side * (gap - distance) * 1.2;
        }
    }
    pts
}
fn main() -> Result {
    let Some(mut a)=args("soldier-s2-eyewear DOCUMENT OUT [--axis-z 0.072] [--wrap 72] [--brow 0.0085] [--face 0.0085] [--eye 0.0145] [--ky 4] [--tilt 0.18] [--pad 0.003] [--arm 0.003] [--arm-h 0.004]") else{return Ok(())};
    let lens = Lens {
        axis: option(&mut a, "--axis-z", 0.072)?,
        wrap: option(&mut a, "--wrap", 72_f64)?.to_radians(),
        brow: option(&mut a, "--brow", 0.0085)?,
        face: option(&mut a, "--face", 0.0085)?,
        eye: option(&mut a, "--eye", 0.0145)?,
        ky: option(&mut a, "--ky", 4.)?,
        tilt: option(&mut a, "--tilt", 0.18)?,
    };
    let pad = option(&mut a, "--pad", 0.003)?;
    let gap = option(&mut a, "--arm", 0.003)?;
    let height = option(&mut a, "--arm-h", 0.004)?;
    let [input, out] = &a[..] else {
        return Err("expected document out".into());
    };
    let b = Body::load(input)?;
    let body = b.triangles("body")?;
    let ear = &b.tree("ear_l").unwrap_or_default() | &b.tree("ear_r").unwrap_or_default();
    let head = b.mounts("body", &ear)?;
    let hair = b.triangles("hair")?;
    let eyes: Vec<_> = b
        .part("eyeball_l")?
        .iter()
        .chain(b.part("eyeball_r")?)
        .map(|&i| b.pos[i])
        .collect();
    let mut doc = Doc::default();
    let pts = lens.build(&body, &eyes);
    let faces = grid_faces(&pts, 24, 7, lens.axis);
    doc.add(
        "eyewear_lens",
        &pts,
        &faces,
        None,
        Some("lens_clear"),
        Some([0.75, 0.80, 0.85]),
    );
    let pads = lens.pads(&points(&pts, &tris(&faces)), &body, pad);
    doc.add(
        "nose_pads",
        &pads,
        &grid_faces(&pads, 10, 2, 0.13),
        None,
        Some("rubber"),
        Some([0.10; 3]),
    );
    for (side, name, index) in [(1., "temple_l", 99), (-1., "temple_r", 75)] {
        let arm = arm(&head, &hair, side, pts[index], height, gap);
        let mut f = grid(12, 1);
        orient(&arm, &mut f, |_| Vec3::X * side);
        doc.add(name, &arm, &f, None, Some("polymer_black"), Some([0.08; 3]));
    }
    doc.write("eyewear", out)?;
    let end = pts[99];
    let delta = end - pts[98];
    let angle = (-delta.z).atan2(delta.x).to_degrees();
    let h = |t| (lens.top(t) - lens.bottom(t)) * 1000.;
    println!("eyewear: lens 168 quads, centre z {:.4} (eye front {:.4}), end x {:.4} z {:.4}, wrap at the end {angle:.0} deg, depth centre-to-end {:.0} mm, height at the eye {:.0} mm, at the end {:.0} mm, arm height {:.1} mm, nose piece 20 quads",pts[87].z,bounds(&eyes).1.z,end.x,end.z,(pts[87].z-end.z)*1000.,h(lens.wrap/3.),h(lens.wrap),height*1000.);
    Ok(())
}
