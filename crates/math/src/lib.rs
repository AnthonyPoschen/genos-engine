//! Positions, directions, and rotations for movement, and the closed forms
//! for a participating medium.
//!
//! Vector components are `f32`. Matrices are column-major. `A * B` applies `B` first.
//! Y is up. The values are plain `Copy` values, and the operations do not allocate.
//! The medium closed forms are `f64`, with `f32` wrappers for the renderer.
//! Exposure curves are [`tonemap`]. The proposed bloom chain is [`bloom`].

pub mod bloom;
pub mod brdf;
pub mod curvature;
mod floor;
pub mod joint_limit;
mod mat;
mod media;
pub mod optics;
mod quat;
pub mod tonemap;
mod vec;

pub use floor::floor_i32;
pub use mat::{Mat3, Mat4};
pub use media::{
    f32_from_f64, height_fog_density, height_fog_density_f32, height_optical_depth, height_optical_depth_f32,
    homogeneous_inscatter, homogeneous_inscatter_f32, phase_hg, phase_hg_f32, transmittance,
    transmittance_f32, HEIGHT_FOG_HORIZONTAL_COS,
};
pub use quat::Quat;
pub use vec::{Vec2, Vec3, Vec4};
