//! The `grade` and `grade_packs` document commands.

use std::collections::BTreeMap;

use genos_json::{array, bool as boolean, float, object, string, Value};

use super::drawing::{landmarks, record, Drawing, Read};
use super::{grade, pack, packs, Cannot, Check, Pack, Region, Verdict};
use crate::Mesh;

fn words(list: &[String]) -> Value {
    array(list.iter().map(|w| string(w.clone())).collect())
}

fn check_value(check: &Check) -> Value {
    object([
        ("name", string(check.name.clone())),
        ("evaluator", string(check.evaluator.clone())),
        ("region", string(check.region.clone())),
        ("detects", words(&check.detects)),
        ("trust", string(check.trust.clone())),
        ("params", check.params.clone()),
    ])
}

fn packs_reply() -> Result<Value, String> {
    let all: Vec<Value> = packs()
        .into_iter()
        .map(|(_, text)| {
            Pack::parse(text).map(|p| {
                object([
                    ("name", string(p.name)),
                    ("about", string(p.about)),
                    ("checks", array(p.checks.iter().map(check_value).collect())),
                ])
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(object([("packs", array(all))]))
}

/// The checks a `grade` command names: packs, then inline, then `only`.
fn checks_of(command: &Value) -> Result<Vec<Check>, String> {
    let mut checks = Vec::new();
    if let Some(named) = command.get("pack") {
        let names: Vec<&str> = if let Some(one) = named.as_str() {
            vec![one]
        } else {
            named
                .as_array()
                .ok_or("pack is a pack name or a list of them")?
                .iter()
                .filter_map(Value::as_str)
                .collect()
        };
        for n in names {
            checks.extend(pack(n)?.checks);
        }
    }
    if let Some(list) = command.get("checks") {
        for item in list.as_array().ok_or("checks is a list of checks")? {
            checks.push(Check::from_value(item)?);
        }
    }
    if let Some(keep) = command.get("only").and_then(Value::as_array) {
        let keep: Vec<&str> = keep.iter().filter_map(Value::as_str).collect();
        checks.retain(|c| keep.contains(&c.name.as_str()));
    }
    if checks.is_empty() {
        return Err("grade takes pack (see grade_packs) or checks".into());
    }
    Ok(checks)
}

fn row(check: &Check, result: Result<Verdict, Cannot>) -> Value {
    let (key, outcome) = match result {
        Ok(verdict) => (
            "verdict",
            object([
                ("flagged", boolean(verdict.flagged)),
                (
                    "readings",
                    Value::Object(
                        verdict
                            .readings
                            .into_iter()
                            .map(|(k, x)| (k, float(x)))
                            .collect(),
                    ),
                ),
                ("note", string(verdict.note)),
            ]),
        ),
        Err(why @ Cannot::Unmet(_)) => ("not_applicable", string(why.to_string())),
        Err(why @ Cannot::Failed(_)) => ("failed", string(why.to_string())),
    };
    let mut pairs = vec![
        ("check".to_owned(), string(check.name.clone())),
        ("region".to_owned(), string(check.region.clone())),
        ("detects".to_owned(), words(&check.detects)),
        ("trust".to_owned(), string(check.trust.clone())),
    ];
    if let Value::Object(inner) = &outcome {
        pairs.extend(inner.iter().cloned());
    } else {
        pairs.push((key.to_owned(), outcome));
    }
    Value::Object(pairs)
}

/// `grade_packs`: every shipped pack and its checks. `grade`: run a pack
/// (`pack`) or inline `checks` (or both) on the regions named in
/// `regions` (`whole` is always defined), optionally `only` some checks,
/// with `reference` the measurements off the subject's own reference.
/// Pass `drawing` (a path, or `{png, crop, facing_right}` / `{reference}`
/// naming a reference image already on the mesh) to have the drawing
/// reader fill the reference record; an explicit `reference` overrides
/// keys the drawing also produced. `drawing` alone is enough: the reply
/// then carries the record, with no checks run.
///
/// # Errors
/// A malformed pack, check, region or drawing, or neither checks nor a drawing.
pub(crate) fn run(mesh: &Mesh, name: &str, command: &Value) -> Result<Value, String> {
    if name == "grade_packs" {
        return packs_reply();
    }
    let drawn = read_drawing(mesh, command)?;
    // An explicit record wins over keys the drawing also produced.
    let mut reference = drawn.clone().unwrap_or_default();
    reference.extend(super::corpus::numbers(command.get("reference")));
    let checks: Vec<Check> = if command.get("pack").is_some() || command.get("checks").is_some() {
        checks_of(command)?
            .iter()
            .map(|c| c.against(&reference))
            .collect()
    } else if drawn.is_some() {
        Vec::new()
    } else {
        return Err(
            "grade takes pack (see grade_packs) or checks, or drawing to fill the reference record"
                .into(),
        );
    };
    let mut regions = BTreeMap::from([("whole".to_owned(), Region::whole())]);
    if let Some(Value::Object(pairs)) = command.get("regions") {
        for (n, r) in pairs {
            regions.insert(
                n.clone(),
                Region::from_value(r).map_err(|e| format!("region {n}: {e}"))?,
            );
        }
    }
    let skipped: Vec<Value> = checks
        .iter()
        .filter(|c| !regions.contains_key(&c.region))
        .map(|c| string(format!("{} (no region {})", c.name, c.region)))
        .collect();
    let rows = grade(mesh, &checks, &regions)
        .into_iter()
        .map(|(c, r)| row(c, r))
        .collect();
    let reference_value = Value::Object(
        reference
            .iter()
            .map(|(k, v)| (k.clone(), float(*v)))
            .collect(),
    );
    Ok(object([
        ("results", array(rows)),
        ("skipped", array(skipped)),
        ("reference", reference_value),
        (
            "use",
            string(
                "A flag or a pass decides keep-or-revert between versions; it does not say \
                 the work is good. Check trust before leaning on a result, and still look at \
                 the renders. The reference object is the record filled from drawing (if \
                 given) and any reference you passed; checks with a reference_key read their \
                 targets from it.",
            ),
        ),
    ]))
}

/// Load a side-view drawing from `command`'s `drawing` and return the
/// landmark record, or `Ok(None)` when the key is absent.
fn read_drawing(mesh: &Mesh, command: &Value) -> Result<Option<BTreeMap<String, f64>>, String> {
    let Some(spec) = command.get("drawing") else {
        return Ok(None);
    };
    let from = if let Value::Object(_) = spec {
        spec
    } else {
        command
    };
    let path = if let Some(text) = spec.as_str() {
        Some(text)
    } else {
        from.get("png")
            .or_else(|| from.get("path"))
            .and_then(Value::as_str)
    };
    let crop = match from.get("crop") {
        None => None,
        Some(value) => {
            let nums: Vec<u64> = value
                .as_array()
                .ok_or("crop is [x, y, width, height]")?
                .iter()
                .map(|n| n.as_u64().ok_or("crop is [x, y, width, height]"))
                .collect::<Result<_, _>>()?;
            let [left, top, wide, tall] = nums
                .try_into()
                .map_err(|_| "crop is [x, y, width, height]")?;
            let to = |k: u64| usize::try_from(k).unwrap_or(0);
            Some([to(left), to(top), to(wide), to(tall)])
        }
    };
    let drawing = if let Some(path) = path {
        let bytes = std::fs::read(path).map_err(|e| format!("could not read {path}: {e}"))?;
        Drawing::decode(&bytes, crop)?
    } else if let Some(name) = from.get("reference").and_then(Value::as_str) {
        let r = mesh
            .references
            .get(name)
            .ok_or_else(|| format!("no reference called {name}"))?;
        let [cx, cy, cw, ch] = crop.unwrap_or([0, 0, r.width, r.height]);
        if cw == 0 || ch == 0 || cx + cw > r.width || cy + ch > r.height {
            return Err(format!(
                "crop {cx},{cy} {cw}x{ch} is outside the {}x{} reference",
                r.width, r.height
            ));
        }
        let mut luma = Vec::with_capacity(cw * ch);
        for row in cy..cy + ch {
            for col in cx..cx + cw {
                luma.push(r.luma.get(row * r.width + col).copied().unwrap_or(255));
            }
        }
        Drawing {
            width: cw,
            height: ch,
            luma,
        }
    } else {
        return Err(
            "drawing is a path, or {png, crop, facing_right}, or {reference} naming an image on the mesh"
                .into(),
        );
    };
    let mut read = Read::default();
    if let Some(v) = from.get("facing_right").and_then(Value::as_bool) {
        read.facing_right = v;
    }
    if let Some(v) = from.get("ink_below").and_then(Value::as_u64) {
        read.ink_below = u8::try_from(v).unwrap_or(read.ink_below);
    }
    Ok(Some(record(&landmarks(&drawing, &read))))
}
