use super::{closest, mean, smooth, tris, vertex_normals, Body, Mat3, Region, Vec3, Vertices};
struct Surface {
    indices: Vec<[usize; 3]>,
    centers: Vec<Vec3>,
}
impl Surface {
    fn new(points: &[Vec3], faces: &[Vec<usize>]) -> Self {
        let indices = tris(faces);
        let centers = indices
            .iter()
            .map(|ids| mean(&ids.map(|i| points[i])))
            .collect();
        Self { indices, centers }
    }
    fn closest(&self, points: &[Vec3], p: Vec3, n: usize) -> Option<([usize; 3], Vec3)> {
        let mut candidates = self
            .centers
            .iter()
            .enumerate()
            .map(|(i, v)| (i, p.distance_squared(*v)))
            .collect::<Vec<_>>();
        if candidates.len() > n {
            candidates.select_nth_unstable_by(n, |a, b| a.1.total_cmp(&b.1));
            candidates.truncate(n);
        }
        candidates
            .into_iter()
            .map(|(i, d)| {
                let ids = self.indices[i];
                let q = closest(p, ids.map(|j| points[j]));
                (ids, q, d)
            })
            .min_by(|a, b| {
                p.distance_squared(a.1)
                    .total_cmp(&p.distance_squared(b.1))
                    .then(a.2.total_cmp(&b.2))
            })
            .map(|(ids, q, _)| (ids, q))
    }
}
fn average(
    pos: &[Vec3],
    ids: &Vertices,
    neighbours: &[Vertices],
    iterations: usize,
    border: bool,
) -> Vec<Vec3> {
    let mut out = pos.to_vec();
    for _ in 0..iterations {
        let mut next = vec![];
        for &i in ids {
            let pts = neighbours[i]
                .iter()
                .filter(|j| border || ids.contains(j))
                .map(|&j| out[j])
                .collect::<Vec<_>>();
            if !pts.is_empty() {
                next.push((i, out[i].lerp(mean(&pts), 0.5)));
            }
        }
        for (i, v) in next {
            out[i] = v;
        }
    }
    out
}
fn interpolate(tri: [Vec3; 3], point: Vec3, delta: [Vec3; 3]) -> Vec3 {
    let u = tri[1] - tri[0];
    let v = tri[2] - tri[0];
    let d = point - tri[0];
    let denom = u.dot(u) * v.dot(v) - u.dot(v).powi(2);
    if denom == 0. {
        return delta[0];
    }
    let wb = (v.dot(v) * d.dot(u) - u.dot(v) * d.dot(v)) / denom;
    let wc = (u.dot(u) * d.dot(v) - u.dot(v) * d.dot(u)) / denom;
    delta[0] * (1. - wb - wc) + delta[1] * wb + delta[2] * wc
}
impl Body {
    fn frames(&self, pos: &[Vec3], ids: &Vertices) -> Vec<Mat3> {
        let (indices, normals) = vertex_normals(pos, &self.m.faces, ids);
        let mut out = vec![Mat3::ZERO; pos.len()];
        for (i, n) in indices.into_iter().zip(normals) {
            let Some(&j) = self.adj[i].iter().min_by_key(|&&k| self.m.ids[k]) else {
                continue;
            };
            let v = pos[j] - pos[i];
            let tangent = (v - n * v.dot(n)).normalize_or_zero();
            out[i] = Mat3::from_cols(tangent, n.cross(tangent), n);
        }
        out
    }
    pub fn restore(&self, pos: &[Vec3], offset: &mut [Vec3], region: &Region, iterations: usize) {
        let rest = &self.m.pos;
        let ids = self
            .skin
            .iter()
            .copied()
            .filter(|&i| rest[i].distance(region.center) < region.radius)
            .collect::<Vertices>();
        let a = average(rest, &ids, &self.adj, iterations, true);
        let b = average(pos, &ids, &self.adj, iterations, true);
        let before = self.frames(&a, &ids);
        let after = self.frames(&b, &ids);
        for i in ids {
            let local = before[i].transpose() * (rest[i] - a[i]);
            offset[i] = (b[i] + after[i] * local - pos[i]) * region.fade(rest[i]);
        }
        let faces = self
            .m
            .faces
            .iter()
            .filter(|f| f.iter().all(|i| self.skin.contains(i)))
            .cloned()
            .collect::<Vec<_>>();
        let surface = Surface::new(rest, &faces);
        for &i in &self.cloth {
            if rest[i].distance(region.center) >= region.radius * 1.15 {
                continue;
            }
            if let Some((tri, pt)) = surface.closest(rest, rest[i], 16) {
                let delta = interpolate(tri.map(|j| rest[j]), pt, tri.map(|j| offset[j]));
                if delta.length() > 1e-7 {
                    offset[i] = delta;
                }
            }
        }
    }
    pub fn separate(
        &self,
        pos: &[Vec3],
        offset: &mut [Vec3],
        region: &Region,
        tuck: bool,
    ) -> usize {
        let rest = &self.m.pos;
        let mut current = pos
            .iter()
            .zip(offset.iter())
            .map(|(p, d)| *p + *d)
            .collect::<Vec<_>>();
        let mut pushed = Vertices::new();
        for step in 0..self.layers.len() {
            let layer_index = if tuck {
                self.layers.len() - 1 - step
            } else {
                step
            };
            let layer = &self.layers[layer_index];
            if (tuck && (layer_index == 0 || step == 0)) || (!tuck && layer.order == 0) {
                continue;
            }
            let ids = layer
                .movable
                .iter()
                .copied()
                .filter(|&i| {
                    if tuck {
                        (0.97..=1.26).contains(&rest[i].y)
                    } else {
                        rest[i].distance(region.center) < region.radius
                    }
                })
                .collect::<Vertices>();
            if ids.is_empty() {
                continue;
            }
            let faces = self
                .layers
                .iter()
                .filter(|l| {
                    if tuck {
                        l.order > layer.order
                    } else {
                        l.order < layer.order
                    }
                })
                .flat_map(|l| &l.faces)
                .filter(|f| {
                    let v = rest[f[0]];
                    if tuck {
                        (0.92..=1.31).contains(&v.y)
                    } else {
                        v.distance(region.center) < region.radius * 1.3
                    }
                })
                .cloned()
                .collect::<Vec<_>>();
            if faces.is_empty() {
                continue;
            }
            let surface = Surface::new(&current, &faces);
            let mut field = vec![Vec3::ZERO; pos.len()];
            for &i in &ids {
                let point = current[i];
                let Some((tri, nearest)) = surface.closest(&current, point, 24) else {
                    continue;
                };
                let [a, b, c] = tri.map(|j| current[j]);
                let normal = (b - a).cross(c - a).normalize_or_zero();
                let depth = (point - nearest).dot(normal);
                if tuck && depth > -0.0015 && point.distance(nearest) < 0.05 {
                    field[i] = -normal
                        * (depth + 0.0015).min(0.03)
                        * smooth(0., 0.03, (rest[i].y - 0.97).min(1.26 - rest[i].y));
                } else if !tuck && depth < 0.0015 && point.distance(nearest) < 0.03 {
                    field[i] = normal * ((0.0015 - depth) * region.fade(rest[i])).min(0.012);
                }
            }
            let filtered = average(&field, &ids, &self.adj, 6, false);
            for i in ids {
                if filtered[i].length() > 1e-5 {
                    offset[i] += filtered[i];
                    current[i] += filtered[i];
                    pushed.insert(i);
                }
            }
        }
        pushed.len()
    }
}
