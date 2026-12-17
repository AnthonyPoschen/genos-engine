//! Shared request format for the terrain probe and a live editor.
use super::{Obstacles, Passage, Vec3};
use genos_json::{array, float, int, object, string, Value};
use genos_math::f32_from_f64;
use std::collections::BTreeMap;

fn point(args: &Value, name: &str) -> Result<Vec3, String> {
    let Some([x, y, z]) = args.get(name).and_then(Value::as_array) else {
        return Err(format!("{name} needs three coordinates"));
    };
    let read = |v: &Value| {
        v.as_f64()
            .map(f32_from_f64)
            .filter(|n| n.is_finite())
            .ok_or_else(|| format!("invalid {name} coordinate"))
    };
    Ok(Vec3::new(read(x)?, read(y)?, read(z)?))
}

impl Obstacles {
    /// Read the current cover along a segment using a game-selected profile.
    ///
    /// # Errors
    /// Rejects missing endpoints, invalid coordinates or malformed surface rules.
    pub fn trace_query(&self, args: &Value) -> Result<Value, String> {
        let from = point(args, "from")?;
        let to = point(args, "to")?;
        if !(to - from).length().is_finite() {
            return Err("invalid segment length".into());
        }
        let Some(Value::Object(rows)) = args.get("profile") else {
            return Err("profile needs surface rules keyed by role".into());
        };
        let mut profile = BTreeMap::new();
        for (role, row) in rows {
            let read = |key: &str| {
                row.get(key)
                    .and_then(Value::as_f64)
                    .map(f32_from_f64)
                    .filter(|x| (0. ..1.).contains(x) && (key != "retain" || *x > 0.))
                    .ok_or_else(|| format!("invalid {key} for {role}"))
            };
            profile.insert(
                role.as_str(),
                Passage {
                    retain: read("retain")?,
                    deflection: read("deflection")?,
                },
            );
        }
        let trace = self.trace(from, to, |p| profile.get(p.role.as_str()).copied());
        let vector = |v: Vec3| array([v.x, v.y, v.z].map(|n| float(f64::from(n))).to_vec());
        let stop = trace.stopped_by.map_or(Value::Null, |id| {
            self.piece(id)
                .map_or_else(|| string("fixed"), |p| string(&p.role))
        });
        let report = object([
            ("end", vector(trace.end)),
            ("direction", vector(trace.direction)),
            ("remaining", float(f64::from(trace.remaining))),
            (
                "passed",
                int(i64::try_from(trace.passed).map_err(|e| e.to_string())?),
            ),
            ("stopped_by", stop),
            (
                "damage_revision",
                int(i64::try_from(self.damage_revision()).map_err(|e| e.to_string())?),
            ),
        ]);
        Ok(report)
    }
}
