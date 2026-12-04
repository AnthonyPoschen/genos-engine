//! Fault injection: known-bad variants of a known-good mesh, made with the
//! kernel's own editing calls, each carrying its label and its severity.
//!
//! This is mutation testing for evaluators. A check that claims a fault
//! kind gets fault cases on real good meshes (not only on the few bad
//! sessions someone happened to save), and a dose-response curve: the
//! smallest severity it catches. Nothing here knows the subject: a
//! mutation is an operation on a named region (move it, grow it, ripple
//! it, dent it, erase its fine detail, flatten it, detach or delete it),
//! so the same set serves a head, a car panel or a fan blade.
//!
//! Severity is dimensionless. Distances are a share of the mesh's largest
//! extent (so 0.06 on a head is 6% of its height); `grow` is the scale
//! change; `erase` and `flatten` are how far each vertex goes towards its
//! smoothed or flattened position (0 none, 1 all the way). Severity 0 is
//! the base itself, labelled clean of the kind: the control for the curve.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::corpus::{Entry, Label};
use super::{Check, Region};
use crate::clothing_ops::SmoothMode;
use crate::select::SetOp;
use crate::vec3::{add, cross, dot, length, scale, sub, V3};
use crate::Mesh;

/// What a mutation does to its region.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Move the region along `dir` by severity × size.
    Shift { dir: V3 },
    /// Scale the region about its centre by 1 + severity.
    Grow,
    /// Scale the region about its centre along `axis` by `1 + sign ×
    /// severity` (perpendicular axes stay put). `sign` is +1 to widen or
    /// thicken, −1 to narrow or thin.
    Scale { axis: V3, sign: f64 },
    /// Ripples across `axis`, `wavelength` × size apart, severity × size deep.
    Bands { axis: V3, wavelength: f64 },
    /// Fine bumpy noise `wavelength` × size across, severity × size deep:
    /// texture a relief check should let through when it is below the
    /// detail band it looks at.
    Noise { wavelength: f64 },
    /// Press the region in along its normals, severity × size deep at the
    /// middle.
    Dent,
    /// Blend each vertex towards a copy smoothed at `scale` × size: detail
    /// finer than the scale (a seam, a rivet, a lid crease, an ear's inner
    /// ridge) fades by the severity.
    Erase { scale: f64 },
    /// Blend each vertex towards the region's best-fit plane.
    Flatten,
    /// Move the region's part away from the rest of the mesh by severity ×
    /// size, so it no longer touches.
    Detach,
    /// Delete the region's faces (severity is ignored above 0).
    Delete,
}

/// One kind of injected fault.
#[derive(Clone, Debug, PartialEq)]
pub struct Mutation {
    /// For tables: `eyes_up`, `seams_erased`.
    pub name: String,
    pub op: Op,
    /// The region the edit is applied to.
    pub region: String,
    /// The region the fault is labelled on (often `whole` for proportions).
    pub judged: String,
    /// The fault kind the variant has.
    pub fault: String,
    /// A change the checks for these kinds must let through at every
    /// severity (fine texture under the detail band a relief check looks
    /// at): every variant is a control, labelled clean of them. Empty for
    /// a fault.
    pub harmless: Vec<String>,
}

impl Mutation {
    #[must_use]
    pub fn new(name: &str, op: Op, region: &str, judged: &str, fault: &str) -> Self {
        Self {
            name: name.to_owned(),
            op,
            region: region.to_owned(),
            judged: judged.to_owned(),
            fault: fault.to_owned(),
            harmless: Vec::new(),
        }
    }

    /// A change that must not read as any of `kinds`.
    #[must_use]
    pub fn harmless(name: &str, op: Op, region: &str, judged: &str, kinds: &[&str]) -> Self {
        Self {
            harmless: kinds.iter().map(|k| (*k).to_owned()).collect(),
            ..Self::new(name, op, region, judged, "")
        }
    }

    /// Whether `check` is one this mutation tests: it claims the fault, or
    /// for a harmless change, every kind it claims is one the change must
    /// not read as.
    #[must_use]
    pub fn tests(&self, check: &Check) -> bool {
        if self.harmless.is_empty() {
            check.detects.contains(&self.fault)
        } else {
            check.detects.iter().all(|k| self.harmless.contains(k))
        }
    }
}

/// The mesh's largest extent.
#[must_use]
pub fn size(mesh: &Mesh) -> f64 {
    let (lo, hi) =
        mesh.model
            .vertices
            .values()
            .fold(([f64::MAX; 3], [f64::MIN; 3]), |(lo, hi), p| {
                (
                    [lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])],
                    [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])],
                )
            });
    (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f64::max)
}

/// `v` scaled to length 1, or zero.
fn unit(v: V3) -> V3 {
    crate::vec3::unit(v).unwrap_or([0.0; 3])
}

fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Each region vertex and how much the edit applies there: 1 on a part,
/// fading to 0 over the outer half of a ball, so a moved feature drags its
/// surroundings rather than tearing.
fn weights(mesh: &Mesh, region: &Region) -> Result<BTreeMap<u64, f64>, String> {
    let ids = region.vertices(mesh).map_err(|c| format!("{c:?}"))?;
    Ok(ids
        .into_iter()
        .filter_map(|v| {
            let p = mesh.model.vertices.get(&v)?;
            let w = region.ball.map_or(1.0, |(c, r)| {
                smoothstep(2.0 * (1.0 - length(sub(*p, c)) / r))
            });
            (w > 0.0).then_some((v, w))
        })
        .collect())
}

/// Area-weighted vertex normals.
#[must_use]
pub fn vertex_normals(mesh: &Mesh) -> BTreeMap<u64, V3> {
    let mut out: BTreeMap<u64, V3> = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        let pts: Vec<V3> = corners
            .iter()
            .filter_map(|v| mesh.model.vertices.get(v).copied())
            .collect();
        let Some(first) = pts.first().copied() else {
            continue;
        };
        let n = pts.windows(2).skip(1).fold([0.0; 3], |a, w| {
            add(a, cross(sub(w[0], first), sub(w[1], first)))
        });
        for v in corners {
            let e = out.entry(*v).or_insert([0.0; 3]);
            *e = add(*e, n);
        }
    }
    for n in out.values_mut() {
        *n = unit(*n);
    }
    out
}

fn centre(mesh: &Mesh, ids: &BTreeMap<u64, f64>) -> V3 {
    let (sum, w) = ids.iter().fold(([0.0; 3], 0.0), |(s, t), (v, w)| {
        let p = mesh.model.vertices.get(v).copied().unwrap_or([0.0; 3]);
        (add(s, scale(p, *w)), t + w)
    });
    scale(sum, 1.0 / w.max(1e-12))
}

/// A deterministic hash noise in -1..1 on a lattice, smoothly interpolated.
fn noise(at: V3) -> f64 {
    // Lattice corners are whole numbers; hash their bit patterns.
    let hash = |x: f64, y: f64, z: f64| {
        let mut h = x.to_bits().wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ y.to_bits().wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
            ^ z.to_bits().wrapping_mul(0x1656_67B1_9E37_79F9);
        h ^= h >> 31;
        h = h.wrapping_mul(0x5851_F42D_4C95_7F2D);
        f64::from(u32::try_from((h >> 40) & 0xFFFF).unwrap_or(0)) / 32_767.5 - 1.0
    };
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let [x0, y0, z0] = [at[0].floor(), at[1].floor(), at[2].floor()];
    let [fx, fy, fz] = [
        smoothstep(at[0] - x0),
        smoothstep(at[1] - y0),
        smoothstep(at[2] - z0),
    ];
    let layer = |z: f64| {
        let low = lerp(hash(x0, y0, z), hash(x0 + 1.0, y0, z), fx);
        let high = lerp(hash(x0, y0 + 1.0, z), hash(x0 + 1.0, y0 + 1.0, z), fx);
        lerp(low, high, fy)
    };
    lerp(layer(z0), layer(z0 + 1.0), fz)
}

fn moves(mesh: &mut Mesh, delta: &BTreeMap<u64, V3>) {
    for (v, d) in delta {
        let _ = mesh.translate_vertices(&[*v], *d);
    }
}

/// Apply `op` at `severity` to `region` of `mesh`.
///
/// # Errors
/// The region is empty or unknown, or the kernel refuses the edit.
pub fn apply_op(mesh: &mut Mesh, region: &Region, op: &Op, severity: f64) -> Result<(), String> {
    if severity <= 0.0 {
        return Ok(());
    }
    let w = weights(mesh, region)?;
    let extent = size(mesh);
    let at = |mesh: &Mesh, v: &u64| mesh.model.vertices.get(v).copied().unwrap_or([0.0; 3]);
    let delta: BTreeMap<u64, V3> = match op {
        Op::Shift { dir } => w
            .iter()
            .map(|(v, k)| (*v, scale(unit(*dir), severity * extent * k)))
            .collect(),
        Op::Grow => {
            let c = centre(mesh, &w);
            w.iter()
                .map(|(v, k)| (*v, scale(sub(at(mesh, v), c), severity * k)))
                .collect()
        }
        Op::Scale { axis, sign } => {
            let c = centre(mesh, &w);
            let along = unit(*axis);
            let factor = 1.0 + *sign * severity;
            w.iter()
                .map(|(v, k)| {
                    let d = sub(at(mesh, v), c);
                    let projected = scale(along, dot(d, along));
                    (*v, scale(projected, (factor - 1.0) * k))
                })
                .collect()
        }
        Op::Bands { axis, wavelength } => {
            let n = vertex_normals(mesh);
            let a = unit(*axis);
            w.iter()
                .map(|(v, k)| {
                    let phase = dot(at(mesh, v), a) / (wavelength * extent) * std::f64::consts::TAU;
                    let nv = n.get(v).copied().unwrap_or([0.0; 3]);
                    (*v, scale(nv, severity * extent * k * phase.sin()))
                })
                .collect()
        }
        Op::Noise { wavelength } => {
            let n = vertex_normals(mesh);
            w.iter()
                .map(|(v, k)| {
                    let h = noise(scale(at(mesh, v), 1.0 / (wavelength * extent)));
                    let nv = n.get(v).copied().unwrap_or([0.0; 3]);
                    (*v, scale(nv, severity * extent * k * h))
                })
                .collect()
        }
        Op::Dent => {
            let n = vertex_normals(mesh);
            w.iter()
                .map(|(v, k)| {
                    let nv = n.get(v).copied().unwrap_or([0.0; 3]);
                    (*v, scale(nv, -severity * extent * k))
                })
                .collect()
        }
        Op::Erase { scale: band } => {
            let mut smooth = mesh.clone();
            smooth.selection.mode = crate::select::Mode::Vertex;
            let ids: BTreeSet<u64> = w.keys().copied().collect();
            smooth.apply_selection(SetOp::Set, ids, BTreeSet::new(), BTreeSet::new());
            smooth.smooth_selection_to_scale(band * extent, SmoothMode::Taubin)?;
            let k = severity.min(1.0);
            w.iter()
                .map(|(v, wt)| {
                    let to = smooth.model.vertices.get(v).copied().unwrap_or(at(mesh, v));
                    (*v, scale(sub(to, at(mesh, v)), k * wt))
                })
                .collect()
        }
        Op::Flatten => {
            let c = centre(mesh, &w);
            let n = vertex_normals(mesh);
            let normal = unit(w.keys().fold([0.0; 3], |a, v| {
                add(a, n.get(v).copied().unwrap_or([0.0; 3]))
            }));
            let k = severity.min(1.0);
            w.iter()
                .map(|(v, wt)| {
                    let off = dot(sub(at(mesh, v), c), normal);
                    (*v, scale(normal, -off * k * wt))
                })
                .collect()
        }
        Op::Detach => {
            // Cut every face that joins the region to the rest, then move
            // the region clear.
            let c = centre(mesh, &w);
            let rest: BTreeMap<u64, f64> = mesh
                .model
                .vertices
                .keys()
                .filter(|v| !w.contains_key(v))
                .map(|v| (*v, 1.0))
                .collect();
            let away = unit(sub(c, centre(mesh, &rest)));
            let joining: Vec<u64> = mesh
                .model
                .faces
                .iter()
                .filter(|(_, c)| {
                    let inside = c.iter().filter(|v| w.contains_key(v)).count();
                    inside > 0 && inside < c.len()
                })
                .map(|(f, _)| *f)
                .collect();
            mesh.delete_faces(&joining)?;
            w.keys()
                .filter(|v| mesh.model.vertices.contains_key(v))
                .map(|v| (*v, scale(away, severity * extent)))
                .collect()
        }
        Op::Delete => {
            let faces: Vec<u64> = mesh
                .model
                .faces
                .iter()
                .filter(|(_, c)| c.iter().all(|v| w.contains_key(v)))
                .map(|(f, _)| *f)
                .collect();
            mesh.delete_faces(&faces)?;
            return Ok(());
        }
    };
    moves(mesh, &delta);
    mesh.selection = crate::select::Selection::default();
    Ok(())
}

/// The base with `mutation` applied at `severity`, labelled: the fault on
/// the judged region above 0, clean of it at 0. Other labels are dropped,
/// since the edit may have changed what they said.
///
/// # Errors
/// As [`apply_op`], or the base lacks the region.
pub fn mutant(base: &Entry, mutation: &Mutation, severity: f64) -> Result<Entry, String> {
    let region = base
        .regions
        .get(&mutation.region)
        .ok_or(format!("{} has no region {}", base.id, mutation.region))?;
    let mut out = base.clone();
    apply_op(&mut out.mesh, region, &mutation.op, severity)?;
    // A moved ball region moves with its vertices, so it still holds them.
    if let (Op::Shift { dir }, Some((c, r))) = (&mutation.op, region.ball) {
        let by = scale(unit(*dir), severity.max(0.0) * size(&base.mesh));
        if let Some(moved) = out.regions.get_mut(&mutation.region) {
            moved.ball = Some((add(c, by), r));
        }
    }
    out.id = format!("{}+{}@{severity}", base.id, mutation.name);

    out.source = format!("{} with {} at {severity}", base.source, mutation.name);
    let fault: BTreeSet<String> = if mutation.harmless.is_empty() {
        [mutation.fault.clone()].into()
    } else {
        mutation.harmless.iter().cloned().collect()
    };
    let bad = severity > 0.0 && mutation.harmless.is_empty();
    // A control keeps whatever the base was already known clean of there,
    // so a check claiming several kinds still has its controls.
    let mut clean = fault.clone();
    for l in base.labels.iter().filter(|l| l.region == mutation.judged) {
        clean.extend(l.clean.iter().cloned());
    }
    out.labels = vec![Label {
        region: mutation.judged.clone(),
        faults: if bad { fault } else { BTreeSet::new() },
        clean: if bad { BTreeSet::new() } else { clean },
        note: format!("{} at {severity}", mutation.name),
    }];
    Ok(out)
}

/// One check's answers on one base as a mutation grows.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub check: String,
    pub mutation: String,
    pub base: String,
    /// Every variant is a control (see [`Mutation::harmless`]).
    pub harmless: bool,
    /// Each severity and what the check said: flagged, passed, or `None`
    /// when it could not say.
    pub points: Vec<(f64, Option<bool>)>,
}

impl Curve {
    /// The base (severity 0) passed.
    #[must_use]
    pub fn control_passes(&self) -> bool {
        self.points
            .iter()
            .any(|(s, f)| *s <= 0.0 && *f == Some(false))
    }

    /// For a harmless change: the largest severity it stays quiet up to.
    #[must_use]
    pub fn quiet_to(&self) -> Option<f64> {
        let mut last = None;
        for (s, f) in &self.points {
            if *f == Some(false) {
                last = Some(*s);
            } else {
                break;
            }
        }
        last
    }

    /// The curve says what it should: a fault caught from some severity on
    /// with the control passing, or a harmless change never flagged.
    #[must_use]
    pub fn right(&self) -> bool {
        if self.harmless {
            self.points.iter().all(|(_, f)| *f == Some(false))
        } else {
            self.control_passes() && self.threshold().is_some()
        }
    }

    /// The smallest severity from which every larger one is flagged.
    #[must_use]
    pub fn threshold(&self) -> Option<f64> {
        let mut found = None;
        for (s, f) in self.points.iter().rev() {
            if *s <= 0.0 {
                break;
            }
            if *f == Some(true) {
                found = Some(*s);
            } else {
                break;
            }
        }
        found
    }
}

/// Run every check that claims the mutation's fault on the base and on a
/// variant at each severity (ascending; 0 is added as the control).
#[must_use]
pub fn dose_response(
    base: &Entry,
    mutation: &Mutation,
    doses: &[f64],
    checks: &[Check],
) -> Vec<Curve> {
    let mut levels = vec![0.0];
    levels.extend(doses.iter().copied().filter(|d| *d > 0.0));
    let variants: Vec<(f64, Option<Entry>)> = levels
        .iter()
        .map(|d| (*d, mutant(base, mutation, *d).ok()))
        .collect();
    checks
        .iter()
        .filter(|c| mutation.tests(c))
        .map(|check| Curve {
            check: check.name.clone(),
            mutation: mutation.name.clone(),
            base: base.id.clone(),
            harmless: !mutation.harmless.is_empty(),
            points: variants
                .iter()
                .map(|(d, e)| {
                    let said = e.as_ref().and_then(|e| {
                        let region = e.regions.get(&mutation.judged)?;
                        check
                            .against(&e.reference)
                            .run(&e.mesh, region, &e.regions)
                            .ok()
                            .map(|v| v.flagged)
                    });
                    (*d, said)
                })
                .collect(),
        })
        .collect()
}

/// Dose-response curves as a markdown table: `.` passed, `X` flagged,
/// `?` could not say, per severity.
#[must_use]
pub fn curves_markdown(curves: &[Curve]) -> String {
    let mut out = String::from(
        "| check | mutation | base | answers by severity (0 is the control) | control passes | caught from |\n|---|---|---|---|---|---|\n",
    );
    for c in curves {
        let marks: Vec<String> = c
            .points
            .iter()
            .map(|(s, f)| {
                let m = match f {
                    Some(true) => "X",
                    Some(false) => ".",
                    None => "?",
                };
                format!("{s}:{m}")
            })
            .collect();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} |",
            c.check,
            c.mutation,
            c.base,
            marks.join(" "),
            if c.control_passes() { "yes" } else { "**no**" },
            if c.harmless {
                match c.quiet_to() {
                    Some(q) if c.right() => format!("harmless: quiet to {q}"),
                    Some(q) => format!("harmless: **flags above {q}**"),
                    None => "harmless: **flags the base**".into(),
                }
            } else {
                c.threshold().map_or("**never**".into(), |t| format!("{t}"))
            },
        );
    }
    out
}
