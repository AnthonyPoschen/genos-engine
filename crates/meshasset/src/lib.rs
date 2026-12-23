//! The bundled mesh asset: one engine type that holds a mesh's parts, levels
//! of detail, material slots with their texture maps, rig, animation clips and
//! collision shapes.
//!
//! It is content, not a prefab. A prefab or a scene object refers to a mesh
//! asset by name, so an edit to the asset reaches every instance. This crate
//! is data, edit commands and checks; it draws nothing. Parts, materials,
//! textures and clips are named by reference, and the host says which exist
//! when it wants those references resolved ([`Known`]); what it does not say
//! is listed as not checked, never as clean. The record is
//! `docs/systems/mesh-asset.md`.

mod check;
mod commands;
mod load;
mod model;
mod tint;

pub use check::{check, Finding, Known, Report};
pub use tint::{apply_tint, MAX_TINTS};
pub use model::{
    AssemblyPart, Attach, Bone, Clip, DensityTag, Form, GeometryMode, Layer, Lod, Map, MeshAsset,
    Part, Shape, Slot,
};

/// The mesh asset documents held open, by name.
pub type Documents = genos_docstore::Store<MeshAsset>;
