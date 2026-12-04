//! Loop cut: a new edge loop across a ring of quads.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::lerp;
use crate::{Change, Mesh};

type Key = (u64, u64);

fn key(a: u64, b: u64) -> Key {
    (a.min(b), a.max(b))
}

/// Where the edge `a`-`b` is in a quad: the index of its first corner.
fn edge_at(corners: &[u64], a: u64, b: u64) -> Option<usize> {
    (0..4).find(|&i| key(corners[i], corners[(i + 1) % 4]) == key(a, b))
}

impl Mesh {
    /// Cut the ring of quads that edge `edge` crosses, with a new vertex on
    /// each crossed edge at `t` of the way from the same side (0 to 1,
    /// exclusive; 0.5 is the middle, and the side is the one `edge[0]` is on).
    /// Each quad becomes two. A cut vertex skins as a blend of the edge's ends
    /// at `t`. The ring ends where the surface does, and it is an error if it
    /// meets a face that is not a quad.
    ///
    /// # Errors
    /// The edge is not in the mesh, `t` is outside 0 to 1, an edge in the
    /// ring has more than two faces, or the ring meets a face that is not a quad.
    pub fn loop_cut(&mut self, edge: [u64; 2], t: f64) -> Result<Change, String> {
        if !(t > 0.0 && t < 1.0) {
            return Err("the cut position is between 0 and 1".into());
        }
        let mut by_edge: BTreeMap<Key, Vec<u64>> = BTreeMap::new();
        for (&id, corners) in &self.model.faces {
            for (i, &a) in corners.iter().enumerate() {
                by_edge
                    .entry(key(a, corners[(i + 1) % corners.len()]))
                    .or_default()
                    .push(id);
            }
        }
        let start = key(edge[0], edge[1]);
        if !by_edge.contains_key(&start) {
            return Err(format!("there is no edge {} to {}", edge[0], edge[1]));
        }
        let (ring, from) = self.ring(&by_edge, start, edge[0])?;
        let mut change = Change::default();
        let mut cuts: BTreeMap<Key, u64> = BTreeMap::new();
        for (&(lo, hi), &near) in &from {
            let far = if near == lo { hi } else { lo };
            let at = lerp(self.position(near)?, self.position(far)?, t);
            let new = self.add_vertex(at);
            if let Some(weights) = self.mix_weights(&[(near, 1.0 - t), (far, t)]) {
                self.model.weights.insert(new, weights);
            }
            cuts.insert((lo, hi), new);
            change.added_vertices.push(new);
        }
        for id in ring {
            let corners = self.face(id)?.clone();
            let i = (0..4)
                .find(|&i| cuts.contains_key(&key(corners[i], corners[(i + 1) % 4])))
                .ok_or("a ring face lost its cut")?;
            let c = |k: usize| corners[(i + k) % 4];
            let (k1, k2) = (key(c(0), c(1)), key(c(2), c(3)));
            let (Some(&m1), Some(&m2)) = (cuts.get(&k1), cuts.get(&k2)) else {
                return Err("a ring face is cut on one side only".into());
            };
            let uvs = self.model.uvs.get(&id).cloned();
            self.model.faces.insert(id, vec![c(0), m1, m2, c(3)]);
            let other = self.push_face(vec![m1, c(1), c(2), m2]);
            if let Some(uvs) = uvs {
                let mid = |k: Key| {
                    let near = from.get(&k).copied()?;
                    let far = if near == k.0 { k.1 } else { k.0 };
                    uvs.get(&near)
                        .zip(uvs.get(&far))
                        .map(|(p, q)| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t])
                };
                let at = |v: u64| uvs.get(&v).copied();
                let (u1, u2) = (mid(k1), mid(k2));
                let keep = [(c(0), at(c(0))), (m1, u1), (m2, u2), (c(3), at(c(3)))];
                let rest = [(m1, u1), (c(1), at(c(1))), (c(2), at(c(2))), (m2, u2)];
                let pick = |list: [(u64, Option<[f64; 2]>); 4]| {
                    list.into_iter()
                        .filter_map(|(v, uv)| uv.map(|uv| (v, uv)))
                        .collect()
                };
                self.model.uvs.insert(id, pick(keep));
                self.model.uvs.insert(other, pick(rest));
            }
            change.added_faces.push(other);
        }
        Ok(change)
    }

    /// The faces of the ring through `start`, and for each crossed edge the
    /// end its cut is measured from.
    fn ring(
        &self,
        by_edge: &BTreeMap<Key, Vec<u64>>,
        start: Key,
        from: u64,
    ) -> Result<(Vec<u64>, BTreeMap<Key, u64>), String> {
        let mut origin: BTreeMap<Key, u64> = BTreeMap::new();
        let mut seen: BTreeSet<u64> = BTreeSet::new();
        let mut order = Vec::new();
        let mut queue = vec![(start, from)];
        origin.insert(start, from);
        while let Some((edge, near)) = queue.pop() {
            let faces = by_edge.get(&edge).ok_or("an edge of the ring is gone")?;
            if faces.len() > 2 {
                return Err(format!(
                    "edge {} to {} has {} faces; a loop cut needs two or fewer",
                    edge.0,
                    edge.1,
                    faces.len()
                ));
            }
            for &face in faces {
                if !seen.insert(face) {
                    continue;
                }
                let corners = self.face(face)?;
                if corners.len() != 4 {
                    return Err(format!(
                        "face {face} has {} corners; a loop cut crosses quads only",
                        corners.len()
                    ));
                }
                let i = edge_at(corners, edge.0, edge.1).ok_or("a face lost its edge")?;
                let (opposite, opposite_near) = if corners[i] == near {
                    (
                        key(corners[(i + 2) % 4], corners[(i + 3) % 4]),
                        corners[(i + 3) % 4],
                    )
                } else {
                    (
                        key(corners[(i + 2) % 4], corners[(i + 3) % 4]),
                        corners[(i + 2) % 4],
                    )
                };
                match origin.get(&opposite) {
                    Some(&known) if known != opposite_near => {
                        return Err("the ring twists back on itself".into())
                    }
                    Some(_) => {}
                    None => {
                        origin.insert(opposite, opposite_near);
                        queue.push((opposite, opposite_near));
                    }
                }
                order.push(face);
            }
        }
        Ok((order, origin))
    }
}
