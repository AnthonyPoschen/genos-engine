//! Lightweight template inputs keep vertex order and stable IDs.
use crate::{Result, Vec3};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashMap, fs, path::Path};
#[derive(Deserialize)]
struct Part {
    name: String,
    vertices: Vec<u64>,
}
#[derive(Deserialize)]
struct Raw {
    vertices: Vec<(u64, f64, f64, f64)>,
    #[serde(default)]
    parts: Vec<Part>,
}
#[derive(Deserialize)]
struct Doc {
    mesh: Raw,
}
pub struct Template {
    pub ids: Vec<u64>,
    pub pos: HashMap<u64, Vec3>,
    pub parts: HashMap<String, Vec<u64>>,
}
impl Template {
    /// # Errors
    /// Reports unreadable template files or malformed mesh JSON.
    pub fn load(path: &Path) -> Result<Self> {
        let m = serde_json::from_slice::<Doc>(&fs::read(path)?)?.mesh;
        Ok(Self {
            ids: m.vertices.iter().map(|v| v.0).collect(),
            pos: m
                .vertices
                .into_iter()
                .map(|(id, x, y, z)| (id, Vec3::new(x, y, z)))
                .collect(),
            parts: m.parts.into_iter().map(|p| (p.name, p.vertices)).collect(),
        })
    }
    /// # Errors
    /// Returns an error for a missing part.
    pub fn part(&self, name: &str) -> Result<Vec<u64>> {
        Ok(self
            .parts
            .get(name)
            .ok_or_else(|| format!("unknown part {name}"))?
            .iter()
            .filter(|id| self.pos.contains_key(id))
            .copied()
            .collect())
    }
    /// # Errors
    /// No candidates were supplied.
    pub fn nearest(&self, ids: &[u64], point: Vec3) -> Result<(u64, f64)> {
        ids.iter()
            .map(|id| (*id, self.pos[id].distance_squared(point)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, d)| (id, d.sqrt()))
            .ok_or_else(|| "empty template".into())
    }
}
#[must_use]
pub fn moves(id: u64, delta: Vec3) -> [Value; 2] {
    [
        json!({"command":"select","mode":"vertex","by":"ids","vertices":[id]}),
        json!({"command":"select_move","delta":delta}),
    ]
}
#[must_use]
pub fn vector(v: &[f64]) -> Vec3 {
    Vec3::from_slice(v)
}
