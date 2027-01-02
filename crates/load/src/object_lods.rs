//! Optional authored replacements for repeated static meshes and assemblies.
use crate::{GltfScene, SidecarLease};
use genos_json::Value;
use std::path::Path;

pub struct ObjectLevels {
    pub proxies: GltfScene,
    pub templates: Vec<ObjectTemplate>,
}

pub struct ObjectTemplate {
    /// Source node names and transforms relative to the first member.
    pub members: Vec<(String, [f32; 16])>,
    /// Maximum projected span in pixels and the proxy node to use.
    pub levels: Vec<(f32, usize)>,
}

fn decode(template: &Value, count: usize) -> Option<ObjectTemplate> {
    let mut members = Vec::new();
    for pair in template.get("members")?.as_array()? {
        let [name, matrix] = pair.as_array()? else {
            return None;
        };
        let mut transform = [0.; 16];
        let entries: &[Value; 16] = matrix.as_array()?.try_into().ok()?;
        for (out, value) in transform.iter_mut().zip(entries) {
            *out = value.as_f64()? as f32;
            if !out.is_finite() {
                return None;
            }
        }
        members.push((name.as_str()?.to_owned(), transform));
    }
    let mut levels = Vec::new();
    for pair in template.get("levels")?.as_array()? {
        let [pixels, node] = pair.as_array()? else {
            return None;
        };
        let threshold = pixels.as_f64()? as f32;
        let index = usize::try_from(node.as_u64()?).ok()?;
        if index >= count || !threshold.is_finite() || threshold <= 0. {
            return None;
        }
        levels.push((threshold, index));
    }
    levels.sort_by(|a, b| a.0.total_cmp(&b.0));
    if levels.is_empty()
        || members.is_empty()
        || members[0].1
            != [
                1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
            ]
    {
        return None;
    }
    Some(ObjectTemplate { members, levels })
}

/// Read the companion of a terrain model. Missing companions keep the source draws.
///
/// # Errors
/// Returns a diagnostic for unreadable geometry or invalid level metadata.
pub fn load_object_levels(source: &Path) -> Result<Option<(ObjectLevels, SidecarLease)>, String> {
    let path = source.with_extension("lod.json");
    let json = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let root = genos_json::parse(&json)?;
    let entries = root
        .get("genos_lods")
        .and_then(Value::as_array)
        .ok_or("missing genos_lods")?;
    let (proxies, lease) = crate::load_gltf_file_scoped(source.with_extension("lod.glb"))
        .map_err(|e| e.to_string())?;
    let templates = entries
        .iter()
        .map(|v| decode(v, proxies.instances.len()))
        .collect::<Option<Vec<_>>>()
        .ok_or("invalid source placement or level")?;
    Ok(Some((ObjectLevels { proxies, templates }, lease)))
}
