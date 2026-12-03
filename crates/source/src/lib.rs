//! Agent-editable source assets (ADR 0044).
//!
//! A directory holds `asset.gsrc` plus one text file per mesh, material, rig
//! and animation clip. Textures and any primitive over [`TEXT_VERTEX_MAX`]
//! vertices are content-addressed blobs named by their SHA-256. Re-encoding a
//! document produces the same bytes.
//!
//! The cook does not read this directory. [`to_import`] builds the import
//! document the cook already accepts. Cooked `.gcook`, `.gskin`, `.gtex` and
//! the GMT1 material record stay cook outputs.
//!
//! `genos-source check DIR` prints a one-line summary or the reason the
//! directory was refused. `genos-source rewrite DIR` writes the canonical bytes
//! back. There is no environment variable.
//!
//! Failure modes, and the check that reports them:
//!
//! - bad header or version — `genos-source check` (`gsrc header`)
//! - hash mismatch — `genos-source check` (`hash …`)
//! - path that leaves the directory — `genos-source check` (`path …`)
//! - unknown id, bad lengths, non-finite number — `genos-source check`
//!
//! An animation clip here is a skin clip. It is not the PCM clip in `CONTEXT.md`.
//!
//! - Replicated state: none. The directory is a local file.
//! - Authority: the machine that has the directory.
//! - Prediction / rollback: none.
//! - Determinism: the same bytes decode to the same asset, and encoding that asset repeats the bytes.
//! - Headless server: the directory can be read with no GPU. This crate does not upload textures.

mod convert;
mod decode;
mod edit;
mod encode;
mod error;
mod model;
mod text;

pub use convert::{from_import, from_scene, from_triangles, import_path, to_import, to_scene};
pub use decode::read_dir;
pub use edit::{apply_edit, Edit};
pub use encode::{encode_files, write_dir};
pub use error::SourceError;
pub use model::{
    validate, KeptJson, MapSlot, SlotRef, SourceAsset, SourceChannel, SourceClip, SourceInstance,
    SourceJoint, SourceMaterial, SourceMesh, SourceNote, SourcePrimitive, SourceRig, SourceTexture,
    GSRC_VERSION, TEXT_VERTEX_MAX,
};
pub use text::{format_f32, is_id, parse_f32, tokenize};

/// Files this crate writes, for a reader that wants the closed set.
pub const SOURCE_DIRS: [&str; 8] = [
    "meshes",
    "materials",
    "textures",
    "rigs",
    "clips",
    "weights",
    "buffers",
    "kept",
];
