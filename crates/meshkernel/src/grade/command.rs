//! The `grade` and `grade_packs` document commands.

use std::collections::BTreeMap;

use genos_json::{array, bool as boolean, float, object, string, Value};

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
///
/// # Errors
/// A malformed pack, check or region.
pub(crate) fn run(mesh: &Mesh, name: &str, command: &Value) -> Result<Value, String> {
    if name == "grade_packs" {
        return packs_reply();
    }
    // Measurements off this subject's reference drawing: checks with a
    // reference_key take their target from here.
    let reference = super::corpus::numbers(command.get("reference"));
    let checks: Vec<Check> = checks_of(command)?
        .iter()
        .map(|c| c.against(&reference))
        .collect();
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
    Ok(object([
        ("results", array(rows)),
        ("skipped", array(skipped)),
        (
            "use",
            string(
                "A flag or a pass decides keep-or-revert between versions; it does not say \
                 the work is good. Check trust before leaning on a result, and still look at \
                 the renders.",
            ),
        ),
    ]))
}
