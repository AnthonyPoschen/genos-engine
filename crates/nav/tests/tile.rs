//! Oracles for one tile. The grid checks are independent of the bake.

#![expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")]
#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_nav::{
    AgentProfile, BakeInput, Millimetre, NavTile, SolidBox, TileSlot, CELLS_PER_EDGE, CELL_MM,
    TILE_EDGE_MM,
};

/// FNV-1a 64 of the floor-and-box fixture's little-endian millimetre bytes.
const GOLDEN_FLOOR_AND_BOX: u64 = 0xd136_5f79_3ce3_d13d;

fn zero_radius(boxes: &[SolidBox]) -> BakeInput<'_> {
    // No erosion. A 4-cell island keeps a 2×2 centre, which is the smallest
    // square the one-cell simplifier does not collapse. The tile then holds
    // more than 256 polygons. `walker_human` erodes two cells and cannot.
    BakeInput {
        profile: AgentProfile::ground_vehicle(-200, 1_800),
        tile_x: 0,
        tile_z: 0,
        origin_y: Millimetre::new(0),
        boxes,
    }
}

fn human(boxes: &[SolidBox]) -> BakeInput<'_> {
    BakeInput {
        profile: AgentProfile::walker_human(),
        tile_x: 0,
        tile_z: 0,
        origin_y: Millimetre::new(0),
        boxes,
    }
}

fn floor() -> SolidBox {
    SolidBox::try_new(0, 0, 0, TILE_EDGE_MM, 200, TILE_EDGE_MM).unwrap()
}

fn obstacle() -> SolidBox {
    SolidBox::try_new(14_000, 200, 14_000, 18_000, 2_200, 18_000).unwrap()
}

fn platform() -> SolidBox {
    SolidBox::try_new(4_000, 800, 4_000, 8_000, 1_000, 8_000).unwrap()
}

fn bake(boxes: &[SolidBox]) -> NavTile {
    let mut slot = TileSlot::new();
    slot.bake(&human(boxes)).unwrap();
    slot.tile().unwrap().clone()
}

#[test]
fn a_tile_hash_matches_the_golden() {
    let boxes = [floor(), obstacle()];
    let tile = bake(&boxes);
    assert_eq!(
        tile.hash(),
        GOLDEN_FLOOR_AND_BOX,
        "golden hash is {:016x}, polygons {}",
        tile.hash(),
        tile.polygons().len()
    );
}

#[test]
fn a_second_bake_matches_bits() {
    let boxes = [floor(), obstacle()];
    let mut slot = TileSlot::new();
    let input = human(&boxes);
    slot.bake(&input).unwrap();
    let first = slot.tile().unwrap().bits();
    let hash = slot.tile_hash();
    slot.bake(&input).unwrap();
    assert_eq!(slot.tile().unwrap().bits(), first);
    assert_eq!(slot.tile_hash(), hash);
}

#[test]
fn box_order_does_not_change_the_bits() {
    let forward = [floor(), obstacle(), platform()];
    let backward = [platform(), obstacle(), floor()];
    assert_eq!(bake(&forward).bits(), bake(&backward).bits());
}

#[test]
fn an_open_floor_covers_the_eroded_interior() {
    let tile = bake(&[floor()]);
    assert_eq!(tile.polygons().len(), 1);
    let inset = 1 + AgentProfile::walker_human().radius_cells();
    let mut inside = 0i32;
    let edge = i32::from(CELLS_PER_EDGE);
    for z in 0..edge {
        for x in 0..edge {
            let point = cell_center(x, z);
            let covered = contains(&tile, point);
            let deep = x >= inset && z >= inset && x < edge - inset && z < edge - inset;
            if deep {
                assert!(covered, "cell {x},{z} should be walkable");
                inside += 1;
            }
            if x == 0 || z == 0 || x == edge - 1 || z == edge - 1 {
                assert!(!covered, "cell {x},{z} is on the tile edge");
            }
        }
    }
    let span = edge - 2 * inset;
    assert_eq!(inside, span * span);
}

#[test]
fn a_tall_box_is_not_crossed_at_floor_height() {
    let tile = bake(&[floor(), obstacle()]);
    let center = (16_000, 2_200, 16_000);
    let at = polygon_at(&tile, (center.0, center.2)).expect("obstacle top");
    let top = tile.vertices()[usize::from(at.vertices()[0].get())].y.get();
    assert_eq!(top, 2_200);
    let beside = (18_000 + 200, 16_000);
    assert!(
        !contains(&tile, beside),
        "a point inside the radius of the box is not walkable"
    );
    let clear = (18_000 + 2_000, 16_000);
    assert!(
        contains(&tile, clear),
        "the floor beyond the radius is walkable"
    );
}

#[test]
fn an_unreachable_platform_is_a_separate_component() {
    let boxes = [floor(), platform()];
    let tile = bake(&boxes);
    let ground = polygon_index(&tile, (16_000, 16_000)).expect("ground");
    let deck = polygon_index(&tile, (6_000, 6_000)).expect("platform");
    assert_ne!(
        tile.polygons()[ground].region().span(),
        tile.polygons()[deck].region().span()
    );
    assert!(!same_component(&tile, ground, deck));
    assert!(!oracle_reaches(&boxes, (16_000, 16_000), (6_000, 6_000)));
}

#[test]
fn random_maps_match_the_grid_oracle_and_repeat() {
    let mut rng = Lcg::new(0x4e31_0001);
    for _ in 0..12 {
        let mut boxes = vec![floor()];
        let extras = 3 + rng.next(5);
        for _ in 0..extras {
            boxes.push(random_box(&mut rng));
        }
        let first = bake(&boxes);
        let second = bake(&boxes);
        assert_eq!(first.bits(), second.bits());
        let mut reversed = boxes.clone();
        reversed.reverse();
        assert_eq!(first.bits(), bake(&reversed).bits());
        assert!(polygons_are_convex(&first));
        assert!(polygon_order(&first));
        agree(&first, &boxes);
    }
}

#[test]
fn a_dense_island_field_keeps_the_previous_tile() {
    let mut slot = TileSlot::new();
    let floor_only = [floor()];
    slot.bake(&human(&floor_only)).unwrap();
    let kept = slot.tile().unwrap().bits();
    let hash = slot.tile_hash();
    let islands = islands();
    let err = slot.bake(&zero_radius(&islands)).unwrap_err();
    assert_eq!(err, genos_nav::BakeError::PolyCap);
    assert_eq!(slot.poly_cap(), 1);
    assert_eq!(slot.source_was_simplified(), 0);
    assert_eq!(slot.tile().unwrap().bits(), kept);
    assert_eq!(slot.tile_hash(), hash);
}

fn islands() -> Vec<SolidBox> {
    let mut boxes = Vec::new();
    let pitch = 5 * CELL_MM;
    let size = 4 * CELL_MM;
    let mut z = CELL_MM;
    while z + size < TILE_EDGE_MM {
        let mut x = CELL_MM;
        while x + size < TILE_EDGE_MM {
            boxes.push(SolidBox::try_new(x, 0, z, x + size, 200, z + size).unwrap());
            x += pitch;
        }
        z += pitch;
    }
    boxes
}

fn cell_center(x: i32, z: i32) -> (i32, i32) {
    (x * CELL_MM + CELL_MM / 2, z * CELL_MM + CELL_MM / 2)
}

fn contains(tile: &NavTile, point: (i32, i32)) -> bool {
    polygon_index(tile, point).is_some()
}

fn polygon_at(tile: &NavTile, point: (i32, i32)) -> Option<&genos_nav::Polygon> {
    polygon_index(tile, point).map(|index| &tile.polygons()[index])
}

fn polygon_index(tile: &NavTile, point: (i32, i32)) -> Option<usize> {
    tile.polygons().iter().position(|polygon| {
        let ring: Vec<(i32, i32)> = polygon
            .vertices()
            .iter()
            .map(|id| {
                let vertex = tile.vertices()[usize::from(id.get())];
                (vertex.x.get(), vertex.z.get())
            })
            .collect();
        point_in_poly(point, &ring)
    })
}

fn point_in_poly(point: (i32, i32), ring: &[(i32, i32)]) -> bool {
    let mut inside = false;
    let mut previous = ring.len() - 1;
    for index in 0..ring.len() {
        let a = ring[previous];
        let b = ring[index];
        let crosses = (a.1 > point.1) != (b.1 > point.1);
        if crosses {
            let dy = i64::from(b.1 - a.1);
            let dx = i64::from(b.0 - a.0);
            let py = i64::from(point.1 - a.1);
            let x_at = i64::from(a.0) + dx * py / dy;
            if i64::from(point.0) < x_at {
                inside = !inside;
            }
        }
        previous = index;
    }
    inside
}

fn same_component(tile: &NavTile, from: usize, to: usize) -> bool {
    let mut seen = vec![false; tile.polygons().len()];
    let mut stack = vec![from];
    seen[from] = true;
    while let Some(index) = stack.pop() {
        if index == to {
            return true;
        }
        for neighbour in tile.polygons()[index].neighbours().iter().flatten() {
            let next = usize::from(neighbour.get());
            if !seen[next] {
                seen[next] = true;
                stack.push(next);
            }
        }
    }
    false
}

/// Brute-force standability. A column's floors are the tops of merged box
/// intervals with room for the agent. A 4-connected step within the climb,
/// after the tile edge is removed, is the oracle. Erosion is a separate
/// chamfer so this check is only used for "no step connects these two tops".
fn oracle_reaches(boxes: &[SolidBox], from: (i32, i32), to: (i32, i32)) -> bool {
    let edge = i32::from(CELLS_PER_EDGE);
    let floors = oracle_floors(boxes);
    let start = cell_of(from);
    let goal = cell_of(to);
    let mut seen = vec![false; floors.len()];
    let mut stack = vec![start];
    seen[start] = true;
    let climb = AgentProfile::walker_human().climb_voxels();
    while let Some(index) = stack.pop() {
        if index == goal {
            return true;
        }
        let x = index % usize::try_from(edge).unwrap();
        let z = index / usize::try_from(edge).unwrap();
        let here = floors[index];
        for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let nx = i32::try_from(x).unwrap() + dx;
            let nz = i32::try_from(z).unwrap() + dz;
            if nx < 0 || nz < 0 || nx >= edge || nz >= edge {
                continue;
            }
            let next = usize::try_from(nx + nz * edge).unwrap();
            if seen[next] {
                continue;
            }
            let Some(floor_y) = here else { continue };
            let Some(next_y) = floors[next] else { continue };
            if (next_y - floor_y).abs() <= climb {
                seen[next] = true;
                stack.push(next);
            }
        }
    }
    false
}

fn oracle_floors(boxes: &[SolidBox]) -> Vec<Option<i32>> {
    let edge = usize::from(CELLS_PER_EDGE);
    let mut floors = vec![None; edge * edge];
    let height = AgentProfile::walker_human().height_voxels();
    for z in 0..edge {
        for x in 0..edge {
            if x == 0 || z == 0 || x + 1 == edge || z + 1 == edge {
                continue;
            }
            let center_x = i32::try_from(x).unwrap() * CELL_MM + CELL_MM / 2;
            let center_z = i32::try_from(z).unwrap() * CELL_MM + CELL_MM / 2;
            floors[x + z * edge] = stand_voxel(boxes, center_x, center_z, height);
        }
    }
    floors
}

fn stand_voxel(boxes: &[SolidBox], x: i32, z: i32, height: i32) -> Option<i32> {
    let mut intervals = Vec::new();
    for solid in boxes {
        if solid.min_x().get() <= x
            && x < solid.max_x().get()
            && solid.min_z().get() <= z
            && z < solid.max_z().get()
        {
            let smin = solid.min_y().get() / 200;
            let smax = solid.max_y().get() / 200;
            intervals.push((smin, smax));
        }
    }
    intervals.sort_unstable();
    let mut merged: Vec<(i32, i32)> = Vec::new();
    for (smin, smax) in intervals {
        if let Some(last) = merged.last_mut() {
            if smin <= last.1 {
                last.1 = last.1.max(smax);
                continue;
            }
        }
        merged.push((smin, smax));
    }
    let mut best = None;
    for (index, (_, top)) in merged.iter().enumerate() {
        let ceiling = merged.get(index + 1).map_or(0xffff, |next| next.0);
        if ceiling - top >= height {
            best = Some(*top);
        }
    }
    best
}

fn cell_of(point: (i32, i32)) -> usize {
    let edge = usize::from(CELLS_PER_EDGE);
    let x = usize::try_from(point.0.div_euclid(CELL_MM)).unwrap();
    let z = usize::try_from(point.1.div_euclid(CELL_MM)).unwrap();
    x + z * edge
}

fn agree(tile: &NavTile, boxes: &[SolidBox]) {
    let inset = 4;
    let edge = i32::from(CELLS_PER_EDGE);
    for z in inset..edge - inset {
        for x in inset..edge - inset {
            let point = cell_center(x, z);
            if near_solid(boxes, point, 4 * CELL_MM) {
                continue;
            }
            let oracle = stand_voxel(
                boxes,
                point.0,
                point.1,
                AgentProfile::walker_human().height_voxels(),
            );
            let covered = contains(tile, point);
            if oracle.is_some() {
                assert!(covered, "oracle walkable at {x},{z} missing from the mesh");
            } else {
                assert!(!covered, "mesh covers a blocked cell {x},{z}");
            }
        }
    }
}

fn near_solid(boxes: &[SolidBox], point: (i32, i32), pad: i32) -> bool {
    boxes.iter().skip(1).any(|solid| {
        point.0 + pad > solid.min_x().get()
            && point.0 - pad < solid.max_x().get()
            && point.1 + pad > solid.min_z().get()
            && point.1 - pad < solid.max_z().get()
    })
}

fn polygons_are_convex(tile: &NavTile) -> bool {
    tile.polygons().iter().all(|polygon| {
        let verts: Vec<(i32, i32)> = polygon
            .vertices()
            .iter()
            .map(|id| {
                let vertex = tile.vertices()[usize::from(id.get())];
                (vertex.x.get(), vertex.z.get())
            })
            .collect();
        let n = verts.len();
        (3..=6).contains(&n)
            && (0..n).all(|index| {
                let a = verts[index];
                let b = verts[(index + 1) % n];
                let c = verts[(index + 2) % n];
                let cross = i64::from(b.0 - a.0) * i64::from(c.1 - a.1)
                    - i64::from(c.0 - a.0) * i64::from(b.1 - a.1);
                cross > 0
            })
    })
}

fn polygon_order(tile: &NavTile) -> bool {
    let mut previous = (i32::MIN, i32::MIN, 0u32);
    for polygon in tile.polygons() {
        let mut min_x = i32::MAX;
        let mut min_z = i32::MAX;
        for id in polygon.vertices() {
            let vertex = tile.vertices()[usize::from(id.get())];
            if vertex.x.get() < min_x || (vertex.x.get() == min_x && vertex.z.get() < min_z) {
                min_x = vertex.x.get();
                min_z = vertex.z.get();
            }
        }
        let key = (min_x, min_z, polygon.region().span());
        if key < previous {
            return false;
        }
        previous = key;
    }
    true
}

fn random_box(rng: &mut Lcg) -> SolidBox {
    let origin_x = 2_000 + rng.next(24_000);
    let origin_z = 2_000 + rng.next(24_000);
    let extent_x = 500 + rng.next(3_000);
    let extent_z = 500 + rng.next(3_000);
    let origin_y = 200 + rng.next(1_600);
    let extent_y = 400 + rng.next(1_600);
    SolidBox::try_new(
        origin_x,
        origin_y,
        origin_z,
        origin_x + extent_x,
        origin_y + extent_y,
        origin_z + extent_z,
    )
    .unwrap()
}

struct Lcg(u32);

impl Lcg {
    fn new(seed: u32) -> Self {
        Self(seed)
    }

    fn next(&mut self, bound: i32) -> i32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_903_223);
        let value = (self.0 >> 16) & 0x7fff;
        i32::try_from(value).unwrap() % bound
    }
}
