//! Bevel: a flat chamfer along chosen edges.
//!
//! Each vertex a beveled edge touches is split into one vertex per sector,
//! where the beveled edges cut the ring of faces around it into sectors. A
//! quad then joins the two sector vertices at each end of a beveled edge, and
//! a vertex with three or more beveled edges also gets a cap face over its
//! sector vertices. The face ids stay; the strips and caps are new.
//!
//! A sector's new vertex sits `width` from each beveled edge that bounds it,
//! measured across the face: with `m_a` and `m_b` the in-face directions
//! away from those two edges and `c` their dot product, it is
//! `v + width * (m_a + m_b) / (1 + c)`. On a flat face that is the corner of
//! the inset outline. Where a sector holds several faces (a beveled loop
//! around the top of a box, say) it slides down the edge between them.
//!
//! The strips and caps carry no UVs, as extrude walls carry none.

use std::collections::{BTreeMap, BTreeSet};

use genos_meshcheck::topology;

use crate::vec3::{add, cross, dot, length, newell, scale, sub, unit, V3};
use crate::{Change, Mesh};

type Key = (u64, u64);

fn key(a: u64, b: u64) -> Key {
    (a.min(b), a.max(b))
}

/// One face seen from a vertex: the corner before it and the corner after it.
#[derive(Clone, Copy)]
struct Corner {
    face: u64,
    prev: u64,
    next: u64,
}

impl Mesh {
    /// Chamfer `edges` (pairs of vertex ids) by `width`.
    ///
    /// # Errors
    /// No edges, a width that is not positive and finite, an edge that is not
    /// in the mesh or does not have exactly two faces, a vertex that is not
    /// surrounded by faces all the way round or that has only one beveled
    /// edge (a bevel has to end where another begins), a width of half the
    /// shortest edge of the faces involved or more, or a result the topology
    /// check names when the mesh was clean before.
    pub fn bevel_edges(&mut self, edges: &[[u64; 2]], width: f64) -> Result<Change, String> {
        if edges.is_empty() {
            return Err("bevel needs at least one edge".into());
        }
        if !(width > 0.0 && width.is_finite()) {
            return Err("the bevel width is a positive number".into());
        }
        let beveled: BTreeSet<Key> = edges.iter().map(|[a, b]| key(*a, *b)).collect();
        let touched: BTreeSet<u64> = beveled.iter().flat_map(|(a, b)| [*a, *b]).collect();
        let sides = self.edge_sides(&beveled)?;
        self.check_width(&touched, width)?;
        let was_clean = topology::check(&self.model).failures().is_empty();
        let before = self.clone();
        let result = self.bevel_checked(&beveled, &touched, &sides, width);
        let clean_now = result.is_ok() && topology::check(&self.model).failures().is_empty();
        if result.is_err() || (was_clean && !clean_now) {
            *self = before;
            return result.and(Err("the bevel would leave an open or tangled surface; nothing changed".into()));
        }
        result
    }

    /// For each beveled edge `(a, b)` as it runs in its two faces: the face that
    /// runs `a` to `b` and the face that runs `b` to `a`.
    fn edge_sides(&self, beveled: &BTreeSet<Key>) -> Result<BTreeMap<Key, (u64, u64)>, String> {
        let mut runs: BTreeMap<Key, Vec<u64>> = BTreeMap::new();
        for (&id, corners) in &self.model.faces {
            for (i, &a) in corners.iter().enumerate() {
                runs.entry((a, corners[(i + 1) % corners.len()])).or_default().push(id);
            }
        }
        let mut sides = BTreeMap::new();
        for &(a, b) in beveled {
            let forward = runs.get(&(a, b)).map_or(&[][..], Vec::as_slice);
            let back = runs.get(&(b, a)).map_or(&[][..], Vec::as_slice);
            let [f] = forward else { return Err(format!("edge {a} to {b} does not have exactly one face on each side")) };
            let [g] = back else { return Err(format!("edge {a} to {b} does not have exactly one face on each side")) };
            sides.insert((a, b), (*f, *g));
        }
        Ok(sides)
    }

    fn check_width(&self, touched: &BTreeSet<u64>, width: f64) -> Result<(), String> {
        let mut shortest = f64::INFINITY;
        for corners in self.model.faces.values().filter(|c| c.iter().any(|v| touched.contains(v))) {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                if touched.contains(&a) || touched.contains(&b) {
                    shortest = shortest.min(length(sub(self.position(a)?, self.position(b)?)));
                }
            }
        }
        if 2.0 * width >= shortest {
            return Err(format!("the width {width} is half the shortest edge it touches ({shortest}) or more"));
        }
        Ok(())
    }

    fn bevel_checked(&mut self, beveled: &BTreeSet<Key>, touched: &BTreeSet<u64>, sides: &BTreeMap<Key, (u64, u64)>, width: f64) -> Result<Change, String> {
        let mut at_vertex: BTreeMap<u64, Vec<Corner>> = BTreeMap::new();
        for (&face, corners) in &self.model.faces {
            for (i, &v) in corners.iter().enumerate() {
                if touched.contains(&v) {
                    let (prev, next) = (corners[(i + corners.len() - 1) % corners.len()], corners[(i + 1) % corners.len()]);
                    at_vertex.entry(v).or_default().push(Corner { face, prev, next });
                }
            }
        }
        let mut change = Change::default();
        // (vertex, face) -> the sector vertex that face now uses at that vertex.
        let mut sector_of: BTreeMap<(u64, u64), u64> = BTreeMap::new();
        for &v in touched {
            let fan = fan_around(v, at_vertex.get(&v).map_or(&[][..], Vec::as_slice), beveled)?;
            for sector in fan {
                let position = self.sector_position(v, &sector, width)?;
                let new = self.clone_vertex(v, position);
                change.added_vertices.push(new);
                for corner in &sector {
                    sector_of.insert((v, corner.face), new);
                }
            }
        }
        self.reattach_faces(&sector_of);
        let mut ends: BTreeMap<u64, Vec<(u64, u64)>> = BTreeMap::new();
        for (&(a, b), &(fwd, back)) in sides {
            let at = |v: u64, face: u64| sector_of.get(&(v, face)).copied().ok_or("a beveled vertex lost its sector");
            let (a_fwd, a_back, b_fwd, b_back) = (at(a, fwd)?, at(a, back)?, at(b, fwd)?, at(b, back)?);
            change.added_faces.push(self.push_face(vec![b_fwd, a_fwd, a_back, b_back]));
            // The cap runs the other way round each strip's end.
            ends.entry(a).or_default().push((a_back, a_fwd));
            ends.entry(b).or_default().push((b_fwd, b_back));
        }
        for (v, links) in &ends {
            if links.len() >= 3 {
                let cap = chain(links).ok_or_else(|| format!("the beveled edges at vertex {v} do not close into a cap"))?;
                change.added_faces.push(self.push_face(cap));
            }
        }
        change.removed_vertices = self.drop_loose(touched.iter().copied().collect::<Vec<_>>());
        Ok(change)
    }

    /// Where a sector's vertex goes: `width` across each bounding face from
    /// the beveled edge that bounds it.
    fn sector_position(&self, v: u64, sector: &[Corner], width: f64) -> Result<V3, String> {
        let (Some(first), Some(last)) = (sector.first(), sector.last()) else { return Err("an empty sector".into()) };
        let at = self.position(v)?;
        let into = |face: u64, along: V3| -> Result<V3, String> {
            let normal = unit(newell(&self.corner_points(self.face(face)?)?)).ok_or_else(|| format!("face {face} has no area"))?;
            unit(cross(normal, along)).ok_or_else(|| format!("an edge at vertex {v} has no length"))
        };
        let m_a = into(first.face, sub(at, self.position(first.prev)?))?;
        let m_b = into(last.face, sub(self.position(last.next)?, at))?;
        let c = dot(m_a, m_b);
        if 1.0 + c < 1e-6 {
            return Err(format!("the faces at vertex {v} fold back on themselves; the bevel has no corner there"));
        }
        Ok(add(at, scale(add(m_a, m_b), width / (1.0 + c))))
    }

    /// Point each touched corner at its sector's vertex, UVs with it.
    fn reattach_faces(&mut self, sector_of: &BTreeMap<(u64, u64), u64>) {
        let faces: Vec<u64> = self.model.faces.keys().copied().collect();
        for id in faces {
            let swap = |v: u64| sector_of.get(&(v, id)).copied().unwrap_or(v);
            if let Some(corners) = self.model.faces.get_mut(&id) {
                for corner in corners.iter_mut() {
                    *corner = swap(*corner);
                }
            }
            if let Some(uvs) = self.model.uvs.get_mut(&id) {
                *uvs = std::mem::take(uvs).into_iter().map(|(v, uv)| (swap(v), uv)).collect();
            }
        }
    }
}

/// The faces around `v` in order, cut into sectors at the beveled edges.
/// Each sector is a run of faces; the edge before its first face and the
/// edge after its last are beveled.
fn fan_around(v: u64, corners: &[Corner], beveled: &BTreeSet<Key>) -> Result<Vec<Vec<Corner>>, String> {
    let mut by_prev: BTreeMap<u64, Corner> = BTreeMap::new();
    for corner in corners {
        if by_prev.insert(corner.prev, *corner).is_some() {
            return Err(format!("vertex {v} is where the surface touches itself"));
        }
    }
    let Some(&start) = corners.first() else { return Err(format!("vertex {v} has no faces")) };
    let mut ring = vec![start];
    loop {
        let Some(&next) = by_prev.get(&ring[ring.len() - 1].next) else {
            return Err(format!("vertex {v} is on the edge of the surface; a bevel needs faces all the way round"));
        };
        if next.face == start.face {
            break;
        }
        if ring.len() > corners.len() {
            return Err(format!("the faces around vertex {v} do not close"));
        }
        ring.push(next);
    }
    if ring.len() != corners.len() {
        return Err(format!("vertex {v} is where the surface touches itself"));
    }
    let cut_before = |corner: &Corner| beveled.contains(&key(v, corner.prev));
    let Some(first) = ring.iter().position(cut_before) else { return Err(format!("vertex {v} has no beveled edge")) };
    ring.rotate_left(first);
    let mut sectors: Vec<Vec<Corner>> = Vec::new();
    for corner in ring {
        match sectors.last_mut() {
            Some(sector) if !cut_before(&corner) => sector.push(corner),
            _ => sectors.push(vec![corner]),
        }
    }
    if sectors.len() < 2 {
        return Err(format!("vertex {v} has one beveled edge; a bevel has to continue through the vertex along another"));
    }
    Ok(sectors)
}

/// The directed links as one cycle of vertices, or `None` when they do not form one.
fn chain(links: &[(u64, u64)]) -> Option<Vec<u64>> {
    let next: BTreeMap<u64, u64> = links.iter().copied().collect();
    if next.len() != links.len() {
        return None;
    }
    let start = links.first()?.0;
    let mut cycle = vec![start];
    let mut at = *next.get(&start)?;
    while at != start {
        if cycle.len() > links.len() {
            return None;
        }
        cycle.push(at);
        at = *next.get(&at)?;
    }
    (cycle.len() == links.len()).then_some(cycle)
}
