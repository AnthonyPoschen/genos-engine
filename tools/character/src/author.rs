//! Native command batches and rest/posed vertex alignment for authoring tools.
use crate::{
    joint_limits::qeuler,
    layer_gaps::{load, Mesh},
    Quat, Result, Vec3,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    path::Path,
    process::{Command, Stdio},
};
/// # Errors
/// Rejects command failures, malformed replies and incomplete batches.
pub fn run(tool: &Path, doc: &Path, cmds: &[Value], save: bool) -> Result<Vec<Value>> {
    let mut child = Command::new(tool)
        .arg(doc)
        .args(["-", "--full"])
        .args((!save).then_some("--no-save"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    serde_json::to_writer(child.stdin.take().ok_or("no stdin")?, cmds)?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(format!("mesh_do failed: {}", out.status).into());
    }
    let mut reply = serde_json::Deserializer::from_slice(&out.stdout)
        .into_iter::<Value>()
        .next()
        .ok_or("empty reply")??;
    let rows = reply["replies"].take();
    let values = if let Value::Array(values) = rows {
        values
    } else {
        vec![reply]
    };
    if values.len() != cmds.len() {
        return Err("missing replies".into());
    }
    Ok(values)
}
/// # Errors
/// Fails if the temporary export or its geometry cannot be read.
pub fn export(tool: &Path, doc: &Path) -> Result<(Value, Mesh)> {
    let dir = tempfile::tempdir()?;
    let path = dir
        .path()
        .join(doc.file_name().ok_or("document name")?)
        .with_extension("json");
    run(tool, doc, &[json!({"command":"save","path":path})], false)?;
    Ok((serde_json::from_slice(&fs::read(&path)?)?, load(&path)?))
}
/// # Errors
/// Rejects missing or unknown vertex IDs.
pub fn positions(mesh: &Mesh, reply: &Value) -> Result<Vec<Vec3>> {
    let mut pos = mesh.pos.clone();
    for row in reply["vertices"]
        .as_array()
        .ok_or("missing pose vertices")?
    {
        let (id, point) = if row.is_object() {
            (&row["id"], row["position"].clone())
        } else {
            (&row[0], json!([row[1], row[2], row[3]]))
        };
        pos[*mesh
            .index
            .get(&id.as_u64().ok_or("vertex id")?)
            .ok_or("unknown vertex")?] = serde_json::from_value(point)?;
    }
    Ok(pos)
}
/// # Errors
/// Rejects tracks without a bone or invalid Euler angles.
pub fn rotations(clip: &Value) -> Result<HashMap<String, Quat>> {
    let mut local = HashMap::new();
    for t in clip["tracks"].as_array().ok_or("missing tracks")? {
        let key = &t["keys"][0]["rotation"];
        let q = if key.is_null() {
            Quat::IDENTITY
        } else {
            qeuler(serde_json::from_value(key.clone())?)
        };
        local.insert(t["bone"].as_str().ok_or("bone")?.to_owned(), q);
    }
    Ok(local)
}
/// # Errors
/// Rejects disconnected or cyclic hierarchies.
pub fn parent<S: std::hash::BuildHasher>(
    bones: &[Value],
    local: &HashMap<String, Quat, S>,
    bone: &str,
) -> Result<Quat> {
    let mut joint = bones
        .iter()
        .find(|b| b["name"] == bone)
        .ok_or("missing driver")?;
    let mut world = Quat::IDENTITY;
    for _ in bones {
        let Some(key) = joint["parent"].as_str() else {
            return Ok(world);
        };
        world = local.get(key).copied().unwrap_or(Quat::IDENTITY) * world;
        joint = bones
            .iter()
            .find(|b| b["name"] == key)
            .ok_or("missing parent")?;
    }
    Err("cyclic bone chain".into())
}
#[must_use]
pub fn angle(rot: Quat, axis: Vec3) -> f64 {
    let q = if rot.w < 0. { -rot } else { rot };
    2. * Vec3::new(q.x, q.y, q.z).dot(axis).atan2(q.w).to_degrees()
}
