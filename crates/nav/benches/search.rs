//! Warm A* query on a two-tile floor. The print is this machine, not the owner's PC.

use std::process::ExitCode;
use std::time::Instant;

use genos_nav::{
    AStarFunnel, AgentProfile, BakeInput, Budget, Millimetre, NavGraph, NavMesh, Planner, Query,
    SearchStep, SolidBox, TILE_EDGE_MM,
};

fn main() -> ExitCode {
    const LOOPS: u32 = 2_000;
    let Ok(floor) = SolidBox::try_new(0, 0, 0, TILE_EDGE_MM * 2, 200, TILE_EDGE_MM) else {
        return ExitCode::from(1);
    };
    let boxes = [floor];
    let mut mesh = NavMesh::new();
    for tile_x in 0..2 {
        let input = BakeInput {
            profile: AgentProfile::walker_human(),
            tile_x,
            tile_z: 0,
            origin_y: Millimetre::new(0),
            boxes: &boxes,
        };
        if mesh.bake(&input).is_err() {
            eprintln!("bake failed");
            return ExitCode::from(1);
        }
    }
    let query = Query {
        start_x: Millimetre::new(4_000),
        start_y: Millimetre::new(200),
        start_z: Millimetre::new(16_000),
        goal_x: Millimetre::new(48_000),
        goal_y: Millimetre::new(200),
        goal_z: Millimetre::new(16_000),
    };
    let mut planner = AStarFunnel::new();
    let mut budget = Budget {
        expansions_left: 10_000,
    };
    let first = planner.search(NavGraph::Ground(&mesh), &query, &mut budget);
    planner.recycle(first);
    let started = Instant::now();
    let mut points = 0usize;
    for _ in 0..LOOPS {
        budget.expansions_left = 10_000;
        let step = planner.search(NavGraph::Ground(&mesh), &query, &mut budget);
        let SearchStep::Found(corridor) = step else {
            eprintln!("search failed");
            return ExitCode::from(1);
        };
        points = corridor.points().len();
        planner.recycle(SearchStep::Found(corridor));
    }
    let elapsed = started.elapsed();
    println!(
        "warm_query_ns={} points={points} nodes={}",
        elapsed.as_nanos() / u128::from(LOOPS),
        mesh.node_count()
    );
    ExitCode::from(0)
}
