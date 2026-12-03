//! Is the surface closed, consistently wound and free of junk?

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{length, newell, Model};

/// What the topology check found. Ids are mesh-workbench ids.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Topology {
    pub vertices: usize,
    pub faces: usize,
    /// Triangles after fanning every face.
    pub triangles: usize,
    pub loose_vertices: Vec<u64>,
    pub degenerate_faces: Vec<u64>,
    pub missing_vertex_faces: Vec<u64>,
    pub duplicate_faces: Vec<[u64; 2]>,
    pub boundary_edges: usize,
    pub boundary_loops: usize,
    pub non_manifold_edges: Vec<[u64; 2]>,
    /// Shared edges where both faces walk the edge the same way.
    pub inconsistent_winding: Vec<[u64; 2]>,
}

/// Area under which a face is degenerate, in square mesh units.
const DEGENERATE_AREA: f64 = 1e-12;

#[must_use]
pub fn check(model: &Model) -> Topology {
    let mut out = Topology {
        vertices: model.vertices.len(),
        faces: model.faces.len(),
        ..Topology::default()
    };
    let mut used = BTreeSet::new();
    let mut edges: BTreeMap<(u64, u64), Vec<(u64, bool)>> = BTreeMap::new();
    let mut seen: BTreeMap<Vec<u64>, u64> = BTreeMap::new();
    for (&id, corners) in &model.faces {
        out.triangles += corners.len().saturating_sub(2);
        used.extend(corners.iter().copied());
        let Some(points) = model.corners(corners) else {
            out.missing_vertex_faces.push(id);
            continue;
        };
        let distinct: BTreeSet<_> = corners.iter().collect();
        if distinct.len() < 3 || length(newell(&points)) * 0.5 < DEGENERATE_AREA {
            out.degenerate_faces.push(id);
        }
        let mut sorted = corners.clone();
        sorted.sort_unstable();
        if let Some(&first) = seen.get(&sorted) {
            out.duplicate_faces.push([first, id]);
        } else {
            seen.insert(sorted, id);
        }
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            edges
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push((id, a < b));
        }
    }
    out.loose_vertices = model
        .vertices
        .keys()
        .filter(|id| !used.contains(id))
        .copied()
        .collect();
    let mut boundary = Vec::new();
    for (&(a, b), faces) in &edges {
        match faces.as_slice() {
            [_] => boundary.push((a, b)),
            [(_, first), (_, second)] if first == second => out.inconsistent_winding.push([a, b]),
            [_, _] => {}
            _ => out.non_manifold_edges.push([a, b]),
        }
    }
    out.boundary_edges = boundary.len();
    out.boundary_loops = components(&boundary);
    out
}

fn root(parent: &mut BTreeMap<u64, u64>, id: u64) -> u64 {
    let mut at = id;
    while let Some(&up) = parent.get(&at) {
        if up == at {
            break;
        }
        at = up;
    }
    parent.insert(id, at);
    at
}

/// Connected pieces of an edge list.
fn components(edges: &[(u64, u64)]) -> usize {
    let mut parent: BTreeMap<u64, u64> = BTreeMap::new();
    for &(a, b) in edges {
        parent.entry(a).or_insert(a);
        parent.entry(b).or_insert(b);
        let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
        parent.insert(ra, rb);
    }
    let ids: Vec<u64> = parent.keys().copied().collect();
    ids.into_iter()
        .map(|id| root(&mut parent, id))
        .collect::<BTreeSet<_>>()
        .len()
}

impl Topology {
    /// Compact failures, none when the surface is clean.
    #[must_use]
    pub fn failures(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut add = |n: usize, what: &str| {
            if n > 0 {
                out.push(format!("{n} {what}"));
            }
        };
        add(self.boundary_loops, "open boundary loops");
        add(self.non_manifold_edges.len(), "non-manifold edges");
        add(
            self.inconsistent_winding.len(),
            "edges with inconsistent winding",
        );
        add(self.degenerate_faces.len(), "degenerate faces");
        add(self.duplicate_faces.len(), "duplicate faces");
        add(self.loose_vertices.len(), "loose vertices");
        add(
            self.missing_vertex_faces.len(),
            "faces naming a missing vertex",
        );
        out
    }
}
