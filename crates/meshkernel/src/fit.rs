//! Fit shapes and the contact check (`docs/systems/character-fit.md`).
//!
//! `fit_to_layer` fits gear (a vest) to what is under it in one worn
//! configuration (top `none`: the bare body) and records the move as a slot
//! shape that configuration drives (`vest_fit_bare`). The gear's inner
//! surface goes onto the nearest shown under-surface plus `gap`; its outer
//! surface moves with it, so the gear keeps its thickness. The move is
//! smoothed over the gear and never leaves the gear inside the under layer.
//! Rigid sub-parts (plates, pouches) move as rigid bodies that follow the
//! area they are attached to. `contact` measures how the gear's inner
//! surface sits on the layer under it.

use std::collections::{BTreeMap, BTreeSet};

use genos_meshcheck::model::{CorrectiveShape, Driver};

use crate::bvh::{Tri, TriBvh};
use crate::vec3::{add, cross, dot, length, newell, scale, sub, unit, V3};
use crate::Mesh;

/// A vertex is inside the under layer when it is this far behind it.
const INSIDE: f64 = 5e-4;
/// After smoothing, an inner vertex may stand this much over `gap`.
const SLACK: f64 = 1e-3;
/// Offsets shorter than this are not recorded.
const MOVED: f64 = 1e-9;

/// What `fit_to_layer` fits, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct FitParams {
    /// The gear parts to fit (with their children).
    pub parts: Vec<String>,
    /// The parts the gear fits onto: the under-layers or the body.
    pub under: Vec<String>,
    /// The slot and option that drive the shape (`none` for no option).
    pub slot: String,
    pub option: String,
    /// Other slot choices for the worn configuration, over the active ones.
    pub wear: BTreeMap<String, String>,
    /// The shape's name; `<first part>_fit_<option>` (`bare` for `none`) when `None`.
    pub name: Option<String>,
    /// The gear's thickness, inner to outer surface; the local thickness kept when `None`.
    pub thickness: Option<f64>,
    /// Metres between the under-surface and the gear's inner surface.
    pub gap: f64,
    /// How far from a gear vertex the under-surface is looked for.
    pub reach: f64,
    /// Smoothing passes over the move.
    pub smooth: usize,
    /// Sub-parts that move as rigid bodies.
    pub rigid: Vec<String>,
    /// How far from a rigid part the gear it follows is looked for.
    pub attach: f64,
}

impl Default for FitParams {
    fn default() -> Self {
        FitParams {
            parts: Vec::new(),
            under: Vec::new(),
            slot: String::new(),
            option: String::new(),
            wear: BTreeMap::new(),
            name: None,
            thickness: None,
            gap: 0.003,
            reach: 0.1,
            smooth: 4,
            rigid: Vec::new(),
            attach: 0.03,
        }
    }
}

/// What `fit_to_layer` recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct FitReport {
    pub name: String,
    /// Gear vertices on the inner and the outer surface that found the under-surface.
    pub inner: usize,
    pub outer: usize,
    /// Vertices the shape moves, and its largest offset.
    pub moved: usize,
    pub max_offset: f64,
    /// Rigid parts moved, each with the gear vertices it followed.
    pub rigid: Vec<(String, usize)>,
    /// After the fit: the largest gap of an inner vertex, and the least
    /// height of any gear vertex over the under-surface.
    pub max_gap: f64,
    pub min_height: f64,
}

/// How one gear part's inner surface sits on the layer under it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contact {
    pub part: String,
    /// Inner-surface vertices with an under-surface within reach.
    pub judged: usize,
    /// Of those, vertices inside the under layer, and the deepest.
    pub inside: usize,
    pub max_depth: f64,
    /// The gap over the under-surface: the largest, the mean and the 95th percentile.
    pub max_gap: f64,
    pub mean_gap: f64,
    pub p95_gap: f64,
}

/// Gear vertices on one side, each with the under-surface normal and its height over it.
type Side = BTreeMap<u64, (V3, f64)>;

/// The shown under-surface: its triangles, for the nearest point and its normal.
pub(crate) struct Under {
    bvh: TriBvh,
    normals: Vec<V3>,
}

impl Under {
    pub(crate) fn build(mesh: &Mesh, faces: &[u64], positions: &BTreeMap<u64, V3>) -> Under {
        let mut tris = Vec::new();
        let mut normals = Vec::new();
        for face in faces {
            let Some(corners) = mesh.model.faces.get(face) else { continue };
            let pts: Vec<V3> = corners.iter().filter_map(|v| positions.get(v).copied()).collect();
            if pts.len() < 3 {
                continue;
            }
            let face_n = unit(newell(&pts)).unwrap_or([0.0; 3]);
            for k in 1..pts.len() - 1 {
                let verts = [pts[0], pts[k], pts[k + 1]];
                let n = unit(cross(sub(verts[1], verts[0]), sub(verts[2], verts[0]))).unwrap_or(face_n);
                tris.push(Tri { verts, normal: n, id: u64::try_from(normals.len()).unwrap_or(u64::MAX) });
                normals.push(face_n);
            }
        }
        Under { bvh: TriBvh::build(tris), normals }
    }

    /// How far along `dir` from `origin` the surface is, within `reach`.
    pub(crate) fn ray(&self, origin: V3, dir: V3, reach: f64) -> Option<f64> {
        self.bvh.ray_hit(origin, dir, reach).map(|h| h.t)
    }

    /// The nearest point within `reach`, the face's outward normal there,
    /// and the height of `p` over the surface along it.
    pub(crate) fn nearest(&self, p: V3, reach: f64) -> Option<(V3, V3, f64)> {
        let hit = self.bvh.closest_point(p, reach)?;
        let n = *self.normals.get(usize::try_from(hit.id).ok()?)?;
        Some((hit.point, n, dot(sub(p, hit.point), n)))
    }
}

/// The faces of `parts` (with children) the choices leave shown.
fn shown_faces(mesh: &Mesh, parts: &[String], hidden: &BTreeSet<u64>) -> Result<Vec<u64>, String> {
    let mut faces = BTreeSet::new();
    for part in parts {
        faces.extend(mesh.part_faces(part)?);
    }
    Ok(faces.into_iter().filter(|f| !hidden.contains(f)).collect())
}

/// The parts of `parts` the choices wear: a part no slot option shows is
/// always worn; a part a slot shows is worn while that slot's worn option
/// shows it. A shell top with the top slot off is not under the vest.
pub(crate) fn worn_only(mesh: &Mesh, parts: &[String], choices: &BTreeMap<String, String>) -> Vec<String> {
    parts
        .iter()
        .filter(|part| {
            let listing: Vec<&crate::layers::Slot> = mesh.slots.values().filter(|s| s.all_parts().contains(part)).collect();
            listing.is_empty()
                || listing.iter().any(|s| {
                    let choice = choices.get(&s.name).map(String::as_str).or(s.active.as_deref());
                    choice.and_then(|c| s.option(c)).is_some_and(|o| o.parts().contains(part))
                })
        })
        .cloned()
        .collect()
}

/// The vertices of `parts` with their children.
fn vertices_of(mesh: &Mesh, parts: &[String]) -> Result<BTreeSet<u64>, String> {
    let mut out = BTreeSet::new();
    for part in parts {
        out.extend(mesh.part_vertices(part, true)?);
    }
    Ok(out)
}

/// Gear vertices that face the under-surface (their normal points into it),
/// each with the nearest point's normal and height. When none faces it the
/// gear is a sheet, and every vertex counts as inner.
fn inner_side(vertices: &BTreeSet<u64>, normals: &BTreeMap<u64, V3>, positions: &BTreeMap<u64, V3>, under: &Under, reach: f64) -> (Side, Side) {
    let mut inner = BTreeMap::new();
    let mut outer = BTreeMap::new();
    for v in vertices {
        let (Some(&p), Some(&n)) = (positions.get(v), normals.get(v)) else { continue };
        let Some((_, nu, h)) = under.nearest(p, reach) else { continue };
        if dot(n, nu) < 0.0 {
            inner.insert(*v, (nu, h));
        } else {
            outer.insert(*v, (nu, h));
        }
    }
    if inner.is_empty() {
        return (outer, BTreeMap::new());
    }
    (inner, outer)
}

/// Each vertex's edge neighbours within `set`.
fn neighbours(mesh: &Mesh, set: &BTreeSet<u64>) -> BTreeMap<u64, BTreeSet<u64>> {
    let mut out: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        for (i, a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            if set.contains(a) && set.contains(&b) {
                out.entry(*a).or_default().insert(b);
                out.entry(b).or_default().insert(*a);
            }
        }
    }
    out
}

impl Mesh {
    /// The choices of a worn configuration: `wear` over the active options,
    /// with `slot` wearing `option`.
    fn fit_choices(&self, params: &FitParams) -> Result<BTreeMap<String, String>, String> {
        let slot = self.slots.get(&params.slot).ok_or_else(|| format!("no slot named {}", params.slot))?;
        if params.option != "none" && slot.option(&params.option).is_none() {
            return Err(format!("{} is not an option of slot {}; none fits the slot with nothing on", params.option, params.slot));
        }
        let mut choices = params.wear.clone();
        choices.insert(params.slot.clone(), params.option.clone());
        Ok(choices)
    }

    /// Fit the gear to the layer under it in one worn configuration and
    /// record the move as a slot shape that `slot` wearing `option` drives
    /// (weight 1). A shape of the same name is replaced; while it is fitted
    /// it is off, so a fit can run again.
    ///
    /// # Errors
    /// An unknown part, slot or option, gear that is also under, a gap or
    /// reach out of range, or no gear vertex near the under-surface.
    #[expect(clippy::too_many_lines, reason = "one fit in its steps: inner, outer, smooth, band, rigid parts, record")]
    pub fn fit_to_layer(&mut self, params: &FitParams) -> Result<FitReport, String> {
        if params.parts.is_empty() || params.under.is_empty() {
            return Err("fit_to_layer needs parts (the gear) and under (what it fits onto)".into());
        }
        if !(params.gap >= 0.0 && params.reach > 0.0 && params.attach >= 0.0) || params.thickness.is_some_and(|t| t.is_nan() || t < 0.0) {
            return Err("gap, attach and thickness are 0 or more, reach above 0".into());
        }
        let choices = self.fit_choices(params)?;
        let name = params.name.clone().unwrap_or_else(|| format!("{}_fit_{}", params.parts[0], if params.option == "none" { "bare" } else { params.option.as_str() }));
        let mut weights = self.shape_weights(&choices);
        weights.remove(&name);
        let rest = self.model.slot_shaped(&weights);
        let hidden_under = self.hidden_under_gear(&choices, &params.parts);
        let under_vertices = vertices_of(self, &params.under)?;
        let gear = vertices_of(self, &params.parts)?;
        if let Some(v) = gear.iter().find(|v| under_vertices.contains(v)) {
            return Err(format!("vertex {v} is in the gear and under it; name parts that do not overlap"));
        }
        let under_parts = worn_only(self, &params.under, &choices);
        let under = Under::build(self, &shown_faces(self, &under_parts, &hidden_under)?, &rest);
        let rigid_vertices = vertices_of(self, &params.rigid)?;
        let soft: BTreeSet<u64> = gear.iter().copied().filter(|v| !rigid_vertices.contains(v)).collect();
        let normals = self.normals_posed(&soft, &rest);
        let (inner, outer) = inner_side(&soft, &normals, &rest, &under, params.reach);
        if inner.is_empty() {
            return Err(format!("no gear vertex has the under-surface within reach {} m", params.reach));
        }
        let mut field: BTreeMap<u64, V3> = soft.iter().map(|v| (*v, [0.0; 3])).collect();
        for (v, (nu, h)) in &inner {
            field.insert(*v, scale(*nu, params.gap - h));
        }
        // The outer surface moves with the inner surface behind it.
        let gear_faces: Vec<u64> = shown_faces(self, &params.parts, &BTreeSet::new())?;
        let own = Under::build(self, &gear_faces, &rest);
        let inner_points: Vec<(u64, V3)> = inner.keys().filter_map(|v| rest.get(v).map(|p| (*v, *p))).collect();
        // Each outer vertex: the inner vertex behind it, and the thickness change.
        let mut behind: BTreeMap<u64, (u64, V3)> = BTreeMap::new();
        for v in outer.keys() {
            let (Some(&p), Some(&n)) = (rest.get(v), normals.get(v)) else { continue };
            let back = own.bvh.ray_hit(add(p, scale(n, -1e-5)), scale(n, -1.0), params.reach);
            let at = back.map_or(p, |h| h.point);
            let nearest = inner_points.iter().min_by(|a, b| length(sub(a.1, at)).total_cmp(&length(sub(b.1, at))));
            let Some((from, _)) = nearest else { continue };
            let grow = match (params.thickness, back) {
                (Some(t), Some(hit)) => scale(n, t - hit.t),
                _ => [0.0; 3],
            };
            behind.insert(*v, (*from, grow));
        }
        let follow = |field: &mut BTreeMap<u64, V3>| {
            for (v, (from, grow)) in &behind {
                let d = add(field.get(from).copied().unwrap_or([0.0; 3]), *grow);
                field.insert(*v, d);
            }
        };
        follow(&mut field);
        // Smooth the move over the gear. Then the inner surface goes back
        // into the band from gap to gap + SLACK over the under-surface, the
        // outer surface follows it again, and no vertex is left inside.
        let links = neighbours(self, &soft);
        for _ in 0..params.smooth {
            let before = field.clone();
            for (v, d) in &mut field {
                let Some(around) = links.get(v).filter(|a| !a.is_empty()) else { continue };
                let mean = around.iter().filter_map(|u| before.get(u)).fold([0.0; 3], |acc, x| add(acc, *x));
                let count = f64::from(u32::try_from(around.len()).unwrap_or(u32::MAX));
                *d = add(scale(*d, 0.5), scale(mean, 0.5 / count));
            }
        }
        // The nearest under-point moves with a vertex that slid, so the band
        // is measured again from where the vertex is now, a few times.
        for _ in 0..3 {
            for v in inner.keys() {
                let (Some(p), Some(d)) = (rest.get(v), field.get_mut(v)) else { continue };
                let Some((_, nu, now)) = under.nearest(add(*p, *d), params.reach) else { continue };
                let want = now.clamp(params.gap, params.gap + SLACK);
                *d = add(*d, scale(nu, want - now));
            }
        }
        follow(&mut field);
        for v in outer.keys() {
            let (Some(p), Some(d)) = (rest.get(v), field.get_mut(v)) else { continue };
            let Some((_, nu, now)) = under.nearest(add(*p, *d), params.reach) else { continue };
            if now < params.gap + INSIDE {
                *d = add(*d, scale(nu, params.gap + INSIDE - now));
            }
        }
        // Rigid parts follow the gear they are attached to, in the order
        // given: a later rigid part also follows the rigid parts placed
        // before it (pouches on a rigid plate panel).
        let mut rigid_report = Vec::new();
        let mut placed: BTreeSet<u64> = BTreeSet::new();
        for part in &params.rigid {
            let own_vertices = self.part_vertices(part, true)?;
            let points: Vec<V3> = own_vertices.iter().filter_map(|v| rest.get(v).copied()).collect();
            let attached: Vec<u64> = soft
                .iter()
                .chain(placed.iter())
                .copied()
                .filter(|v| !own_vertices.contains(v))
                .filter(|v| rest.get(v).is_some_and(|p| points.iter().any(|q| length(sub(*p, *q)) <= params.attach)))
                .collect();
            let from: Vec<V3> = attached.iter().filter_map(|v| rest.get(v).copied()).collect();
            let to: Vec<V3> = attached.iter().filter_map(|v| Some(add(*rest.get(v)?, *field.get(v)?))).collect();
            let (turn, shift) = if from.len() >= 3 { rigid_fit(&from, &to) } else { (IDENTITY, mean_of(&to).zip(mean_of(&from)).map_or([0.0; 3], |(a, b)| sub(a, b))) };
            let mut moved: BTreeMap<u64, V3> = own_vertices.iter().filter_map(|v| rest.get(v).map(|p| (*v, add(rotate(&turn, *p), shift)))).collect();
            // A rigid part that ends inside the under layer steps out along the mean normal.
            let mut deepest = (0.0_f64, [0.0; 3]);
            for p in moved.values() {
                if let Some((_, nu, h)) = under.nearest(*p, params.reach) {
                    if params.gap - h > deepest.0 {
                        deepest = (params.gap - h, nu);
                    }
                }
            }
            if deepest.0 > 0.0 {
                for p in moved.values_mut() {
                    *p = add(*p, scale(deepest.1, deepest.0));
                }
            }
            for (v, p) in moved {
                if let Some(r) = rest.get(&v) {
                    field.insert(v, sub(p, *r));
                }
            }
            placed.extend(own_vertices.iter().copied());
            rigid_report.push((part.clone(), attached.len()));
        }
        let deltas: BTreeMap<u64, V3> = field.into_iter().filter(|(_, d)| length(*d) > MOVED).collect();
        let max_offset = deltas.values().map(|d| length(*d)).fold(0.0, f64::max);
        let mut fitted = rest.clone();
        for (v, d) in &deltas {
            if let Some(p) = fitted.get_mut(v) {
                *p = add(*p, *d);
            }
        }
        let after = self.contact_at(&params.parts, &params.rigid, &under_parts, &fitted, &hidden_under, params.reach)?;
        let max_gap = after.iter().map(|c| c.max_gap).fold(0.0, f64::max);
        let min_height = gear.iter().filter_map(|v| fitted.get(v)).filter_map(|p| under.nearest(*p, params.reach)).map(|(_, _, h)| h).fold(f64::INFINITY, f64::min);
        let report = FitReport { name: name.clone(), inner: inner.len(), outer: outer.len(), moved: deltas.len(), max_offset, rigid: rigid_report, max_gap, min_height };
        self.model.correctives.retain(|c| c.name != name);
        self.add_corrective_shape(CorrectiveShape { name: name.clone(), driver: Driver::Slots, deltas })?;
        let mut shapes = self.slots.get(&params.slot).and_then(|s| s.worn_option(Some(&params.option))).map_or_else(BTreeMap::new, |o| o.shapes.clone());
        shapes.insert(name, 1.0);
        self.set_option_effects(&params.slot.clone(), &params.option.clone(), None, Some(shapes))?;
        Ok(report)
    }

    /// How each gear part's inner surface sits on the shown faces of
    /// `under` in the configuration `wear` (over the active options): slot
    /// and fit shapes on, hidden faces left out (a face that only the gear's
    /// own options hide is still under it). The vertices of the parts
    /// in `except` (rigid pouches that stand off the vest) are not judged.
    ///
    /// # Errors
    /// An unknown part.
    pub fn contact(&self, parts: &[String], except: &[String], under: &[String], wear: &BTreeMap<String, String>, reach: f64) -> Result<Vec<Contact>, String> {
        let rest = self.worn_rest(&self.shape_weights(wear));
        self.contact_at(parts, except, &worn_only(self, under, wear), rest.as_ref(), &self.hidden_under_gear(wear, parts), reach)
    }

    /// The faces hidden in the configuration `choices`, less those that only
    /// the options wearing `gear` hide: the layer as it lies under the gear
    /// (the trousers under the belt are still under the belt).
    fn hidden_under_gear(&self, choices: &BTreeMap<String, String>, gear: &[String]) -> BTreeSet<u64> {
        let mut without_gear = choices.clone();
        for slot in self.slots.values() {
            let worn = slot.worn_option(choices.get(&slot.name).or(slot.active.as_ref()).map(String::as_str));
            if worn.is_some_and(|o| o.parts().iter().any(|p| gear.contains(p))) {
                without_gear.insert(slot.name.clone(), "none".to_owned());
            }
        }
        self.hidden_faces(&without_gear)
    }

    /// As [`Mesh::contact`], at `positions` (a worn rest or a pose) with
    /// `hidden` faces, and every part of `under` counted as worn.
    ///
    /// # Errors
    /// An unknown part.
    pub fn contact_at(&self, parts: &[String], except: &[String], under: &[String], positions: &BTreeMap<u64, V3>, hidden: &BTreeSet<u64>, reach: f64) -> Result<Vec<Contact>, String> {
        let surface = Under::build(self, &shown_faces(self, under, hidden)?, positions);
        let skipped = vertices_of(self, except)?;
        let mut out = Vec::new();
        for part in parts {
            let faces = shown_faces(self, std::slice::from_ref(part), hidden)?;
            let shown: BTreeSet<u64> = faces.iter().filter_map(|f| self.model.faces.get(f)).flatten().copied().filter(|v| !skipped.contains(v)).collect();
            let normals = self.normals_posed(&shown, positions);
            let (inner, _) = inner_side(&shown, &normals, positions, &surface, reach);
            let mut gaps: Vec<f64> = inner.values().map(|(_, h)| *h).collect();
            gaps.sort_by(f64::total_cmp);
            let inside: Vec<f64> = gaps.iter().copied().filter(|h| *h < -INSIDE).collect();
            let count = gaps.len();
            let mean = if count == 0 { 0.0 } else { gaps.iter().sum::<f64>() / f64::from(u32::try_from(count).unwrap_or(u32::MAX)) };
            let p95 = gaps.get((count * 95 / 100).min(count.saturating_sub(1))).copied().unwrap_or(0.0);
            out.push(Contact {
                part: part.clone(),
                judged: count,
                inside: inside.len(),
                max_depth: inside.iter().map(|h| -h).fold(0.0, f64::max),
                max_gap: gaps.last().copied().unwrap_or(0.0).max(0.0),
                mean_gap: mean,
                p95_gap: p95,
            });
        }
        Ok(out)
    }
}

pub(crate) type M3 = [[f64; 3]; 3];
const IDENTITY: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

pub(crate) fn rotate(m: &M3, p: V3) -> V3 {
    [0, 1, 2].map(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2])
}

fn mean_of(points: &[V3]) -> Option<V3> {
    let n = f64::from(u32::try_from(points.len()).ok().filter(|n| *n > 0)?);
    Some(scale(points.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / n))
}

/// The rotation and shift that carry `from` onto `to` best in least squares
/// (Horn's quaternion method): `to ≈ R · from + t`.
fn rigid_fit(from: &[V3], to: &[V3]) -> (M3, V3) {
    let (Some(ca), Some(cb)) = (mean_of(from), mean_of(to)) else { return (IDENTITY, [0.0; 3]) };
    let mut s = [[0.0; 3]; 3];
    for (a, b) in from.iter().zip(to) {
        add_outer(&mut s, sub(*a, ca), sub(*b, cb));
    }
    let r = best_rotation(&s);
    (r, sub(cb, rotate(&r, ca)))
}

/// `s += a bᵀ`.
pub(crate) fn add_outer(s: &mut M3, a: V3, b: V3) {
    for (row, ai) in s.iter_mut().zip(a) {
        for (cell, bj) in row.iter_mut().zip(b) {
            *cell += ai * bj;
        }
    }
}

/// The rotation `R` that best turns the `a` of a covariance `Σ a bᵀ` onto
/// its `b` (Horn's quaternion method).
#[expect(clippy::many_single_char_names, reason = "the terms of Horn's quaternion method")]
pub(crate) fn best_rotation(s: &M3) -> M3 {
    let [[xx, xy, xz], [yx, yy, yz], [zx, zy, zz]] = *s;
    let n = [
        [xx + yy + zz, yz - zy, zx - xz, xy - yx],
        [yz - zy, xx - yy - zz, xy + yx, zx + xz],
        [zx - xz, xy + yx, -xx + yy - zz, yz + zy],
        [xy - yx, zx + xz, yz + zy, -xx - yy + zz],
    ];
    let [w, x, y, z] = largest_eigenvector(n);
    [
        [w * w + x * x - y * y - z * z, 2.0 * (x * y - w * z), 2.0 * (x * z + w * y)],
        [2.0 * (x * y + w * z), w * w - x * x + y * y - z * z, 2.0 * (y * z - w * x)],
        [2.0 * (x * z - w * y), 2.0 * (y * z + w * x), w * w - x * x - y * y + z * z],
    ]
}

/// The unit eigenvector of the largest eigenvalue of a symmetric 4x4 (Jacobi).
#[expect(clippy::many_single_char_names, clippy::needless_range_loop, reason = "the Jacobi rotation in its textbook form")]
fn largest_eigenvector(mut a: [[f64; 4]; 4]) -> [f64; 4] {
    let mut v = [[0.0; 4]; 4];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _ in 0..64 {
        let mut off = 0.0;
        for i in 0..4 {
            for j in i + 1..4 {
                off += a[i][j] * a[i][j];
            }
        }
        if off < 1e-30 {
            break;
        }
        for p in 0..4 {
            for q in p + 1..4 {
                if a[p][q].abs() < 1e-300 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..4 {
                    let (akp, akq) = (a[k][p], a[k][q]);
                    a[k][p] = c * akp - s * akq;
                    a[k][q] = s * akp + c * akq;
                }
                for k in 0..4 {
                    let (apk, aqk) = (a[p][k], a[q][k]);
                    a[p][k] = c * apk - s * aqk;
                    a[q][k] = s * apk + c * aqk;
                }
                for row in &mut v {
                    let (vkp, vkq) = (row[p], row[q]);
                    row[p] = c * vkp - s * vkq;
                    row[q] = s * vkp + c * vkq;
                }
            }
        }
    }
    let best = (0..4).max_by(|i, j| a[*i][*i].total_cmp(&a[*j][*j])).unwrap_or(0);
    let e = [v[0][best], v[1][best], v[2][best], v[3][best]];
    let len = e.iter().map(|x| x * x).sum::<f64>().sqrt();
    if len > 0.0 {
        e.map(|x| x / len)
    } else {
        [1.0, 0.0, 0.0, 0.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rigid_fit_finds_a_quarter_turn_and_a_shift() {
        let from = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let to: Vec<V3> = from.iter().map(|p| [-p[1] + 0.5, p[0], p[2] - 0.25]).collect();
        let (r, t) = rigid_fit(&from, &to);
        for (a, b) in from.iter().zip(&to) {
            assert!(length(sub(add(rotate(&r, *a), t), *b)) < 1e-9, "{a:?} -> {b:?}");
        }
    }
}
