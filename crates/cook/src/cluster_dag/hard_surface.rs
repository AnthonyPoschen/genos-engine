use std::collections::HashMap;

use genos_mesh::MeshTriangle;

use super::{dist_sq, quantize_pos, MergedGroup};

type Point = [f32; 3];
type Face = [usize; 3];

const MIN_FACE_DOT: f32 = 0.94;
const MIN_FAN_DOT: f32 = -0.7;

#[derive(Eq, Ord, PartialEq, PartialOrd)]
enum Candidate {
    Corner(Face),
    Edge([usize; 2]),
}

impl Candidate {
    fn vertices(&self) -> &[usize] {
        match self {
            Self::Corner(face) => face,
            Self::Edge(edge) => edge,
        }
    }
}

pub(super) struct Reduction {
    pub positions: Vec<Point>,
    pub indices: Vec<u32>,
    pub error: f32,
}

struct Topology {
    points: Vec<Point>,
    faces: Vec<Face>,
    incident: Vec<Vec<usize>>,
    locked: Vec<bool>,
    moved: Vec<usize>,
    original: Vec<Point>,
}

fn dot(a: Point, b: Point) -> f32 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}

fn collapsed([a, b, c]: Face) -> bool {
    a == b || b == c || c == a
}

impl Topology {
    fn valid_fan(&self, corners: &[usize], center: Point) -> bool {
        let mut rim = Vec::<[usize; 2]>::new();
        let mut normals = Vec::new();
        let mut removed = Vec::new();
        for &corner in corners {
            for &fi in &self.incident[corner] {
                let face = self.faces[fi];
                let [a, b, c] = face.map(|i| self.moved[i]);
                if collapsed([a, b, c]) {
                    continue;
                }
                let other = if corner == a {
                    [b, c]
                } else if corner == b {
                    [c, a]
                } else {
                    [a, b]
                };
                match other.map(|v| corners.contains(&v)) {
                    [true, true] => {}
                    [true, false] => removed.push(other[1]),
                    [false, true] => removed.push(other[0]),
                    [false, false] => {
                        let prev = MeshTriangle::flat(face.map(|i| self.original[i]), 0, false);
                        let next = MeshTriangle::flat(
                            [center, self.points[other[0]], self.points[other[1]]],
                            0,
                            false,
                        );
                        let normal = next.normals[0];
                        if dot(prev.normals[0], normal) < MIN_FACE_DOT
                            || !(0.5..=2.0).contains(&(next.area() / prev.area()))
                            || normals.iter().any(|&n| dot(n, normal) < MIN_FAN_DOT)
                            || rim.iter().any(|edge| edge[0] == other[0])
                        {
                            return false;
                        }
                        normals.push(normal);
                        rim.push(other);
                    }
                }
            }
        }
        if rim.len() < 3
            || removed
                .iter()
                .any(|v| !rim.iter().any(|edge| edge[0] == *v))
        {
            return false;
        }
        let start = rim[0][0];
        let mut cursor = start;
        loop {
            let Some(i) = rim.iter().position(|edge| edge[0] == cursor) else {
                return false;
            };
            cursor = rim.swap_remove(i)[1];
            if cursor == start {
                return rim.is_empty();
            }
        }
    }

    fn contract(&mut self, corners: &[usize], center: Point) {
        for &i in corners {
            self.points[i] = center;
            self.locked[i] = true;
            self.moved[i] = corners[0];
        }
    }

    fn candidates(&mut self) -> Vec<(f32, Candidate)> {
        let mut edges = HashMap::new();
        for face in &self.faces {
            for i in 0..3 {
                let a = face[i];
                let b = face[(i + 1) % 3];
                let counts = edges.entry((a.min(b), a.max(b))).or_insert([0; 2]);
                counts[usize::from(a > b)] += 1;
            }
        }
        let mut candidates = Vec::new();
        for ((a, b), counts) in edges {
            if counts != [1, 1] {
                self.locked[a] = true;
                self.locked[b] = true;
                continue;
            }
            candidates.push((
                dist_sq(self.points[a], self.points[b]),
                Candidate::Edge([a, b]),
            ));
        }
        for &[a, b, c] in &self.faces {
            let lengths = [
                dist_sq(self.points[a], self.points[b]),
                dist_sq(self.points[b], self.points[c]),
                dist_sq(self.points[c], self.points[a]),
            ];
            let longest = lengths.into_iter().fold(0.0_f32, f32::max);
            let shortest = lengths.into_iter().fold(f32::INFINITY, f32::min);
            if longest <= shortest * 1.5 {
                candidates.push((shortest, Candidate::Corner([a, b, c])));
            }
        }
        candidates.retain(|(_, c)| c.vertices().iter().all(|&i| !self.locked[i]));
        candidates.sort_unstable_by(|(a, x), (b, y)| a.total_cmp(b).then_with(|| x.cmp(y)));
        candidates
    }
}

pub(super) fn contract(
    group: &MergedGroup,
    origin: Point,
    step: f32,
    max_error: f32,
) -> Option<Reduction> {
    let mut by_position = HashMap::new();
    let mut points = Vec::new();
    let mut wedges = Vec::new();
    let mut locked = Vec::new();
    let mut ids = Vec::new();
    for (index, &p) in group.positions.iter().enumerate() {
        let i = *by_position
            .entry(quantize_pos(p, origin, step))
            .or_insert_with(|| {
                points.push(p);
                wedges.push(0);
                locked.push(false);
                points.len() - 1
            });
        ids.push(i);
        locked[i] |= group.locks[index];
        wedges[i] += 1;
    }
    for (lock, count) in locked.iter_mut().zip(wedges) {
        *lock |= count < 3;
    }
    if locked.iter().all(|&v| v) {
        return None;
    }
    let mut incident = vec![Vec::new(); points.len()];
    let mut faces = Vec::new();
    for tri in group.indices.as_chunks::<3>().0 {
        let face = tri.map(|vi| ids[usize::try_from(vi).unwrap_or_default()]);
        if collapsed(face) {
            return None;
        }
        for i in face {
            incident[i].push(faces.len());
        }
        faces.push(face);
    }
    let mut mesh = Topology {
        moved: (0..points.len()).collect(),
        original: points.clone(),
        points,
        faces,
        locked,
        incident,
    };
    let mut error = 0.0_f32;
    let rounding = 2.0 * step;
    for (_, candidate) in mesh.candidates() {
        let corners = candidate.vertices();
        if corners.iter().any(|&i| mesh.locked[i]) {
            continue;
        }
        let count = f32::from(u16::try_from(corners.len()).ok()?);
        let center = std::array::from_fn(|axis| {
            let base = mesh.points[corners[0]][axis];
            base + corners
                .iter()
                .map(|&i| mesh.points[i][axis] - base)
                .sum::<f32>()
                / count
        });
        let radius = corners
            .iter()
            .map(|&i| dist_sq(mesh.points[i], center))
            .fold(0.0_f32, f32::max)
            .sqrt();
        let key = quantize_pos(center, origin, step);
        if radius + rounding > max_error
            || by_position.contains_key(&key)
            || !mesh.valid_fan(corners, center)
        {
            continue;
        }
        by_position.insert(key, corners[0]);
        mesh.contract(corners, center);
        error = error.max(radius);
    }
    if error == 0.0 {
        return None;
    }
    let positions = ids.iter().map(|&i| mesh.points[i]).collect();
    let mut indices = Vec::new();
    for (face, tri) in mesh.faces.iter().zip(group.indices.as_chunks::<3>().0) {
        if !collapsed(face.map(|i| mesh.moved[i])) {
            indices.extend_from_slice(tri);
        }
    }
    if indices.len() * 4 > group.indices.len() * 3 {
        return None;
    }
    Some(Reduction {
        positions,
        indices,
        error: error + rounding,
    })
}
