//! Navigation mesh and the first planner, stages N1 and N2 of ADR 0043.
//!
//! Tiles are built from axis-aligned solids. Vertices are integer millimetres.
//! A floor that continues into the next tile keeps a border portal on the
//! shared edge. `AStarFunnel` searches the polygon graph and pulls a funnel
//! through that corridor. A corner keeps the portal vertex's height. This
//! crate does not call Vulkan and it does not own `step`.
//!
//! - Replicated state: none in this stage. The mesh and the planner stay on
//!   the authority. `NavIntent` is a later stage.
//! - Authority: the process that bakes and searches. A later server is the
//!   only writer. This crate does not check which process called it.
//! - Prediction / rollback: none. A published tile is replaced only by a
//!   finished bake. A search does not predict a pose.
//! - Determinism: the same solids, profile, and tile index produce the same
//!   millimetre bytes. The same query pops nodes in `(f, g, node id)` order.
//!   Span order is +X then +Z. Polygon order is (minimum vertex x, minimum
//!   vertex z, region id). Node order is (tile x, tile z, polygon index).
//! - Headless server: no window, no Vulkan, no threads. The bake and the
//!   search run the same way.

#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

mod bake;
mod contour;
mod heightfield;
mod mesh;
mod planner;
mod polymesh;
mod profile;
mod region;
mod tile;

pub use bake::{BakeError, BakeInput, TileSlot};
pub use mesh::NavMesh;
pub use planner::{
    edge_cost_mm, heuristic_mm, AStarFunnel, Budget, Corridor, NavGraph, Planner, PlannerId, Query,
    SearchStep, VolumeGraph,
};
pub use profile::{AgentProfile, ProfileId};
pub use tile::{Millimetre, NavTile, Polygon, PolygonId, RegionId, SolidBox, Vertex, VertexId};

/// Tile edge. ADR 0043: 32 m.
pub const TILE_EDGE_MM: i32 = 32_000;
/// Voxel size on X and Z. ADR 0043: 0.25 m.
pub const CELL_MM: i32 = 250;
/// Voxel height. ADR 0043: 0.20 m.
pub const CELL_HEIGHT_MM: i32 = 200;
/// `TILE_EDGE_MM / CELL_MM`.
pub const CELLS_PER_EDGE: u16 = 128;
/// A tile that would emit more than this fails and keeps the previous tile.
pub const MAX_POLYGONS: usize = 256;
