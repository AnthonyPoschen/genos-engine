//! Automatic sidecar `.gcook` Nanite [`ClusterDag`] lookup for `.glb`/`.gltf` files.
//!
//! When `<asset>.gcook` sits next to `<asset>.glb` (or `.gltf`) and its SHA-256
//! trailer and `asset_id` match the source file's SHA-256, [`load_sidecar_gcook`]
//! decodes its per-primitive [`ClusterDag`]s and indexes them by exact primitive
//! geometry digest so every renderer import (`World::add_gltf`,
//! `World::add_landscape_instances`, etc.) streams cooked DAGs automatically
//! without changing [`GltfScene`] struct literals.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

use crate::cluster_dag::ClusterDag;
use crate::cooked::read_geometry;
use crate::gltf::{GltfScene, Primitive};
use crate::sha256;

/// Resolve a logical model name without replacing a present editable source.
#[must_use]
pub fn model_path(path: &Path) -> PathBuf {
    if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("glb") || ext.eq_ignore_ascii_case("gltf"))
        && matches!(path.try_exists(), Ok(false))
    {
        let cooked = sidecar_path_for(path);
        if cooked.is_file() {
            return cooked;
        }
    }
    path.to_owned()
}

pub(crate) fn load_runtime(path: &Path) -> Result<GltfScene, crate::LoadError> {
    use crate::{ByteSource, FileSource, LoadError};
    let bytes = FileSource::new(path).read_bytes()?;
    let model = crate::runtime_model::Model::open(&bytes).map_err(|_| LoadError::Unrecognized)?;
    let geometry = model.geometry().map_err(|_| LoadError::Unrecognized)?;
    if !geometry.starts_with(b"GCK1") {
        return Err(LoadError::Unrecognized);
    }
    let decoded = read_geometry(&geometry, true).map_err(|_| LoadError::Unrecognized)?;
    drop(geometry);
    let scene = model.scene().map_err(|_| LoadError::Unrecognized)?;
    if register(&scene, decoded.cluster_dags) == 0 {
        return Err(LoadError::Unrecognized);
    }
    Ok(scene)
}

type PrimitiveKey = (u64, u64);

static SIDECAR_DAGS: OnceLock<RwLock<HashMap<PrimitiveKey, Arc<ClusterDag>>>> = OnceLock::new();

fn registry() -> &'static RwLock<HashMap<PrimitiveKey, Arc<ClusterDag>>> {
    SIDECAR_DAGS.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Return the sidecar `.gcook` path next to a `.glb`/`.gltf` source file.
#[must_use]
pub fn sidecar_path_for(gltf_path: &Path) -> PathBuf {
    gltf_path.with_extension("gcook")
}

#[inline]
fn mix64(mut h: u64, v: u64) -> u64 {
    h ^= v;
    h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^ (h >> 30)
}

/// Deterministic 128-bit content key over a [`Primitive`]'s geometry buffers.
#[must_use]
pub fn primitive_dag_key(primitive: &Primitive) -> PrimitiveKey {
    let p_len = u64::try_from(primitive.positions.len()).unwrap_or(0);
    let i_len = u64::try_from(primitive.indices.len()).unwrap_or(0);
    let n_len = u64::try_from(primitive.normals.len()).unwrap_or(0);
    let u_len = u64::try_from(primitive.texcoords.len()).unwrap_or(0);
    let mut h0 = mix64(0x243F_6A88_85A3_08D3, p_len);
    let mut h1 = mix64(0x1319_8A2E_0370_7344, i_len);
    h0 = mix64(h0, n_len);
    h1 = mix64(h1, u_len);

    for p in &primitive.positions {
        let a = u64::from(p[0].to_bits()) | (u64::from(p[1].to_bits()) << 32);
        let b = u64::from(p[2].to_bits());
        h0 = mix64(h0, a);
        h1 = mix64(h1, b);
    }
    for pair in primitive.indices.chunks(2) {
        let lo = u64::from(pair[0]);
        let hi = pair.get(1).copied().map_or(0, u64::from);
        let packed = lo | (hi << 32);
        h0 = mix64(h0, packed);
        h1 = mix64(h1, packed.rotate_left(17));
    }
    for n in &primitive.normals {
        let a = u64::from(n[0].to_bits()) | (u64::from(n[1].to_bits()) << 32);
        let b = u64::from(n[2].to_bits());
        h0 = mix64(h0, a.rotate_left(7));
        h1 = mix64(h1, b);
    }
    for uv in &primitive.texcoords {
        let a = u64::from(uv[0].to_bits()) | (u64::from(uv[1].to_bits()) << 32);
        h0 = mix64(h0, a);
        h1 = mix64(h1, a.rotate_right(13));
    }
    (h0, h1)
}

/// If a valid, up-to-date sidecar `<file>.gcook` exists next to `gltf_path`,
/// decode and register its per-primitive [`ClusterDag`]s. Returns the number
/// of registered primitives (0 if absent, stale, or invalid).
#[must_use]
pub fn load_sidecar_gcook(gltf_path: &Path, source_bytes: &[u8], scene: &GltfScene) -> usize {
    let sidecar = sidecar_path_for(gltf_path);
    if !sidecar.is_file() {
        return 0;
    }
    let Ok(bytes) = std::fs::read(&sidecar) else {
        return 0;
    };
    let Ok(decoded) = read_geometry(&bytes, true) else {
        return 0;
    };
    if decoded.cluster_dags.is_empty() {
        return 0;
    }
    if decoded.asset_id != sha256(source_bytes) {
        return 0;
    }
    let Ok(uris) = crate::gltf_external_uris(source_bytes) else { return 0 };
    let dir = gltf_path.parent().unwrap_or_else(|| Path::new("."));
    if decoded.inputs.len() != uris.len() + 1
        || uris.iter().zip(decoded.inputs.iter().skip(1)).any(|(uri, (name, hash))| {
            uri != name || !std::fs::read(dir.join(uri)).is_ok_and(|data| sha256(&data) == *hash)
        })
    {
        return 0;
    }
    register(scene, decoded.cluster_dags)
}

fn register(scene: &GltfScene, dags: Vec<ClusterDag>) -> usize {
    let non_empty: Vec<&Primitive> = scene
        .meshes
        .iter()
        .flat_map(|m| m.primitives.iter())
        .filter(|p| !p.positions.is_empty() && p.indices.len() >= 3)
        .collect();
    if non_empty.len() != dags.len() {
        return 0;
    }

    let entries: Vec<(PrimitiveKey, Arc<ClusterDag>)> = non_empty
        .into_iter()
        .zip(dags)
        .filter(|(_, dag)| !dag.clusters.is_empty())
        .map(|(prim, dag)| (primitive_dag_key(prim), Arc::new(dag)))
        .collect();
    let count = entries.len();
    if count == 0 {
        return 0;
    }
    if let Ok(mut guard) = registry().write() {
        for (key, dag) in entries {
            guard.insert(key, dag);
        }
    }
    count
}

/// Look up a pre-cooked sidecar [`ClusterDag`] matching `primitive`, if loaded.
#[must_use]
pub fn lookup_sidecar_dag(primitive: &Primitive) -> Option<Arc<ClusterDag>> {
    let guard = registry().read().ok()?;
    if guard.is_empty() {
        return None;
    }
    let key = primitive_dag_key(primitive);
    guard.get(&key).cloned()
}

/// Register a cooked [`ClusterDag`] directly for `primitive` (used by tests).
pub fn register_sidecar_dag(primitive: &Primitive, dag: Arc<ClusterDag>) {
    let key = primitive_dag_key(primitive);
    if let Ok(mut guard) = registry().write() {
        guard.insert(key, dag);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_path_replaces_glb_extension_with_gcook() {
        assert_eq!(
            sidecar_path_for(Path::new("assets/world/region/approach.glb")),
            PathBuf::from("assets/world/region/approach.gcook")
        );
    }

    #[test]
    fn primitive_key_is_deterministic_and_sensitive_to_geometry() {
        let a = Primitive {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            indices: vec![0, 1, 2],
            ..Primitive::default()
        };
        let mut b = a.clone();
        assert_eq!(primitive_dag_key(&a), primitive_dag_key(&b));
        b.positions[2][1] = 1.5;
        assert_ne!(primitive_dag_key(&a), primitive_dag_key(&b));
    }
}
