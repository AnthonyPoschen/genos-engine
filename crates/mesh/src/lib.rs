//! Triangle meshes on the CPU: the triangle soup every tracer and baker shares, and
//! an in-repo bounding volume hierarchy (ADR 0007) for ray and closest-point queries.
//!
//! The CPU reference tracer, import-time bakers and GPU landscape shadows share the BVH.

mod bvh;
mod triangle;

pub use bvh::{Bvh, RayHit};
pub use triangle::{Aabb, MeshTriangle};
