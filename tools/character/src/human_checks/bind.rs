//! Validate native bind records and animation masks by name and document ID.
use super::{BTreeMap, BTreeSet, Result, Value, Vec3};

fn joints(bones: &Value) -> Result<BTreeMap<&str, &Value>> {
    bones
        .as_array()
        .ok_or("Missing bones")?
        .iter()
        .map(|b| Ok((b["name"].as_str().ok_or("Missing bone name")?, b)))
        .collect()
}
fn point(v: &Value) -> Result<Vec3> {
    Ok(serde_json::from_value(v.clone())?)
}
/// Check bind and exported influences, returning the names of unused bones.
/// # Errors
/// Returns an error on mismatched binds or missing, duplicate or invalid influences.
pub fn check_skin(
    mesh: &Value,
    bones: &Value,
    max_influences: usize,
    tolerance: f64,
) -> Result<BTreeSet<String>> {
    let skeleton = joints(bones)?;
    let bind = joints(&mesh["bones"])?;
    if !bind.keys().eq(skeleton.keys()) {
        return Err("Mesh and skeleton bone names differ".into());
    }
    for (name, b) in &bind {
        let joint = skeleton[name];
        if joint["parent"] != b["parent"]
            || point(&joint["position"])? != point(&b["position"])?
            || point(&joint["tail"])? != point(&b["tail"])?
        {
            return Err(format!("Bind mismatch at {name}").into());
        }
    }
    let mut unused: BTreeSet<_> = bind.keys().map(|s| (*s).to_owned()).collect();
    let mut vertices = mesh["vertices"]
        .as_array()
        .ok_or("Missing vertices")?
        .iter()
        .map(|v| v[0].as_u64().ok_or("Missing ID"))
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;
    let rows: Vec<(u64, Vec<(String, f64)>)> = serde_json::from_value(mesh["weights"].clone())?;
    for (id, row) in rows {
        let mut seen = BTreeSet::new();
        if !vertices.remove(&id)
            || row.is_empty()
            || row.len() > max_influences
            || !row
                .iter()
                .all(|(name, w)| *w > 0. && bind.contains_key(name.as_str()) && seen.insert(name))
            || (row.iter().map(|(_, w)| w).sum::<f64>() - 1.).abs() >= tolerance
        {
            return Err(format!("Invalid influences on vertex {id} {row:?}").into());
        }
        for name in seen {
            unused.remove(name);
        }
    }
    if !vertices.is_empty() {
        return Err("Expected one influence list for each mesh vertex".into());
    }
    Ok(unused)
}
/// # Errors
/// Rejects missing tracks, mask mismatches and overlaps when disjoint is set.
pub fn check_masks(
    groups: &Value,
    clips: &Value,
    assignments: &Value,
    disjoint: bool,
) -> Result<()> {
    let mut seen = BTreeSet::new();
    for (name, group) in assignments.as_object().ok_or("Missing assignments")? {
        let group = group.as_str().ok_or("Missing group name")?;
        let mask: BTreeSet<String> = serde_json::from_value(groups[group].clone())?;
        let clip = clips
            .as_array()
            .ok_or("Missing clips")?
            .iter()
            .find(|c| c["name"] == *name)
            .ok_or("Missing assigned clip")?;
        let tracks = clip["tracks"]
            .as_array()
            .ok_or("Missing tracks")?
            .iter()
            .map(|t| {
                t["bone"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or("Missing track name")
            })
            .collect::<std::result::Result<BTreeSet<_>, _>>()?;
        if tracks != mask {
            return Err(format!(
                "{name} differs from {group} on {:?}",
                tracks.symmetric_difference(&mask)
            )
            .into());
        }
        if disjoint && !seen.is_disjoint(&mask) {
            return Err(format!(
                "{name} overlaps prior masks on {:?}",
                seen.intersection(&mask)
            )
            .into());
        }
        seen.extend(mask);
    }
    Ok(())
}
/// # Errors
/// Rejects open or multiply used edges in native face loops.
pub fn check_closed(faces: &Value) -> Result<()> {
    let mut edges = BTreeMap::new();
    for f in faces.as_array().ok_or("Missing faces")? {
        let ids: Vec<u64> = serde_json::from_value(f[1].clone())?;
        for (a, b) in ids.iter().zip(ids.iter().cycle().skip(1)) {
            *edges.entry((*a.min(b), *a.max(b))).or_insert(0) += 1;
        }
    }
    for (edge, n) in edges {
        if n != 2 {
            return Err(format!("Edge {edge:?} belongs to {n} faces").into());
        }
    }
    Ok(())
}
/// # Errors
/// Rejects missing or shared skin and hair vertices.
pub fn hair_height(vertices: &Value, skin: &[u64], hair: &[u64]) -> Result<f64> {
    if skin.iter().any(|i| hair.contains(i)) {
        return Err("Hair shares vertices with the skin".into());
    }
    let mut height = BTreeMap::new();
    for v in vertices.as_array().ok_or("Missing vertices")? {
        height.insert(
            v[0].as_u64().ok_or("Missing ID")?,
            v[2].as_f64().ok_or("Missing height")?,
        );
    }
    let crown = |ids: &[u64]| -> Result<f64> {
        if ids.is_empty() {
            return Err("Empty region".into());
        }
        ids.iter().try_fold(f64::NEG_INFINITY, |h, i| {
            Ok(h.max(*height.get(i).ok_or("Missing vertex")?))
        })
    };
    Ok(crown(hair)? - crown(skin)?)
}
/// Unsigned angle in degrees between two bone directions.
/// # Errors
/// Rejects missing or degenerate bones.
pub fn bone_angle(sample: &Value, proximal: &str, distal: &str) -> Result<f64> {
    let bones = joints(&sample["bones"])?;
    let direction = |name: &str| -> Result<Vec3> {
        let b = bones.get(name).ok_or("Missing bone")?;
        let v = point(&b["tail"])? - point(&b["position"])?;
        if !v.is_finite() || v.length() < 1e-9 {
            return Err("Invalid bone length".into());
        }
        Ok(v.normalize())
    };
    Ok(direction(proximal)?
        .angle_between(direction(distal)?)
        .to_degrees())
}
pub use bone_angle as finger_bend;
/// Absolute change from bind, independent of foot pitch.
/// # Errors
/// Rejects invalid foot or toe bones.
pub fn toe_bend(mesh: &Value, sample: &Value, foot: &str, toes: &str) -> Result<f64> {
    Ok((bone_angle(sample, foot, toes)? - bone_angle(mesh, foot, toes)?).abs())
}
