//! Whether each bone sits inside the mesh, and how far it is from the
//! local cross-section centroid.

#![expect(
    clippy::many_single_char_names,
    reason = "triangle vertices and plane bases use short geometric names"
)]

use crate::model::{count, length, sub, Bone, Model};

const SAMPLES: usize = 16;

/// How one bone sits in the mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct BoneFit {
    pub name: String,
    /// Share of the bone segment that is outside the mesh volume, 0 to 1.
    pub outside_fraction: f64,
    /// Greatest distance, in mesh units, of a sample that is outside; 0 if none are.
    pub max_outside: f64,
    /// Distance from the mid-segment point to the centroid of the mesh
    /// cross-section at that plane. None when the plane misses the mesh.
    pub centroid_offset: Option<f64>,
    /// Mean radius of that cross-section, when it exists.
    pub section_radius: Option<f64>,
}

/// The rig-fit check for every bone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fit {
    pub bones: Vec<BoneFit>,
    /// True when the mesh is closed, so an inside test is meaningful.
    pub closed: bool,
    pub outside_fraction_limit: f64,
    pub outside_distance_limit: f64,
    pub centroid_ratio_limit: f64,
}

/// Limits: outside fraction (0 to 1), max distance outside (mesh units), and
/// centroid offset as a fraction of the local section radius.
#[must_use]
pub fn check(
    model: &Model,
    outside_fraction_limit: f64,
    outside_distance_limit: Option<f64>,
    centroid_ratio_limit: f64,
) -> Fit {
    let bounds = bounding_diagonal(model);
    let distance_limit = outside_distance_limit.unwrap_or(0.02 * bounds.max(1e-9));
    let closed = is_closed(model);
    let tris = triangles(model);
    let mut bones = Vec::new();
    for bone in &model.bones {
        let (a, b) = segment(bone, &model.bones);
        let span = sub(b, a);
        let axis = if length(span) < 1e-12 {
            incoming_axis(bone, &model.bones)
        } else {
            span
        };
        let mut outside = 0usize;
        let mut max_outside: f64 = 0.0;
        for i in 0..=SAMPLES {
            let t = count(i) / count(SAMPLES);
            let p = [a[0] + span[0] * t, a[1] + span[1] * t, a[2] + span[2] * t];
            let (inside, dist) = location(p, &tris, closed);
            if !inside {
                outside += 1;
                max_outside = max_outside.max(dist);
            }
        }
        let mid = [
            a[0] + span[0] * 0.5,
            a[1] + span[1] * 0.5,
            a[2] + span[2] * 0.5,
        ];
        let (centroid_offset, section_radius) = cross_section(&tris, mid, axis);
        bones.push(BoneFit {
            name: bone.name.clone(),
            outside_fraction: count(outside) / count(SAMPLES + 1),
            max_outside,
            centroid_offset,
            section_radius,
        });
    }
    Fit {
        bones,
        closed,
        outside_fraction_limit,
        outside_distance_limit: distance_limit,
        centroid_ratio_limit,
    }
}

impl Fit {
    /// Compact failures, naming the bone and the figure that missed its limit.
    #[must_use]
    pub fn failures(&self) -> Vec<String> {
        let mut out = Vec::new();
        for b in &self.bones {
            if self.closed && b.outside_fraction > self.outside_fraction_limit + 1e-12 {
                out.push(format!(
                    "{}: {:.0}% of the bone is outside the mesh (limit {:.0}%)",
                    b.name,
                    b.outside_fraction * 100.0,
                    self.outside_fraction_limit * 100.0
                ));
            }
            if self.closed && b.max_outside > self.outside_distance_limit + 1e-12 {
                out.push(format!(
                    "{}: sits {:.3} outside the mesh (limit {:.3})",
                    b.name, b.max_outside, self.outside_distance_limit
                ));
            }
            if let (Some(offset), Some(radius)) = (b.centroid_offset, b.section_radius) {
                if radius > 1e-12 && offset / radius > self.centroid_ratio_limit + 1e-12 {
                    out.push(format!(
                        "{}: {:.2} from the section centre ({:.0}% of the local radius, limit {:.0}%)",
                        b.name,
                        offset,
                        (offset / radius) * 100.0,
                        self.centroid_ratio_limit * 100.0
                    ));
                }
            }
        }
        out
    }
}

fn bounding_diagonal(model: &Model) -> f64 {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in model.vertices.values() {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    if min[0] > max[0] {
        return 0.0;
    }
    length(sub(max, min))
}

fn is_closed(model: &Model) -> bool {
    crate::topology::check(model).boundary_loops == 0 && !model.faces.is_empty()
}

fn triangles(model: &Model) -> Vec<[[f64; 3]; 3]> {
    let mut out = Vec::new();
    for corners in model.faces.values() {
        let p: Vec<[f64; 3]> = corners
            .iter()
            .filter_map(|c| model.vertices.get(c).copied())
            .collect();
        for k in 1..p.len().saturating_sub(1) {
            out.push([p[0], p[k], p[k + 1]]);
        }
    }
    out
}

fn incoming_axis(bone: &Bone, bones: &[Bone]) -> [f64; 3] {
    if let Some(parent) = bone.parent.as_deref() {
        if let Some(p) = bones.iter().find(|b| b.name == parent) {
            let d = sub(bone.position, p.position);
            if length(d) > 1e-12 {
                return d;
            }
            if let Some(tail) = p.tail {
                let d = sub(tail, p.position);
                if length(d) > 1e-12 {
                    return d;
                }
            }
        }
    }
    [0.0, 1.0, 0.0]
}

fn segment(bone: &Bone, bones: &[Bone]) -> ([f64; 3], [f64; 3]) {
    if let Some(tail) = bone.tail {
        if length(sub(tail, bone.position)) > 1e-12 {
            return (bone.position, tail);
        }
    }
    if let Some(child) = bones
        .iter()
        .find(|b| b.parent.as_deref() == Some(bone.name.as_str()))
    {
        if length(sub(child.position, bone.position)) > 1e-12 {
            return (bone.position, child.position);
        }
    }
    (bone.position, bone.position)
}

/// Whether `p` is inside a closed mesh. `None` when the mesh is open or empty.
#[must_use]
pub fn contains(model: &Model, p: [f64; 3]) -> Option<bool> {
    if !is_closed(model) {
        return None;
    }
    let tris = triangles(model);
    if tris.is_empty() {
        return None;
    }
    Some(location(p, &tris, true).0)
}

/// Inside, and the distance to the surface (zero on the surface).
fn location(p: [f64; 3], tris: &[[[f64; 3]; 3]], closed: bool) -> (bool, f64) {
    let (_, dist) = closest_point(p, tris);
    if dist <= 1e-9 {
        return (true, 0.0);
    }
    if !closed {
        return (false, dist);
    }
    let inside = ray_hits(p, [1.0, 0.13, 0.07], tris) % 2 == 1;
    (inside, if inside { 0.0 } else { dist })
}

fn closest_point(p: [f64; 3], tris: &[[[f64; 3]; 3]]) -> ([f64; 3], f64) {
    let mut best = p;
    let mut best_d = f64::INFINITY;
    for t in tris {
        let q = closest_on_triangle(p, *t);
        let d = length(sub(p, q));
        if d < best_d {
            best_d = d;
            best = q;
        }
    }
    if best_d.is_finite() {
        (best, best_d)
    } else {
        (p, 0.0)
    }
}

fn closest_on_triangle(p: [f64; 3], tri: [[f64; 3]; 3]) -> [f64; 3] {
    let [a, b, c] = tri;
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return [a[0] + ab[0] * v, a[1] + ab[1] * v, a[2] + ab[2] * v];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let v = d2 / (d2 - d6);
        return [a[0] + ac[0] * v, a[1] + ac[1] * v, a[2] + ac[2] * v];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let v = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        let bc = sub(c, b);
        return [b[0] + bc[0] * v, b[1] + bc[1] * v, b[2] + bc[2] * v];
    }
    let denom = va + vb + vc;
    if denom.abs() < 1e-18 {
        return a;
    }
    let v = vb / denom;
    let w = vc / denom;
    [
        a[0] + ab[0] * v + ac[0] * w,
        a[1] + ab[1] * v + ac[1] * w,
        a[2] + ab[2] * v + ac[2] * w,
    ]
}

fn ray_hits(origin: [f64; 3], dir: [f64; 3], tris: &[[[f64; 3]; 3]]) -> usize {
    tris.iter()
        .filter(|t| ray_hits_triangle(origin, dir, **t))
        .count()
}

fn ray_hits_triangle(origin: [f64; 3], dir: [f64; 3], tri: [[f64; 3]; 3]) -> bool {
    let [a, b, c] = tri;
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let pvec = cross(dir, e2);
    let det = dot(e1, pvec);
    if det.abs() < 1e-12 {
        return false;
    }
    let inv = 1.0 / det;
    let tvec = sub(origin, a);
    let u = dot(tvec, pvec) * inv;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let qvec = cross(tvec, e1);
    let v = dot(dir, qvec) * inv;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    dot(e2, qvec) * inv > 1e-9
}

fn cross_section(
    tris: &[[[f64; 3]; 3]],
    origin: [f64; 3],
    axis: [f64; 3],
) -> (Option<f64>, Option<f64>) {
    let len = length(axis);
    let normal = if len < 1e-12 {
        [0.0, 1.0, 0.0]
    } else {
        [axis[0] / len, axis[1] / len, axis[2] / len]
    };
    let mut points = Vec::new();
    for t in tris {
        points.extend(plane_triangle(*t, origin, normal));
    }
    if points.len() < 3 {
        return (None, None);
    }
    let (u, v) = basis(normal);
    let mut pts2: Vec<[f64; 2]> = points
        .iter()
        .map(|p| {
            let d = sub(*p, origin);
            [dot(d, u), dot(d, v)]
        })
        .collect();
    // Polar sort around the mean so a convex section becomes a polygon.
    let mean = [
        pts2.iter().map(|p| p[0]).sum::<f64>() / count(pts2.len()),
        pts2.iter().map(|p| p[1]).sum::<f64>() / count(pts2.len()),
    ];
    pts2.sort_by(|a, b| {
        (a[1] - mean[1])
            .atan2(a[0] - mean[0])
            .total_cmp(&(b[1] - mean[1]).atan2(b[0] - mean[0]))
    });
    pts2.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    if pts2.len() < 3 {
        return (None, None);
    }
    let c = polygon_centroid(&pts2).unwrap_or(mean);
    let radius = pts2.iter().map(|p| length2(*p, c)).sum::<f64>() / count(pts2.len());
    let offset = length2(c, [0.0, 0.0]);
    // `c` is in the plane of `origin`; [0,0] is the bone's plane point.
    (Some(offset), Some(radius))
}

fn plane_triangle(tri: [[f64; 3]; 3], origin: [f64; 3], normal: [f64; 3]) -> Vec<[f64; 3]> {
    let s = tri.map(|p| dot(sub(p, origin), normal));
    let mut hits = Vec::new();
    for i in 0..3 {
        let j = (i + 1) % 3;
        let (si, sj) = (s[i], s[j]);
        if si.abs() <= 1e-12 {
            hits.push(tri[i]);
        }
        if si * sj < 0.0 {
            let t = si / (si - sj);
            hits.push([
                tri[i][0] + (tri[j][0] - tri[i][0]) * t,
                tri[i][1] + (tri[j][1] - tri[i][1]) * t,
                tri[i][2] + (tri[j][2] - tri[i][2]) * t,
            ]);
        }
    }
    hits
}

fn polygon_centroid(pts: &[[f64; 2]]) -> Option<[f64; 2]> {
    let n = pts.len();
    let mut area = 0.0;
    let mut cx = 0.0;
    let mut cy = 0.0;
    for i in 0..n {
        let j = (i + 1) % n;
        let cross = pts[i][0] * pts[j][1] - pts[j][0] * pts[i][1];
        area += cross;
        cx += (pts[i][0] + pts[j][0]) * cross;
        cy += (pts[i][1] + pts[j][1]) * cross;
    }
    let area = area / 2.0;
    if area.abs() < 1e-18 {
        return None;
    }
    Some([cx / (6.0 * area), cy / (6.0 * area)])
}

fn basis(normal: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let helper = if normal[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = norm(cross(normal, helper));
    let v = norm(cross(normal, u));
    (u, v)
}

fn norm(v: [f64; 3]) -> [f64; 3] {
    let n = length(v);
    if n < 1e-18 {
        [0.0, 0.0, 0.0]
    } else {
        [v[0] / n, v[1] / n, v[2] / n]
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length2(a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    (dx * dx + dy * dy).sqrt()
}
