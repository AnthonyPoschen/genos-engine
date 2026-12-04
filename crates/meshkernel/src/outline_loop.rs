//! Picking one rim out of a patch's outline: the outline of the selected
//! faces (edges used by exactly one of them) can hold several loops, an
//! annulus has two, and loops that touch at a corner share a vertex. Starting
//! at the outline edge nearest a point, the walk goes round taking the
//! straightest way on at each shared vertex, so it follows one rim, such as a
//! nostril's opening, a window's frame or a leaf's edge, and comes back.

use std::collections::{BTreeMap, BTreeSet};

use crate::select::Mode;
use crate::vec3::{dot, length, lerp, sub, unit};
use crate::Mesh;

impl Mesh {
    /// Select (as edges) the outline loop of the selected faces nearest
    /// `point`. Returns its edge count.
    ///
    /// # Errors
    /// No faces selected, or the walk does not come back round.
    pub fn select_outline_loop(&mut self, point: [f64; 3]) -> Result<usize, String> {
        if self.selection.faces.is_empty() {
            return Err("select_outline_loop needs selected faces".into());
        }
        let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for f in &self.selection.faces {
            if let Some(c) = self.model.faces.get(f) {
                for i in 0..c.len() {
                    let (a, b) = (c[i], c[(i + 1) % c.len()]);
                    *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
                }
            }
        }
        let outline: Vec<[u64; 2]> = uses
            .into_iter()
            .filter(|(_, n)| *n == 1)
            .map(|(e, _)| e)
            .collect();
        let at = |v: u64| self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
        let gap = |e: &[u64; 2]| length(sub(lerp(at(e[0]), at(e[1]), 0.5), point));
        let first = *outline
            .iter()
            .min_by(|a, b| gap(a).total_cmp(&gap(b)))
            .ok_or("the selected faces have no outline")?;
        let mut next: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for [a, b] in &outline {
            next.entry(*a).or_default().push(*b);
            next.entry(*b).or_default().push(*a);
        }
        let key = |a: u64, b: u64| if a < b { [a, b] } else { [b, a] };
        let mut taken = BTreeSet::from([first]);
        let (start, mut prev, mut here) = (first[0], first[0], first[1]);
        while here != start {
            let heading = unit(sub(at(here), at(prev))).unwrap_or([0.0; 3]);
            let way = next
                .get(&here)
                .into_iter()
                .flatten()
                .filter(|n| !taken.contains(&key(here, **n)))
                .max_by(|a, b| {
                    let turn =
                        |n: &u64| dot(heading, unit(sub(at(*n), at(here))).unwrap_or([0.0; 3]));
                    turn(a).total_cmp(&turn(b))
                })
                .copied()
                .ok_or("the outline does not close round from the nearest edge")?;
            taken.insert(key(here, way));
            prev = here;
            here = way;
        }
        self.selection.mode = Mode::Edge;
        self.selection.faces.clear();
        self.selection.vertices = taken.iter().flat_map(|e| [e[0], e[1]]).collect();
        self.selection.edges = taken;
        Ok(self.selection.edges.len())
    }
}
