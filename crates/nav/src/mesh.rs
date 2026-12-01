//! Tiles linked across their shared borders, and the polygon graph A* walks.
//!
//! A border portal is the contour edge on the tile boundary when the floor
//! continues into the neighbour. It is not an off-mesh link. The graph is
//! rebuilt when a tile is published. A query does not build it.

use std::collections::BTreeMap;

use crate::bake::{build_tile, BakeError, BakeInput};
use crate::heightfield::tile_origin;
use crate::tile::{Millimetre, NavTile, Polygon, Vertex};
use crate::TILE_EDGE_MM;

#[derive(Clone, Copy)]
struct Link {
    to: u32,
    left_x: i32,
    left_y: i32,
    left_z: i32,
    right_x: i32,
    right_y: i32,
    right_z: i32,
}

struct Node {
    tile_x: i32,
    tile_z: i32,
    poly: u16,
    centroid: Vertex,
}

/// Published tiles and the polygon graph across them.
pub struct NavMesh {
    tiles: BTreeMap<(i32, i32), NavTile>,
    nodes: Vec<Node>,
    adj: Vec<Vec<Link>>,
    neigh: Vec<Vec<u32>>,
    poly_cap: u64,
    generation: u32,
}

impl Default for NavMesh {
    fn default() -> Self {
        Self::new()
    }
}

impl NavMesh {
    /// An empty mesh. No tile, no graph.
    #[must_use]
    pub fn new() -> Self {
        Self {
            tiles: BTreeMap::new(),
            nodes: Vec::new(),
            adj: Vec::new(),
            neigh: Vec::new(),
            poly_cap: 0,
            generation: 0,
        }
    }

    /// Bake one tile and relink portals. A `PolyCap` error leaves the old tile.
    ///
    /// # Errors
    ///
    /// The same [`BakeError`] values as [`crate::TileSlot::bake`].
    pub fn bake(&mut self, input: &BakeInput<'_>) -> Result<(), BakeError> {
        let tile = match build_tile(input) {
            Ok(tile) => tile,
            Err(BakeError::PolyCap) => {
                self.poly_cap += 1;
                return Err(BakeError::PolyCap);
            }
            Err(err) => return Err(err),
        };
        self.tiles.insert((input.tile_x, input.tile_z), tile);
        self.rebuild();
        Ok(())
    }

    /// `nav.poly_cap`.
    #[must_use]
    pub const fn poly_cap(&self) -> u64 {
        self.poly_cap
    }

    /// Bumps when a bake publishes a tile. A resumed search restarts after it.
    #[must_use]
    pub const fn generation(&self) -> u32 {
        self.generation
    }

    /// The published tile at this index.
    #[must_use]
    pub fn tile(&self, tile_x: i32, tile_z: i32) -> Option<&NavTile> {
        self.tiles.get(&(tile_x, tile_z))
    }

    /// Polygon nodes in `(tile x, tile z, polygon index)` order.
    #[must_use]
    pub fn node_count(&self) -> u32 {
        u32::try_from(self.nodes.len()).unwrap_or(u32::MAX)
    }

    /// Tile that owns this node.
    #[must_use]
    pub fn node_tile(&self, node: u32) -> Option<(i32, i32)> {
        self.nodes
            .get(usize::try_from(node).ok()?)
            .map(|item| (item.tile_x, item.tile_z))
    }

    /// Integer centroid. Edge costs use this point.
    #[must_use]
    pub fn centroid(&self, node: u32) -> Option<Vertex> {
        self.nodes
            .get(usize::try_from(node).ok()?)
            .map(|item| item.centroid)
    }

    /// Neighbour node ids, sorted ascending.
    #[must_use]
    pub fn neighbours(&self, node: u32) -> &[u32] {
        usize::try_from(node)
            .ok()
            .and_then(|index| self.neigh.get(index))
            .map_or(&[], Vec::as_slice)
    }

    /// Portal endpoints for an agent leaving `from` toward `to`: left, then right.
    #[must_use]
    pub fn crossing(&self, from: u32, to: u32) -> Option<(Vertex, Vertex)> {
        let links = self.adj.get(usize::try_from(from).ok()?)?;
        let link = links.iter().find(|item| item.to == to)?;
        Some((
            point(link.left_x, link.left_y, link.left_z),
            point(link.right_x, link.right_y, link.right_z),
        ))
    }

    /// Lowest node id whose polygon contains `(x, z)`. Two floors at the same
    /// `(x, z)` pick the centroid Y closest to `y`, then the lower id.
    #[must_use]
    pub fn locate(&self, x: Millimetre, y: Millimetre, z: Millimetre) -> Option<u32> {
        let mut best: Option<(u32, u32)> = None;
        for (index, node) in self.nodes.iter().enumerate() {
            if !self.contains_node(index, x.get(), z.get()) {
                continue;
            }
            let dy = node.centroid.y.get().abs_diff(y.get());
            let Ok(id) = u32::try_from(index) else {
                continue;
            };
            let replace = best.is_none_or(|(best_dy, best_id)| (dy, id) < (best_dy, best_id));
            if replace {
                best = Some((dy, id));
            }
        }
        best.map(|(_, id)| id)
    }

    fn contains_node(&self, index: usize, x: i32, z: i32) -> bool {
        let Some(node) = self.nodes.get(index) else {
            return false;
        };
        let Some(tile) = self.tiles.get(&(node.tile_x, node.tile_z)) else {
            return false;
        };
        let Some(polygon) = tile.polygons().get(usize::from(node.poly)) else {
            return false;
        };
        let mut xs = [0i32; 6];
        let mut zs = [0i32; 6];
        let mut count = 0usize;
        for id in polygon.vertices() {
            let Some(vert) = tile.vertices().get(usize::from(id.get())) else {
                return false;
            };
            if count >= xs.len() {
                return false;
            }
            xs[count] = vert.x.get();
            zs[count] = vert.z.get();
            count += 1;
        }
        contains_xz(&xs[..count], &zs[..count], x, z)
    }

    fn rebuild(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.nodes.clear();
        self.adj.clear();
        self.neigh.clear();
        let mut bases: BTreeMap<(i32, i32), u32> = BTreeMap::new();
        for (&key, tile) in &self.tiles {
            bases.insert(key, u32::try_from(self.nodes.len()).unwrap_or(u32::MAX));
            for (index, polygon) in tile.polygons().iter().enumerate() {
                let Ok(poly) = u16::try_from(index) else {
                    continue;
                };
                self.nodes.push(Node {
                    tile_x: key.0,
                    tile_z: key.1,
                    poly,
                    centroid: centroid(tile, polygon),
                });
            }
        }
        self.adj.resize(self.nodes.len(), Vec::new());
        self.link_inside(&bases);
        self.link_borders(&bases);
        for links in &mut self.adj {
            links.sort_by_key(|link| link.to);
            links.dedup_by_key(|link| link.to);
        }
        self.neigh = self
            .adj
            .iter()
            .map(|links| links.iter().map(|link| link.to).collect())
            .collect();
    }

    fn link_inside(&mut self, bases: &BTreeMap<(i32, i32), u32>) {
        let mut batch = Vec::new();
        for (&key, tile) in &self.tiles {
            let Some(&base) = bases.get(&key) else {
                continue;
            };
            let mut edges = Vec::new();
            for (index, polygon) in tile.polygons().iter().enumerate() {
                let from = base.saturating_add(u32::try_from(index).unwrap_or(0));
                for edge in 0..polygon.vertices().len() {
                    let Some((start, end)) = edge_verts(tile, polygon, edge) else {
                        continue;
                    };
                    edges.push((from, start, end));
                }
            }
            for left in 0..edges.len() {
                for right in (left + 1)..edges.len() {
                    if edges[left].0 == edges[right].0 {
                        continue;
                    }
                    if !segments_overlap(
                        edges[left].1,
                        edges[left].2,
                        edges[right].1,
                        edges[right].2,
                    ) {
                        continue;
                    }
                    let (node_a, start_a, end_a) = edges[left];
                    let (node_b, start_b, end_b) = edges[right];
                    batch.push((node_a, node_b, end_a, start_a));
                    batch.push((node_b, node_a, end_b, start_b));
                }
            }
        }
        for (from, to, left, right) in batch {
            self.add_link(from, to, left, right);
        }
    }

    fn link_borders(&mut self, bases: &BTreeMap<(i32, i32), u32>) {
        let mut edges = Vec::new();
        for (&key, tile) in &self.tiles {
            let Some(&base) = bases.get(&key) else {
                continue;
            };
            let Some((min_x, min_z)) = tile_origin(key.0, key.1) else {
                continue;
            };
            let Some(max_x) = min_x.checked_add(TILE_EDGE_MM) else {
                continue;
            };
            let Some(max_z) = min_z.checked_add(TILE_EDGE_MM) else {
                continue;
            };
            for (index, polygon) in tile.polygons().iter().enumerate() {
                let from = base.saturating_add(u32::try_from(index).unwrap_or(0));
                for (edge, neighbour) in polygon.neighbours().iter().enumerate() {
                    if neighbour.is_some() {
                        continue;
                    }
                    let Some((start, end)) = edge_verts(tile, polygon, edge) else {
                        continue;
                    };
                    let Some(span) = border_span(start, end, min_x, max_x, min_z, max_z) else {
                        continue;
                    };
                    edges.push(BorderEnd {
                        node: from,
                        start,
                        end,
                        fixed: span.0,
                        low: span.1,
                        high: span.2,
                    });
                }
            }
        }
        let mut pairs = Vec::new();
        for left in 0..edges.len() {
            for right in (left + 1)..edges.len() {
                if edges[left].fixed != edges[right].fixed {
                    continue;
                }
                let low = edges[left].low.max(edges[right].low);
                let high = edges[left].high.min(edges[right].high);
                if low < high && edges[left].node != edges[right].node {
                    pairs.push((left, right));
                }
            }
        }
        for (left, right) in pairs {
            let first = edges[left];
            let second = edges[right];
            self.add_link(first.node, second.node, first.end, first.start);
            self.add_link(second.node, first.node, second.end, second.start);
        }
    }

    fn add_link(&mut self, from: u32, to: u32, left: Vertex, right: Vertex) {
        let Some(links) = usize::try_from(from)
            .ok()
            .and_then(|index| self.adj.get_mut(index))
        else {
            return;
        };
        if from == to || links.iter().any(|link| link.to == to) {
            return;
        }
        links.push(Link {
            to,
            left_x: left.x.get(),
            left_y: left.y.get(),
            left_z: left.z.get(),
            right_x: right.x.get(),
            right_y: right.y.get(),
            right_z: right.z.get(),
        });
    }
}

#[derive(Clone, Copy)]
struct BorderEnd {
    node: u32,
    start: Vertex,
    end: Vertex,
    /// Constant world coordinate of the tile side, packed with the axis in the
    /// high bit so an X side cannot match a Z side.
    fixed: i64,
    low: i32,
    high: i32,
}

fn point(x: i32, y: i32, z: i32) -> Vertex {
    Vertex {
        x: Millimetre::new(x),
        y: Millimetre::new(y),
        z: Millimetre::new(z),
    }
}

/// `(packed axis and coordinate, interval low, interval high)` for an edge
/// that lies on a tile side. `None` when the edge is an obstacle boundary.
fn border_span(
    start: Vertex,
    end: Vertex,
    min_x: i32,
    max_x: i32,
    min_z: i32,
    max_z: i32,
) -> Option<(i64, i32, i32)> {
    let x0 = start.x.get();
    let x1 = end.x.get();
    let z0 = start.z.get();
    let z1 = end.z.get();
    if x0 == x1 && (x0 == min_x || x0 == max_x) && z0 != z1 {
        let fixed = i64::from(x0);
        return Some((fixed, z0.min(z1), z0.max(z1)));
    }
    if z0 == z1 && (z0 == min_z || z0 == max_z) && x0 != x1 {
        let fixed = i64::from(z0) + (1i64 << 32);
        return Some((fixed, x0.min(x1), x0.max(x1)));
    }
    None
}

fn segments_overlap(a0: Vertex, a1: Vertex, b0: Vertex, b1: Vertex) -> bool {
    let cross = |sx: i32, sz: i32, tx: i32, tz: i32, ux: i32, uz: i32| {
        let dx = i64::from(tx) - i64::from(sx);
        let dz = i64::from(tz) - i64::from(sz);
        let ex = i64::from(ux) - i64::from(sx);
        let ez = i64::from(uz) - i64::from(sz);
        dx * ez - ex * dz
    };
    if cross(
        a0.x.get(),
        a0.z.get(),
        a1.x.get(),
        a1.z.get(),
        b0.x.get(),
        b0.z.get(),
    ) != 0
    {
        return false;
    }
    if cross(
        a0.x.get(),
        a0.z.get(),
        a1.x.get(),
        a1.z.get(),
        b1.x.get(),
        b1.z.get(),
    ) != 0
    {
        return false;
    }
    let along_x = (i64::from(a1.x.get()) - i64::from(a0.x.get())).abs()
        >= (i64::from(a1.z.get()) - i64::from(a0.z.get())).abs();
    let (s0, s1, t0, t1) = if along_x {
        (a0.x.get(), a1.x.get(), b0.x.get(), b1.x.get())
    } else {
        (a0.z.get(), a1.z.get(), b0.z.get(), b1.z.get())
    };
    let low = s0.min(s1).max(t0.min(t1));
    let high = s0.max(s1).min(t0.max(t1));
    low < high
}

fn edge_verts(tile: &NavTile, polygon: &Polygon, edge: usize) -> Option<(Vertex, Vertex)> {
    let ids = polygon.vertices();
    let start = ids.get(edge)?;
    let end = ids.get((edge + 1) % ids.len())?;
    let verts = tile.vertices();
    Some((
        *verts.get(usize::from(start.get()))?,
        *verts.get(usize::from(end.get()))?,
    ))
}

fn centroid(tile: &NavTile, polygon: &Polygon) -> Vertex {
    let mut sum_x = 0i64;
    let mut sum_y = 0i64;
    let mut sum_z = 0i64;
    let mut count = 0i64;
    for id in polygon.vertices() {
        let Some(vert) = tile.vertices().get(usize::from(id.get())) else {
            continue;
        };
        sum_x += i64::from(vert.x.get());
        sum_y += i64::from(vert.y.get());
        sum_z += i64::from(vert.z.get());
        count += 1;
    }
    if count == 0 {
        return point(0, 0, 0);
    }
    point(
        i32::try_from(sum_x.div_euclid(count)).unwrap_or(0),
        i32::try_from(sum_y.div_euclid(count)).unwrap_or(0),
        i32::try_from(sum_z.div_euclid(count)).unwrap_or(0),
    )
}

fn contains_xz(xs: &[i32], zs: &[i32], x: i32, z: i32) -> bool {
    if xs.len() < 3 || xs.len() != zs.len() {
        return false;
    }
    let mut inside = false;
    let mut previous = xs.len() - 1;
    for index in 0..xs.len() {
        let cx = xs[index];
        let cz = zs[index];
        let px = xs[previous];
        let pz = zs[previous];
        let cross = i64::from(x - cx) * i64::from(pz - cz) - i64::from(z - cz) * i64::from(px - cx);
        if cross == 0 && x >= cx.min(px) && x <= cx.max(px) && z >= cz.min(pz) && z <= cz.max(pz) {
            return true;
        }
        let dz = i64::from(pz - cz);
        if (cz > z) != (pz > z) {
            let left = i64::from(x - cx) * dz;
            let right = i64::from(px - cx) * i64::from(z - cz);
            let crosses = if dz > 0 { left < right } else { left > right };
            if crosses {
                inside = !inside;
            }
        }
        previous = index;
    }
    inside
}
