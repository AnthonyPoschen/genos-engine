//! Recover blade coordinates before cluster welding. A leaf can share a
//! point with its neighbour at the bud, but never a whole edge.
use genos_math::Vec3;
use std::collections::HashMap;

fn point([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3::new(x, y, z)
}

fn root(parents: &mut [usize], mut i: usize) -> usize {
    while parents[i] != i {
        parents[i] = parents[parents[i]];
        i = parents[i];
    }
    i
}

pub(super) fn coordinates(vertices: &[[f32; 3]], colors: &[[f32; 3]]) -> Vec<[f32; 2]> {
    let count = vertices.len() / 3;
    let mut parents: Vec<_> = (0..count).collect();
    let mut edges = HashMap::new();
    let mut active = Vec::new();
    let mut uv = vec![[0.; 2]; vertices.len()];
    for (i, tri) in vertices.as_chunks::<3>().0.iter().enumerate() {
        let Some(&[red, green, blue]) = colors.get(i * 3) else {
            continue;
        };
        if green <= red || green <= blue {
            continue;
        }
        active.push(i);
        let key = |k: usize| tri[k].map(f32::to_bits);
        for j in 0..3 {
            let a = key(j);
            let b = key((j + 1) % 3);
            if let Some(other) = edges.insert((a.min(b), a.max(b)), i) {
                let x = root(&mut parents, i);
                parents[x] = root(&mut parents, other);
            }
        }
    }
    let mut groups = HashMap::new();
    for i in active {
        let next = [0., 6., 12.][groups.len() % 3];
        let (_, ids) = groups
            .entry(root(&mut parents, i))
            .or_insert_with(|| (next, Vec::new()));
        ids.extend(3 * i..3 * i + 3);
    }
    let p = |i: usize| point(vertices[i]);
    for (offset, ids) in groups.values() {
        if ids.len() == 3 {
            let base = 2. + offset;
            for (&i, coord) in ids.iter().zip([[-1., base], [1., base], [0., base + 1.]]) {
                uv[i] = coord;
            }
            continue;
        }
        if folded(ids, vertices, &mut uv, *offset) {
            continue;
        }
        let far = |a: Vec3| {
            ids.iter()
                .map(|&i| p(i))
                .max_by(|x, y| {
                    (*x - a)
                        .length_squared()
                        .total_cmp(&(*y - a).length_squared())
                })
                .unwrap_or(a)
        };
        let mut a = far(p(ids[0]));
        let mut b = far(a);
        if a.length_squared() > b.length_squared() {
            std::mem::swap(&mut a, &mut b);
        }
        let axis = (b - a).normalize();
        let side = |q: Vec3| q - a - axis * (q - a).dot(axis);
        let span = ids
            .iter()
            .map(|&i| side(p(i)))
            .max_by(|x, y| x.length_squared().total_cmp(&y.length_squared()))
            .unwrap_or(Vec3::ZERO);
        if span.length_squared() < 1e-12 {
            continue;
        }
        let across = span / span.length_squared();
        let along = axis / (b - a).length();
        for &i in ids {
            let d = p(i) - a;
            uv[i] = [d.dot(across), offset + d.dot(along).clamp(0., 1.)];
        }
    }
    uv
}

// Estimate skylight lost under overlapping leaves once per species.
// Integrate projected area from the top down. A trilinear lookup keeps
// the grid out of the silhouette and moves with the wind palette.
const SIDE: usize = 16;
pub(super) struct Cover {
    low: Vec3,
    scale: f32,
    cells: Vec<f32>,
}
impl Cover {
    pub(super) fn new(points: &[[f32; 3]]) -> Self {
        let mut low = point(points[0]);
        let mut high = low;
        for &v in points {
            let p = point(v);
            low = Vec3::new(low.x.min(p.x), low.y.min(p.y), low.z.min(p.z));
            high = Vec3::new(high.x.max(p.x), high.y.max(p.y), high.z.max(p.z));
        }
        let span = high - low;
        let scale = 13.0 / span.x.max(span.y).max(span.z).max(0.001);
        let mut grid = Self {
            low,
            scale,
            cells: vec![0.; SIDE * SIDE * SIDE],
        };
        for tri in points.as_chunks::<3>().0 {
            let (a, b, c) = (point(tri[0]), point(tri[1]), point(tri[2]));
            let area = (b - a).cross(c - a).y.abs() * 0.5 * scale * scale;
            for (i, w) in grid.weights((a + b + c) / 3.) {
                grid.cells[i] += area * w;
            }
        }
        for i in (0..grid.cells.len() - SIDE * SIDE).rev() {
            grid.cells[i] += grid.cells[i + SIDE * SIDE];
        }
        grid
    }
    fn weights(&self, position: Vec3) -> [(usize, f32); 8] {
        let local = (position - self.low) * self.scale;
        let axis = |x: f32| {
            let x = x.clamp(0., 14.);
            let i = genos_math::floor_i32(f64::from(x));
            let f = x - f32::from(u8::try_from(i).unwrap_or(0));
            let j = usize::try_from(i).unwrap_or(0);
            [(j, 1. - f), (j + 1, f)]
        };
        let (x, y, z) = (axis(local.x), axis(local.y), axis(local.z));
        std::array::from_fn(|k| {
            let (ix, wx) = x[k & 1];
            let (iy, wy) = y[(k >> 1) & 1];
            let (iz, wz) = z[k >> 2];
            (ix + SIDE * (iz + SIDE * iy), wx * wy * wz)
        })
    }
    pub(super) fn visibility(&self, p: Vec3) -> f32 {
        let above = p + Vec3::Y * (1.1 / self.scale);
        let depth = self
            .weights(above)
            .iter()
            .map(|&(i, w)| self.cells[i] * w)
            .sum::<f32>();
        0.32 + 0.68 / (1. + 0.68 * depth)
    }
}
// A folded blade has two triangles at each pole and four per interval.
// Check the shared edges before using the middle column as the vein.
// Measuring arc length keeps the texture attached on curled leaves.
fn folded(ids: &[usize], vertices: &[[f32; 3]], uv: &mut [[f32; 2]], offset: f32) -> bool {
    if ids.len() < 24 || !ids.len().is_multiple_of(12) {
        return false;
    }
    let same = |a: usize, b: usize| vertices[a].map(f32::to_bits) == vertices[b].map(f32::to_bits);
    let (start, rest) = ids.split_at(6);
    let (body, end) = rest.split_at(rest.len() - 6);
    if !same(start[1], start[4]) || !same(start[2], start[3]) {
        return false;
    }
    let mut row = [start[0], start[2], start[5]];
    let mut rows = vec![row];
    for q in body.chunks_exact(12) {
        let [l, m, r] = row;
        if ![
            (l, q[0]),
            (m, q[1]),
            (m, q[4]),
            (m, q[6]),
            (r, q[7]),
            (r, q[10]),
            (q[2], q[3]),
            (q[5], q[8]),
            (q[5], q[9]),
        ]
        .iter()
        .all(|&(a, b)| same(a, b))
        {
            return false;
        }
        row = [q[2], q[5], q[11]];
        rows.push(row);
    }
    if !same(row[0], end[0])
        || !same(row[1], end[1])
        || !same(row[1], end[3])
        || !same(row[2], end[4])
        || !same(end[2], end[5])
    {
        return false;
    }
    let key = |i: usize| vertices[i].map(f32::to_bits);
    let mut coords = HashMap::with_capacity(rows.len() * 3 + 2);
    let mut last = point(vertices[start[1]]);
    let mut length = 0.;
    coords.insert(key(start[1]), [0., 0.]);
    for [l, m, r] in rows {
        let center = point(vertices[m]);
        length += (center - last).length();
        for (i, x) in [(l, -1.), (m, 0.), (r, 1.)] {
            coords.insert(key(i), [x, length]);
        }
        last = center;
    }
    length += (point(vertices[end[2]]) - last).length();
    if length <= 1e-8 {
        return false;
    }
    coords.insert(key(end[2]), [0., length]);
    for &i in ids {
        let [x, y] = coords[&key(i)];
        uv[i] = [x, offset + 4. + y / length];
    }
    true
}

#[test]
fn leaves_at_one_bud_keep_separate_continuous_patterns() {
    let bud = [0.; 3];
    let mut points = Vec::new();
    for dir in [[1., 0.], [-1., 0.], [0., 1.]] {
        let [x, z] = dir;
        let tip = [x, 2., z];
        let left = [0.5 * x - z, 1., 0.5 * z + x];
        let right = [0.5 * x + z, 1., 0.5 * z - x];
        points.extend([bud, right, tip, tip, left, bud]);
    }
    let uv = coordinates(&points, &[[0., 1., 0.]; 18]);
    let mut variants = std::collections::HashSet::new();
    for leaf in uv.chunks_exact(6) {
        assert_eq!(leaf[0].map(f32::to_bits), leaf[5].map(f32::to_bits));
        assert_eq!(leaf[2].map(f32::to_bits), leaf[3].map(f32::to_bits));
        let base = leaf[0][1];
        assert!(leaf.iter().all(|[_, t]| (base..=base + 1.).contains(t)));
        variants.insert(base.to_bits());
    }
    assert_eq!(variants.len(), 3);
}

#[test]
fn folded_leaf_follows_the_ridge_around_a_bend() {
    let root = [0., 0., 0.];
    let [a, b, c] = [-1., 0., 1.].map(|x| [x, 1., 0.]);
    let [d, e, f] = [-1., 0., 1.].map(|x| [x, 1., 2.]);
    let tip = [0., 0., 2.];
    let points = [
        a, root, b, b, root, c, a, b, d, d, b, e, b, c, e, e, c, f, d, e, tip, e, f, tip,
    ];
    let uv = coordinates(&points, &[[0., 1., 0.]; 24]);
    for (i, [u, v]) in uv.iter().copied().enumerate() {
        assert!((u - points[i][0]).abs() < 0.0001);
        let distance = if i == 1 || i == 4 {
            0.
        } else if i == 20 || i == 23 {
            4.
        } else {
            1. + points[i][2]
        };
        assert!((v - 4. - distance / 4.).abs() < 0.0001);
    }
}
