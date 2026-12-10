//! The worn-configuration checks the combination gate runs
//! (`docs/systems/character-fit.md`), ported from the S3b surface checks
//! (`tools/character/soldier_s3b/surface_check.py`):
//!
//! - tears: on each drawn face of a garment or kit layer (a slot of order
//!   above 0), each edge keeps between [`TEAR_SHORT`] and [`TEAR_LONG`]
//!   times its rest length, and the face does not turn over against the
//!   local rotation of the surface round it. Bad edges and turned faces join
//!   into patches; a patch is visible from [`TEAR_MIN_AREA`] of posed area
//!   or [`TEAR_MIN_ELEMENTS`] elements.
//! - exposed: each face a worn option hides stays under that option's
//!   parts: a ray from its centre along its normal meets them within
//!   [`EXPOSE_REACH`].
//! - pocket: a socket the butt rests on (`shoulder_pocket_r`) lies on the
//!   outermost drawn surface, not inside a layer and not under one.

use std::collections::{BTreeMap, BTreeSet};

use crate::fit::{add_outer, best_rotation, rotate, Under, M3};
use crate::layers::Poses;
use crate::vec3::{add, dot, length, newell, scale, sub, unit, V3};
use crate::Mesh;

pub const TEAR_LONG: f64 = 1.6;
pub const TEAR_SHORT: f64 = 0.5;
pub const TEAR_MIN_AREA: f64 = 2e-4;
pub const TEAR_MIN_ELEMENTS: usize = 3;
pub const EXPOSE_REACH: f64 = 0.05;

/// The root of `v` in a union-find forest, with the path shortened.
fn root(parent: &mut BTreeMap<u64, u64>, v: u64) -> u64 {
    let mut r = v;
    while let Some(&p) = parent.get(&r).filter(|p| **p != r) {
        r = p;
    }
    parent.insert(v, r);
    r
}

/// Elements (each a chain of vertices) joined where they share a vertex:
/// per patch, its element count and its vertices.
fn patches(elements: Vec<Vec<u64>>) -> Vec<(usize, BTreeSet<u64>)> {
    let mut parent: BTreeMap<u64, u64> = BTreeMap::new();
    for chain in &elements {
        for w in chain.windows(2) {
            parent.entry(w[0]).or_insert(w[0]);
            parent.entry(w[1]).or_insert(w[1]);
            let (ra, rb) = (root(&mut parent, w[0]), root(&mut parent, w[1]));
            if ra != rb {
                parent.insert(ra.max(rb), ra.min(rb));
            }
        }
    }
    let mut out: BTreeMap<u64, (usize, BTreeSet<u64>)> = BTreeMap::new();
    for chain in elements {
        let Some(first) = chain.first().copied() else { continue };
        let entry = out.entry(root(&mut parent, first)).or_default();
        entry.0 += 1;
        entry.1.extend(chain);
    }
    out.into_values().collect()
}

/// Poses by name, each with every vertex position.
pub type PoseSet = Vec<(String, BTreeMap<u64, V3>)>;

/// The tears in one pose.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tears {
    /// Patches large enough to see, and smaller ones.
    pub visible: usize,
    pub small: usize,
    pub edges: usize,
    pub flipped: usize,
    pub min_ratio: f64,
    pub max_ratio: f64,
}

/// Where a pocket socket sits on the drawn surface.
#[derive(Clone, Debug, PartialEq)]
pub struct Pocket {
    /// Height over the nearest drawn face, along its normal (below 0: inside).
    pub height: f64,
    /// A drawn face lies over the pocket within 5 cm along that normal.
    pub buried: bool,
}

impl Mesh {
    /// The faces the active options draw: the parts of the active layers
    /// less the faces they hide; with `garments_only`, only layers of slots
    /// of order above 0.
    #[must_use]
    pub fn drawn_faces(&self, garments_only: bool) -> BTreeSet<u64> {
        let hidden = self.hidden_faces(&BTreeMap::new());
        let mut out = BTreeSet::new();
        for (order, part) in self.active_layers() {
            if garments_only && order == 0 {
                continue;
            }
            out.extend(self.part_faces(&part).unwrap_or_default());
        }
        out.retain(|f| !hidden.contains(f));
        out
    }

    /// The poses the posed checks judge besides rest, as the layer check
    /// does: the stress poses (`All`), every clip key of the document's and
    /// the active options' clip sets (`Clips`, `All`), or none (`Rest`). All
    /// start from the worn rest. The second list says what did not read.
    #[must_use]
    pub fn check_poses(&self, poses: Poses) -> (PoseSet, Vec<String>) {
        if poses == Poses::Rest {
            return (Vec::new(), Vec::new());
        }
        let rest = self.worn_rest(&self.shape_weights(&BTreeMap::new()));
        let mut out = if poses == Poses::All { genos_meshcheck::skin::sampled_poses_from(&self.model, rest.as_ref()) } else { Vec::new() };
        let (copy, _, problems) = crate::document::with_clip_sets(self);
        out.extend(copy.clip_frames());
        (out, problems)
    }

    /// The tears on the drawn garment faces at `posed`, from the worn rest `rest`.
    #[must_use]
    pub fn tears(&self, rest: &BTreeMap<u64, V3>, posed: &BTreeMap<u64, V3>) -> Tears {
        let faces: Vec<u64> = self.drawn_faces(true).into_iter().collect();
        let mut edges: BTreeSet<[u64; 2]> = BTreeSet::new();
        let mut around: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for f in &faces {
            let Some(c) = self.model.faces.get(f) else { continue };
            for (i, a) in c.iter().enumerate() {
                let b = c[(i + 1) % c.len()];
                edges.insert([(*a).min(b), (*a).max(b)]);
                around.entry(*a).or_default().insert(b);
                around.entry(b).or_default().insert(*a);
            }
        }
        let at = |m: &BTreeMap<u64, V3>, v: u64| m.get(&v).copied().unwrap_or([0.0; 3]);
        let mut out = Tears { min_ratio: f64::INFINITY, max_ratio: 0.0, ..Tears::default() };
        let mut bad: Vec<[u64; 2]> = Vec::new();
        for [a, b] in &edges {
            let ratio = length(sub(at(posed, *a), at(posed, *b))) / length(sub(at(rest, *a), at(rest, *b))).max(1e-9);
            out.min_ratio = out.min_ratio.min(ratio);
            out.max_ratio = out.max_ratio.max(ratio);
            if !(TEAR_SHORT..=TEAR_LONG).contains(&ratio) {
                bad.push([*a, *b]);
            }
        }
        out.edges = bad.len();
        // Each vertex's covariance of its edges, rest to posed.
        let cov: BTreeMap<u64, M3> = around
            .iter()
            .map(|(v, ns)| {
                let mut s = [[0.0; 3]; 3];
                for n in ns {
                    add_outer(&mut s, sub(at(rest, *n), at(rest, *v)), sub(at(posed, *n), at(posed, *v)));
                }
                (*v, s)
            })
            .collect();
        let normal = |m: &BTreeMap<u64, V3>, c: &[u64]| newell(&c.iter().map(|v| at(m, *v)).collect::<Vec<_>>());
        let mut turned: Vec<u64> = Vec::new();
        for f in &faces {
            let Some(c) = self.model.faces.get(f) else { continue };
            let (n0, n1) = (normal(rest, c), normal(posed, c));
            let mut s = [[0.0; 3]; 3];
            for m in c.iter().filter_map(|v| cov.get(v)) {
                for (row, add_row) in s.iter_mut().zip(m) {
                    for (cell, x) in row.iter_mut().zip(add_row) {
                        *cell += x;
                    }
                }
            }
            if dot(rotate(&best_rotation(&s), n0), n1) < 0.0 {
                turned.push(*f);
            }
        }
        out.flipped = turned.len();
        // Patches: connected bad edges and turned faces.
        let mut elements: Vec<Vec<u64>> = bad.iter().map(|e| e.to_vec()).collect();
        elements.extend(turned.iter().filter_map(|f| self.model.faces.get(f).cloned()));
        let patches = patches(elements);
        for (count, vertices) in &patches {
            let area: f64 = faces
                .iter()
                .filter_map(|f| self.model.faces.get(f))
                .filter(|c| c.iter().filter(|v| vertices.contains(v)).count() >= 2)
                .map(|c| length(normal(posed, c)) / 2.0)
                .sum();
            if area >= TEAR_MIN_AREA || *count >= TEAR_MIN_ELEMENTS {
                out.visible += 1;
            } else {
                out.small += 1;
            }
        }
        if out.min_ratio.is_infinite() {
            out.min_ratio = 1.0;
        }
        out
    }

    /// The faces the active options hide that are not under the parts of
    /// the option that hides them at `positions`. A face of those parts
    /// that an outer option hides still covers: that face is judged against
    /// its own option (skin under trousers under a belt is covered by the
    /// trousers, and the trousers there by the belt). Faces of parts that no
    /// active option wears are not judged.
    #[must_use]
    pub fn exposed(&self, positions: &BTreeMap<u64, V3>) -> usize {
        // A hidden face of a part no active option wears is not drawn either
        // way (the blouse's faces under the vest while a T-shirt is worn).
        let mut worn = BTreeSet::new();
        for (_, part) in self.active_layers() {
            worn.extend(self.part_faces(&part).unwrap_or_default());
        }
        let mut count = 0;
        for slot in self.slots.values() {
            let Some(option) = slot.worn_option(slot.active.as_deref()) else { continue };
            if option.hides.is_empty() || option.parts().is_empty() {
                continue;
            }
            let mut cover = Vec::new();
            for part in option.parts() {
                cover.extend(self.part_faces(part).unwrap_or_default());
            }
            let surface = Under::build(self, &cover, positions);
            for region in &option.hides {
                for f in self.part_faces(region).unwrap_or_default() {
                    if !worn.contains(&f) {
                        continue;
                    }
                    let Some(c) = self.model.faces.get(&f) else { continue };
                    let points: Vec<V3> = c.iter().filter_map(|v| positions.get(v).copied()).collect();
                    let Some(n) = unit(newell(&points)) else { continue };
                    let centre = scale(points.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / f64::from(u32::try_from(points.len()).unwrap_or(1)));
                    if surface.ray(centre, n, EXPOSE_REACH).is_none() {
                        count += 1;
                    }
                }
            }
        }
        count
    }

    /// Where `point` sits on the drawn surface at `positions`; `None` when
    /// nothing is drawn within 10 cm.
    #[must_use]
    pub fn pocket(&self, point: V3, positions: &BTreeMap<u64, V3>) -> Option<Pocket> {
        let drawn: Vec<u64> = self.drawn_faces(false).into_iter().collect();
        let surface = Under::build(self, &drawn, positions);
        let (_, n, height) = surface.nearest(point, 0.1)?;
        let buried = surface.ray(add(point, scale(n, (-height).max(0.0) + 1e-4)), n, 0.05).is_some();
        Some(Pocket { height, buried })
    }
}
