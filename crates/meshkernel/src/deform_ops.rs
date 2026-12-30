//! Blender batch 5, deform and sculpt on the selection: shrinkwrap onto a
//! part, to sphere, shear, randomize, array, and the inflate, flatten,
//! pinch and draw brushes as falloff deforms.

use std::collections::{BTreeMap, BTreeSet};

use crate::select::{Mode, SetOp};
use crate::tip::Tip;
use crate::vec3::{add, centroid, dot, length, newell, scale, sub, unit, V3};
use crate::{Change, Mesh};

/// The point of triangle `t` nearest to `p` (Ericson, Real-Time Collision Detection 5.1.5).
pub(crate) fn closest_on_triangle(point: V3, tri: [V3; 3]) -> V3 {
    let [a, b, c] = tri;
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(point, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(point, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, scale(ab, d1 / (d1 - d3)));
    }
    let cp = sub(point, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, scale(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return add(b, scale(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = 1.0 / (va + vb + vc);
    add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))
}

/// A small deterministic generator (`SplitMix64`), so randomize repeats.
pub(crate) fn splitmix(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    let top = u32::try_from(z >> 32).unwrap_or(u32::MAX);
    f64::from(top) / f64::from(u32::MAX) * 2.0 - 1.0
}

/// A sculpt brush.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brush {
    /// Along each vertex normal.
    Inflate,
    /// Toward the mean plane of the vertices under the brush.
    Flatten,
    /// Toward the brush centre.
    Pinch,
    /// Along the mean normal under the brush.
    Draw,
    /// By `delta`, as a grab stroke.
    Grab,
    /// Pinch toward the centre and press in along the mean normal: a groove.
    Crease,
    /// Toward the mean of each vertex's edge neighbours.
    Smooth,
    /// Smooth along the surface only: the move toward the neighbours' mean
    /// with its part along the vertex normal taken out, so it evens out the
    /// spacing and stretched quads without shrinking the form.
    Relax,
    /// Volume-preserving smooth (Taubin's λ|μ): a smooth step, then a
    /// slightly larger step back, which cancels the shrink of plain smooth
    /// while still removing small bumps.
    Taubin,
    /// Up (or, with a negative strength, down) to the plane under the brush
    /// raised by the strength: fills hollows, builds flat layers.
    Clay,
    /// Clay with a square tip laid along the stroke (`delta` gives the
    /// direction for a single dab).
    ClayStrips,
    /// Paints the paint mask: a positive strength protects, a negative one
    /// frees; nothing moves.
    Mask,
}

/// Taubin's back step for a forward step `lambda`, with pass-band 0.1.
#[must_use]
pub fn taubin_mu(lambda: f64) -> f64 {
    lambda / (0.1 * lambda - 1.0)
}

/// The move toward the mean of `near`, scaled by `factor`, or nothing.
pub(crate) fn toward_mean(p: V3, near: &[V3], factor: f64) -> V3 {
    if near.is_empty() {
        [0.0; 3]
    } else {
        scale(sub(centroid(near), p), factor)
    }
}

/// `step` with its part along unit `normal` taken out.
pub(crate) fn along_surface(step: V3, normal: V3) -> V3 {
    sub(step, scale(normal, dot(step, normal)))
}

impl Brush {
    /// # Errors
    /// Unknown name.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "inflate" => Ok(Self::Inflate),
            "flatten" => Ok(Self::Flatten),
            "pinch" => Ok(Self::Pinch),
            "draw" => Ok(Self::Draw),
            "grab" => Ok(Self::Grab),
            "crease" => Ok(Self::Crease),
            "smooth" => Ok(Self::Smooth),
            "relax" => Ok(Self::Relax),
            "taubin" => Ok(Self::Taubin),
            "clay" => Ok(Self::Clay),
            "clay_strips" => Ok(Self::ClayStrips),
            "mask" => Ok(Self::Mask),
            other => Err(format!(
                "brush is inflate, flatten, pinch, draw, grab, crease, smooth, relax, taubin, clay, clay_strips or mask, not {other}"
            )),
        }
    }
}

/// How [`Mesh::follow_surface`] snaps a moved vertex back.
#[derive(Clone, Debug)]
pub struct Follow {
    /// 0 leaves the move alone, 1 lands on the old surface.
    pub strength: f64,
    /// Least dot of a target's normal with the vertex's normal.
    pub min_dot: f64,
    /// How many edges from the vertex a target triangle may start.
    pub rings: usize,
    /// Vertices that neither snap nor serve as a target.
    pub exclude: BTreeSet<u64>,
}

impl Default for Follow {
    fn default() -> Self {
        Self { strength: 1.0, min_dot: 0.6, rings: 8, exclude: BTreeSet::new() }
    }
}

impl Mesh {
    fn selected_or_error(&self) -> Result<Vec<u64>, String> {
        if self.selection.vertices.is_empty() {
            return Err("nothing is selected".into());
        }
        Ok(self.selection.vertices.iter().copied().collect())
    }

    /// Move each selected vertex onto the nearest point of part `target`'s
    /// surface, then `offset` out along that face's normal, as Blender's
    /// Carry the vertices a transform just moved back onto the surface as it
    /// was before the move (`before`, every vertex's old position): each
    /// moved vertex goes `follow.strength` (0 to 1) of the way to the nearest
    /// point of the old surface that it may snap to. A feature widened or
    /// slid across a curved surface then wraps round the curve instead of
    /// standing off it as a shelf.
    ///
    /// A target triangle counts only when (1) its old normal agrees with the
    /// vertex's old normal (`dot` at least `follow.min_dot`), so an inner
    /// wall or the far side of an opening is never taken, (2) it lies within
    /// `follow.rings` edges of the vertex, so a surface that merely passes
    /// nearby is never taken, and (3) it touches no `follow.exclude` vertex.
    /// Excluded vertices are not snapped either. Relief the move carried is
    /// pulled to the old surface too, so use it for slides and spreads, not
    /// for pushing a mass out. Returns how many vertices it moved.
    ///
    /// # Errors
    /// A strength outside 0 to 1, or a `min_dot` outside -1 to 1.
    pub fn follow_surface(&mut self, before: &BTreeMap<u64, V3>, follow: &Follow) -> Result<usize, String> {
        if !(0.0..=1.0).contains(&follow.strength) {
            return Err("follow is a strength from 0 to 1".into());
        }
        if !(-1.0..=1.0).contains(&follow.min_dot) {
            return Err("follow min_dot is from -1 to 1".into());
        }
        let mut tris: Vec<([V3; 3], V3, [u64; 3])> = Vec::new();
        let mut around: BTreeMap<u64, V3> = BTreeMap::new();
        let mut near: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for c in self.model.faces.values() {
            let pts: Vec<V3> = c.iter().filter_map(|v| before.get(v).copied()).collect();
            if pts.len() != c.len() {
                continue;
            }
            let n = newell(&pts);
            for (i, v) in c.iter().enumerate() {
                let slot = around.entry(*v).or_insert([0.0; 3]);
                *slot = add(*slot, n);
                near.entry(*v).or_default().insert(c[(i + 1) % c.len()]);
                near.entry(c[(i + 1) % c.len()]).or_default().insert(*v);
            }
            let flat = unit(n).unwrap_or([0.0; 3]);
            for k in 1..pts.len().saturating_sub(1) {
                tris.push(([pts[0], pts[k], pts[k + 1]], flat, [c[0], c[k], c[k + 1]]));
            }
        }
        let moved: Vec<(u64, V3)> = self
            .model
            .vertices
            .iter()
            .filter(|(id, p)| !follow.exclude.contains(id) && before.get(id).is_some_and(|q| length(sub(**p, *q)) > 1e-12))
            .map(|(id, p)| (*id, *p))
            .collect();
        let mut snapped = Vec::new();
        for (id, p) in &moved {
            let Some(normal) = around.get(id).and_then(|n| unit(*n)) else { continue };
            let mut reach: BTreeSet<u64> = BTreeSet::from([*id]);
            let mut edge = vec![*id];
            for _ in 0..follow.rings {
                let mut next = Vec::new();
                for v in &edge {
                    for w in near.get(v).into_iter().flatten() {
                        if reach.insert(*w) {
                            next.push(*w);
                        }
                    }
                }
                edge = next;
            }
            let nearest = tris
                .iter()
                .filter(|(_, n, ids)| {
                    dot(*n, normal) >= follow.min_dot
                        && ids.iter().any(|v| reach.contains(v))
                        && !ids.iter().any(|v| follow.exclude.contains(v))
                })
                .map(|(t, _, _)| closest_on_triangle(*p, *t))
                .min_by(|a, b| length(sub(*a, *p)).total_cmp(&length(sub(*b, *p))));
            if let Some(q) = nearest {
                snapped.push((*id, add(*p, scale(sub(q, *p), follow.strength))));
            }
        }
        for (id, p) in &snapped {
            self.model.vertices.insert(*id, *p);
        }
        Ok(snapped.len())
    }

    /// Shrinkwrap (nearest surface point). Returns how many moved.
    ///
    /// # Errors
    /// Nothing selected, an unknown part, or a part with no faces.
    pub fn shrinkwrap(&mut self, target: &str, offset: f64) -> Result<usize, String> {
        self.shrinkwrap_along(target, offset, None)
    }

    /// Shrinkwrap along `direction`: each selected vertex moves along that
    /// line (either way) to the nearest point where it meets the target, so
    /// a move made before the wrap (a lid raised, a panel slid) is kept
    /// across the line. A vertex whose line misses the target stays. With
    /// no direction, the nearest surface point, as `shrinkwrap`.
    ///
    /// # Errors
    /// Nothing selected, an unknown part, a part with no faces, or a
    /// direction of zero length.
    pub fn shrinkwrap_along(&mut self, target: &str, offset: f64, direction: Option<V3>) -> Result<usize, String> {
        let direction = match direction {
            Some(d) => Some(unit(d).ok_or("the direction has a length")?),
            None => None,
        };
        let chosen = self.selected_or_error()?;
        let members = self.part_vertices(target, true)?;
        let mut tris: Vec<([V3; 3], V3)> = Vec::new();
        for c in self
            .model
            .faces
            .values()
            .filter(|c| !c.is_empty() && c.iter().all(|v| members.contains(v)))
        {
            let pts: Vec<V3> = c
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect();
            let n = unit(newell(&pts)).unwrap_or([0.0; 3]);
            for k in 1..pts.len().saturating_sub(1) {
                tris.push(([pts[0], pts[k], pts[k + 1]], n));
            }
        }
        if tris.is_empty() {
            return Err(format!("part {target} has no faces"));
        }
        let mut moved = 0;
        for v in chosen.into_iter().filter(|v| !members.contains(v)) {
            let p = self.position(v)?;
            let best = match direction {
                None => tris
                    .iter()
                    .map(|(t, n)| (closest_on_triangle(p, *t), *n))
                    .min_by(|a, b| length(sub(a.0, p)).total_cmp(&length(sub(b.0, p)))),
                Some(d) => tris
                    .iter()
                    .filter_map(|(t, n)| line_hit(p, d, *t).map(|s| (add(p, scale(d, s)), *n, s.abs())))
                    .min_by(|a, b| a.2.total_cmp(&b.2))
                    .map(|(q, n, _)| (q, n)),
            };
            if let Some((q, n)) = best {
                self.model.vertices.insert(v, add(q, scale(n, offset)));
                moved += 1;
            }
        }
        Ok(moved)
    }

    /// Shrinkwrap the selection onto `target`, then carry the move out to
    /// the vertices around it: one within `radius` of a moved vertex takes
    /// that vertex's move, faded by a smooth falloff and held by the mask.
    /// The target's own vertices stay.
    ///
    /// # Errors
    /// As `shrinkwrap`, or a radius that is not above 0.
    pub fn shrinkwrap_blend(
        &mut self,
        target: &str,
        offset: f64,
        radius: f64,
        direction: Option<V3>,
    ) -> Result<usize, String> {
        if !(radius > 0.0 && radius.is_finite()) {
            return Err("the falloff radius is above 0".into());
        }
        let before = self.model.vertices.clone();
        let chosen = self.selected_or_error()?;
        let moved = self.shrinkwrap_along(target, offset, direction)?;
        let members = self.part_vertices(target, true)?;
        let shifts: Vec<(V3, V3)> = chosen
            .iter()
            .filter_map(|v| {
                Some((
                    before.get(v).copied()?,
                    sub(
                        self.model.vertices.get(v).copied()?,
                        before.get(v).copied()?,
                    ),
                ))
            })
            .collect();
        let around: Vec<u64> = before
            .keys()
            .copied()
            .filter(|v| !chosen.contains(v) && !members.contains(v))
            .collect();
        for v in around {
            let p = before[&v];
            let nearest = shifts
                .iter()
                .map(|(q, d)| (length(sub(p, *q)), *d))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((dist, d)) = nearest.filter(|(dist, _)| *dist < radius) {
                let t = 1.0 - dist / radius;
                let w = t * t * (3.0 - 2.0 * t) * self.freedom(v);
                self.model.vertices.insert(v, add(p, scale(d, w)));
            }
        }
        Ok(moved)
    }

    /// Round the selection toward a cylinder: about the line through its
    /// centre along `axis`, each vertex moves `factor` of the way to the
    /// mean distance from that line (or to `radius`). Vertices nearer the line than half the
    /// mean (a cap's middle) stay, so a capped tube keeps its cap.
    ///
    /// # Errors
    /// Nothing selected, a factor outside 0 to 1, or an axis of zero length.
    pub fn to_cylinder(
        &mut self,
        factor: f64,
        axis: V3,
        radius: Option<f64>,
    ) -> Result<(), String> {
        if !(0.0..=1.0).contains(&factor) {
            return Err("the factor is 0 to 1".into());
        }
        let axis = unit(axis).ok_or("the axis has a length")?;
        let chosen = self.selected_or_error()?;
        let points: Vec<V3> = chosen
            .iter()
            .filter_map(|v| self.model.vertices.get(v).copied())
            .collect();
        let mid = centroid(&points);
        let off = |p: V3| {
            let d = sub(p, mid);
            sub(d, scale(axis, dot(d, axis)))
        };
        let mean = points.iter().map(|p| length(off(*p))).sum::<f64>()
            / f64::from(u32::try_from(points.len()).unwrap_or(u32::MAX));
        let radius = match radius {
            Some(r) if r > 0.0 && r.is_finite() => r,
            Some(_) => return Err("the radius is above 0".into()),
            None => mean,
        };
        for v in chosen {
            let p = self.position(v)?;
            let r = off(p);
            let now = length(r);
            if now < 0.5 * mean {
                continue;
            }
            let goal = scale(r, radius / now);
            let moved = add(p, scale(sub(goal, r), factor * self.freedom(v)));
            self.model.vertices.insert(v, moved);
        }
        Ok(())
    }

    /// Blend the selection toward a sphere about its centre, as Blender's
    /// To Sphere: `factor` 1 puts every vertex at the mean radius.
    ///
    /// # Errors
    /// Nothing selected, or a factor outside 0 to 1.
    pub fn to_sphere(&mut self, factor: f64) -> Result<(), String> {
        if !(0.0..=1.0).contains(&factor) {
            return Err("the factor is 0 to 1".into());
        }
        let chosen = self.selected_or_error()?;
        let points: Vec<V3> = chosen
            .iter()
            .filter_map(|v| self.model.vertices.get(v).copied())
            .collect();
        let mid = centroid(&points);
        let radius = points.iter().map(|p| length(sub(*p, mid))).sum::<f64>()
            / f64::from(u32::try_from(points.len()).unwrap_or(u32::MAX));
        for v in chosen {
            let p = self.position(v)?;
            let Some(dir) = unit(sub(p, mid)) else {
                continue;
            };
            let target = add(mid, scale(dir, radius));
            self.model
                .vertices
                .insert(v, add(p, scale(sub(target, p), factor)));
        }
        Ok(())
    }

    /// Shear the selection: each vertex moves `factor` times its offset
    /// from the pivot along `axis`, in direction `along`, as Blender's Shear.
    ///
    /// # Errors
    /// Nothing selected, or an axis or direction of zero length.
    pub fn shear(&mut self, factor: f64, axis: V3, along: V3) -> Result<(), String> {
        let k = unit(axis).ok_or("the shear axis has no length")?;
        let d = unit(along).ok_or("the shear direction has no length")?;
        let chosen = self.selected_or_error()?;
        let mid = self.selection_centre();
        for v in chosen {
            let p = self.position(v)?;
            let height = dot(sub(p, mid), k);
            self.model
                .vertices
                .insert(v, add(p, scale(d, factor * height)));
        }
        Ok(())
    }

    /// Move each selected vertex by up to `amount` on each axis, from a
    /// generator seeded with `seed` and walked in vertex-id order, as
    /// Blender's Randomize with a seed.
    ///
    /// # Errors
    /// Nothing selected, or an amount that is negative.
    pub fn randomize(&mut self, amount: f64, seed: u64) -> Result<(), String> {
        if !(amount.is_finite() && amount >= 0.0) {
            return Err("the amount is zero or more".into());
        }
        let chosen = self.selected_or_error()?;
        let mut state = seed;
        for v in chosen {
            let p = self.position(v)?;
            let jitter = [
                splitmix(&mut state),
                splitmix(&mut state),
                splitmix(&mut state),
            ];
            self.model.vertices.insert(v, add(p, scale(jitter, amount)));
        }
        Ok(())
    }

    /// `count` more copies of the selected faces, each `offset` further on,
    /// as Blender's Array modifier applied with a constant offset. The copies
    /// are selected.
    ///
    /// # Errors
    /// No faces, or a count outside 1 to 256.
    pub fn array_selection(&mut self, count: u32, offset: V3) -> Result<Change, String> {
        self.repeat_faces(count, |mesh, step, ids| mesh.translate_vertices(ids, scale(offset, step)))
    }

    pub(crate) fn radial_array(&mut self, count: u32, axis: V3, pivot: V3) -> Result<Change, String> {
        unit(axis).ok_or("the rotation axis has no length")?;
        let degrees = 360.0 / (f64::from(count) + 1.0);
        self.repeat_faces(count, |mesh, step, _| {
            mesh.rotate_selection(axis, degrees * step, crate::select::Pivot::Point(pivot), None)
        })
    }

    fn repeat_faces(
        &mut self,
        count: u32,
        place: impl Fn(&mut Self, f64, &[u64]) -> Result<(), String>,
    ) -> Result<Change, String> {
        if count == 0 || count > 256 {
            return Err("count is 1 to 256".into());
        }
        if self.selection.faces.is_empty() {
            return Err("no faces are selected".into());
        }
        let original = self.selection.faces.clone();
        let mut total = Change::default();
        let mut all = BTreeSet::new();
        for k in 1..=count {
            self.selection.mode = Mode::Face;
            self.apply_selection(
                SetOp::Set,
                BTreeSet::new(),
                BTreeSet::new(),
                original.clone(),
            );
            let c = self.duplicate_selection()?;
            place(self, f64::from(k), &c.added_vertices)?;
            all.extend(c.added_faces.iter().copied());
            total.added_vertices.extend(c.added_vertices);
            total.added_faces.extend(c.added_faces);
        }
        self.apply_selection(SetOp::Set, BTreeSet::new(), BTreeSet::new(), all);
        Ok(total)
    }

    /// One dab of a sculpt brush at `centre` with `radius` and `strength`
    /// (metres at the centre), smooth falloff, on the selected vertices
    /// (every vertex when none are selected).
    ///
    /// # Errors
    /// A radius that is not positive.
    pub fn brush(
        &mut self,
        kind: Brush,
        centre: V3,
        radius: f64,
        strength: f64,
        delta: V3,
    ) -> Result<usize, String> {
        self.brush_tip(kind, centre, radius, strength, delta, &Tip::default())
    }

    /// [`Mesh::brush`] with a tip's falloff and feathering.
    ///
    /// # Errors
    /// A radius that is not positive.
    pub fn brush_tip(
        &mut self,
        kind: Brush,
        centre: V3,
        radius: f64,
        strength: f64,
        delta: V3,
        tip: &Tip,
    ) -> Result<usize, String> {
        if !(radius.is_finite() && radius > 0.0) {
            return Err("the brush radius is above zero".into());
        }
        if let Some(moved) = self.clay_or_mask(kind, centre, radius, strength, delta, tip) {
            return Ok(moved);
        }
        let scope: BTreeSet<u64> = if self.selection.vertices.is_empty() {
            self.model.vertices.keys().copied().collect()
        } else {
            self.selection.vertices.clone()
        };
        let under: BTreeMap<u64, f64> = scope
            .iter()
            .filter_map(|v| {
                let d = length(sub(self.model.vertices[v], centre));
                tip.weight(d, radius)
                    .map(|w| (*v, w * self.freedom(*v)))
                    .filter(|(_, w)| *w > 0.0)
            })
            .collect();
        if under.is_empty() {
            return Ok(0);
        }
        let ids: BTreeSet<u64> = under.keys().copied().collect();
        let normals = self.normals_at(&ids);
        let points: Vec<V3> = ids.iter().map(|v| self.model.vertices[v]).collect();
        let mid = centroid(&points);
        let mean_normal =
            unit(normals.values().fold([0.0; 3], |a, n| add(a, *n))).unwrap_or([0.0, 1.0, 0.0]);
        let mut around: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        if matches!(kind, Brush::Smooth | Brush::Relax | Brush::Taubin) {
            for e in self.all_edges() {
                around.entry(e[0]).or_default().insert(e[1]);
                around.entry(e[1]).or_default().insert(e[0]);
            }
        }
        let before = self.model.vertices.clone();
        for (v, w) in &under {
            let p = before[v];
            let step = match kind {
                Brush::Inflate => scale(normals.get(v).copied().unwrap_or([0.0; 3]), strength * w),
                Brush::Draw => scale(mean_normal, strength * w),
                Brush::Flatten => scale(
                    mean_normal,
                    -dot(sub(p, mid), mean_normal) * (strength / radius).min(1.0) * w,
                ),
                Brush::Pinch => {
                    let to = sub(centre, p);
                    let flat = sub(to, scale(mean_normal, dot(to, mean_normal)));
                    scale(flat, (strength / radius).min(1.0) * w)
                }
                Brush::Grab => scale(delta, *w),
                Brush::Clay | Brush::ClayStrips | Brush::Mask => [0.0; 3],
                Brush::Crease => {
                    let to = sub(centre, p);
                    let flat = sub(to, scale(mean_normal, dot(to, mean_normal)));
                    add(
                        scale(flat, 0.5 * (strength / radius).min(1.0) * w),
                        scale(mean_normal, -strength * w),
                    )
                }
                Brush::Smooth | Brush::Relax | Brush::Taubin => {
                    let near: Vec<V3> = around
                        .get(v)
                        .into_iter()
                        .flatten()
                        .filter_map(|n| before.get(n).copied())
                        .collect();
                    let step = toward_mean(p, &near, strength.clamp(0.0, 1.0) * w);
                    if kind == Brush::Relax {
                        along_surface(step, normals.get(v).copied().unwrap_or([0.0; 3]))
                    } else {
                        step
                    }
                }
            };
            self.model.vertices.insert(*v, add(p, step));
        }
        if kind == Brush::Taubin {
            let forward = self.model.vertices.clone();
            for (v, w) in &under {
                let p = forward[v];
                let near: Vec<V3> = around
                    .get(v)
                    .into_iter()
                    .flatten()
                    .filter_map(|n| forward.get(n).copied())
                    .collect();
                let back = taubin_mu(strength.clamp(0.0, 1.0) * w);
                self.model
                    .vertices
                    .insert(*v, add(p, toward_mean(p, &near, back)));
            }
        }
        Ok(under.len())
    }
}

/// Where the line `from + s·along` meets triangle `tri`, as `s` (either sign).
fn line_hit(from: V3, along: V3, tri: [V3; 3]) -> Option<f64> {
    let (e1, e2) = (sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let cross = |x: V3, y: V3| [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    let ph = cross(along, e2);
    let det = dot(e1, ph);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let rel = sub(from, tri[0]);
    let bu = inv * dot(rel, ph);
    if !(-1e-9..=1.0 + 1e-9).contains(&bu) {
        return None;
    }
    let qv = cross(rel, e1);
    let bw = inv * dot(along, qv);
    if bw < -1e-9 || bu + bw > 1.0 + 1e-9 {
        return None;
    }
    Some(inv * dot(e2, qv))
}
