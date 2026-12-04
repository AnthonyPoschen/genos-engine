//! Detail capture: a per-region checklist of the details a reference shows,
//! each checked on the region alone.
//!
//! A reference (a concept sheet, a proportion drawing, a photo) is
//! inspiration, not a template: the mesh need not match it pixel for
//! pixel, but every detail it shows should exist and read. The checklist
//! names each detail and the geometric cue that makes it read:
//!
//! | cue | reads as | organic | hard surface |
//! |---|---|---|---|
//! | `ridge` | a raised line | brow ridge, ear helix and antihelix, philtrum columns, lid margin | weld bead, raised trim, rib |
//! | `groove` | a sunk line | lid crease, nasolabial fold, alar groove, lip line | panel seam, cut line, vent slot |
//! | `bump` | a raised spot | the tragus, a mole, a knuckle | rivet, bolt head, greeble |
//! | `pit` | a sunk spot | nostril, ear canal, dimple | screw hole, port |
//! | `bevelled` | no razor-sharp edges | (rarely used) | every hard edge chamfered |
//!
//! Relief is measured in a band: the region is smoothed at `fine` (grain,
//! texture and noise go) and at `coarse` (the details go, the form stays),
//! and each vertex's relief is the first minus the second along the
//! normal. Runs of vertices raised or sunk past `depth` are the details;
//! a long thin run is a line, a compact one a spot. Fit is loose on
//! purpose: a detail counts if it is there at any position inside the
//! region, at any length above `min_length` of the region's span.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use genos_json::Value;

use super::core::num;
use super::mutate::{size, vertex_normals};
use super::{Cannot, Evaluator, Region, Verdict};
use crate::clothing_ops::SmoothMode;
use crate::reference::count;
use crate::select::{Mode, SetOp};
use crate::vec3::{dot, length, sub, V3};
use crate::Mesh;

pub const KINDS: &[&str] = &["details"];

/// The geometric cue a detail reads by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cue {
    Ridge,
    Groove,
    Bump,
    Pit,
    Bevelled,
}

impl Cue {
    fn parse(word: &str) -> Result<Self, String> {
        Ok(match word {
            "ridge" => Self::Ridge,
            "groove" => Self::Groove,
            "bump" => Self::Bump,
            "pit" => Self::Pit,
            "bevelled" => Self::Bevelled,
            other => {
                return Err(format!(
                    "cue {other} is not ridge, groove, bump, pit or bevelled"
                ))
            }
        })
    }

    fn word(self) -> &'static str {
        match self {
            Self::Ridge => "ridge",
            Self::Groove => "groove",
            Self::Bump => "bump",
            Self::Pit => "pit",
            Self::Bevelled => "bevelled",
        }
    }
}

/// One detail on the checklist.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub cue: Cue,
    /// How many of it (two rivets, two philtrum columns).
    pub min: usize,
    /// For lines: the shortest that counts, as a share of the region's span.
    pub min_length: f64,
    /// The most of this cue the region may show, for a region whose
    /// listed details are all it should have: a flat panel with six rivets
    /// says `max: 6` on the rivets and `max: 0` on pits, so a dent or a
    /// stray lump reads as an extra detail.
    pub max: Option<usize>,
}

/// The checklist for one region.
pub struct Details {
    pub items: Vec<Item>,
    /// Shares of the mesh's size: relief finer than `fine` is ignored, and
    /// forms broader than `coarse` are the base the details sit on.
    pub fine: f64,
    pub coarse: f64,
    /// How far raised or sunk a detail must be, as a share of the size.
    pub depth: f64,
    /// For `bevelled`: an edge whose faces turn more than this is sharp.
    pub sharp_degrees: f64,
}

/// # Errors
/// Bad params.
pub(crate) fn build(kind: &str, params: &Value) -> Result<Option<Box<dyn Evaluator>>, String> {
    if kind != "details" {
        return Ok(None);
    }
    let items = params
        .get("items")
        .and_then(Value::as_array)
        .ok_or("details needs items: [{name, cue, min, min_length, max}]")?
        .iter()
        .map(|it| {
            let word = |k: &str| it.get(k).and_then(Value::as_str).unwrap_or("");
            Ok(Item {
                name: word("name").to_owned(),
                cue: Cue::parse(word("cue"))?,
                min: it
                    .get("min")
                    .and_then(Value::as_u64)
                    .map_or(1, |n| usize::try_from(n).unwrap_or(usize::MAX)),
                min_length: num(it, "min_length", 0.25)?,
                max: it
                    .get("max")
                    .and_then(Value::as_u64)
                    .map(|n| usize::try_from(n).unwrap_or(usize::MAX)),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Some(Box::new(Details {
        items,
        fine: num(params, "fine", 0.004)?,
        coarse: num(params, "coarse", 0.15)?,
        depth: num(params, "depth", 0.0008)?,
        sharp_degrees: num(params, "sharp_degrees", 60.0)?,
    })))
}

/// `mesh` with `ids` smoothed at `scale` (world units), or as it was when
/// the mesh is too coarse to hold anything that fine.
fn smoothed(mesh: &Mesh, ids: &BTreeSet<u64>, scale: f64) -> Result<Mesh, Cannot> {
    let mut copy = mesh.clone();
    if scale <= 0.0 {
        return Ok(copy);
    }
    copy.selection.mode = Mode::Vertex;
    copy.apply_selection(SetOp::Set, ids.clone(), BTreeSet::new(), BTreeSet::new());
    match copy.smooth_selection_to_scale(scale, SmoothMode::Taubin) {
        Ok(_) => Ok(copy),
        Err(why) if why.contains("under two edges") => Ok(copy),
        Err(why) => Err(Cannot::Failed(why)),
    }
}

/// A run of raised or sunk vertices.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub raised: bool,
    pub vertices: usize,
    /// Along its longest path, world units.
    pub length: f64,
    /// Area over length, world units.
    pub width: f64,
    /// The largest relief in it, world units.
    pub peak: f64,
}

impl Run {
    #[must_use]
    pub fn is_line(&self) -> bool {
        self.length >= 3.0 * self.width
    }
}

fn neighbours(mesh: &Mesh, ids: &BTreeSet<u64>) -> BTreeMap<u64, BTreeSet<u64>> {
    let mut out: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        for (k, a) in corners.iter().enumerate() {
            let b = corners[(k + 1) % corners.len()];
            if ids.contains(a) && ids.contains(&b) {
                out.entry(*a).or_default().insert(b);
                out.entry(b).or_default().insert(*a);
            }
        }
    }
    out
}

/// The vertex furthest from `start` inside `set`, walking edges, and how
/// far (world units).
fn farthest(
    mesh: &Mesh,
    adj: &BTreeMap<u64, BTreeSet<u64>>,
    set: &BTreeSet<u64>,
    start: u64,
) -> (u64, f64) {
    let at = |v: &u64| mesh.model.vertices.get(v).copied().unwrap_or([0.0; 3]);
    let mut dist: BTreeMap<u64, f64> = BTreeMap::from([(start, 0.0)]);
    let mut queue = VecDeque::from([start]);
    // Breadth-first with relaxation: exact enough on a mesh's short edges.
    while let Some(v) = queue.pop_front() {
        let here = dist.get(&v).copied().unwrap_or(0.0);
        for n in adj
            .get(&v)
            .into_iter()
            .flatten()
            .filter(|n| set.contains(n))
        {
            let d = here + length(sub(at(n), at(&v)));
            if dist.get(n).is_none_or(|old| d < *old - 1e-12) {
                dist.insert(*n, d);
                queue.push_back(*n);
            }
        }
    }
    dist.into_iter().fold(
        (start, 0.0),
        |best, (v, d)| if d > best.1 { (v, d) } else { best },
    )
}

/// The runs of vertices whose relief passes `depth` either way.
///
/// Band-pass relief rings: a raised line leaves shallow sunk lines along
/// its flanks, and a pit a shallow raised rim. A run within two rings of
/// an opposite run at least twice as strong is taken for such a flank and
/// dropped; a real crease beside a ridge is about as strong as the ridge.
#[must_use]
pub fn runs(mesh: &Mesh, relief: &BTreeMap<u64, f64>, depth: f64) -> Vec<Run> {
    let ids: BTreeSet<u64> = relief.keys().copied().collect();
    let adj = neighbours(mesh, &ids);
    let at = |v: &u64| mesh.model.vertices.get(v).copied().unwrap_or([0.0; 3]);
    let mut found: Vec<(Run, BTreeSet<u64>)> = Vec::new();
    for raised in [true, false] {
        let hot: BTreeSet<u64> = relief
            .iter()
            .filter(|(_, h)| if raised { **h > depth } else { **h < -depth })
            .map(|(v, _)| *v)
            .collect();
        let mut seen = BTreeSet::new();
        for &seed in &hot {
            if !seen.insert(seed) {
                continue;
            }
            let mut set = BTreeSet::from([seed]);
            let mut queue = VecDeque::from([seed]);
            while let Some(v) = queue.pop_front() {
                for n in adj.get(&v).into_iter().flatten() {
                    if hot.contains(n) && seen.insert(*n) {
                        set.insert(*n);
                        queue.push_back(*n);
                    }
                }
            }
            if set.len() < 3 {
                continue;
            }
            let (end, _) = farthest(mesh, &adj, &set, seed);
            let (_, len) = farthest(mesh, &adj, &set, end);
            let edges: Vec<f64> = set
                .iter()
                .flat_map(|v| {
                    adj.get(v)
                        .into_iter()
                        .flatten()
                        .filter(|n| set.contains(n))
                        .map(move |n| (v, n))
                })
                .map(|(a, b)| length(sub(at(a), at(b))))
                .collect();
            let edge = edges.iter().sum::<f64>() / count(edges.len().max(1));
            let area = count(set.len()) * edge * edge;
            let length = len.max(edge);
            let peak = set
                .iter()
                .map(|v| relief.get(v).copied().unwrap_or(0.0).abs())
                .fold(0.0, f64::max);
            found.push((
                Run {
                    raised,
                    vertices: set.len(),
                    length,
                    width: area / length,
                    peak,
                },
                set,
            ));
        }
    }
    let owner: BTreeMap<u64, usize> = found
        .iter()
        .enumerate()
        .flat_map(|(k, (_, set))| set.iter().map(move |v| (*v, k)))
        .collect();
    let near = |set: &BTreeSet<u64>| -> BTreeSet<usize> {
        let mut ring: BTreeSet<u64> = set.clone();
        for _ in 0..2 {
            let next: BTreeSet<u64> = ring
                .iter()
                .flat_map(|v| adj.get(v).into_iter().flatten().copied())
                .collect();
            ring.extend(next);
        }
        ring.iter().filter_map(|v| owner.get(v).copied()).collect()
    };
    found
        .iter()
        .filter(|(run, set)| {
            !near(set).into_iter().any(|k| {
                found
                    .get(k)
                    .is_some_and(|(o, _)| o.raised != run.raised && o.peak >= 2.0 * run.peak)
            })
        })
        .map(|(run, _)| run.clone())
        .collect()
}

/// Each region vertex's relief in the band: smoothed at `fine` minus
/// smoothed at `coarse`, along the coarse normal.
///
/// # Errors
/// The kernel refuses to smooth.
pub fn band_relief(
    mesh: &Mesh,
    ids: &BTreeSet<u64>,
    fine: f64,
    coarse: f64,
) -> Result<BTreeMap<u64, f64>, Cannot> {
    // Smooth a margin beyond the region too: smoothing with the region's
    // own edge held still would flatten its broad curvature into relief.
    let pts: Vec<V3> = ids
        .iter()
        .filter_map(|v| mesh.model.vertices.get(v).copied())
        .collect();
    let centre = crate::vec3::scale(
        pts.iter().fold([0.0; 3], |a, p| crate::vec3::add(a, *p)),
        1.0 / count(pts.len().max(1)),
    );
    let reach = pts
        .iter()
        .map(|p| length(sub(*p, centre)))
        .fold(0.0, f64::max)
        + 2.0 * coarse;
    let wide: BTreeSet<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| length(sub(**p, centre)) <= reach)
        .map(|(v, _)| *v)
        .collect();
    let detail = smoothed(mesh, &wide, fine)?;
    let base = smoothed(&detail, &wide, coarse)?;
    let normals = vertex_normals(&base);
    Ok(ids
        .iter()
        .filter_map(|v| {
            let d = detail.model.vertices.get(v)?;
            let b = base.model.vertices.get(v)?;
            Some((
                *v,
                dot(sub(*d, *b), normals.get(v).copied().unwrap_or([0.0; 3])),
            ))
        })
        .collect())
}

/// Edges inside the region whose two faces turn more than `degrees`.
fn sharp_edges(mesh: &Mesh, ids: &BTreeSet<u64>, degrees: f64) -> usize {
    let at = |v: &u64| mesh.model.vertices.get(v).copied().unwrap_or([0.0; 3]);
    let normal = |c: &[u64]| -> V3 {
        let first = c.first().map_or([0.0; 3], at);
        let n = c.windows(2).skip(1).fold([0.0; 3], |a, w| {
            crate::vec3::add(
                a,
                crate::vec3::cross(sub(at(&w[0]), first), sub(at(&w[1]), first)),
            )
        });
        crate::vec3::unit(n).unwrap_or([0.0; 3])
    };
    let mut by_edge: BTreeMap<[u64; 2], Vec<V3>> = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        if !corners.iter().all(|v| ids.contains(v)) {
            continue;
        }
        let n = normal(corners);
        for (k, a) in corners.iter().enumerate() {
            let b = corners[(k + 1) % corners.len()];
            by_edge
                .entry([(*a).min(b), (*a).max(b)])
                .or_default()
                .push(n);
        }
    }
    let limit = degrees.to_radians().cos();
    by_edge
        .values()
        .filter(|ns| ns.len() == 2 && dot(ns[0], ns[1]) < limit)
        .count()
}

fn span(mesh: &Mesh, ids: &BTreeSet<u64>) -> f64 {
    let pts: Vec<V3> = ids
        .iter()
        .filter_map(|v| mesh.model.vertices.get(v).copied())
        .collect();
    let c = pts.iter().fold([0.0; 3], |a, p| crate::vec3::add(a, *p));
    let c = crate::vec3::scale(c, 1.0 / count(pts.len().max(1)));
    2.0 * pts.iter().map(|p| length(sub(*p, c))).fold(0.0, f64::max)
}

impl Evaluator for Details {
    fn evaluate(
        &self,
        mesh: &Mesh,
        region: &Region,
        _named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        let ids = region.vertices(mesh)?;
        let extent = size(mesh);
        let reach = span(mesh, &ids);
        let needs_relief = self.items.iter().any(|i| i.cue != Cue::Bevelled);
        let found = if needs_relief {
            let relief = band_relief(mesh, &ids, self.fine * extent, self.coarse * extent)?;
            runs(mesh, &relief, self.depth * extent)
        } else {
            Vec::new()
        };
        let mut readings = Vec::new();
        let mut lines = Vec::new();
        let mut missing = Vec::new();
        let mut extra = Vec::new();
        for cue in [Cue::Ridge, Cue::Groove, Cue::Bump, Cue::Pit, Cue::Bevelled] {
            let mut wanted: Vec<&Item> = self.items.iter().filter(|i| i.cue == cue).collect();
            if wanted.is_empty() {
                continue;
            }
            if cue == Cue::Bevelled {
                let sharp = sharp_edges(mesh, &ids, self.sharp_degrees);
                readings.push(("sharp_edges".to_owned(), count(sharp)));
                for item in wanted {
                    if sharp > 0 {
                        missing.push(item.name.clone());
                    }
                    lines.push(format!("{}: {sharp} sharp edges", item.name));
                }
                continue;
            }
            let raised = matches!(cue, Cue::Ridge | Cue::Bump);
            let line = matches!(cue, Cue::Ridge | Cue::Groove);
            let mut have: Vec<f64> = found
                .iter()
                .filter(|r| r.raised == raised && r.is_line() == line)
                .map(|r| r.length)
                .collect();
            have.sort_by(|a, b| b.total_cmp(a));
            readings.push((format!("{}s", cue.word()), count(have.len())));
            if wanted.iter().any(|i| i.max.is_some()) {
                let allowed: usize = wanted.iter().map(|i| i.max.unwrap_or(i.min)).sum();
                if have.len() > allowed {
                    extra.push(format!("{}s", cue.word()));
                    lines.push(format!(
                        "{} {}s where at most {allowed} belong",
                        have.len(),
                        cue.word()
                    ));
                }
            }
            wanted.sort_by(|a, b| b.min_length.total_cmp(&a.min_length));
            let mut next = have.iter().copied();
            for item in wanted {
                let shortest = if line { item.min_length * reach } else { 0.0 };
                let got = next
                    .by_ref()
                    .take(item.min)
                    .filter(|l| *l >= shortest)
                    .count();
                if got < item.min {
                    missing.push(item.name.clone());
                }
                lines.push(format!(
                    "{}: {got} of {} {}",
                    item.name,
                    item.min,
                    cue.word()
                ));
            }
        }
        readings.push(("missing".into(), count(missing.len())));
        readings.push(("extra".into(), count(extra.len())));
        let mut wrong = Vec::new();
        if !missing.is_empty() {
            wrong.push(format!("missing {}", missing.join(", ")));
        }
        if !extra.is_empty() {
            wrong.push(format!("extra {}", extra.join(", ")));
        }
        let note = if wrong.is_empty() {
            format!("every detail reads ({})", lines.join("; "))
        } else {
            format!("{} ({})", wrong.join("; "), lines.join("; "))
        };
        Ok(Verdict {
            flagged: !wrong.is_empty(),
            readings,
            note,
        })
    }
}
