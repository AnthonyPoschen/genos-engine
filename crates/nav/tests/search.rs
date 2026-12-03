//! A* across tiles, the funnel, and a grid reachability oracle.

#![expect(clippy::unwrap_used, reason = "a fixture that fails aborts the test")]
#![expect(clippy::panic, reason = "a fixture that fails aborts the test")]

use genos_nav::{
    edge_cost_mm, AStarFunnel, AgentProfile, BakeInput, Budget, Millimetre, NavGraph, NavMesh,
    Planner, Query, SearchStep, SolidBox, VolumeGraph, TILE_EDGE_MM,
};

fn floor_span(min_x: i32, max_x: i32) -> SolidBox {
    SolidBox::try_new(min_x, 0, 0, max_x, 200, TILE_EDGE_MM).unwrap()
}

fn bake_pair(extra: &[SolidBox]) -> NavMesh {
    let mut boxes = vec![
        floor_span(0, TILE_EDGE_MM * 2),
        floor_span(0, TILE_EDGE_MM * 2),
    ];
    boxes.extend_from_slice(extra);
    let mut mesh = NavMesh::new();
    for tile_x in 0..2 {
        mesh.bake(&BakeInput {
            profile: AgentProfile::walker_human(),
            tile_x,
            tile_z: 0,
            origin_y: Millimetre::new(0),
            boxes: &boxes,
        })
        .unwrap();
    }
    mesh
}

fn query(start_x: i32, start_z: i32, goal_x: i32, goal_z: i32) -> Query {
    Query {
        start_x: Millimetre::new(start_x),
        start_y: Millimetre::new(200),
        start_z: Millimetre::new(start_z),
        goal_x: Millimetre::new(goal_x),
        goal_y: Millimetre::new(200),
        goal_z: Millimetre::new(goal_z),
    }
}

fn run(mesh: &NavMesh, query: &Query) -> SearchStep {
    let mut planner = AStarFunnel::new();
    let mut budget = Budget {
        expansions_left: 10_000,
    };
    planner.search(NavGraph::Ground(mesh), query, &mut budget)
}

fn path_cost(mesh: &NavMesh, nodes: &[u32]) -> u32 {
    let mut cost = 0u32;
    for pair in nodes.windows(2) {
        let from = mesh.centroid(pair[0]).unwrap();
        let to = mesh.centroid(pair[1]).unwrap();
        cost = cost.saturating_add(edge_cost_mm(from, to));
    }
    cost
}

/// Dijkstra with the same tie-break: lower g, then lower node id. f is g.
fn dijkstra(mesh: &NavMesh, start: u32, goal: u32) -> Option<u32> {
    let count = mesh.node_count();
    let mut best = vec![u32::MAX; usize::try_from(count).unwrap()];
    let mut heap: Vec<(u32, u32)> = vec![(0, start)];
    best[usize::try_from(start).unwrap()] = 0;
    while !heap.is_empty() {
        heap.sort_by(|left, right| right.0.cmp(&left.0).then(right.1.cmp(&left.1)));
        let (g, id) = heap.pop().unwrap();
        if g != best[usize::try_from(id).unwrap()] {
            continue;
        }
        if id == goal {
            return Some(g);
        }
        let from = mesh.centroid(id).unwrap();
        for &next in mesh.neighbours(id) {
            let to = mesh.centroid(next).unwrap();
            let next_g = g.saturating_add(edge_cost_mm(from, to));
            let slot = &mut best[usize::try_from(next).unwrap()];
            if next_g < *slot {
                *slot = next_g;
                heap.push((next_g, next));
            }
        }
    }
    None
}

#[test]
fn astar_cost_matches_dijkstra() {
    let mesh = bake_pair(&[]);
    let query = query(4_000, 16_000, 48_000, 16_000);
    let SearchStep::Found(corridor) = run(&mesh, &query) else {
        panic!("expected a corridor");
    };
    let start = corridor.nodes()[0];
    let goal = *corridor.nodes().last().unwrap();
    let oracle = dijkstra(&mesh, start, goal).unwrap();
    assert_eq!(path_cost(&mesh, corridor.nodes()), oracle);
}

#[test]
fn a_corridor_crosses_the_tile_border() {
    let mesh = bake_pair(&[]);
    let query = query(4_000, 16_000, 48_000, 16_000);
    let SearchStep::Found(corridor) = run(&mesh, &query) else {
        panic!("expected a corridor");
    };
    let tiles: Vec<(i32, i32)> = corridor
        .nodes()
        .iter()
        .map(|node| mesh.node_tile(*node).unwrap())
        .collect();
    assert!(tiles.contains(&(0, 0)));
    assert!(tiles.contains(&(1, 0)));
    assert!(corridor.points().len() >= 2);
    let first = corridor.points()[0];
    let last = *corridor.points().last().unwrap();
    assert_eq!(first.x.get(), 4_000);
    assert_eq!(last.x.get(), 48_000);
}

#[test]
fn funnel_is_taut_in_the_corridor() {
    let mesh = bake_pair(&[]);
    let query = query(4_000, 8_000, 48_000, 20_000);
    let SearchStep::Found(corridor) = run(&mesh, &query) else {
        panic!("expected a corridor");
    };
    let points = corridor.points();
    assert!(points.len() >= 2);
    for triple in points.windows(3) {
        let abx = i64::from(triple[1].x.get()) - i64::from(triple[0].x.get());
        let abz = i64::from(triple[1].z.get()) - i64::from(triple[0].z.get());
        let bcx = i64::from(triple[2].x.get()) - i64::from(triple[1].x.get());
        let bcz = i64::from(triple[2].z.get()) - i64::from(triple[1].z.get());
        let turn = abx * bcz - bcx * abz;
        assert_ne!(turn, 0, "a collinear middle point is not taut");
        assert!(
            portal_vertex(
                &mesh,
                corridor.nodes(),
                triple[1].x.get(),
                triple[1].z.get()
            ),
            "a funnel corner must be a portal vertex"
        );
    }
}

fn portal_vertex(mesh: &NavMesh, nodes: &[u32], x: i32, z: i32) -> bool {
    for pair in nodes.windows(2) {
        let Some((left, right)) = mesh.crossing(pair[0], pair[1]) else {
            continue;
        };
        if (left.x.get() == x && left.z.get() == z) || (right.x.get() == x && right.z.get() == z) {
            return true;
        }
    }
    false
}

#[test]
fn an_unreachable_goal_is_none() {
    let wall = SolidBox::try_new(30_000, 0, 0, 34_000, 4_000, TILE_EDGE_MM).unwrap();
    let mesh = bake_pair(&[wall]);
    let query = query(4_000, 16_000, 48_000, 16_000);
    assert!(matches!(run(&mesh, &query), SearchStep::None));
    assert!(dijkstra_unreachable(&mesh, &query));
}

fn dijkstra_unreachable(mesh: &NavMesh, query: &Query) -> bool {
    let Some(start) = mesh.locate(query.start_x, query.start_y, query.start_z) else {
        return true;
    };
    let Some(goal) = mesh.locate(query.goal_x, query.goal_y, query.goal_z) else {
        return true;
    };
    dijkstra(mesh, start, goal).is_none()
}

#[test]
fn a_repeated_query_matches_bytes() {
    let mesh = bake_pair(&[]);
    let query = query(6_000, 4_000, 40_000, 24_000);
    let SearchStep::Found(first) = run(&mesh, &query) else {
        panic!("expected a corridor");
    };
    let SearchStep::Found(second) = run(&mesh, &query) else {
        panic!("expected a corridor");
    };
    assert_eq!(first.nodes(), second.nodes());
    assert_eq!(first.points(), second.points());
}

#[test]
fn a_warm_query_does_not_grow_scratch() {
    let mesh = bake_pair(&[]);
    let query = query(4_000, 16_000, 48_000, 16_000);
    let mut planner = AStarFunnel::new();
    let mut budget = Budget {
        expansions_left: 10_000,
    };
    let first = planner.search(NavGraph::Ground(&mesh), &query, &mut budget);
    planner.recycle(first);
    budget.expansions_left = 10_000;
    let second = planner.search(NavGraph::Ground(&mesh), &query, &mut budget);
    assert!(!planner.scratch_grew());
    assert!(matches!(second, SearchStep::Found(_)));
}

#[test]
fn a_volume_query_is_unsupported() {
    let mesh = bake_pair(&[]);
    let _ = mesh;
    let mut planner = AStarFunnel::new();
    let mut budget = Budget {
        expansions_left: 10,
    };
    let volume = VolumeGraph;
    let step = planner.search(NavGraph::Volume(&volume), &query(1, 1, 2, 2), &mut budget);
    assert!(matches!(step, SearchStep::Unsupported));
    assert_eq!(planner.unsupported(), 1);
}

#[test]
fn every_planner_matches_its_oracle() {
    let mesh = bake_pair(&[]);
    for (sx, sz, gx, gz) in [
        (4_000, 4_000, 8_000, 8_000),
        (4_000, 16_000, 48_000, 16_000),
        (8_000, 24_000, 50_000, 4_000),
    ] {
        let query = query(sx, sz, gx, gz);
        let SearchStep::Found(corridor) = run(&mesh, &query) else {
            panic!("open floor should connect {sx},{sz} to {gx},{gz}");
        };
        let oracle = dijkstra(
            &mesh,
            corridor.nodes()[0],
            *corridor.nodes().last().unwrap(),
        );
        assert_eq!(Some(path_cost(&mesh, corridor.nodes())), oracle);
    }
}

#[test]
fn random_maps_match_grid_bfs() {
    let mut seed = 0x1234_5678u32;
    for _map in 0..4 {
        let mut boxes = vec![floor_span(0, TILE_EDGE_MM * 2)];
        for _ in 0..4 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let column = i32::try_from((seed >> 16) % 14).unwrap() + 1;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let row = i32::try_from((seed >> 16) % 10).unwrap() + 1;
            let min_x = column * 4_000;
            let min_z = row * 2_500;
            boxes.push(
                SolidBox::try_new(min_x, 200, min_z, min_x + 2_000, 2_000, min_z + 1_500).unwrap(),
            );
        }
        let mut mesh = NavMesh::new();
        for tile_x in 0..2 {
            mesh.bake(&BakeInput {
                profile: AgentProfile::walker_human(),
                tile_x,
                tile_z: 0,
                origin_y: Millimetre::new(0),
                boxes: &boxes,
            })
            .unwrap();
        }
        let open = walkable_grid(&mesh);
        let cells: Vec<usize> = open
            .iter()
            .enumerate()
            .filter(|(_, on)| **on)
            .map(|(index, _)| index)
            .collect();
        if cells.len() < 2 {
            continue;
        }
        for sample in 0..6 {
            let start_index = cells[(sample * 3) % cells.len()];
            let goal_index = cells[(sample * 5 + 7) % cells.len()];
            let start = cell_mm(start_index);
            let goal = cell_mm(goal_index);
            let reached = grid_reaches(&mesh, &open, start_index, goal_index);
            let step = run(&mesh, &query(start.0, start.1, goal.0, goal.1));
            let found = matches!(step, SearchStep::Found(_));
            assert_eq!(
                found, reached,
                "seed path {start:?} -> {goal:?} mesh {found} grid {reached}"
            );
        }
    }
}

fn cell_mm(index: usize) -> (i32, i32) {
    let width = 64i32;
    let x = i32::try_from(index).unwrap() % width;
    let z = i32::try_from(index).unwrap() / width;
    (x * 1_000 + 500, z * 1_000 + 500)
}

/// 1 m cells. A cell is open when its centre lies in a published polygon.
/// The BFS does not use polygon neighbours, so a missing border portal shows
/// up as a grid path the search cannot find.
fn walkable_grid(mesh: &NavMesh) -> Vec<bool> {
    let width = 64usize;
    let depth = 32usize;
    let mut open = vec![false; width * depth];
    for (index, cell) in open.iter_mut().enumerate() {
        let (x, z) = cell_mm(index);
        *cell = mesh
            .locate(Millimetre::new(x), Millimetre::new(200), Millimetre::new(z))
            .is_some();
    }
    open
}

fn grid_reaches(mesh: &NavMesh, open: &[bool], start: usize, goal: usize) -> bool {
    let width = 64i32;
    let mut seen = vec![false; open.len()];
    let mut queue = vec![start];
    seen[start] = true;
    let mut head = 0usize;
    while head < queue.len() {
        let current = queue[head];
        head += 1;
        if current == goal {
            return true;
        }
        let x = i32::try_from(current).unwrap() % width;
        let z = i32::try_from(current).unwrap() / width;
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let nx = x + dx;
            let nz = z + dz;
            if nx < 0 || nz < 0 || nx >= width || nz >= 32 {
                continue;
            }
            let next = usize::try_from(nz * width + nx).unwrap();
            let (cx, cz) = cell_mm(current);
            let (east, north) = cell_mm(next);
            let mid_x = i32::midpoint(cx, east);
            let mid_z = i32::midpoint(cz, north);
            let mid_inside = mesh
                .locate(
                    Millimetre::new(mid_x),
                    Millimetre::new(200),
                    Millimetre::new(mid_z),
                )
                .is_some();
            if open[next] && mid_inside && !seen[next] {
                seen[next] = true;
                queue.push(next);
            }
        }
    }
    false
}
