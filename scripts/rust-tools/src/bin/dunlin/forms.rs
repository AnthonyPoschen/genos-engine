use super::{
    math::{add, average, bary, cross, dot, gauss, len, mul, number, sub, unit, Face, Point},
    read, Result,
};
use serde::Deserialize;
use std::{collections::HashMap, f64::consts::TAU};

#[derive(Deserialize)]
pub struct Solid {
    pub part: String,
    pub finish: String,
    #[serde(default)]
    pub points: Vec<Point>,
    #[serde(default)]
    pub triangles: Vec<Face>,
    #[serde(default)]
    rows: Vec<Vec<Point>>,
    #[serde(default, rename = "loop")]
    closed: bool,
    loft: Option<Loft>,
    pad: Option<Pad>,
    pipe: Option<Pipe>,
    panel: Option<Panel>,
}
#[derive(Deserialize)]
struct Loft {
    profile: Vec<[f64; 5]>,
    n: usize,
    exponent: f64,
    lining: f64,
    crown: bool,
}
#[derive(Deserialize)]
struct Pad {
    center: Point,
    size: Point,
    rotate: f64,
    bevel: f64,
    n: usize,
}
#[derive(Deserialize)]
struct Pipe {
    path: Vec<Point>,
    radius: f64,
    n: usize,
    #[serde(rename = "loop")]
    closed: bool,
    up: Point,
}
#[derive(Deserialize)]
struct Panel {
    under: String,
    side: f64,
    axis: usize,
    detail: [usize; 2],
    inside: Vec<[f64; 2]>,
    outside: Vec<Point>,
}

#[derive(Deserialize)]
struct Control {
    parts: Vec<String>,
    center: Point,
    radius: Point,
    offset: Point,
    scale: Point,
}
impl Control {
    fn apply(&self, p: &mut Point) {
        let delta = sub(*p, self.center);
        let mut weight = 1.;
        for (value, radius) in delta.into_iter().zip(self.radius) {
            if radius > 0. {
                weight *= gauss(value / radius);
            }
        }
        for k in 0..3 {
            p[k] += weight * (self.offset[k] + delta[k] * (self.scale[k] - 1.));
        }
    }
}

fn bridge(out: &mut Vec<Face>, a: &[usize], b: &[usize], closed: bool) -> Result<()> {
    if a.len() == b.len() {
        let start = usize::from(!closed);
        let prev = |i: usize| (i + a.len() - 1) % a.len();
        out.extend((start..a.len()).map(|i| [a[prev(i)], a[i], b[i]]));
        out.extend((start..a.len()).map(|i| [a[prev(i)], b[i], b[prev(i)]]));
    } else if a.len() < b.len() {
        let start = out.len();
        bridge(out, b, a, closed)?;
        for tri in &mut out[start..] {
            tri.reverse();
        }
    } else if a.len() == 2 * b.len() && closed {
        for (i, &v) in b.iter().enumerate() {
            let prev = (i + b.len() - 1) % b.len();
            let left = a[2 * prev];
            let mid = a[2 * prev + 1];
            out.extend([[left, mid, b[prev]], [mid, v, b[prev]], [mid, a[2 * i], v]]);
        }
    } else {
        return Err("ring counts must match or halve".into());
    }
    Ok(())
}

fn power(x: f64, e: f64) -> f64 {
    x.signum() * x.abs().powf(e)
}
fn section(n: usize, e: f64) -> Vec<[f64; 2]> {
    (0..n)
        .map(|i| {
            let (sine, cosine) = (TAU * number(i) / number(n)).sin_cos();
            [power(sine, e), power(cosine, e)]
        })
        .collect()
}

impl Solid {
    fn loft(&mut self, shape: &Loft) {
        let ring = section(shape.n, shape.exponent);
        for &[height, x, z, width, depth] in &shape.profile {
            self.rows.push(
                ring.iter()
                    .map(|[u, v]| [x + width * u, height, z + depth * v])
                    .collect(),
            );
        }
        if shape.lining > 0. {
            let mut inner = self.rows.clone();
            let end = number(inner.len() - 1);
            for (i, row) in inner.iter_mut().enumerate() {
                for (p, [u, v]) in row.iter_mut().zip(&ring) {
                    p[0] -= shape.lining * u;
                    p[2] -= shape.lining * v;
                    if shape.crown {
                        p[1] -= shape.lining * number(i) / end;
                    }
                }
            }
            inner.reverse();
            if shape.crown {
                inner.append(&mut self.rows);
                self.rows = inner;
            } else {
                self.closed = true;
                self.rows.append(&mut inner);
            }
        }
    }
    fn pad(&mut self, pad: &Pad) {
        let [width, height, depth] = mul(pad.size, 0.5);
        let (sine, cosine) = pad.rotate.to_radians().sin_cos();
        let ring = section(pad.n, 0.47);
        for (h, r) in [
            (-1., 0.76),
            (pad.bevel - 1., 1.),
            (1. - pad.bevel, 1.),
            (1., 0.76),
        ] {
            self.rows.push(
                ring.iter()
                    .map(|[u, v]| {
                        let x = u * width * r;
                        let z = v * depth * r;
                        add(
                            pad.center,
                            [x * cosine + z * sine, h * height, z * cosine - x * sine],
                        )
                    })
                    .collect(),
            );
        }
    }
    fn pipe(&mut self, pipe: &Pipe) {
        let n = pipe.path.len();
        self.closed = pipe.closed;
        for (i, &p) in pipe.path.iter().enumerate() {
            let prev = if i == 0 && !pipe.closed {
                i
            } else {
                (i + n - 1) % n
            };
            let next = if i + 1 == n && !pipe.closed {
                i
            } else {
                (i + 1) % n
            };
            let tangent = unit(sub(pipe.path[next], pipe.path[prev]));
            let right = unit(cross(tangent, pipe.up));
            let vertical = cross(right, tangent);
            self.rows.push(
                section(pipe.n, 1.)
                    .into_iter()
                    .map(|[sin, cos]| {
                        add(
                            p,
                            mul(add(mul(right, cos), mul(vertical, sin)), pipe.radius),
                        )
                    })
                    .collect(),
            );
        }
    }
    fn rings(&mut self) -> Result<()> {
        let mut ids = Vec::new();
        for row in self.rows.drain(..) {
            if row.len() < 3 {
                return Err("ring has fewer than 3 vertices".into());
            }
            ids.push((self.points.len()..self.points.len() + row.len()).collect::<Vec<_>>());
            self.points.extend(row);
        }
        for i in usize::from(!self.closed)..ids.len() {
            bridge(
                &mut self.triangles,
                &ids[(i + ids.len() - 1) % ids.len()],
                &ids[i],
                true,
            )?;
        }
        if !self.closed {
            ids[0].reverse();
            for row in [&ids[0], &ids[ids.len() - 1]] {
                let centre = self.points.len();
                self.points.push(average(
                    &row.iter().map(|&i| self.points[i]).collect::<Vec<_>>(),
                ));
                self.triangles.extend(
                    (0..row.len()).map(|i| [row[(i + row.len() - 1) % row.len()], row[i], centre]),
                );
            }
        }
        Ok(())
    }
    fn panel(&mut self, panel: &Panel, under: &[Solid]) -> Result<()> {
        let [nx, ny] = panel.detail;
        let n = (nx + 1) * (ny + 1);
        if panel.inside.len() != n || panel.outside.len() != n {
            return Err("panel grid dimensions differ".into());
        }
        let inner = panel.inside.iter().map(|&[x, y]| [x, y, 0.]);
        for [x, y, thickness] in inner.chain(panel.outside.iter().copied()) {
            let base = surface(under, &panel.under, [x, y], panel.axis, panel.side)?;
            let mut p = [x, y, base + (1.1 + thickness) * panel.side];
            p.swap(panel.axis, 2);
            self.points.push(p);
        }
        let ids: Vec<_> = (0..n).collect();
        let rows: Vec<_> = ids.chunks(nx + 1).collect();
        for adjacent in rows.windows(2) {
            bridge(&mut self.triangles, adjacent[0], adjacent[1], false)?;
        }
        let outer: Vec<_> = self
            .triangles
            .iter()
            .map(|&[a, b, c]| [c + n, b + n, a + n])
            .collect();
        self.triangles.extend(outer);
        let mut edge = rows[0][..nx].to_vec();
        edge.extend(rows[..ny].iter().map(|r| r[nx]));
        edge.extend(rows[ny][1..].iter().rev());
        edge.extend(rows[1..].iter().rev().map(|r| r[0]));
        edge.reverse();
        let outer: Vec<_> = edge.iter().map(|i| i + n).collect();
        bridge(&mut self.triangles, &edge, &outer, true)
    }
    fn validate(&mut self) -> Result<()> {
        if self.finish.is_empty() {
            return Err("missing finish".into());
        }
        let mut volume = 0.;
        let mut edges = HashMap::new();
        for &tri in &self.triangles {
            let [a, b, c] = tri.map(|i| self.points[i]);
            let normal = cross(sub(b, a), sub(c, a));
            if len(normal) < 1e-5 {
                return Err(format!("collapsed triangle on {}", self.part).into());
            }
            volume += dot(a, normal);
            for i in 0..3 {
                let (start, end) = (tri[i], tri[(i + 1) % 3]);
                *edges.entry((start.min(end), start.max(end))).or_insert(0) +=
                    if start < end { 1 } else { -1 };
            }
        }
        if !matches!(self.part.as_str(), "face" | "ear_l" | "ear_r") {
            if edges.values().any(|&v| v != 0) {
                return Err(format!("open or reversed edge on {}", self.part).into());
            }
            if volume < 0. {
                for t in &mut self.triangles {
                    t.reverse();
                }
            }
        }
        Ok(())
    }
}

pub fn surface(solids: &[Solid], name: &str, xy: [f64; 2], axis: usize, side: f64) -> Result<f64> {
    let mut best = f64::NEG_INFINITY;
    for solid in solids.iter().filter(|s| s.part == name) {
        for &face in &solid.triangles {
            let points = face.map(|i| {
                let mut p = solid.points[i];
                p.swap(axis, 2);
                p
            });
            if let Some(weights) = bary(points.map(|p| [p[0], p[1]]), xy) {
                if weights.iter().all(|&w| w >= -1e-6) {
                    best = best.max(side * dot(weights, points.map(|p| p[2])));
                }
            }
        }
    }
    if best.is_finite() {
        Ok(best * side)
    } else {
        Err(format!("missed {name} at {xy:?}").into())
    }
}

pub fn make() -> Result<Vec<Solid>> {
    let patterns: Vec<String> = read("assembly")?;
    let controls: std::collections::BTreeMap<String, Control> = read("controls")?;
    let mut solids = Vec::new();
    for name in patterns {
        let data: Vec<Solid> = read(&name)?;
        for mut solid in data {
            if let Some(shape) = solid.loft.take() {
                solid.loft(&shape);
            }
            if let Some(pad) = solid.pad.take() {
                solid.pad(&pad);
            }
            if let Some(pipe) = solid.pipe.take() {
                solid.pipe(&pipe);
            }
            if let Some(panel) = solid.panel.take() {
                solid.panel(&panel, &solids)?;
            }
            if !solid.rows.is_empty() {
                solid.rings()?;
            }
            for control in controls.values().filter(|c| c.parts.contains(&solid.part)) {
                for point in &mut solid.points {
                    control.apply(point);
                }
            }
            solid.validate()?;
            solids.push(solid);
        }
    }
    Ok(solids)
}
