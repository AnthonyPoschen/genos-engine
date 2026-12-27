//! Joint strain, capped volume and signed contact on a native clip sample.
//! Input positions are in metres, the working frame and measurements in mm.
use crate::{Mat3, Result, Vec3};
use num_traits::ToPrimitive;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(clap::Args, Debug)]
pub struct Bend {
    /// Joint such as `forearm_l` or `shin_r`
    #[arg(long)]
    pub bone: String,
    /// Restrict the rest skin to this part
    #[arg(long)]
    pub part: Option<String>,
    /// Upper arm or thigh for a custom chain
    #[arg(long)]
    pub proximal: Option<String>,
    /// Hand or foot for a custom chain
    #[arg(long)]
    pub distal: Option<String>,
    /// Half the rest joint thickness
    #[arg(long)]
    pub radius_mm: f64,
    /// Distance from pivot in each direction for strain and volume
    #[arg(long)]
    pub half_band_mm: f64,
    /// Largest gap counted as near contact
    #[arg(long, default_value_t = 3.0)]
    pub clearance_mm: f64,
}
fn unit(v: Vec3) -> Result<Vec3> {
    if !v.is_finite() || v.length() < 1e-9 {
        return Err(
            "Degenerate bone, face or bend plane. Choose a bent pose with a continuous skin."
                .into(),
        );
    }
    Ok(v.normalize())
}
fn count(n: usize) -> f64 {
    n.to_f64().unwrap_or(f64::NAN)
}
fn list(v: &Value) -> Result<&[Value]> {
    Ok(v.as_array().ok_or("Missing list in document")?)
}
fn id(v: &Value) -> Result<u64> {
    Ok(v.as_u64().ok_or("Invalid vertex id")?)
}
fn edges(f: &[usize]) -> impl Iterator<Item = (usize, usize)> + '_ {
    f.iter().copied().zip(f.iter().cycle().skip(1).copied())
}
struct Patch {
    ids: Vec<u64>,
    rest: Vec<Vec3>,
    along: Vec<f64>,
    faces: Vec<Vec<usize>>,
}
impl Bend {
    fn heads(&self, mesh: &Value) -> Result<[Vec3; 3]> {
        let default = match self.bone.rsplit_once('_') {
            Some(("forearm", s @ ("l" | "r"))) => [format!("upper_arm_{s}"), format!("hand_{s}")],
            Some(("shin", s @ ("l" | "r"))) => [format!("thigh_{s}"), format!("foot_{s}")],
            _ => [String::new(), String::new()],
        };
        let get = |name: &str| -> Result<Vec3> {
            if name.is_empty() {
                return Err("Supply --proximal and --distal for a custom bone chain".into());
            }
            let b = list(&mesh["bones"])?
                .iter()
                .find(|b| b["name"] == name)
                .ok_or_else(|| format!("Missing bone {name}"))?;
            Ok(serde_json::from_value::<Vec3>(b["position"].clone())? * 1000.)
        };
        Ok([
            get(self.proximal.as_ref().unwrap_or(&default[0]))?,
            get(&self.bone)?,
            get(self.distal.as_ref().unwrap_or(&default[1]))?,
        ])
    }
    // Select the connected skin nearest the pivot before measuring the band.
    fn patch(&self, mesh: &Value) -> Result<Patch> {
        let [top, center, tip] = self.heads(mesh)?;
        let axis = unit(tip - top)?;
        let allowed = if let Some(name) = &self.part {
            let part = list(&mesh["parts"])?
                .iter()
                .find(|p| p["name"] == *name)
                .ok_or("Unknown part")?;
            Some(serde_json::from_value::<BTreeSet<u64>>(
                part["vertices"].clone(),
            )?)
        } else {
            None
        };
        let mut index = BTreeMap::new();
        let mut patch = Patch {
            ids: vec![],
            rest: vec![],
            along: vec![],
            faces: vec![],
        };
        let radius = self.radius_mm;
        for row in list(&mesh["vertices"])? {
            let (i, x, y, z): (u64, f64, f64, f64) = serde_json::from_value(row.clone())?;
            if allowed.as_ref().is_some_and(|a| !a.contains(&i)) {
                continue;
            }
            let point = Vec3::new(x, y, z) * 1000. - center;
            let height = point.dot(axis);
            if (point - axis * height).length() < 1.9 * radius
                && height.abs() < (3.65 * radius).max(self.half_band_mm + radius)
            {
                index.insert(i, patch.ids.len());
                patch.ids.push(i);
                patch.rest.push(point);
                patch.along.push(height);
            }
        }
        let mut neighbours = vec![vec![]; index.len()];
        for face in list(&mesh["faces"])? {
            let ids: Vec<u64> = serde_json::from_value(face[1].clone())?;
            if ids.len() < 3 {
                return Err("Invalid face".into());
            }
            if let Some(f) = ids
                .iter()
                .map(|i| index.get(i).copied())
                .collect::<Option<Vec<_>>>()
            {
                for (i, j) in edges(&f) {
                    neighbours[i].push(j);
                    neighbours[j].push(i);
                }
                patch.faces.push(f);
            }
        }
        let seed = patch
            .faces
            .iter()
            .flatten()
            .copied()
            .min_by(|&i, &j| {
                patch.rest[i]
                    .length_squared()
                    .total_cmp(&patch.rest[j].length_squared())
            })
            .ok_or("No skin around the joint. Check the part and radius.")?;
        let mut stack = vec![seed];
        let mut keep = BTreeSet::new();
        while let Some(i) = stack.pop() {
            if keep.insert(i) {
                stack.extend(&neighbours[i]);
            }
        }
        let map: BTreeMap<_, _> = keep
            .iter()
            .copied()
            .enumerate()
            .map(|(i, k)| (k, i))
            .collect();
        Ok(Patch {
            ids: keep.iter().map(|&i| patch.ids[i]).collect(),
            rest: keep.iter().map(|&i| patch.rest[i]).collect(),
            along: keep.iter().map(|&i| patch.along[i]).collect(),
            faces: patch
                .faces
                .iter()
                .filter(|f| keep.contains(&f[0]))
                .map(|f| f.iter().map(|i| map[i]).collect())
                .collect(),
        })
    }
}
type Cap = Vec<(usize, usize)>;
struct Band<'a> {
    faces: Vec<&'a [usize]>,
    pairs: Vec<(usize, usize)>,
    caps: [Cap; 2],
}
impl<'a> Band<'a> {
    fn new(patch: &'a Patch, half: f64) -> Result<Self> {
        let faces: Vec<_> = patch
            .faces
            .iter()
            .filter(|f| {
                f.iter().map(|&i| patch.along[i]).sum::<f64>().abs() < half * count(f.len())
            })
            .map(Vec::as_slice)
            .collect();
        let mut links = BTreeMap::new();
        for (i, f) in faces.iter().enumerate() {
            for (a, b) in edges(f) {
                if a == b || links.insert((a, b), i).is_some() {
                    return Err("Inconsistent winding or non-manifold skin".into());
                }
            }
        }
        let mut pairs = vec![];
        let mut caps = [vec![], vec![]];
        for (&(a, b), &i) in &links {
            if let Some(&j) = links.get(&(b, a)) {
                if a < b {
                    pairs.push((i, j));
                }
            } else {
                caps[usize::from(patch.along[a] < 0.)].push((a, b));
            }
        }
        if pairs.is_empty() || caps.iter().all(Vec::is_empty) {
            return Err("Missing band or end caps. Check the half-band and radius.".into());
        }
        for cap in &caps {
            let mut following: BTreeMap<_, _> = cap.iter().copied().collect();
            let start = cap.first().map_or(0, |e| e.0);
            let mut v = start;
            while let Some(next) = following.remove(&v) {
                v = next;
            }
            if cap.len() < 3
                || v != start
                || !following.is_empty()
                || cap.iter().map(|e| e.0).collect::<BTreeSet<_>>().len() != cap.len()
            {
                return Err(
                    "Open joint band. Select an unbroken skin and check the radius.".into(),
                );
            }
        }
        Ok(Self { faces, pairs, caps })
    }
    fn geometry(&self, p: &[Vec3]) -> Result<(f64, Vec<Vec3>, Vec<f64>)> {
        // Each boundary is closed with an oppositely wound centroid fan for volume only.
        let mut volume = 0.;
        let mut normals = vec![];
        let mut lengths = vec![];
        for f in &self.faces {
            let mut n = Vec3::ZERO;
            let mut center = Vec3::ZERO;
            for (a, b) in edges(f) {
                let d = p[a].distance(p[b]);
                if d < 1e-9 {
                    return Err("Collapsed edge".into());
                }
                lengths.push(d);
                center += p[a];
                n += p[a].cross(p[b]);
            }
            normals.push(unit(n)?);
            volume += center.dot(n) / count(f.len());
        }
        for cap in &self.caps {
            let center = cap.iter().map(|&(a, _)| p[a]).sum::<Vec3>() / count(cap.len());
            for &(a, b) in cap {
                volume -= p[a].cross(p[b]).dot(center);
            }
        }
        Ok((volume / 6., normals, lengths))
    }
}
fn contact(posed: &[Vec3], patch: &Patch, radius: f64, clearance: f64) -> (Option<f64>, [f64; 3]) {
    // Rays run along +Y. Keep the lowest upper hit and highest lower hit independently.
    let mut grid = vec![[[f64::INFINITY, f64::NEG_INFINITY]; 118]; 31];
    for face in &patch.faces {
        for pair in face[1..].windows(2) {
            let ids = [face[0], pair[0], pair[1]];
            let side = ids.map(|alpha| patch.along[alpha]).iter().sum::<f64>() / 3.;
            let [origin, second, third] = ids.map(|alpha| posed[alpha]);
            let edge_b = second - origin;
            let edge_c = third - origin;
            let normal = edge_b.cross(edge_c);
            if side.abs() <= 0.1 * radius || normal.y.abs() <= 0.1 * normal.length() {
                continue;
            }
            for (row, line) in grid.iter_mut().enumerate() {
                let x = (count(row) - 15.) * 0.06 * radius;
                if x < origin.x.min(second.x).min(third.x)
                    || x > origin.x.max(second.x).max(third.x)
                {
                    continue;
                }
                let dx = x - origin.x;
                for (depth, hit) in line.iter_mut().enumerate() {
                    let dz = (0.38 + count(depth) * 0.025) * radius - origin.z;
                    let alpha = (dx * edge_c.z - dz * edge_c.x) / -normal.y;
                    let beta = (dz * edge_b.x - dx * edge_b.z) / -normal.y;
                    if alpha >= -1e-6 && beta >= -1e-6 && alpha + beta <= 1.000_001 {
                        let y = origin.y + alpha * edge_b.y + beta * edge_c.y;
                        if side < 0. {
                            hit[0] = hit[0].min(y);
                        } else {
                            hit[1] = hit[1].max(y);
                        }
                    }
                }
            }
        }
    }
    let gap = |hit: &[f64; 2]| hit[0] - hit[1];
    let min = grid.iter().flatten().map(gap).fold(f64::INFINITY, f64::min);
    let runs = [8, 15, 22].map(|alpha: usize| {
        count(
            grid[alpha]
                .split(|edge_b| !(0.0..=clearance).contains(&gap(edge_b)))
                .map(<[_]>::len)
                .max()
                .unwrap_or_default(),
        ) * 0.025
            * radius
    });
    (min.is_finite().then_some(min), runs)
}
/// Measure a native mesh against one unmodified `sample_clip` reply.
/// # Errors
/// Rejects incomplete chains, straight poses and invalid or unclosed skin bands.
pub fn measure_bend(mesh: &Value, sample: &Value, options: &Bend) -> Result<Value> {
    if [
        options.radius_mm,
        options.half_band_mm,
        options.clearance_mm,
    ]
    .iter()
    .any(|x| !x.is_finite() || *x <= 0.)
    {
        return Err("Radius, half-band and clearance must be positive and finite".into());
    }
    let patch = options.patch(mesh)?;
    let [top, pivot, tip] = options.heads(sample)?;
    let up = unit(top - pivot)?;
    let down = unit(tip - pivot)?;
    let vertical = unit(up - down)?;
    let inward = unit(up + down)?;
    let frame = Mat3::from_cols(vertical.cross(inward), vertical, inward).transpose();
    let mut points = BTreeMap::new();
    for v in list(&sample["vertices"])? {
        points.insert(
            id(&v["id"])?,
            serde_json::from_value::<Vec3>(v["position"].clone())?,
        );
    }
    let posed = patch
        .ids
        .iter()
        .map(|i| Ok(frame * (*points.get(i).ok_or("Missing posed vertex")? * 1000. - pivot)))
        .collect::<Result<Vec<_>>>()?;
    let band = Band::new(&patch, options.half_band_mm)?;
    let (volume, _, lengths) = band.geometry(&patch.rest)?;
    if volume.abs() < 1e-9 {
        return Err("Zero rest volume".into());
    }
    let (bent, normals, distances) = band.geometry(&posed)?;
    let turn = band
        .pairs
        .iter()
        .map(|&(i, j)| normals[i].angle_between(normals[j]).to_degrees())
        .fold(0., f64::max);
    let ratio = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x / y).fold(0., f64::max);
    let (gap, runs) = contact(&posed, &patch, options.radius_mm, options.clearance_mm);
    Ok(
        json!({"bone":options.bone,"clip":sample["clip"],"time":sample["time"],"angle_deg":(-up).angle_between(down).to_degrees(),
        "volume_ratio":bent/volume,"max_fold_deg":turn,"stretch":ratio(&distances,&lengths),"compression":ratio(&lengths,&distances),
        "min_gap_mm":gap,"runs_mm":runs,"center_run_mm":runs[1]}),
    )
}
