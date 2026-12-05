//! Band-limited smoothing: take out relief between two wavelengths and keep
//! what is broader (the form) and what is finer (creases, lid margins).
//!
//! At each vertex the surface is fitted twice by a weighted quadric in the
//! local tangent frame: a fine fit (Gaussian weights of width `low / 4`)
//! and a coarse one (`high / 5.35`, which keeps about half of a wave `high`
//! long).
//! The vertex moves along the frame normal by the coarse height minus the
//! fine height, so the band between the two fits is removed and the vertex
//! never slides along the surface. A quadric reproduces a sphere or a
//! cylinder exactly, so curved form does not shrink as it does under
//! Laplacian smoothing.
//!
//! A linear band filter cannot keep a narrow crease: most of a 3 mm groove's
//! depth is in long wavelengths. So the shift is gated: a crease or rim
//! narrower than the fine fit leaves that fit far from the vertex, while
//! streaks inside the band leave it close, and a vertex is held in proportion
//! to the miss (`keep`).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::Mesh;

type V3 = [f64; 3];

/// Gaussian width per wavelength at the half-response point: a Gaussian of
/// width `w / 5.35` passes half of a wave `w` long.
const WIDTH_PER_WAVE: f64 = 5.35;
/// The fine fit is a little wider than its half-response point, so a crease
/// about half `low` across falls outside it and the keep gate sees it.
const FINE_WIDTH_PER_WAVE: f64 = 4.0;

/// What [`Mesh::band_smooth_selection`] is asked to do.
#[derive(Clone, Copy, Debug)]
pub struct Band {
    /// The shortest wavelength removed, in world units.
    pub low: f64,
    /// The longest wavelength removed, in world units.
    pub high: f64,
    /// Passes; each removes most of what is left in the band.
    pub repeat: u32,
    /// How much of each pass's shift is applied, 0 to 1.
    pub strength: f64,
    /// Crease keeping: a vertex whose fine fit misses it by more than this
    /// share of its band shift is held (fully at 1 share, freely at 0).
    /// 0 turns it off. 0.5 keeps a 3 mm crease through a 6 to 20 mm band.
    pub keep: f64,
}

/// What [`Mesh::band_smooth_selection`] did.
#[derive(Clone, Copy, Debug, Default)]
pub struct BandReport {
    /// Selected vertices that moved.
    pub moved: usize,
    /// Selected vertices held: on an open boundary, or too few neighbours to fit.
    pub held: usize,
    /// The largest total shift of one vertex.
    pub max_shift: f64,
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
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
    (len > 1e-15).then(|| [a[0] / len, a[1] / len, a[2] / len])
}

/// Solve the small symmetric system `m x = r` by elimination with partial
/// pivoting. `None` when it is singular.
fn solve<const N: usize>(mut m: [[f64; N]; N], mut r: [f64; N]) -> Option<[f64; N]> {
    let scale = (0..N)
        .map(|i| m[i][i].abs())
        .fold(0.0, f64::max)
        .max(1e-300);
    for col in 0..N {
        let pivot = (col..N).max_by(|a, b| m[*a][col].abs().total_cmp(&m[*b][col].abs()))?;
        if m[pivot][col].abs() < 1e-10 * scale {
            return None;
        }
        m.swap(col, pivot);
        r.swap(col, pivot);
        for row in col + 1..N {
            let ratio = m[row][col] / m[col][col];
            for k in col..N {
                m[row][k] -= ratio * m[col][k];
            }
            r[row] -= ratio * r[col];
        }
    }
    let mut out = [0.0; N];
    for row in (0..N).rev() {
        let tail: f64 = (row + 1..N).map(|k| m[row][k] * out[k]).sum();
        out[row] = (r[row] - tail) / m[row][row];
    }
    Some(out)
}

/// One neighbour in the vertex's frame: tangent coordinates in units of the
/// fit width, height along the frame normal, squared distance.
struct Sample {
    u: f64,
    v: f64,
    h: f64,
    d2: f64,
}

/// A weighted least-squares fit of the samples' heights on `basis`; the
/// constant term (the height at the vertex). `None` when singular.
fn least_squares<const N: usize>(
    near: &[&Sample],
    width: f64,
    basis: impl Fn(f64, f64) -> [f64; N],
) -> Option<f64> {
    let mut normal = [[0.0; N]; N];
    let mut rhs = [0.0; N];
    for sample in near {
        let terms = basis(sample.u / width, sample.v / width);
        let weight = (-sample.d2 / (2.0 * width * width)).exp();
        for (row, first) in terms.iter().enumerate() {
            rhs[row] += weight * first * sample.h;
            for (col, second) in terms.iter().enumerate() {
                normal[row][col] += weight * first * second;
            }
        }
    }
    solve(normal, rhs).map(|fit| fit[0])
}

/// The fitted height at the vertex for Gaussian width `width`: a quadric
/// with ten or more samples in reach, a plane with four or more, else `None`.
fn fitted_height(samples: &[Sample], width: f64) -> Option<f64> {
    let reach2 = 9.0 * width * width;
    let near: Vec<&Sample> = samples.iter().filter(|s| s.d2 <= reach2).collect();
    if near.len() >= 10 {
        let quadric = least_squares(&near, width, |across, along| {
            [
                1.0,
                across,
                along,
                across * across,
                across * along,
                along * along,
            ]
        });
        if quadric.is_some() {
            return quadric;
        }
    }
    if near.len() >= 4 {
        return least_squares(&near, width, |across, along| [1.0, across, along]);
    }
    None
}

/// Area-weighted vertex normals and the vertices on an open boundary.
fn normals_and_open(mesh: &Mesh) -> (BTreeMap<u64, V3>, BTreeSet<u64>) {
    let mut sums: BTreeMap<u64, V3> = BTreeMap::new();
    let mut uses: BTreeMap<[u64; 2], u32> = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        let points: Vec<V3> = corners
            .iter()
            .filter_map(|v| mesh.model.vertices.get(v).copied())
            .collect();
        if points.len() != corners.len() || points.len() < 3 {
            continue;
        }
        let mut normal = [0.0; 3];
        for k in 1..points.len() - 1 {
            let c = cross(sub(points[k], points[0]), sub(points[k + 1], points[0]));
            normal = [normal[0] + c[0], normal[1] + c[1], normal[2] + c[2]];
        }
        for (i, &a) in corners.iter().enumerate() {
            let sum = sums.entry(a).or_insert([0.0; 3]);
            *sum = [sum[0] + normal[0], sum[1] + normal[1], sum[2] + normal[2]];
            let b = corners[(i + 1) % corners.len()];
            *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
        }
    }
    let normals = sums
        .into_iter()
        .filter_map(|(v, n)| unit(n).map(|n| (v, n)))
        .collect();
    let open = uses
        .into_iter()
        .filter(|(_, n)| *n == 1)
        .flat_map(|(e, _)| e)
        .collect();
    (normals, open)
}

/// Vertices by grid cell, for the neighbours within one reach.
struct Cells {
    size: f64,
    cells: HashMap<[i64; 3], Vec<u64>>,
}

impl Cells {
    fn of(points: &BTreeMap<u64, V3>, size: f64) -> Self {
        let mut cells: HashMap<[i64; 3], Vec<u64>> = HashMap::new();
        for (v, p) in points {
            cells.entry(Self::key(*p, size)).or_default().push(*v);
        }
        Self { size, cells }
    }

    fn key(p: V3, size: f64) -> [i64; 3] {
        let at = |x: f64| {
            format!("{:.0}", (x / size).floor())
                .parse::<i64>()
                .unwrap_or(0)
        };
        [at(p[0]), at(p[1]), at(p[2])]
    }

    fn around(&self, p: V3) -> impl Iterator<Item = u64> + '_ {
        let [x, y, z] = Self::key(p, self.size);
        (-1..=1).flat_map(move |dx| {
            (-1..=1).flat_map(move |dy| {
                (-1..=1).flat_map(move |dz| {
                    self.cells
                        .get(&[x + dx, y + dy, z + dz])
                        .into_iter()
                        .flatten()
                        .copied()
                })
            })
        })
    }
}

impl Mesh {
    /// Remove relief between `band.low` and `band.high` (wavelengths, world
    /// units) from the selected vertices, keeping broader form and finer
    /// detail; see the module notes. Neighbourhoods use the whole mesh, but
    /// only vertices facing within about 70° of the vertex, so the far side
    /// of a lip or an ear does not count. Open-boundary vertices stay put.
    ///
    /// # Errors
    /// Nothing selected, `low` not above zero or not under `high`, `repeat`
    /// outside 1 to 20, or `strength` outside 0 to 1.
    pub fn band_smooth_selection(&mut self, band: &Band) -> Result<BandReport, String> {
        if !(band.low.is_finite()
            && band.low > 0.0
            && band.high.is_finite()
            && band.high > band.low)
        {
            return Err("give low and high wavelengths, 0 < low < high, in world units".into());
        }
        if band.repeat == 0 || band.repeat > 20 {
            return Err("repeat is 1 to 20".into());
        }
        if !(0.0..=1.0).contains(&band.strength) {
            return Err("strength is 0 to 1".into());
        }
        if !(band.keep.is_finite() && band.keep >= 0.0) {
            return Err("keep is 0 (off) or more".into());
        }
        if self.selection.vertices.is_empty() {
            return Err("nothing is selected".into());
        }
        let fine = band.low / FINE_WIDTH_PER_WAVE;
        let coarse = band.high / WIDTH_PER_WAVE;
        let start: BTreeMap<u64, V3> = self
            .selection
            .vertices
            .iter()
            .filter_map(|v| self.model.vertices.get(v).map(|p| (*v, *p)))
            .collect();
        let mut report = BandReport::default();
        for _ in 0..band.repeat {
            let (normals, open) = normals_and_open(self);
            let cells = Cells::of(&self.model.vertices, 3.0 * coarse);
            let mut shifts: Vec<(u64, V3)> = Vec::new();
            let mut held = 0;
            for v in &self.selection.vertices {
                let (Some(&p), Some(&n)) = (self.model.vertices.get(v), normals.get(v)) else {
                    held += 1;
                    continue;
                };
                if open.contains(v) {
                    held += 1;
                    continue;
                }
                match self.band_shift(p, n, &normals, &cells, fine, coarse, band.keep) {
                    Some(shift) => shifts.push((*v, shift)),
                    None => held += 1,
                }
            }
            for (v, shift) in shifts {
                if let Some(p) = self.model.vertices.get_mut(&v) {
                    *p = [
                        p[0] + band.strength * shift[0],
                        p[1] + band.strength * shift[1],
                        p[2] + band.strength * shift[2],
                    ];
                }
            }
            report.held = held;
        }
        for (v, before) in &start {
            if let Some(p) = self.model.vertices.get(v) {
                let moved = dot(sub(*p, *before), sub(*p, *before)).sqrt();
                if moved > 0.0 {
                    report.moved += 1;
                }
                report.max_shift = report.max_shift.max(moved);
            }
        }
        Ok(report)
    }

    /// The shift that takes the band out at one vertex: along the frame
    /// normal, the coarse fit's height minus the fine fit's.
    #[expect(clippy::too_many_arguments, reason = "one vertex's fit inputs")]
    fn band_shift(
        &self,
        at: V3,
        facing: V3,
        normals: &BTreeMap<u64, V3>,
        cells: &Cells,
        fine: f64,
        coarse: f64,
        ratio: f64,
    ) -> Option<V3> {
        let reach2 = 9.0 * coarse * coarse;
        let mut frame_sum = [0.0; 3];
        let mut near: Vec<(V3, f64)> = Vec::new();
        for other in cells.around(at) {
            let (Some(&point), Some(&its_normal)) =
                (self.model.vertices.get(&other), normals.get(&other))
            else {
                continue;
            };
            let offset = sub(point, at);
            let d2 = dot(offset, offset);
            if d2 > reach2 || dot(its_normal, facing) < 0.35 {
                continue;
            }
            let weight = (-d2 / (2.0 * coarse * coarse)).exp();
            frame_sum = [
                frame_sum[0] + weight * its_normal[0],
                frame_sum[1] + weight * its_normal[1],
                frame_sum[2] + weight * its_normal[2],
            ];
            near.push((offset, d2));
        }
        let axis = unit(frame_sum)?;
        let helper = if axis[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let across = unit(cross(axis, helper))?;
        let along = cross(axis, across);
        let samples: Vec<Sample> = near
            .iter()
            .map(|(d, d2)| Sample {
                u: dot(*d, across),
                v: dot(*d, along),
                h: dot(*d, axis),
                d2: *d2,
            })
            .collect();
        let high = fitted_height(&samples, coarse)?;
        let low = fitted_height(&samples, fine).unwrap_or(0.0);
        let lift = high - low;
        // A crease or rim narrower than the fine fit leaves the fine fit far
        // from the vertex. Streaks inside the band leave it close. Hold the
        // vertex in proportion to how far the fine fit misses.
        let gate = if ratio > 0.0 {
            (1.0 - low.abs() / (ratio * lift.abs() + 1e-15)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let lift = lift * gate;
        Some([axis[0] * lift, axis[1] * lift, axis[2] * lift])
    }
}
