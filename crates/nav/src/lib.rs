//! Navigation-mesh bake, stage N1 of ADR 0043.
//!
//! One tile is built from axis-aligned solids. Vertices are integer
//! millimetres. Regions come from the monotone sweep, and each region id is
//! the span that opened it. The planner, the funnel, further tiles, and the
//! debug binary are later stages. This crate does not call Vulkan and it does
//! not own `step`.
//!
//! - Replicated state: none in this stage. The mesh stays on the authority.
//!   `NavIntent` is a later stage.
//! - Authority: the process that bakes the tile. A later server is the only
//!   writer. This crate does not check which process called it.
//! - Prediction / rollback: none. A published tile is replaced only by a
//!   finished bake.
//! - Determinism: the same solids, profile, and tile index produce the same
//!   millimetre bytes. Span order is +X then +Z. Polygon order is
//!   (minimum vertex x, minimum vertex z, region id).
//! - Headless server: no window, no Vulkan, no threads.

#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

mod bake;
mod contour;
mod heightfield;
mod polymesh;
mod profile;
mod region;
mod tile;

pub use bake::{BakeError, BakeInput, TileSlot};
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
