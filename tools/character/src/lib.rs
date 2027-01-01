//! Shared, double-precision calculations for offline character authoring.
pub use glam::{DMat3 as Mat3, DQuat as Quat, DVec3 as Vec3};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub mod joint_limits;
mod solve;
pub use solve::least_squares;
pub mod author;
pub mod deformation;
pub mod deformation_map;
pub mod document;
pub mod geometry;
pub mod human_bend;
pub mod human_checks;
pub mod layer_gaps;
pub mod neck;
pub mod poses;
pub mod skin;
pub mod surface_check;
pub mod template;
