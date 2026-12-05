//! Keeping a selection to the outer skin. A box or sphere around a mouth, an
//! eye or a vent also takes the inner walls, the floor and the far side of
//! the opening, and a move or a `follow` snap then drags those layers with
//! the skin. The filter keeps a face when the viewer sees it first along
//! the given direction, or when it joins such a face through a chain of
//! faces that turn by no more than `max_turn` degrees from one to the next.
//! A wall behind an opening meets the skin at the rim in a sharp turn, so
//! the chain stops there.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{dot, newell, sub, unit, V3};
use crate::Mesh;

impl Mesh {
    /// The faces of `candidates` that are outer skin as seen along `toward`
    /// (the direction to the viewer): faces first along the view with an
    /// outward normal within `angle` degrees of `toward`, plus faces they
    /// reach through turns of at most `max_turn` degrees, staying inside the
    /// candidates. Patches smaller than `min_share` of the biggest patch
    /// (a pocket's floor, which is seen but is not skin) are dropped.
    ///
    /// # Errors
    /// A direction with no length.
    pub fn outer_skin_faces(
        &self,
        candidates: &BTreeSet<u64>,
        toward: V3,
        angle: f64,
        max_turn: f64,
        min_share: f64,
    ) -> Result<BTreeSet<u64>, String> {
        let toward = unit(toward).ok_or("the direction has no length")?;
        let (facing, turn) = (angle.to_radians().cos(), max_turn.to_radians().cos());
        let corners = |face: u64| -> Vec<V3> {
            self.model.faces.get(&face).map_or_else(Vec::new, |c| {
                c.iter()
                    .filter_map(|v| self.model.vertices.get(v).copied())
                    .collect()
            })
        };
        let normals: BTreeMap<u64, V3> = candidates
            .iter()
            .filter_map(|f| unit(newell(&corners(*f))).map(|n| (*f, n)))
            .collect();
        let mut seeds: Vec<u64> = Vec::new();
        for (face, normal) in &normals {
            if dot(*normal, toward) < facing {
                continue;
            }
            let pts = corners(*face);
            let n = f64::from(u32::try_from(pts.len()).unwrap_or(1));
            let centre = pts.iter().fold([0.0; 3], |a, p| {
                [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n]
            });
            if self
                .cast_toward(centre, toward)
                .is_some_and(|hit| hit.face == *face || dot(sub(hit.point, centre), toward) < 1e-6)
            {
                seeds.push(*face);
            }
        }
        let mut across: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
        for face in normals.keys() {
            if let Some(c) = self.model.faces.get(face) {
                for i in 0..c.len() {
                    let (a, b) = (c[i], c[(i + 1) % c.len()]);
                    across
                        .entry(if a < b { [a, b] } else { [b, a] })
                        .or_default()
                        .push(*face);
                }
            }
        }
        let mut next_to: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for pair in across.values().filter(|p| p.len() == 2) {
            next_to.entry(pair[0]).or_default().push(pair[1]);
            next_to.entry(pair[1]).or_default().push(pair[0]);
        }
        // Each smooth patch the viewer reaches is a component. A pocket's
        // floor is seen too, but it is a small patch walled off by sharp
        // turns, so only the patches near the size of the largest stay.
        let mut label: BTreeMap<u64, usize> = BTreeMap::new();
        let mut sizes: Vec<usize> = Vec::new();
        for seed in seeds {
            if label.contains_key(&seed) {
                continue;
            }
            let id = sizes.len();
            sizes.push(0);
            let mut open = vec![seed];
            label.insert(seed, id);
            while let Some(face) = open.pop() {
                sizes[id] += 1;
                for other in next_to.get(&face).into_iter().flatten() {
                    if !label.contains_key(other)
                        && dot(normals[&face], normals[other]) >= turn
                        && dot(normals[other], toward) > 0.0
                    {
                        label.insert(*other, id);
                        open.push(*other);
                    }
                }
            }
        }
        let biggest = sizes.iter().copied().max().unwrap_or(0);
        let keep = |id: usize| {
            f64::from(u32::try_from(sizes[id]).unwrap_or(u32::MAX))
                >= min_share * f64::from(u32::try_from(biggest).unwrap_or(u32::MAX))
        };
        let skin: BTreeSet<u64> = label
            .iter()
            .filter(|(_, id)| keep(**id))
            .map(|(f, _)| *f)
            .collect();
        Ok(skin)
    }
}
