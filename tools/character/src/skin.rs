//! Stable vertex IDs, named influences, and mirror correspondences.
use crate::{Result, Vec3};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path};
pub const FINGERS: [&str; 5] = ["thumb", "index", "middle", "ring", "pinky"];
pub type Weights = BTreeMap<String, f64>;
/// # Errors
/// Rejects malformed influences or missing vertex IDs.
pub fn weights(doc: &Value) -> Result<Vec<(u64, Weights)>> {
    let mut output = vec![];
    for row in doc["mesh"]["weights"].as_array().ok_or("missing weights")? {
        let mut w = Weights::new();
        for pair in row[1].as_array().ok_or("missing influences")? {
            let (key, n) = if pair.is_array() {
                (&pair[0], &pair[1])
            } else {
                (&pair["bone"], &pair["weight"])
            };
            w.insert(
                key.as_str().ok_or("missing bone")?.to_owned(),
                n.as_f64().ok_or("missing weight")?,
            );
        }
        output.push((row[0].as_u64().ok_or("missing vertex ID")?, w));
    }
    Ok(output)
}
#[must_use]
pub fn normalized(w: &Weights) -> Vec<(String, f64)> {
    let mut top: Vec<_> = w.iter().map(|(k, v)| (k.clone(), *v)).collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    top.truncate(4);
    let total = top.iter().map(|p| p.1).sum::<f64>();
    top.retain(|p| p.1 > 1e-6 * total);
    let remaining = top.iter().map(|p| p.1).sum::<f64>();
    for pair in &mut top {
        pair.1 /= remaining;
    }
    top
}
#[must_use]
pub fn update(id: u64, before: &Weights, after: &Weights) -> Option<Value> {
    let rows = normalized(after);
    if rows.len() == before.len()
        && rows
            .iter()
            .all(|(b, w)| before.get(b).is_some_and(|a| (a - w).abs() <= 1e-9))
    {
        return None;
    }
    Some(
        json!({"command":"set_weights","vertices":[id],"weights":rows.iter().map(|(b,w)|json!({"bone":b,"weight":w})).collect::<Vec<_>>()}),
    )
}
/// # Errors
/// Returns failures creating a directory or writing a batch.
pub fn batches(prefix: &str, commands: &[Value]) -> Result<()> {
    let stem = prefix.strip_suffix(".json").unwrap_or(prefix);
    if let Some(dir) = Path::new(stem).parent() {
        fs::create_dir_all(dir)?;
    }
    for (i, chunk) in commands.chunks(1000).enumerate() {
        let name = format!("{stem}_{i}.json");
        fs::write(&name, serde_json::to_vec(chunk)?)?;
        println!("{name}");
    }
    Ok(())
}
/// A height-sorted index for queries near the same body level.
pub struct Nearest<'a> {
    points: &'a [Vec3],
    order: Vec<usize>,
}
impl<'a> Nearest<'a> {
    #[must_use]
    pub fn new(points: &'a [Vec3]) -> Self {
        let mut order: Vec<_> = (0..points.len()).collect();
        order.sort_by(|&i, &j| points[i].y.total_cmp(&points[j].y));
        Self { points, order }
    }
    #[must_use]
    pub fn find(&self, p: Vec3) -> (usize, f64) {
        let split = self.order.partition_point(|&i| self.points[i].y < p.y);
        let mut best = (0, f64::INFINITY);
        let mut scan = |&i: &usize| {
            let q = self.points[i];
            if (q.y - p.y).powi(2) > best.1 {
                return false;
            }
            let dist = q.distance_squared(p);
            if dist.total_cmp(&best.1).then(i.cmp(&best.0)).is_lt() {
                best = (i, dist);
            }
            true
        };
        self.order[..split].iter().rev().all(&mut scan);
        self.order[split..].iter().all(scan);
        (best.0, best.1.sqrt())
    }
}
#[must_use]
pub fn mirror(p: Vec3) -> Vec3 {
    Vec3::new(-p.x, p.y, p.z)
}
#[must_use]
pub fn smooth(lo: f64, hi: f64, x: f64) -> f64 {
    let t = ((x - lo) / (hi - lo)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
