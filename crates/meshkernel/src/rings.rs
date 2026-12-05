//! Concentric edge loops round an opening (orbicularis loops): `rings` even
//! rings between the selected rim and the skin, spread over `width`, on the
//! surface as it was.
//!
//! The rim stays where it is and becomes the innermost ring. The old rim
//! vertices move `width` out across the skin, the new rings sit evenly
//! between, and the skin within `margin` beyond is pressed outward so the
//! band has room and no face folds. Every moved or added vertex is projected
//! back onto the original surface. New vertices join the rim's parts. The
//! selection becomes the new rim, ready for `lid_open`.

use std::collections::BTreeMap;

use crate::Mesh;

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: V3) -> Option<V3> {
    let len = dot(a, a).sqrt();
    (len > 1e-15).then(|| scale(a, 1.0 / len))
}

/// The closest point to `p` on triangle `tri` (Ericson's regions).
pub(crate) fn closest_on_triangle(p: V3, tri: [V3; 3]) -> V3 {
    let [a, b, c] = tri;
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, scale(ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, scale(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return add(b, scale(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = 1.0 / (va + vb + vc);
    add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))
}

/// A frozen copy of part of the surface, to project moved vertices back onto.
pub(crate) struct Surface {
    triangles: Vec<[V3; 3]>,
}

impl Surface {
    /// The triangles of faces with a corner within `reach` of `near`.
    pub(crate) fn around(mesh: &Mesh, near: &[V3], reach: f64) -> Self {
        let mut triangles = Vec::new();
        for corners in mesh.model.faces.values() {
            let points: Vec<V3> = corners
                .iter()
                .filter_map(|v| mesh.model.vertices.get(v).copied())
                .collect();
            if points.len() < 3
                || !points.iter().any(|p| {
                    near.iter()
                        .any(|q| dot(sub(*p, *q), sub(*p, *q)) <= reach * reach)
                })
            {
                continue;
            }
            for k in 1..points.len() - 1 {
                triangles.push([points[0], points[k], points[k + 1]]);
            }
        }
        Self { triangles }
    }

    /// Whether it holds no triangles.
    pub(crate) fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    /// The nearest point on the frozen surface whose triangle faces within
    /// 90° of `facing`.
    pub(crate) fn project(&self, p: V3, facing: V3) -> V3 {
        let mut best = p;
        let mut gap = f64::INFINITY;
        for tri in &self.triangles {
            let normal = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
            if dot(normal, facing) <= 0.0 {
                continue;
            }
            let q = closest_on_triangle(p, *tri);
            let d = dot(sub(q, p), sub(q, p));
            if d < gap {
                gap = d;
                best = q;
            }
        }
        best
    }
}

/// What [`Mesh::rim_rings`] did.
#[derive(Clone, Debug, Default)]
pub struct RingsReport {
    pub rim: usize,
    pub added_vertices: usize,
    pub added_faces: usize,
    pub skin_moved: usize,
}

impl Mesh {
    /// Vertex normals by area-weighted face normals.
    fn ring_normals(&self) -> BTreeMap<u64, V3> {
        let mut sums: BTreeMap<u64, V3> = BTreeMap::new();
        for corners in self.model.faces.values() {
            let points: Vec<V3> = corners
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect();
            if points.len() != corners.len() || points.len() < 3 {
                continue;
            }
            let mut normal = [0.0; 3];
            for k in 1..points.len() - 1 {
                normal = add(
                    normal,
                    cross(sub(points[k], points[0]), sub(points[k + 1], points[0])),
                );
            }
            for v in corners {
                let sum = sums.entry(*v).or_insert([0.0; 3]);
                *sum = add(*sum, normal);
            }
        }
        sums.into_iter()
            .filter_map(|(v, n)| unit(n).map(|n| (v, n)))
            .collect()
    }

    /// Whether the face holding rim edge `a`→`b` runs that way (so the new
    /// quad beside it must run `b`→`a`).
    fn rim_runs_forward(&self, a: u64, b: u64) -> bool {
        self.model
            .faces
            .values()
            .any(|c| (0..c.len()).any(|i| c[i] == a && c[(i + 1) % c.len()] == b))
    }

    /// Add `rings` even loops round the selected rim over `width`, pressing
    /// the skin within `margin` beyond outward; see the module notes.
    ///
    /// # Errors
    /// No single rim loop selected, `rings` outside 1 to 8, a width or
    /// margin that is not positive, or a pointed rim (a corner under 80°).
    pub fn rim_rings(
        &mut self,
        rings: u32,
        width: f64,
        margin: f64,
    ) -> Result<RingsReport, String> {
        if rings == 0 || rings > 8 {
            return Err("rings is 1 to 8".into());
        }
        if !(width.is_finite() && width > 0.0 && margin.is_finite() && margin > 0.0) {
            return Err("width and margin are world distances above zero".into());
        }
        let rim = self.selected_rim()?;
        let count = rim.len();
        let points: Vec<V3> = rim.iter().map(|v| self.model.vertices[v]).collect();
        if let Some((v, turn)) = sharpest_corner(&rim, &points).filter(|(_, t)| *t > MAX_TURN_DEG) {
            return Err(format!(
                "rim_rings refuses a pointed rim: it turns {turn:.0}° at vertex {v} (more than {MAX_TURN_DEG:.0}°, a corner under {:.0}°), and the rings fold at such a corner; lay the rings with outline_patch, or round the corner first (select_smooth_curve)",
                180.0 - MAX_TURN_DEG
            ));
        }
        let centre = scale(
            points.iter().fold([0.0; 3], |s, p| add(s, *p)),
            1.0 / f64::from(u32::try_from(count).unwrap_or(1)),
        );
        let normals = self.ring_normals();
        let mut outs = Vec::with_capacity(count);
        for i in 0..count {
            let along = sub(points[(i + 1) % count], points[(i + count - 1) % count]);
            let normal = normals.get(&rim[i]).copied().unwrap_or([0.0, 0.0, 1.0]);
            let mut out =
                unit(cross(normal, along)).ok_or("a rim vertex has no direction across the rim")?;
            if dot(out, sub(points[i], centre)) < 0.0 {
                out = scale(out, -1.0);
            }
            outs.push((out, normal));
        }
        let surface = Surface::around(self, &points, 2.0 * (width + margin));
        let skin_moved = self.press_skin(&rim, &points, &outs, width, margin, &surface);
        let forward = self.rim_runs_forward(rim[0], rim[1 % count]);
        // Ring 0 is the old rim (moved out by width); ring `rings` is new and
        // sits where the rim was.
        let mut loops: Vec<Vec<u64>> = vec![rim.clone()];
        for m in 1..=rings {
            let share = f64::from(rings - m) / f64::from(rings);
            let ring: Vec<u64> = (0..count)
                .map(|i| {
                    let target = add(points[i], scale(outs[i].0, width * share));
                    let placed = if m == rings {
                        points[i]
                    } else {
                        surface.project(target, outs[i].1)
                    };
                    self.add_vertex(placed)
                })
                .collect();
            loops.push(ring);
        }
        for (i, v) in rim.iter().enumerate() {
            let moved = surface.project(add(points[i], scale(outs[i].0, width)), outs[i].1);
            self.model.vertices.insert(*v, moved);
        }
        let mut added_faces = 0;
        for m in 0..loops.len() - 1 {
            for i in 0..count {
                let j = (i + 1) % count;
                let (outer, inner) = (&loops[m], &loops[m + 1]);
                let quad = if forward {
                    vec![outer[j], outer[i], inner[i], inner[j]]
                } else {
                    vec![outer[i], outer[j], inner[j], inner[i]]
                };
                self.add_face(quad)?;
                added_faces += 1;
            }
        }
        let added: Vec<u64> = loops[1..].iter().flatten().copied().collect();
        let parts: Vec<String> = self
            .parts
            .iter()
            .filter(|(_, p)| rim.iter().any(|v| p.vertices.contains(v)))
            .map(|(n, _)| n.clone())
            .collect();
        for name in parts {
            self.part_add_vertices(&name, &added)?;
        }
        self.selection.vertices = loops[loops.len() - 1].iter().copied().collect();
        Ok(RingsReport {
            rim: count,
            added_vertices: added.len(),
            added_faces,
            skin_moved,
        })
    }

    /// Press skin within `width + margin` of the rim out into
    /// `[width, width + margin]`, along the nearest rim vertex's outward
    /// direction, back onto the surface. Returns how many moved.
    fn press_skin(
        &mut self,
        rim: &[u64],
        points: &[V3],
        outs: &[(V3, V3)],
        width: f64,
        margin: f64,
        surface: &Surface,
    ) -> usize {
        let reach = width + margin;
        let on_rim: std::collections::BTreeSet<u64> = rim.iter().copied().collect();
        let mut planned = Vec::new();
        for (v, p) in &self.model.vertices {
            if on_rim.contains(v) {
                continue;
            }
            let Some((i, d)) = points
                .iter()
                .enumerate()
                .map(|(i, q)| (i, dot(sub(*p, *q), sub(*p, *q)).sqrt()))
                .min_by(|a, b| a.1.total_cmp(&b.1))
            else {
                continue;
            };
            let (out, normal) = outs[i];
            if d >= reach
                || dot(sub(*p, points[i]), out) <= 0.0
                || dot(sub(*p, points[i]), normal).abs() > d
            {
                continue;
            }
            let pressed = width + d * margin / reach;
            planned.push((
                *v,
                surface.project(add(*p, scale(out, pressed - d)), normal),
            ));
        }
        let moved = planned.len();
        for (v, p) in planned {
            self.model.vertices.insert(v, p);
        }
        moved
    }
}

/// The sharpest turn a rim may take: a corner under 80° (an almond eye's
/// tip is about 70°) folds the rings, because the outward directions of
/// the vertices either side of it swing by about the turn.
const MAX_TURN_DEG: f64 = 100.0;

/// The rim vertex where the loop turns most, and that turn in degrees,
/// measured over the edges either side that are at least a fifth of the
/// mean edge long (so a doubled vertex does not read as a corner).
fn sharpest_corner(rim: &[u64], points: &[V3]) -> Option<(u64, f64)> {
    let count = points.len();
    if count < 3 {
        return None;
    }
    let mean = (0..count)
        .map(|i| {
            dot(
                sub(points[(i + 1) % count], points[i]),
                sub(points[(i + 1) % count], points[i]),
            )
            .sqrt()
        })
        .sum::<f64>()
        / f64::from(u32::try_from(count).unwrap_or(1));
    let step = |i: usize, forward: bool| -> Option<V3> {
        let mut j = i;
        for _ in 0..count {
            j = if forward {
                (j + 1) % count
            } else {
                (j + count - 1) % count
            };
            let d = sub(points[j], points[i]);
            if dot(d, d).sqrt() >= 0.2 * mean {
                return unit(d);
            }
        }
        None
    };
    (0..count)
        .filter_map(|i| {
            let (back, ahead) = (step(i, false)?, step(i, true)?);
            // Straight on is back and ahead opposite: turn 0.
            let turn = 180.0 - dot(back, ahead).clamp(-1.0, 1.0).acos().to_degrees();
            Some((rim[i], turn))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
}
