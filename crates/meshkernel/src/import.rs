//! Import a glTF file (through the engine's loader) as an editable mesh, for
//! reading outside meshes such as scanned references into a corpus. Each
//! glTF mesh becomes a part; vertices the file split along UV or normal
//! seams are welded back by position so the surface is one piece again.

use std::collections::BTreeMap;

use crate::Mesh;

/// A position rounded to `grid` units, as a weld key.
fn key(p: [f64; 3], grid: f64) -> [i64; 3] {
    #[expect(clippy::as_conversions, reason = "a rounded coordinate on a weld grid")]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "coordinates are far inside i64"
    )]
    p.map(|c| (c / grid).round() as i64)
}

/// Column-major 4×4 applied to a point.
fn transform(matrix: &[f32; 16], point: [f32; 3]) -> [f64; 3] {
    let cols = matrix.map(f64::from);
    let at = point.map(f64::from);
    [0, 1, 2].map(|row| {
        cols[row] * at[0] + cols[4 + row] * at[1] + cols[8 + row] * at[2] + cols[12 + row]
    })
}

/// Read every mesh instance of the file's scene, welded within `weld` (world
/// units; 0 welds only identical positions).
///
/// # Errors
/// The file doesn't load, or holds no triangles.
pub fn gltf(path: &std::path::Path, weld: f64) -> Result<Mesh, String> {
    let scene =
        genos_load::load_gltf_file(path).map_err(|e| format!("{}: {e:?}", path.display()))?;
    let grid = if weld > 0.0 { weld } else { 1e-9 };
    let mut mesh = Mesh::new();
    let mut ids: BTreeMap<[i64; 3], u64> = BTreeMap::new();
    for (k, instance) in scene.instances.iter().enumerate() {
        let Some(source) = scene.meshes.get(instance.mesh) else {
            continue;
        };
        let mut faces = Vec::new();
        for prim in &source.primitives {
            let local: Vec<u64> = prim
                .positions
                .iter()
                .map(|p| {
                    let w = transform(&instance.transform, *p);
                    *ids.entry(key(w, grid))
                        .or_insert_with(|| mesh.add_vertex(w))
                })
                .collect();
            for tri in prim.indices.as_chunks::<3>().0 {
                let corners: Vec<u64> = tri
                    .iter()
                    .filter_map(|i| usize::try_from(*i).ok().and_then(|i| local.get(i).copied()))
                    .collect();
                if let Ok(f) = mesh.add_face(corners) {
                    faces.push(f);
                }
            }
        }
        if faces.is_empty() {
            continue;
        }
        let base = instance
            .node_name
            .clone()
            .or_else(|| source.name.clone())
            .unwrap_or_else(|| format!("mesh{k}"));
        let mut name = base.clone();
        let mut n = 2;
        while mesh.parts.contains_key(&name) {
            name = format!("{base}_{n}");
            n += 1;
        }
        mesh.add_part(&name, None, &[], &faces)?;
    }
    if mesh.model.faces.is_empty() {
        return Err(format!("{} holds no triangles", path.display()));
    }
    Ok(mesh)
}
