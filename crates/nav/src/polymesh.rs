//! Convex polygons from region contours.
//!
//! A contour is triangulated, then triangles merge across a shared edge while
//! the result stays strictly convex and within six vertices. Polygons are
//! ordered by `(minimum vertex x, minimum vertex z, region id)`.

use std::collections::BTreeMap;

use crate::contour::Contour;
use crate::tile::{NavTile, Polygon, PolygonId, RegionId, Vertex, VertexId};
use crate::{CELL_HEIGHT_MM, CELL_MM, MAX_POLYGONS};

#[derive(Clone, Copy)]
pub(crate) enum MeshError {
    Partition,
    PolyCap,
}

struct Draft {
    region: u32,
    verts: Vec<[i32; 3]>,
}

pub(crate) fn build_mesh(
    contours: &[Contour],
    origin_x: i32,
    origin_y: i32,
    origin_z: i32,
) -> Result<NavTile, MeshError> {
    let mut drafts = Vec::new();
    for contour in contours {
        append_contour(&mut drafts, contour)?;
    }
    if drafts.len() > MAX_POLYGONS {
        return Err(MeshError::PolyCap);
    }
    drafts.sort_by(|left, right| {
        key(left)
            .cmp(&key(right))
            .then_with(|| left.region.cmp(&right.region))
    });
    assemble(&drafts, origin_x, origin_y, origin_z)
}

fn key(draft: &Draft) -> (i32, i32) {
    let mut min_x = i32::MAX;
    let mut min_z = i32::MAX;
    for vert in &draft.verts {
        if vert[0] < min_x || (vert[0] == min_x && vert[2] < min_z) {
            min_x = vert[0];
            min_z = vert[2];
        }
    }
    (min_x, min_z)
}

fn append_contour(drafts: &mut Vec<Draft>, contour: &Contour) -> Result<(), MeshError> {
    if contour.points.len() < 3 || contour.region == 0 {
        return Ok(());
    }
    let mut verts: Vec<[i32; 3]> = contour
        .points
        .iter()
        .map(|point| [point.x, point.y, point.z])
        .collect();
    if signed_area(&verts) < 0 {
        verts.reverse();
    }
    if verts.len() <= 6 && strictly_convex(&verts) {
        drafts.push(Draft {
            region: contour.region,
            verts,
        });
        return Ok(());
    }
    let triangles = triangulate(&verts).ok_or(MeshError::Partition)?;
    let merged = merge_triangles(&verts, &triangles);
    for ring in merged {
        if !(3..=6).contains(&ring.len()) {
            return Err(MeshError::Partition);
        }
        let poly = ring.into_iter().map(|index| verts[index]).collect();
        drafts.push(Draft {
            region: contour.region,
            verts: poly,
        });
    }
    Ok(())
}

fn signed_area(verts: &[[i32; 3]]) -> i64 {
    let mut area = 0i64;
    for index in 0..verts.len() {
        let a = verts[index];
        let b = verts[(index + 1) % verts.len()];
        area += i64::from(a[0]) * i64::from(b[2]) - i64::from(b[0]) * i64::from(a[2]);
    }
    area
}

fn strictly_convex(verts: &[[i32; 3]]) -> bool {
    let n = verts.len();
    if n < 3 {
        return false;
    }
    for index in 0..n {
        let a = verts[index];
        let b = verts[(index + 1) % n];
        let c = verts[(index + 2) % n];
        if cross_xz(a, b, c) <= 0 {
            return false;
        }
    }
    true
}

fn cross_xz(a: [i32; 3], b: [i32; 3], c: [i32; 3]) -> i64 {
    let abx = i64::from(b[0] - a[0]);
    let abz = i64::from(b[2] - a[2]);
    let acx = i64::from(c[0] - a[0]);
    let acz = i64::from(c[2] - a[2]);
    abx * acz - acx * abz
}

fn triangulate(verts: &[[i32; 3]]) -> Option<Vec<[usize; 3]>> {
    let n = verts.len();
    if n < 3 {
        return None;
    }
    if n == 3 {
        return Some(vec![[0, 1, 2]]);
    }
    let mut left: Vec<usize> = (0..n).collect();
    let mut tris = Vec::new();
    let mut guard = 0;
    let limit = n * n;
    while left.len() > 3 {
        guard += 1;
        if guard > limit {
            return None;
        }
        let ear = find_ear(verts, &left)?;
        let m = left.len();
        let i0 = left[(ear + m - 1) % m];
        let i1 = left[ear];
        let i2 = left[(ear + 1) % m];
        tris.push([i0, i1, i2]);
        left.remove(ear);
    }
    tris.push([left[0], left[1], left[2]]);
    Some(tris)
}

fn find_ear(verts: &[[i32; 3]], left: &[usize]) -> Option<usize> {
    let m = left.len();
    let mut best: Option<(i64, usize)> = None;
    for index in 0..m {
        let i0 = left[(index + m - 1) % m];
        let i1 = left[index];
        let i2 = left[(index + 1) % m];
        if cross_xz(verts[i0], verts[i1], verts[i2]) <= 0 {
            continue;
        }
        let blocked = left.iter().any(|&other| {
            other != i0
                && other != i1
                && other != i2
                && strictly_inside(verts[other], verts[i0], verts[i1], verts[i2])
        });
        if blocked {
            continue;
        }
        let dx = i64::from(verts[i2][0] - verts[i0][0]);
        let dz = i64::from(verts[i2][2] - verts[i0][2]);
        let len = dx * dx + dz * dz;
        let better = best.is_none_or(|(best_len, best_index)| {
            len < best_len || (len == best_len && index < best_index)
        });
        if better {
            best = Some((len, index));
        }
    }
    best.map(|(_, index)| index)
}

fn strictly_inside(p: [i32; 3], a: [i32; 3], b: [i32; 3], c: [i32; 3]) -> bool {
    cross_xz(a, b, p) > 0 && cross_xz(b, c, p) > 0 && cross_xz(c, a, p) > 0
}

fn merge_triangles(verts: &[[i32; 3]], tris: &[[usize; 3]]) -> Vec<Vec<usize>> {
    let mut polys: Vec<Vec<usize>> = tris.iter().map(|tri| tri.to_vec()).collect();
    while let Some((left, right)) = best_merge(verts, &polys) {
        let Some(merged) = merge_rings(verts, &polys[left], &polys[right]) else {
            break;
        };
        polys[left] = merged;
        polys.remove(right);
    }
    polys
}

fn best_merge(verts: &[[i32; 3]], polys: &[Vec<usize>]) -> Option<(usize, usize)> {
    let mut best: Option<(i64, usize, usize)> = None;
    for left in 0..polys.len() {
        for right in (left + 1)..polys.len() {
            let Some(score) = merge_score(verts, &polys[left], &polys[right]) else {
                continue;
            };
            let replace = best.is_none_or(|(best_score, bi, bj)| {
                score > best_score || (score == best_score && (left, right) < (bi, bj))
            });
            if replace {
                best = Some((score, left, right));
            }
        }
    }
    best.map(|(_, left, right)| (left, right))
}

fn merge_score(verts: &[[i32; 3]], a: &[usize], b: &[usize]) -> Option<i64> {
    let (ea, eb) = shared_edge(a, b)?;
    if a.len() + b.len() - 2 > 6 {
        return None;
    }
    if !joins_convex(verts, a, b, ea, eb) {
        return None;
    }
    let va = verts[a[ea]];
    let vb = verts[a[(ea + 1) % a.len()]];
    let dx = i64::from(va[0] - vb[0]);
    let dz = i64::from(va[2] - vb[2]);
    Some(dx * dx + dz * dz)
}

fn shared_edge(a: &[usize], b: &[usize]) -> Option<(usize, usize)> {
    for ia in 0..a.len() {
        let a0 = a[ia];
        let a1 = a[(ia + 1) % a.len()];
        for ib in 0..b.len() {
            let b0 = b[ib];
            let b1 = b[(ib + 1) % b.len()];
            if a0 == b1 && a1 == b0 {
                return Some((ia, ib));
            }
        }
    }
    None
}

fn joins_convex(verts: &[[i32; 3]], a: &[usize], b: &[usize], ea: usize, eb: usize) -> bool {
    let na = a.len();
    let nb = b.len();
    let a_prev = verts[a[(ea + na - 1) % na]];
    let a_at = verts[a[ea]];
    let b_next = verts[b[(eb + 2) % nb]];
    let b_prev = verts[b[(eb + nb - 1) % nb]];
    let b_at = verts[b[eb]];
    let a_next = verts[a[(ea + 2) % na]];
    cross_xz(a_prev, a_at, b_next) > 0 && cross_xz(b_prev, b_at, a_next) > 0
}

fn merge_rings(verts: &[[i32; 3]], a: &[usize], b: &[usize]) -> Option<Vec<usize>> {
    let (ea, eb) = shared_edge(a, b)?;
    if !joins_convex(verts, a, b, ea, eb) {
        return None;
    }
    let mut out = Vec::with_capacity(a.len() + b.len() - 2);
    for step in 0..a.len() - 1 {
        out.push(a[(ea + 1 + step) % a.len()]);
    }
    for step in 0..b.len() - 1 {
        out.push(b[(eb + 1 + step) % b.len()]);
    }
    Some(out)
}

fn assemble(
    drafts: &[Draft],
    origin_x: i32,
    origin_y: i32,
    origin_z: i32,
) -> Result<NavTile, MeshError> {
    let mut index_of: BTreeMap<(i32, i32, i32), u16> = BTreeMap::new();
    let mut vertices = Vec::new();
    let mut polygons = Vec::with_capacity(drafts.len());
    for draft in drafts {
        let region = RegionId::from_span(draft.region).ok_or(MeshError::Partition)?;
        let mut ids = Vec::with_capacity(draft.verts.len());
        for cell in &draft.verts {
            let world = world_mm(*cell, origin_x, origin_y, origin_z);
            let id = *index_of.entry(world).or_insert_with(|| {
                let id = u16::try_from(vertices.len()).unwrap_or(u16::MAX);
                vertices.push(Vertex {
                    x: crate::tile::Millimetre::new(world.0),
                    y: crate::tile::Millimetre::new(world.1),
                    z: crate::tile::Millimetre::new(world.2),
                });
                id
            });
            if usize::from(id) >= vertices.len() {
                return Err(MeshError::Partition);
            }
            ids.push(VertexId::new(id));
        }
        polygons.push(Polygon::new(region, &ids).ok_or(MeshError::Partition)?);
    }
    link_neighbours(&mut polygons);
    Ok(NavTile::from_parts(vertices, polygons))
}

fn world_mm(cell: [i32; 3], origin_x: i32, origin_y: i32, origin_z: i32) -> (i32, i32, i32) {
    (
        origin_x.saturating_add(cell[0].saturating_mul(CELL_MM)),
        origin_y.saturating_add(cell[1].saturating_mul(CELL_HEIGHT_MM)),
        origin_z.saturating_add(cell[2].saturating_mul(CELL_MM)),
    )
}

fn link_neighbours(polygons: &mut [Polygon]) {
    let mut owner: BTreeMap<(u16, u16), (usize, usize)> = BTreeMap::new();
    for (index, polygon) in polygons.iter().enumerate() {
        let verts = polygon.vertices();
        for edge in 0..verts.len() {
            let a = verts[edge].get();
            let b = verts[(edge + 1) % verts.len()].get();
            owner.insert((a, b), (index, edge));
        }
    }
    let mut links = Vec::new();
    for ((a, b), (index, edge)) in &owner {
        if let Some((other, other_edge)) = owner.get(&(*b, *a)) {
            if *other != *index {
                links.push((*index, *edge, *other));
                links.push((*other, *other_edge, *index));
            }
        }
    }
    for (index, edge, other) in links {
        if let Ok(id) = u16::try_from(other) {
            polygons[index].set_neighbour(edge, PolygonId::new(id));
        }
    }
}
