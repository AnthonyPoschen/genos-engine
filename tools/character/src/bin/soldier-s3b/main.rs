mod bind;
mod correctives;
mod hand;
mod openings;
use clap::{Parser, Subcommand};
use genos_character::{
    author::{export, positions, run},
    geometry::mean,
    layer_gaps::Mesh,
    skin::{mirror, Weights},
    Result, Vec3,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
};
#[derive(Parser)]
/// Bind and inspect the dressed S3b soldier.
struct Cli {
    #[command(subcommand)]
    command: Task,
}
#[derive(Subcommand)]
enum Task {
    Correctives(correctives::Args),
    Openings(openings::Args),
    Bind(bind::Args),
    /// Probe layer contacts and apply hand-sculpted corrective strokes.
    HandFix(hand::Args),
}
fn swap(name: &str) -> String {
    if let Some(p) = name.strip_suffix("_l") {
        format!("{p}_r")
    } else if let Some(p) = name.strip_suffix("_r") {
        format!("{p}_l")
    } else {
        name.to_owned()
    }
}
fn roots(mesh: &Mesh, doc: &Value) -> Result<Vec<String>> {
    let mut out = vec![String::new(); mesh.ids.len()];
    for part in array(&doc["mesh"]["parts"])? {
        let name = text(&part["name"])?;
        let mut root = name;
        for _ in 0..mesh.parts.len() {
            let Some(parent) = mesh.parts.get(root).and_then(|p| p["parent"].as_str()) else {
                break;
            };
            root = parent;
        }
        for i in mesh.direct(name)? {
            if out[i].is_empty() {
                out[i] = root.into();
            }
        }
    }
    Ok(out)
}
fn text(v: &Value) -> Result<&str> {
    v.as_str()
        .ok_or_else(|| format!("expected string, got {v}").into())
}
fn array(v: &Value) -> Result<&[Value]> {
    Ok(v.as_array().ok_or("missing array")?)
}
fn rows(v: &mut Value) -> Result<&mut Vec<Value>> {
    Ok(v.as_array_mut().ok_or("missing rows")?)
}
fn number(v: &Value) -> Result<f64> {
    Ok(v.as_f64().ok_or("expected number")?)
}
fn index(m: &Mesh, v: &Value) -> Result<usize> {
    Ok(*m
        .index
        .get(&v.as_u64().ok_or("vertex")?)
        .ok_or("missing vertex")?)
}
fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn write(path: &Path, v: &Value) -> Result<()> {
    fs::write(path, serde_json::to_vec(v)?)?;
    Ok(())
}
fn main() -> Result<()> {
    match Cli::parse().command {
        Task::Bind(args) => bind::execute(&args),
        Task::Openings(args) => openings::execute(&args),
        Task::Correctives(args) => correctives::execute(&args),
        Task::HandFix(args) => hand::execute(&args),
    }
}
