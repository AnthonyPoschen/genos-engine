//! Grading: evaluators that measure one thing about a region of a mesh,
//! rubric packs that name which evaluators to run where, and a validation
//! harness that decides which of them can be trusted.
//!
//! Nothing here knows what the mesh is. A [`Region`] is a set of vertices
//! (parts, a ball, both, less excluded parts); an evaluator is a parameterised
//! measurement with a verdict; a [`Check`] binds one evaluator to a region
//! name and lists the fault kinds it claims to catch. A face rubric, a
//! hard-surface rubric and a vehicle rubric are all just lists of checks.
//!
//! A check earns trust only on a labelled corpus ([`corpus`]): it must flag
//! every region labelled with a fault it claims and pass every region
//! labelled clean of them ([`harness`]). Scores never gate anything here;
//! they inform keep-or-revert decisions, and a human or an independent judge
//! still decides whether the work is good.

pub(crate) mod command;
pub mod core;
pub mod corpus;
pub mod drawing;
pub mod feature;
pub mod form;
pub mod harness;
pub mod inventory;
pub mod lines;
pub mod mutate;
pub mod profile;
pub mod structure;

use std::collections::{BTreeMap, BTreeSet};

use genos_json::Value;

use crate::vec3::{length, sub, V3};
use crate::Mesh;

/// A named piece of the mesh to measure.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    /// The union of these parts (with their children); every vertex when empty.
    pub parts: Vec<String>,
    /// Then keep only the vertices within `radius` of `center`.
    pub ball: Option<(V3, f64)>,
    /// Then drop these parts' vertices.
    pub exclude: Vec<String>,
    /// View the region's outline is measured in (degrees). Ignored by
    /// evaluators that don't need a view.
    pub yaw: f64,
    pub pitch: f64,
    /// The traced reference outline in this view, `[right, up]` in world
    /// units about the view centre. Empty when the region has no outline
    /// (an `outline_fit` check is then not applicable).
    pub outline: Vec<[f64; 2]>,
    /// Half the view square, when set; otherwise the region's ball radius
    /// or a frame of the region's vertices.
    pub view_center: Option<V3>,
    pub view_radius: Option<f64>,
}

impl Region {
    /// The whole mesh.
    #[must_use]
    pub fn whole() -> Self {
        Self::default()
    }

    /// One part.
    #[must_use]
    pub fn part(name: &str) -> Self {
        Self {
            parts: vec![name.to_owned()],
            ..Self::default()
        }
    }

    /// The vertices within `radius` of `center`.
    #[must_use]
    pub fn ball(center: V3, radius: f64) -> Self {
        Self {
            ball: Some((center, radius)),
            ..Self::default()
        }
    }

    /// # Errors
    /// An unknown part, or nothing left ([`Cannot::Unmet`]).
    pub fn vertices(&self, mesh: &Mesh) -> Result<BTreeSet<u64>, Cannot> {
        let mut out: BTreeSet<u64> = if self.parts.is_empty() {
            mesh.model.vertices.keys().copied().collect()
        } else {
            let mut set = BTreeSet::new();
            for p in &self.parts {
                set.extend(mesh.part_vertices(p, true).map_err(Cannot::Unmet)?);
            }
            set
        };
        if let Some((c, r)) = self.ball {
            out.retain(|v| {
                mesh.model
                    .vertices
                    .get(v)
                    .is_some_and(|p| length(sub(*p, c)) <= r)
            });
        }
        for p in &self.exclude {
            for v in mesh.part_vertices(p, true).map_err(Cannot::Unmet)? {
                out.remove(&v);
            }
        }
        if out.is_empty() {
            return Err(Cannot::Unmet("the region holds no vertices".into()));
        }
        Ok(out)
    }

    /// For evaluators that frame a whole part: `Ok(None)` for the whole
    /// mesh, `Ok(Some(part))` for exactly one part.
    ///
    /// # Errors
    /// Any other region ([`Cannot::Unmet`]).
    pub fn whole_or_part(&self) -> Result<Option<&str>, Cannot> {
        match (self.parts.as_slice(), self.ball, self.exclude.is_empty()) {
            ([], None, true) => Ok(None),
            ([one], None, true) => Ok(Some(one.as_str())),
            _ => Err(Cannot::Unmet(
                "this evaluator frames the whole mesh or one part, not a ball or a mix".into(),
            )),
        }
    }

    /// `{parts, center, radius, exclude}`, every key optional.
    ///
    /// # Errors
    /// A malformed key.
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let names = |key: &str| -> Result<Vec<String>, String> {
            match v.get(key) {
                None => Ok(Vec::new()),
                Some(list) => list
                    .as_array()
                    .ok_or(format!("{key} is a list of part names"))?
                    .iter()
                    .map(|n| {
                        n.as_str()
                            .map(str::to_owned)
                            .ok_or(format!("{key} is a list of part names"))
                    })
                    .collect(),
            }
        };
        let ball = match (v.get("center"), v.get("radius")) {
            (None, None) => None,
            (Some(c), Some(r)) => Some((
                vec3_of(c).ok_or("center is three numbers")?,
                r.as_f64().ok_or("radius is a number")?,
            )),
            _ => return Err("a ball region gives both center and radius".into()),
        };
        let num = |key: &str, default: f64| -> Result<f64, String> {
            match v.get(key) {
                None => Ok(default),
                Some(n) => n.as_f64().ok_or(format!("{key} is a number")),
            }
        };
        let view_center = match v.get("view_center") {
            None => None,
            Some(c) => Some(vec3_of(c).ok_or("view_center is three numbers")?),
        };
        let view_radius = match v.get("view_radius") {
            None => None,
            Some(r) => Some(r.as_f64().ok_or("view_radius is a number")?),
        };
        Ok(Self {
            parts: names("parts")?,
            ball,
            exclude: names("exclude")?,
            yaw: num("yaw", 0.0)?,
            pitch: num("pitch", 0.0)?,
            outline: form::points(v.get("outline"))?,
            view_center,
            view_radius,
        })
    }
}

pub(crate) fn vec3_of(v: &Value) -> Option<V3> {
    match v.as_array()? {
        [x, y, z] => Some([x.as_f64()?, y.as_f64()?, z.as_f64()?]),
        _ => None,
    }
}

/// What one evaluator found in one region.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Verdict {
    /// The evaluator thinks the region has the faults it looks for.
    pub flagged: bool,
    /// The measured numbers, by name.
    pub readings: Vec<(String, f64)>,
    /// Why, in a line.
    pub note: String,
}

impl Verdict {
    #[must_use]
    pub fn reading(&self, name: &str) -> Option<f64> {
        self.readings
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, x)| *x)
    }
}

/// Why an evaluator gave no verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cannot {
    /// The mesh or region lacks what it measures (no such part, no
    /// reference, a region it can't scope to): not applicable here.
    Unmet(String),
    /// It should have been able to say and couldn't.
    Failed(String),
}

impl std::fmt::Display for Cannot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unmet(why) => write!(f, "not applicable: {why}"),
            Self::Failed(why) => write!(f, "failed: {why}"),
        }
    }
}

/// One parameterised measurement.
pub trait Evaluator {
    /// # Errors
    /// [`Cannot::Unmet`] when the region or the mesh lacks what the
    /// evaluator needs; [`Cannot::Failed`] otherwise. Neither is a pass.
    /// `named` holds every region the caller defined, for evaluators that
    /// measure between regions (proportions, coverage by another part).
    fn evaluate(
        &self,
        mesh: &Mesh,
        region: &Region,
        named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot>;
}

/// An evaluator bound to a region name, with the fault kinds it claims.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub name: String,
    /// The evaluator kind ([`evaluator`]).
    pub evaluator: String,
    pub params: Value,
    /// Which region (by name) it measures; the caller or the corpus says
    /// what that region is on a given mesh.
    pub region: String,
    /// The fault kinds a flag means. Validation tests exactly these claims.
    pub detects: Vec<String>,
    /// What validation last found (`trusted`, or why not), shipped with the
    /// pack so an agent reading a verdict knows how much it is worth.
    pub trust: String,
}

impl Check {
    /// # Errors
    /// A missing name, evaluator, region or detects.
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let text = |key: &str| {
            v.get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or(format!("a check needs {key}"))
        };
        let detects = v
            .get("detects")
            .and_then(Value::as_array)
            .ok_or("a check lists the fault kinds it detects")?
            .iter()
            .filter_map(|d| d.as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        if detects.is_empty() {
            return Err("a check detects at least one fault kind".into());
        }
        Ok(Self {
            name: text("name")?,
            evaluator: text("evaluator")?,
            params: v
                .get("params")
                .cloned()
                .unwrap_or(Value::Object(Vec::new())),
            region: text("region")?,
            detects,
            trust: v
                .get("trust")
                .and_then(Value::as_str)
                .unwrap_or("unvalidated")
                .to_owned(),
        })
    }

    /// This check with its target read from the subject's reference record
    /// (measurements taken off the reference the mesh was built against):
    /// a check with `reference_key` takes `target` from the record's value
    /// under that key, and keeps its own fallback when the record lacks it.
    /// Each item of an `expect` list is read the same way.
    #[must_use]
    pub fn against(&self, reference: &BTreeMap<String, f64>) -> Self {
        let mut out = self.clone();
        set_target(&mut out.params, reference);
        if let Value::Object(pairs) = &mut out.params {
            for (k, v) in pairs.iter_mut() {
                if let (true, Value::Array(items)) = (k == "expect", v) {
                    for item in items.iter_mut() {
                        set_target(item, reference);
                    }
                }
            }
        }
        out
    }

    /// Run on `region`.
    ///
    /// # Errors
    /// An unknown evaluator or bad params ([`Cannot::Failed`]), or the
    /// evaluator can't say.
    pub fn run(
        &self,
        mesh: &Mesh,
        region: &Region,
        named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        evaluator(&self.evaluator, &self.params)
            .map_err(Cannot::Failed)?
            .evaluate(mesh, region, named)
    }
}

/// Set `target` in `v` from `reference` under `v`'s `reference_key`.
fn set_target(v: &mut Value, reference: &BTreeMap<String, f64>) {
    let key = v.get("reference_key").and_then(Value::as_str);
    let Some(value) = key.and_then(|k| reference.get(k)).copied() else {
        return;
    };
    if let Value::Object(pairs) = v {
        pairs.retain(|(k, _)| k != "target");
        pairs.push((
            "target".to_owned(),
            Value::Number(genos_json::Number::Float(value)),
        ));
    }
}

/// Build an evaluator of `kind` from its params.
///
/// # Errors
/// An unknown kind or bad params.
pub fn evaluator(kind: &str, params: &Value) -> Result<Box<dyn Evaluator>, String> {
    if let Some(e) = core::build(kind, params)? {
        return Ok(e);
    }
    if let Some(e) = structure::build(kind, params)? {
        return Ok(e);
    }
    if let Some(e) = inventory::build(kind, params)? {
        return Ok(e);
    }
    if let Some(e) = profile::build(kind, params)? {
        return Ok(e);
    }
    if let Some(e) = feature::build(kind, params)? {
        return Ok(e);
    }
    if let Some(e) = form::build(kind, params)? {
        return Ok(e);
    }
    Err(format!(
        "no evaluator called {kind}; known: {}",
        known().join(", ")
    ))
}

/// Every evaluator kind.
#[must_use]
pub fn known() -> Vec<&'static str> {
    let mut all = core::KINDS.to_vec();
    all.extend_from_slice(structure::KINDS);
    all.extend_from_slice(feature::KINDS);
    all.extend_from_slice(inventory::KINDS);
    all.extend_from_slice(profile::KINDS);
    all.extend_from_slice(form::KINDS);
    all
}

/// A rubric pack: a named list of checks.
#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    pub name: String,
    pub about: String,
    pub checks: Vec<Check>,
}

impl Pack {
    /// # Errors
    /// Malformed JSON or a malformed check.
    pub fn parse(text: &str) -> Result<Self, String> {
        let v = genos_json::parse(text)?;
        Ok(Self {
            name: v
                .get("name")
                .and_then(Value::as_str)
                .ok_or("a pack needs a name")?
                .to_owned(),
            about: v
                .get("about")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            checks: v
                .get("checks")
                .and_then(Value::as_array)
                .ok_or("a pack lists checks")?
                .iter()
                .map(Check::from_value)
                .collect::<Result<_, _>>()?,
        })
    }
}

/// The packs that ship with the kernel, by name.
#[must_use]
pub fn packs() -> Vec<(&'static str, &'static str)> {
    vec![
        ("legacy", include_str!("../../rubrics/legacy.json")),
        ("surface", include_str!("../../rubrics/surface.json")),
        ("head", include_str!("../../rubrics/head.json")),
    ]
}

/// A shipped pack.
///
/// # Errors
/// An unknown name.
pub fn pack(name: &str) -> Result<Pack, String> {
    let all = packs();
    let text = all
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, t)| *t)
        .ok_or_else(|| {
            format!(
                "no pack called {name}; known: {}",
                all.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
            )
        })?;
    Pack::parse(text)
}

/// Run every check whose region is in `regions`. Each result is the check
/// and its verdict, or why it couldn't say. A `details` check on a region
/// whose `outline_fit` did not pass is flagged: detail ticks count only
/// when the region's gross-form criterion passes.
#[must_use]
pub fn grade<'a>(
    mesh: &Mesh,
    checks: &'a [Check],
    regions: &BTreeMap<String, Region>,
) -> Vec<(&'a Check, Result<Verdict, Cannot>)> {
    let mut results: Vec<(&'a Check, Result<Verdict, Cannot>)> = checks
        .iter()
        .filter_map(|c| regions.get(&c.region).map(|r| (c, c.run(mesh, r, regions))))
        .collect();
    // Detail checklist ticks count only when the region's gross-form
    // criterion passes. A details check on a region whose outline_fit
    // flagged or failed is itself flagged, even if every item was present.
    let form_failed: BTreeSet<String> = results
        .iter()
        .filter(|(c, r)| {
            c.evaluator == "outline_fit"
                && match r {
                    Ok(v) => v.flagged,
                    Err(Cannot::Failed(_)) => true,
                    Err(Cannot::Unmet(_)) => false,
                }
        })
        .map(|(c, _)| c.region.clone())
        .collect();
    for (check, result) in &mut results {
        if check.evaluator != "details" || !form_failed.contains(&check.region) {
            continue;
        }
        if let Ok(v) = result {
            v.flagged = true;
            v.readings.push(("form_blocked".into(), 1.0));
            v.note = format!("gross form failed; detail ticks do not count ({})", v.note);
        }
    }
    results
}
