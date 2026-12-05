//! Bevel: a chamfer, flat or rounded, along chosen edges.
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
//! With more than one segment each strip is cut into rows. At each end of a
//! strip the row's vertices follow a rational quadratic curve from one sector
//! vertex to the other, with the original vertex as its middle control point
//! (so the curve leaves each face along the face, as a fillet does). Its
//! weight is `sin(psi / 2) * p / (1 - p)`, where `psi` is the angle at the
//! original vertex between the two sector vertices and `p` is the profile: 0
//! is the flat chamfer, 0.5 a circular arc where the two sides are as far from
//! the corner as each other (a box's rim), and near 1 a square corner. A cap
//! over three or more strips is one flat polygon over every row's end.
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
        self.bevel_rounded(edges, width, 1, 0.5)
    }

    /// Bevel `edges` by `width` in `segments` rows (1 to 64) along a curve of the given `profile`
    /// (0 up to but not including 1; 0.5 is round). One segment is the flat chamfer.
    ///
    /// # Errors
    /// Those of `bevel_edges`, plus a segment count outside 1 to 64 and a profile outside 0 to 1.
    pub fn bevel_rounded(
        &mut self,
        edges: &[[u64; 2]],
        width: f64,
        segments: usize,
        profile: f64,
    ) -> Result<Change, String> {
        if !(1..=64).contains(&segments) {
            return Err("segments is a whole number from 1 to 64".into());
        }
        if !(0.0..1.0).contains(&profile) {
            return Err("the profile is a number from 0 up to but not including 1".into());
        }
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
        let result = self.bevel_checked(&beveled, &touched, &sides, width, (segments, profile));
        let clean_now = result.is_ok() && topology::check(&self.model).failures().is_empty();
        if result.is_err() || (was_clean && !clean_now) {
            *self = before;
            return result.and(Err(
                "the bevel would leave an open or tangled surface; nothing changed".into(),
            ));
        }
        result
    }

    /// For each beveled edge `(a, b)` as it runs in its two faces: the face that
    /// runs `a` to `b` and the face that runs `b` to `a`.
    fn edge_sides(&self, beveled: &BTreeSet<Key>) -> Result<BTreeMap<Key, (u64, u64)>, String> {
        let mut runs: BTreeMap<Key, Vec<u64>> = BTreeMap::new();
        for (&id, corners) in &self.model.faces {
            for (i, &a) in corners.iter().enumerate() {
                runs.entry((a, corners[(i + 1) % corners.len()]))
                    .or_default()
                    .push(id);
            }
        }
        let mut sides = BTreeMap::new();
        for &(a, b) in beveled {
            let forward = runs.get(&(a, b)).map_or(&[][..], Vec::as_slice);
            let back = runs.get(&(b, a)).map_or(&[][..], Vec::as_slice);
            let [f] = forward else {
                return Err(format!(
                    "edge {a} to {b} does not have exactly one face on each side"
                ));
            };
            let [g] = back else {
                return Err(format!(
                    "edge {a} to {b} does not have exactly one face on each side"
                ));
            };
            sides.insert((a, b), (*f, *g));
        }
        Ok(sides)
    }

    fn check_width(&self, touched: &BTreeSet<u64>, width: f64) -> Result<(), String> {
        let mut shortest = f64::INFINITY;
        for corners in self
            .model
            .faces
            .values()
            .filter(|c| c.iter().any(|v| touched.contains(v)))
        {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                if touched.contains(&a) || touched.contains(&b) {
                    shortest = shortest.min(length(sub(self.position(a)?, self.position(b)?)));
                }
            }
        }
        if 2.0 * width >= shortest {
            return Err(format!(
                "the width {width} is half the shortest edge it touches ({shortest}) or more"
            ));
        }
        Ok(())
    }

    fn bevel_checked(
        &mut self,
        beveled: &BTreeSet<Key>,
        touched: &BTreeSet<u64>,
        sides: &BTreeMap<Key, (u64, u64)>,
        width: f64,
        round: (usize, f64),
    ) -> Result<Change, String> {
        let mut at_vertex: BTreeMap<u64, Vec<Corner>> = BTreeMap::new();
        for (&face, corners) in &self.model.faces {
            for (i, &v) in corners.iter().enumerate() {
                if touched.contains(&v) {
                    let (prev, next) = (
                        corners[(i + corners.len() - 1) % corners.len()],
                        corners[(i + 1) % corners.len()],
                    );
                    at_vertex
                        .entry(v)
                        .or_default()
                        .push(Corner { face, prev, next });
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
        let mut ends: BTreeMap<u64, Vec<Vec<u64>>> = BTreeMap::new();
        // The curve between two sectors of a vertex, kept so the two strips that meet there share it.
        let mut rows: BTreeMap<(u64, u64, u64), Vec<u64>> = BTreeMap::new();
        for (&(a, b), &(fwd, back)) in sides {
            let at = |v: u64, face: u64| {
                sector_of
                    .get(&(v, face))
                    .copied()
                    .ok_or("a beveled vertex lost its sector")
            };
            let (a_fwd, a_back, b_fwd, b_back) =
                (at(a, fwd)?, at(a, back)?, at(b, fwd)?, at(b, back)?);
            let a_row = self.shared_row(a, [a_fwd, a_back], round, &mut change, &mut rows)?;
            let b_row = self.shared_row(b, [b_fwd, b_back], round, &mut change, &mut rows)?;
            for k in 0..a_row.len() - 1 {
                change.added_faces.push(self.push_face(vec![
                    b_row[k],
                    a_row[k],
                    a_row[k + 1],
                    b_row[k + 1],
                ]));
            }
            // The cap runs the other way round each strip's end.
            ends.entry(a)
                .or_default()
                .push(a_row.iter().rev().copied().collect());
            ends.entry(b).or_default().push(b_row);
        }
        for (v, links) in &ends {
            if links.len() >= 3 {
                let cap = chain(links).ok_or_else(|| {
                    format!("the beveled edges at vertex {v} do not close into a cap")
                })?;
                change.added_faces.push(self.push_face(cap));
            }
        }
        change.removed_vertices = self.drop_loose(touched.iter().copied().collect::<Vec<_>>());
        Ok(change)
    }

    /// `profile_row` once for each pair of sectors of a vertex; the second strip to ask gets the first's row.
    fn shared_row(
        &mut self,
        vertex: u64,
        [fwd, back]: [u64; 2],
        round: (usize, f64),
        change: &mut Change,
        rows: &mut BTreeMap<(u64, u64, u64), Vec<u64>>,
    ) -> Result<Vec<u64>, String> {
        let key = (vertex, fwd.min(back), fwd.max(back));
        let row = if let Some(row) = rows.get(&key) {
            row.clone()
        } else {
            let row = self.profile_row(vertex, fwd, back, round, change)?;
            rows.insert(key, row.clone());
            row
        };
        Ok(if row.first() == Some(&fwd) {
            row
        } else {
            row.into_iter().rev().collect()
        })
    }

    /// The vertices of one strip end, from the `fwd` sector vertex to the `back` one: the two
    /// themselves, with `segments - 1` new vertices between them along the profile curve.
    fn profile_row(
        &mut self,
        vertex: u64,
        fwd: u64,
        back: u64,
        (segments, profile): (usize, f64),
        change: &mut Change,
    ) -> Result<Vec<u64>, String> {
        let mut row = vec![fwd];
        if segments > 1 {
            let (at, p0, p2) = (
                self.position(vertex)?,
                self.position(fwd)?,
                self.position(back)?,
            );
            let (first, second) = (unit(sub(p0, at)), unit(sub(p2, at)));
            let (Some(d0), Some(d2)) = (first, second) else {
                return Err(format!(
                    "the bevel at vertex {vertex} has no width to round"
                ));
            };
            let half = (dot(d0, d2).clamp(-1.0, 1.0).acos()) * 0.5;
            let weight = half.sin() * profile / (1.0 - profile);
            for k in 1..segments {
                let along = f64::from(u32::try_from(k).map_err(|_| "too many segments")?)
                    / f64::from(u32::try_from(segments).map_err(|_| "too many segments")?);
                let (near, pull, far) = (
                    (1.0 - along) * (1.0 - along),
                    2.0 * weight * along * (1.0 - along),
                    along * along,
                );
                let point = scale(
                    add(add(scale(p0, near), scale(at, pull)), scale(p2, far)),
                    1.0 / (near + pull + far),
                );
                let new = self.clone_vertex(vertex, point);
                change.added_vertices.push(new);
                row.push(new);
            }
        }
        row.push(back);
        Ok(row)
    }

    /// Where a sector's vertex goes: `width` across each bounding face from
    /// the beveled edge that bounds it.
    fn sector_position(&self, v: u64, sector: &[Corner], width: f64) -> Result<V3, String> {
        let (Some(first), Some(last)) = (sector.first(), sector.last()) else {
            return Err("an empty sector".into());
        };
        let at = self.position(v)?;
        let into = |face: u64, along: V3| -> Result<V3, String> {
            let normal = unit(newell(&self.corner_points(self.face(face)?)?))
                .ok_or_else(|| format!("face {face} has no area"))?;
            unit(cross(normal, along)).ok_or_else(|| format!("an edge at vertex {v} has no length"))
        };
        let m_a = into(first.face, sub(at, self.position(first.prev)?))?;
        let m_b = into(last.face, sub(self.position(last.next)?, at))?;
        let c = dot(m_a, m_b);
        if 1.0 + c < 1e-6 {
            return Err(format!(
                "the faces at vertex {v} fold back on themselves; the bevel has no corner there"
            ));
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
                *uvs = std::mem::take(uvs)
                    .into_iter()
                    .map(|(v, uv)| (swap(v), uv))
                    .collect();
            }
        }
    }
}

/// The faces around `v` in order, cut into sectors at the beveled edges.
/// Each sector is a run of faces; the edge before its first face and the
/// edge after its last are beveled.
fn fan_around(
    v: u64,
    corners: &[Corner],
    beveled: &BTreeSet<Key>,
) -> Result<Vec<Vec<Corner>>, String> {
    let mut by_prev: BTreeMap<u64, Corner> = BTreeMap::new();
    for corner in corners {
        if by_prev.insert(corner.prev, *corner).is_some() {
            return Err(format!("vertex {v} is where the surface touches itself"));
        }
    }
    let Some(&start) = corners.first() else {
        return Err(format!("vertex {v} has no faces"));
    };
    let mut ring = vec![start];
    loop {
        let Some(&next) = by_prev.get(&ring[ring.len() - 1].next) else {
            return Err(format!(
                "vertex {v} is on the edge of the surface; a bevel needs faces all the way round"
            ));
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
    let Some(first) = ring.iter().position(cut_before) else {
        return Err(format!("vertex {v} has no beveled edge"));
    };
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

/// The paths, each from one vertex to the next path's first, as one cycle of vertices (each
/// path's last vertex is the next path's first, so it is listed once), or `None` when they do
/// not form one.
fn chain(paths: &[Vec<u64>]) -> Option<Vec<u64>> {
    let by_start: BTreeMap<u64, &Vec<u64>> = paths
        .iter()
        .filter_map(|path| Some((*path.first()?, path)))
        .collect();
    if by_start.len() != paths.len() {
        return None;
    }
    let start = *paths.first()?.first()?;
    let mut cycle = Vec::new();
    let mut at = start;
    let mut used = 0;
    loop {
        let path = by_start.get(&at)?;
        cycle.extend(path.iter().take(path.len() - 1));
        used += 1;
        at = *path.last()?;
        if at == start {
            break;
        }
        if used > paths.len() {
            return None;
        }
    }
    (used == paths.len()).then_some(cycle)
}
