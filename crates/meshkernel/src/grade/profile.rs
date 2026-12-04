//! Profile landmarks: the bumps and dips along a subject's front profile,
//! read the same way off a mesh's midline and off a side-view drawing.
//!
//! A profile is one forward distance per row, top to bottom, in units of
//! one row. Its extrema (peaks stick forward, valleys sink back) are the
//! landmarks: for a head in profile the brow, nasion, nose tip, lips and
//! chin; for a car the bonnet line and bumper; for a fan the guard and hub.
//! Heights are shares of the span from the top of the profile (the crown)
//! to its most prominent peak (a nose tip, a bumper), so a drawing and a
//! mesh compare at any scale: the main peak is 1, what lies above it less,
//! what lies below more. Nothing here knows what the subject is.

use std::collections::BTreeMap;

use genos_json::Value;

use super::core::num;
use super::mutate::size;
use super::{Cannot, Evaluator, Region, Verdict};
use crate::reference::count;
use crate::vec3::{add, cross, dot, scale, sub, V3};
use crate::Mesh;

pub const KINDS: &[&str] = &["profile"];

/// One landmark on a profile.
#[derive(Clone, Debug, PartialEq)]
pub struct Extremum {
    /// Sticks forward (a nose tip) or sinks back (a nasion).
    pub peak: bool,
    /// Row, from the top.
    pub row: f64,
    /// Share of the span from the top to the main peak.
    pub at: f64,
    /// How far it stands out from the profile on both sides, in rows.
    pub prominence: f64,
}

/// Fill gaps by linear interpolation and smooth with a moving average of
/// `window` rows. `None` where the whole profile is empty.
fn filled(samples: &[Option<f64>], window: usize) -> Option<(usize, Vec<f64>)> {
    let first = samples.iter().position(Option::is_some)?;
    let last = samples.iter().rposition(Option::is_some)?;
    let mut out = Vec::with_capacity(last + 1 - first);
    let mut prev = (first, samples[first].unwrap_or(0.0));
    for (k, s) in samples.iter().enumerate().take(last + 1).skip(first) {
        if let Some(v) = s {
            prev = (k, *v);
            out.push(*v);
            continue;
        }
        let next = samples[k..=last]
            .iter()
            .enumerate()
            .find_map(|(j, s)| s.map(|v| (k + j, v)))
            .unwrap_or(prev);
        let t = count(k - prev.0) / count((next.0 - prev.0).max(1));
        out.push(prev.1 + (next.1 - prev.1) * t);
    }
    let half = window / 2;
    let smooth = (0..out.len())
        .map(|k| {
            let lo = k.saturating_sub(half);
            let hi = (k + half + 1).min(out.len());
            out[lo..hi].iter().sum::<f64>() / count(hi - lo)
        })
        .collect();
    Some((first, smooth))
}

/// The landmarks on a profile: local extrema standing out by at least
/// `min_prominence` rows on both sides within `reach` rows, after
/// smoothing over `window` rows.
#[must_use]
pub fn extrema(
    samples: &[Option<f64>],
    window: usize,
    reach: usize,
    min_prominence: f64,
) -> Vec<Extremum> {
    let Some((first, x)) = filled(samples, window) else {
        return Vec::new();
    };
    let mut found: Vec<Extremum> = Vec::new();
    for k in 1..x.len().saturating_sub(1) {
        let (a, b, c) = (x[k - 1], x[k], x[k + 1]);
        let peak = b > a && b >= c;
        if !(peak || (b < a && b <= c)) {
            continue;
        }
        let lo = k.saturating_sub(reach);
        let hi = (k + reach + 1).min(x.len());
        let stand = |side: &[f64]| {
            side.iter()
                .map(|v| if peak { b - v } else { v - b })
                .fold(0.0, f64::max)
        };
        let prominence = stand(&x[lo..k]).min(stand(&x[k..hi]));
        if prominence < min_prominence {
            continue;
        }
        // A plateau gives several rows; keep the first.
        if let Some(last) = found.last() {
            if last.peak == peak && count(first + k) - last.row < 3.0 {
                continue;
            }
        }
        found.push(Extremum {
            peak,
            row: count(first + k),
            at: 0.0,
            prominence,
        });
    }
    let main = found
        .iter()
        .filter(|e| e.peak)
        .max_by(|a, b| a.prominence.total_cmp(&b.prominence))
        .map_or(f64::NAN, |e| e.row);
    let span = main - count(first);
    for e in &mut found {
        e.at = if span > 0.0 {
            (e.row - count(first)) / span
        } else {
            f64::NAN
        };
    }
    found
}

/// A mesh's front profile along its midline: the region's faces cut by
/// the plane through its centre across `side` (`up` × `forward`), the cut
/// binned into `rows` down `up`, each row's most forward point, in units of
/// one row. Faces with no vertex in the region are left out; `band` widens
/// the plane to a slab for meshes too coarse to cut cleanly.
#[must_use]
pub fn mesh_profile(
    mesh: &Mesh,
    ids: &std::collections::BTreeSet<u64>,
    up: V3,
    forward: V3,
    band: f64,
    rows: usize,
) -> Vec<Option<f64>> {
    let side = cross(up, forward);
    let at = |v: &u64| mesh.model.vertices.get(v).copied();
    let pts: Vec<V3> = ids.iter().filter_map(at).collect();
    let mid = pts.iter().map(|p| dot(*p, side)).sum::<f64>() / count(pts.len().max(1));
    let mut cut: Vec<V3> = pts
        .iter()
        .filter(|p| (dot(**p, side) - mid).abs() <= band)
        .copied()
        .collect();
    let mut segments: Vec<(V3, V3)> = Vec::new();
    for corners in mesh.model.faces.values() {
        if !corners.iter().any(|v| ids.contains(v)) {
            continue;
        }
        let mut hits = Vec::new();
        for (k, a) in corners.iter().enumerate() {
            let b = corners[(k + 1) % corners.len()];
            let (Some(pa), Some(pb)) = (at(a), at(&b)) else {
                continue;
            };
            let (da, db) = (dot(pa, side) - mid, dot(pb, side) - mid);
            if (da < 0.0) == (db < 0.0) || (da - db).abs() < 1e-15 {
                continue;
            }
            let t = da / (da - db);
            hits.push(add(pa, scale(sub(pb, pa), t)));
        }
        for pair in hits.windows(2) {
            segments.push((pair[0], pair[1]));
        }
        cut.extend(hits);
    }
    let top = cut.iter().map(|p| dot(*p, up)).fold(f64::MIN, f64::max);
    let bottom = cut.iter().map(|p| dot(*p, up)).fold(f64::MAX, f64::min);
    let height = (top - bottom) / count(rows.max(1));
    let mut out = vec![None; rows];
    if height <= 0.0 {
        return out;
    }
    // Each face's cut is a segment: sample it at half-row steps so every
    // row it spans gets a point, however coarse the mesh.
    for (a, b) in segments {
        let steps = (dot(sub(b, a), up).abs() / (0.5 * height))
            .ceil()
            .min(10_000.0);
        let n = (1..=10_000usize).find(|n| count(*n) >= steps).unwrap_or(1);
        for j in 1..n {
            cut.push(add(a, scale(sub(b, a), count(j) / count(n))));
        }
    }
    for p in cut {
        let k = ((top - dot(p, up)) / height).floor();
        let Some(k) = crate::reference::cell(k, rows) else {
            continue;
        };
        let f = dot(p, forward) / height;
        out[k] = Some(out[k].map_or(f, |o: f64| o.max(f)));
    }
    out
}

/// One landmark a check expects, at a height from the reference.
#[derive(Clone, Debug, PartialEq)]
pub struct Expect {
    pub name: String,
    pub peak: bool,
    pub target: f64,
    pub tolerance: f64,
}

/// Midline-profile landmarks on a mesh against expected heights.
pub struct Profile {
    pub up: V3,
    pub forward: V3,
    /// Shares of the mesh's size.
    pub band: f64,
    pub rows: usize,
    /// Shares of `rows`.
    pub smooth: f64,
    pub reach: f64,
    pub min_prominence: f64,
    pub expect: Vec<Expect>,
}

fn v3(params: &Value, key: &str, default: V3) -> Result<V3, String> {
    params.get(key).map_or(Ok(default), |v| {
        super::vec3_of(v).ok_or(format!("{key} is three numbers"))
    })
}

/// # Errors
/// Bad params.
pub(crate) fn build(kind: &str, params: &Value) -> Result<Option<Box<dyn Evaluator>>, String> {
    if kind != "profile" {
        return Ok(None);
    }
    let expect = params
        .get("expect")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .map(|e| {
            let kind = e.get("kind").and_then(Value::as_str).unwrap_or("peak");
            if kind != "peak" && kind != "valley" {
                return Err(format!("expect kind {kind} is not peak or valley"));
            }
            Ok(Expect {
                name: e
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(kind)
                    .to_owned(),
                peak: kind == "peak",
                target: num(e, "target", f64::NAN)?,
                tolerance: num(e, "tolerance", 0.04)?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let rows = num(params, "rows", 200.0)?.clamp(20.0, 2000.0);
    Ok(Some(Box::new(Profile {
        up: v3(params, "up", [0.0, 1.0, 0.0])?,
        forward: v3(params, "forward", [0.0, 0.0, 1.0])?,
        band: num(params, "band", 0.0)?,
        rows: (0..=2000usize).find(|n| count(*n) >= rows).unwrap_or(200),
        smooth: num(params, "smooth", 0.015)?,
        reach: num(params, "reach", 0.12)?,
        min_prominence: num(params, "min_prominence", 0.006)?,
        expect,
    })))
}

/// Rows from a share of `rows`, at least one.
fn rows_of(share: f64, rows: usize) -> usize {
    let want = share * count(rows);
    (1..rows).find(|n| count(*n) >= want).unwrap_or(1)
}

/// A one-line list of landmarks: `peak 0.31, valley 0.42, ...`.
#[must_use]
pub fn describe(found: &[Extremum]) -> String {
    found
        .iter()
        .map(|e| format!("{} {:.3}", if e.peak { "peak" } else { "valley" }, e.at))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Match each expected landmark to the nearest found one of its kind.
/// Returns, per expected landmark, the found height (or `None`).
#[must_use]
pub fn matched(found: &[Extremum], expect: &[Expect]) -> Vec<Option<f64>> {
    expect
        .iter()
        .map(|x| {
            found
                .iter()
                .filter(|e| e.peak == x.peak && e.at.is_finite())
                .map(|e| e.at)
                .min_by(|a, b| (a - x.target).abs().total_cmp(&(b - x.target).abs()))
        })
        .collect()
}

impl Evaluator for Profile {
    fn evaluate(
        &self,
        mesh: &Mesh,
        region: &Region,
        _named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        let ids = region.vertices(mesh)?;
        let samples = mesh_profile(
            mesh,
            &ids,
            self.up,
            self.forward,
            self.band * size(mesh),
            self.rows,
        );
        let found = extrema(
            &samples,
            rows_of(self.smooth, self.rows),
            rows_of(self.reach, self.rows),
            self.min_prominence * count(self.rows),
        );
        if found.is_empty() {
            return Err(Cannot::Unmet(
                "no profile landmarks on the midline".to_owned(),
            ));
        }
        let mut readings = vec![("landmarks".to_owned(), count(found.len()))];
        let mut wrong = Vec::new();
        let mut lines = Vec::new();
        for (x, got) in self.expect.iter().zip(matched(&found, &self.expect)) {
            if let Some(at) = got {
                readings.push((x.name.clone(), at));
                lines.push(format!("{} {at:.3} (reference {:.3})", x.name, x.target));
                if (at - x.target).abs() > x.tolerance {
                    wrong.push(x.name.clone());
                }
            } else {
                lines.push(format!("{} not found", x.name));
                wrong.push(x.name.clone());
            }
        }
        readings.push(("off".to_owned(), count(wrong.len())));
        let note = format!(
            "{}{}; landmarks: {}",
            if wrong.is_empty() {
                "every expected landmark in place".to_owned()
            } else {
                format!("off or missing: {}", wrong.join(", "))
            },
            if lines.is_empty() {
                String::new()
            } else {
                format!(" ({})", lines.join("; "))
            },
            describe(&found)
        );
        Ok(Verdict {
            flagged: !wrong.is_empty(),
            readings,
            note,
        })
    }
}
