use super::{
    load, move_points, neighbors, normals, number, read, save, smooth, Mesh, Path, PathBuf, Result,
    Tree, Vec3,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Deserialize)]
struct Field {
    offset: Vec3,
    skip: Vec<String>,
    #[serde(default)]
    follow: Vec<String>,
    region: [Vec3; 2],
    smooth: Option<usize>,
    max_reach: Option<f64>,
    terms: Vec<Term>,
}
#[derive(Deserialize)]
struct Term {
    #[serde(flatten)]
    kind: Kind,
    mm: f64,
    dir: Option<Direction>,
    #[serde(default)]
    off: bool,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Direction {
    Vector(Vec3),
    Name(String),
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Kind {
    Blob {
        center: Vec3,
        sigma: Vec3,
    },
    Line {
        from: Vec3,
        to: Vec3,
        span: Option<[f64; 2]>,
        fade: Option<f64>,
        sigma: f64,
    },
    UnderBorder {
        from: Vec3,
        to: Vec3,
        depth: [f64; 4],
        z: [f64; 2],
        x_min: Option<f64>,
    },
    NeckSides {
        y: Vec<f64>,
        profile: Vec<f64>,
        x: [f64; 2],
        z: [f64; 2],
    },
    JawEdge {
        axis_z: f64,
        gn_y: f64,
        border: Vec<[f64; 2]>,
        theta: [f64; 4],
        out: [f64; 3],
        #[serde(rename = "in")]
        inside: [f64; 3],
    },
    LiftToLine {
        from: [f64; 2],
        to: [f64; 2],
        depth: f64,
        x: [f64; 2],
    },
}
fn interp(x: f64, n: usize, knot: impl Fn(usize) -> [f64; 2]) -> f64 {
    let mut prev = knot(0);
    if x < prev[0] {
        return prev[1];
    }
    for i in 1..n {
        let curr = knot(i);
        if x <= curr[0] {
            return prev[1] + (curr[1] - prev[1]) * (x - prev[0]) / (curr[0] - prev[0]);
        }
        prev = curr;
    }
    prev[1]
}
fn ramp([lo, hi]: [f64; 2], p: f64) -> f64 {
    smooth((p - lo) / (hi - lo))
}
fn band([lo, hi]: [f64; 2], fade: f64, p: f64) -> f64 {
    ramp([lo - fade, lo + fade], p) * (1. - ramp([hi - fade, hi + fade], p))
}
fn gate([start, lo, hi, end]: [f64; 4], p: f64) -> f64 {
    ramp([start, lo], p) * (1. - ramp([hi, end], p))
}
fn gaussian(x: f64) -> f64 {
    (-0.5 * x * x).exp()
}
impl Term {
    fn delta(&self, pos: Vec3, normal: Vec3) -> Vec3 {
        let sign = pos.x.signum();
        let p = Vec3::new(pos.x.abs(), pos.y, pos.z);
        let mut amp = self.mm * 0.001;
        let weight = match &self.kind {
            Kind::Blob { center, sigma } => gaussian(((p - *center) / *sigma).length()),
            Kind::Line {
                from,
                to,
                span,
                fade,
                sigma,
            } => {
                let axis = *to - *from;
                let t = (p - *from).dot(axis) / axis.length_squared();
                let radius = p.distance(from.lerp(*to, t.clamp(0., 1.)));
                band(span.unwrap_or([0., 1.]), fade.unwrap_or(0.1), t) * gaussian(radius / sigma)
            }
            Kind::UnderBorder {
                from,
                to,
                depth,
                z,
                x_min,
            } => {
                let t = ((from.z - p.z) / (from.z - to.z)).clamp(-0.3, 1.3);
                let edge = from.lerp(*to, t.clamp(0., 1.)).x;
                let start = x_min.unwrap_or_default();
                let side = if start > 0. {
                    ramp([start, start + 0.015], p.x)
                } else {
                    1.
                };
                gate(*depth, from.lerp(*to, t).y - p.y)
                    * band(*z, 0.01, p.z)
                    * side
                    * (1. - ramp([edge + 0.012, edge + 0.03], p.x))
            }
            Kind::NeckSides { y, profile, x, z } => {
                amp = 0.001;
                interp(p.y, y.len(), |i| [y[i], profile[i]]) * ramp(*x, p.x) * band(*z, 0.015, p.z)
            }
            Kind::JawEdge {
                axis_z,
                gn_y,
                border,
                theta,
                out,
                inside,
            } => {
                let radial = Vec3::new(pos.x, 0., p.z - axis_z);
                let angle = p.x.atan2(radial.z).to_degrees();
                let height = (p.y - gn_y) * 1000. - interp(angle, border.len(), |i| border[i]);
                let profile =
                    |[size, center, sigma]: [f64; 3]| size * gaussian((height - center) / sigma);
                return radial / radial.length().max(1e-6)
                    * ((profile(*out) - profile(*inside)) * gate(*theta, angle) * 0.001);
            }
            Kind::LiftToLine { from, to, depth, x } => {
                let t = (p.z - from[0]) / (to[0] - from[0]);
                let target = from[1] + (to[1] - from[1]) * t.clamp(0., 1.);
                let d = (target - p.y).clamp(0., *depth);
                return Vec3::Y
                    * (d * (1. - d / depth)
                        * gate([-0.15, 0.1, 0.95, 1.2], t)
                        * (1. - ramp(*x, p.x)));
            }
        };
        let dir = match &self.dir {
            Some(Direction::Name(name)) if name == "medial" => Vec3::X * -sign,
            Some(Direction::Vector(v)) => *v * Vec3::new(sign, 1., 1.),
            _ => -normal,
        };
        dir * (amp * weight)
    }
}
impl Field {
    fn skip(&self, mesh: &Mesh, follow: bool) -> Result<BTreeSet<usize>> {
        let mut skipped = BTreeSet::new();
        for name in mesh.parts.keys() {
            if self.skip.iter().any(|s| name.starts_with(s)) {
                skipped.extend(mesh.direct(name)?);
            }
        }
        if follow {
            for part in &self.follow {
                if mesh.parts.contains_key(part) {
                    for id in mesh.direct(part)? {
                        skipped.remove(&id);
                    }
                }
            }
        }
        Ok(skipped)
    }
    fn build(&self, mesh: &Mesh) -> Result<(Tree, Vec<Vec3>)> {
        let excluded = self.skip(mesh, false)?;
        let skin: Vec<_> = (0..mesh.pos.len())
            .filter(|i| !excluded.contains(i))
            .collect();
        let normal = normals(mesh);
        let mut delta = vec![Vec3::ZERO; mesh.pos.len()];
        for &i in &skin {
            delta[i] = self
                .terms
                .iter()
                .filter(|t| !t.off)
                .map(|t| t.delta(mesh.pos[i] - self.offset, normal[i]))
                .sum();
        }
        let links = neighbors(mesh);
        for _ in 0..self.smooth.unwrap_or(3) {
            let prev = delta.clone();
            for &i in &skin {
                let row = links[i].difference(&excluded);
                let count = row.clone().count();
                if count > 0 {
                    delta[i] =
                        prev[i].midpoint(row.map(|&j| prev[j]).sum::<Vec3>() / number(count));
                }
            }
        }
        for &i in &skin {
            let mut local = mesh.pos[i] - self.offset;
            local.x = local.x.abs();
            if local.cmplt(self.region[0]).any() || local.cmpgt(self.region[1]).any() {
                delta[i] = Vec3::ZERO;
            }
        }
        println!(
            "field: {} skin vertices, largest move {:.2} mm",
            delta.iter().filter(|p| p.length() > 1e-6).count(),
            delta.iter().map(|p| p.length()).fold(0., f64::max) * 1000.
        );
        Ok((Tree::new(mesh, skin), delta))
    }
}
pub fn reshape(field: &Path, src: &Path, dst: &Path, pairs: &[PathBuf]) -> Result<()> {
    if !pairs.len().is_multiple_of(2) {
        return Err("provide source and output pairs".into());
    }
    let config: Field = serde_json::from_value(read(field)?)?;
    let (tree, delta) = config.build(&load(src)?)?;
    let reach = config.max_reach.unwrap_or(0.06).powi(2);
    for (input, out) in std::iter::once((src, dst)).chain(
        pairs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[a, b]| (a.as_path(), b.as_path())),
    ) {
        let mut mesh = load(input)?;
        let skip = config.skip(&mesh, true)?;
        let mut moved = 0;
        let mut max = 0_f64;
        for (i, p) in mesh.pos.iter_mut().enumerate() {
            if skip.contains(&i) {
                continue;
            }
            let hits = tree.nearest(*p, 6);
            if hits.first().is_none_or(|h| h.0 > reach) {
                continue;
            }
            let mut total = 0.;
            let mut offset = Vec3::ZERO;
            for (d2, j) in hits {
                let w = 1. / d2.max(1e-10);
                offset += delta[j] * w;
                total += w;
            }
            offset /= total;
            if offset.length() > 1e-7 {
                *p += offset;
                moved += 1;
                max = max.max(offset.length());
            }
        }
        let mut doc = read(input)?;
        move_points(&mut doc, &mesh.pos)?;
        save(out, &doc)?;
        println!(
            "{}: {moved} vertices moved, largest {:.2} mm",
            out.display(),
            max * 1000.
        );
    }
    Ok(())
}
const PARTS:&str="combat_shirt_collar collar hem_collar tshirt combat_shirt chin_cup chin_strap chin_buckle eyewear eyewear_lens nose_pads";
type Stats = (f64, f64, usize, usize);
fn measure(path: &Path) -> Result<BTreeMap<&'static str, Stats>> {
    let mesh = load(path)?;
    let normal = normals(&mesh);
    let mut skin = BTreeSet::new();
    for name in "body head jaw lips nose neck_ring scalp".split_whitespace() {
        if mesh.parts.contains_key(name) {
            skin.extend(mesh.direct(name)?);
        }
    }
    let tree = Tree::new(&mesh, skin);
    let mut stats = BTreeMap::new();
    for name in PARTS.split_whitespace() {
        if !mesh.parts.contains_key(name) {
            continue;
        }
        let mut values = vec![];
        let mut inside = 0;
        for i in mesh.direct(name)? {
            let p = mesh.pos[i];
            if p.y <= 1.45 {
                continue;
            }
            let &(dist, j) = tree.nearest(p, 1).first().ok_or("missing skin")?;
            if (p - mesh.pos[j]).dot(normal[j]) < -0.0005 {
                inside += 1;
            }
            values.push(dist.sqrt() * 1000.);
        }
        if !values.is_empty() {
            values.sort_by(f64::total_cmp);
            let n = values.len();
            stats.insert(
                name,
                (
                    f64::midpoint(values[n / 2], values[(n - 1) / 2]),
                    values[0],
                    inside,
                    n,
                ),
            );
        }
    }
    Ok(stats)
}
pub fn gaps(before: &Path, after: &Path) -> Result<()> {
    let first = measure(before)?;
    let last = measure(after)?;
    println!("part (above 1.45 m)    median before  after min before  after inside before  after");
    for name in PARTS.split_whitespace() {
        if let Some(&(median, min, count, total)) = first.get(name) {
            let (next, nearest, inward, _) = last.get(name).copied().unwrap_or_default();
            println!("{name:22} {median:13.2} {next:6.2} {min:10.2} {nearest:6.2} {count:13} {inward:6}  of {total}");
        }
    }
    Ok(())
}
