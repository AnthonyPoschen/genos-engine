//! A quad strip laid by hand along one guide and snapped to the source.

use crate::vec3::{add, cross, dot, length, scale, sub, unit, V3};
use crate::Mesh;

use super::geom::resample;
use super::surf::{Projector, Surface};

/// What to ask of a strip.
#[derive(Clone, Debug)]
pub struct StripAsk {
    pub guide: Vec<V3>,
    /// Quads along the guide.
    pub segments: usize,
    /// World-space width of the whole strip.
    pub width: f64,
    /// Quads across the width.
    pub rows: usize,
    pub closed: bool,
}

/// Lay `rows` of quads along `guide`, snapped to `mesh`. The mesh is not modified.
///
/// # Errors
/// The guide is shorter than two points, the size is not positive, or the
/// source has no faces.
pub fn strip(mesh: &Mesh, ask: &StripAsk) -> Result<Mesh, String> {
    if ask.guide.len() < 2 {
        return Err("a strip needs a guide of two or more points".into());
    }
    if ask.segments == 0 || ask.rows == 0 {
        return Err("segments and rows are at least 1".into());
    }
    if !(ask.width.is_finite() && ask.width > 0.0) {
        return Err("width is above zero".into());
    }
    let surf = Surface::from_mesh(mesh)?;
    let proj = Projector::new(&surf);
    let guide: Vec<V3> = ask.guide.iter().map(|p| proj.project(&surf, *p).0).collect();
    let closed = ask.closed || length(sub(guide[0], guide[guide.len() - 1])) <= surf.mean_edge() * 0.35;
    let along = if closed { ask.segments } else { ask.segments + 1 };
    let samples = resample(&guide, along, closed);
    let rows = ask.rows;
    let mut grid = vec![vec![[0.0; 3]; samples.len()]; rows + 1];
    for (s, sample) in samples.iter().enumerate() {
        let prev = samples[(s + samples.len() - 1) % samples.len()];
        let next = samples[(s + 1) % samples.len()];
        let tang = unit(sub(next, prev)).unwrap_or([1.0, 0.0, 0.0]);
        for (r, row) in grid.iter_mut().enumerate() {
            let u = f64::from(u32::try_from(r).unwrap_or(0)) / f64::from(u32::try_from(rows).unwrap_or(1));
            let dist = -ask.width * 0.5 + ask.width * u;
            row[s] = walk_offset(&surf, &proj, *sample, tang, dist);
        }
    }
    let mut out = Mesh::new();
    let mut ids = vec![vec![0u64; samples.len()]; rows + 1];
    for r in 0..=rows {
        for s in 0..samples.len() {
            ids[r][s] = out.add_vertex(grid[r][s]);
        }
    }
    let seg = if closed { samples.len() } else { samples.len().saturating_sub(1) };
    for r in 0..rows {
        for s in 0..seg {
            let s2 = (s + 1) % samples.len();
            let corners = [ids[r][s], ids[r][s2], ids[r + 1][s2], ids[r + 1][s]];
            let pts: Vec<V3> = corners.iter().filter_map(|id| out.model.vertices.get(id).copied()).collect();
            let want = proj.project(&surf, pts.first().copied().unwrap_or([0.0; 3])).1;
            let mut corners = corners.to_vec();
            if dot(crate::vec3::newell(&pts), want) < 0.0 {
                corners.reverse();
            }
            out.push_face(corners);
        }
    }
    Ok(out)
}

fn walk_offset(surf: &Surface, proj: &Projector, origin: V3, tang: V3, dist: f64) -> V3 {
    if dist.abs() < 1e-10 {
        return proj.project(surf, origin).0;
    }
    let step_len = (surf.mean_edge() * 0.45).max(1e-4);
    let n = (dist.abs() / step_len).ceil().clamp(1.0, 64.0);
    let steps = usize::try_from(u32::try_from(super::geom::iround(n).max(1)).unwrap_or(1)).unwrap_or(1).max(1);
    let along = dist / f64::from(u32::try_from(steps).unwrap_or(1));
    let mut p = origin;
    for _ in 0..steps {
        let (_, normal) = proj.project(surf, p);
        let side = unit(cross(normal, tang)).unwrap_or([1.0, 0.0, 0.0]);
        p = proj.project(surf, add(p, scale(side, along))).0;
    }
    p
}
