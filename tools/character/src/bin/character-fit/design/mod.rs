//! Head control points. The tracing and profile heights are in millimetres,
//! the final template and the landmarks measured on the skull are in metres.
mod ear;
mod seam;
mod spoke;
use super::{fs, number, smooth, Path, Result, Vec3};
use ear::Reference;
use glam::DVec2 as Point;
use num_traits::ToPrimitive;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
#[derive(Deserialize)]
struct Shape {
    neck_r1: Vec<Vec3>,
    grid: Vec<Vec<Vec3>>,
    crown: Vec<Vec3>,
    ball_c: Vec3,
    ball_r: f64,
    margin_xy: [Point; 8],
    mouth: [Vec<Vec3>; 4],
    mouth_m: Vec<Vec3>,
    nose_rim: Vec<Vec3>,
    nose_cav: Vec<Vec3>,
    ear_length: f64,
    ear_lean: f64,
    ear_widen: f64,
    tragus_at: [f64; 2],
    skull: [f64; 3],
    n_spokes: usize,
    edge_lift: f64,
    seam_free: f64,
    seam_blur: f64,
    seam_grade: f64,
    seam_out: f64,
    seam_skin: [f64; 2],
    crus_root: [f64; 2],
    seam_attach: f64,
    skin_turn_max: f64,
    hole_pull: f64,
    rim: Vec<[f64; 3]>,
    free: Vec<[f64; 2]>,
}
fn rounded(p: Vec3) -> Vec3 {
    (p * 1e5).round() / 1e5
}
fn degrees(p: Point) -> f64 {
    p.y.atan2(p.x).to_degrees().rem_euclid(360.)
}
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + t * (b - a)
}
fn table<const N: usize>(data: &[[f64; N]], angle: f64, col: usize) -> f64 {
    for row in data.windows(2) {
        if angle <= row[1][0] {
            return mix(
                row[0][col],
                row[1][col],
                (angle - row[0][0]) / (row[1][0] - row[0][0]),
            );
        }
    }
    data[0][col]
}
impl Shape {
    fn eye(&self, out: &mut Value) {
        let center = self.margin_xy.iter().sum::<Point>() / 8.;
        let surface = |p: Point| {
            self.ball_c.z
                + (self.ball_r.powi(2) - p.distance_squared(self.ball_c.truncate()))
                    .max(0.)
                    .sqrt()
        };
        let margin: Vec<_> = self
            .margin_xy
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                p.extend(match i {
                    3 => 0.0705,
                    7 => 0.0775,
                    _ => surface(p) + 0.0013,
                })
            })
            .collect();
        let mut front = vec![];
        let mut crease = vec![];
        let mut fold = vec![];
        let mut tuck = vec![];
        for (i, p) in margin.iter().enumerate() {
            let up = (4..=6).contains(&i);
            let outer = |distance: f64, lift: f64, drop: f64| {
                let q: Point =
                    p.truncate() + distance * (p.truncate() - center).normalize_or_zero();
                q.extend((surface(q) + lift).max(p.z - drop))
            };
            front.push(outer(0.0008, if i >= 3 { 0.0027 } else { 0.0024 }, 0.004));
            fold.push(outer(
                if up {
                    0.0042
                } else if i < 3 {
                    0.0032
                } else {
                    0.003
                },
                if up { 0.0036 } else { 0.0024 },
                if i < 3 { 0.0015 } else { 0.004 },
            ));
            let mut q = outer(if up { 0.0078 } else { 0.0055 }, 0., 0.004);
            q.z += if up { 0.002 } else { 0.0028 };
            crease.push(q);
            tuck.push(p.truncate().lerp(center, 0.25).extend(p.z - 0.0045));
        }
        front[3].z = margin[3].z + 0.0008;
        front[7] = Vec3::new(0.0148, 0.1326, margin[7].z + 0.0008);
        fold[3].z = 0.0715;
        fold[7] = Vec3::new(0.0142, 0.1328, 0.079);
        crease[3] = Vec3::new(0.052, 0.1362, 0.068);
        crease[7] = Vec3::new(0.0135, 0.133, 0.080);
        crease[4].z = 0.0815;
        crease[5].z = 0.0845;
        crease[6].z = 0.0835;
        for (i, row) in [crease, fold, front, margin, tuck].into_iter().enumerate() {
            out[format!("eye_r{}", i + 1)] =
                json!(row.into_iter().map(rounded).collect::<Vec<_>>());
        }
        out["eye_cap"] = json!([rounded(center.extend(self.ball_c.z - 0.004))]);
        out["eyeball"] = json!(self.ball_c.extend(self.ball_r));
    }
    fn head_x(&self, z: f64) -> f64 {
        self.skull[0] + self.skull[1] * (z - self.skull[2])
    }
    fn root(&self) -> Vec<Vec3> {
        let anchors =
            [(6, 5), (6, 6), (7, 6), (8, 6), (8, 5), (7, 5)].map(|(i, j)| self.grid[i - 2][j]);
        (0..24)
            .map(|i| anchors[i / 4].lerp(anchors[(i / 4 + 1) % 6], number(i % 4) / 4.))
            .collect()
    }
}
pub fn write(path: &Path, measurements: &Path) -> Result<()> {
    let shape: Shape = serde_json::from_slice(&fs::read(measurements)?)?;
    if shape.n_spokes != 24 || shape.grid.len() != 13 || shape.grid.iter().any(|row| row.len() != 8)
    {
        return Err("expected a 13 by 8 grid and 24 ear spokes".into());
    }
    let mut out = json!({"neck_r1":shape.neck_r1,"grid":shape.grid,"crown":shape.crown,"mouth_m":shape.mouth_m,"nose_rim":shape.nose_rim,"nose_cav":shape.nose_cav});
    for (i, row) in shape.mouth.iter().enumerate() {
        out[format!("mouth_r{}", i + 1)] = json!(row);
    }
    shape.eye(&mut out);
    let reference = Reference::load(&shape)?;
    spoke::rings(&reference, &mut out)?;
    fs::write(path, serde_json::to_vec_pretty(&out)?)?;
    Ok(())
}
