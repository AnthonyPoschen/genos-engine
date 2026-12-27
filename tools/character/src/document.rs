//! Execute a batch on a private copy of a native document.
use crate::Result;
use genos_meshkernel::{document::Documents, Mesh};
use serde_json::Value;
use std::{
    path::Path,
    process::{Command, Stdio},
};
/// # Errors
/// Returns document, protocol and execution failures.
pub fn execute(doc: &Path, commands: &Value, external: Option<&Path>) -> Result<Value> {
    if let Some(tool) = external {
        let mut child = Command::new(tool)
            .arg(doc)
            .args(["-", "--no-save", "--full"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        serde_json::to_writer(child.stdin.take().ok_or("no pipe")?, commands)?;
        let out = child.wait_with_output()?;
        if !out.status.success() {
            return Err(format!("{} failed: {}", tool.display(), out.status).into());
        }
        // A save or import may append a status line after the protocol reply.
        return Ok(serde_json::Deserializer::from_slice(&out.stdout)
            .into_iter::<Value>()
            .next()
            .ok_or("empty mesh_do reply")??);
    }
    let mesh = if doc.exists() {
        Mesh::load_file(doc)?
    } else {
        Mesh::new()
    };
    let mut docs = Documents::new();
    let name = doc
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("character");
    docs.open(name, mesh)?;
    let request = genos_json::parse(&serde_json::to_string(commands)?)?;
    let response = docs.execute(name, "agent", &request, None)?;
    Ok(serde_json::from_str(&genos_json::encode(&response))?)
}
/// # Errors
/// Rejects missing or extra responses as well as execution failures.
pub fn batch(doc: &Path, commands: &[Value], external: Option<&Path>) -> Result<Vec<Value>> {
    let response = execute(doc, &Value::Array(commands.to_vec()), external)?;
    let replies = response["replies"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| vec![response]);
    if replies.len() != commands.len() {
        return Err("incomplete mesh replies".into());
    }
    Ok(replies)
}
