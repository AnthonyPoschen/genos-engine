//! One-tile bake. The check is the golden hash. The print is local timing.

use std::process::ExitCode;
use std::time::Instant;

use genos_nav::{AgentProfile, BakeInput, Millimetre, SolidBox, TileSlot, TILE_EDGE_MM};

fn main() -> ExitCode {
    let Ok(floor) = SolidBox::try_new(0, 0, 0, TILE_EDGE_MM, 200, TILE_EDGE_MM) else {
        return ExitCode::from(1);
    };
    let Ok(obstacle) = SolidBox::try_new(14_000, 200, 14_000, 18_000, 2_200, 18_000) else {
        return ExitCode::from(1);
    };
    let boxes = [floor, obstacle];
    let input = BakeInput {
        profile: AgentProfile::walker_human(),
        tile_x: 0,
        tile_z: 0,
        origin_y: Millimetre::new(0),
        boxes: &boxes,
    };
    let started = Instant::now();
    let mut slot = TileSlot::new();
    for _ in 0..20 {
        if slot.bake(&input).is_err() {
            eprintln!("bake failed");
            return ExitCode::from(1);
        }
    }
    let elapsed = started.elapsed();
    let Some(hash) = slot.tile_hash() else {
        eprintln!("no tile");
        return ExitCode::from(1);
    };
    let polygons = slot.tile().map_or(0, |tile| tile.polygons().len());
    println!(
        "bake_us={} polygons={polygons} hash={hash:016x}",
        elapsed.as_micros() / 20
    );
    if polygons == 0 {
        eprintln!("empty mesh");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
