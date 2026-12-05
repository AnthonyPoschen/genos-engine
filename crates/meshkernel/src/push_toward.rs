//! Push vertices toward a target, each along its own line to it.
//!
//! A world-axis move pulls every vertex the same way, so on a rim that
//! wraps round a ball (an eyelid round an eyeball, a cuff round a wrist)
//! some vertices slide along the target while others dig into it. Here each
//! selected vertex moves straight at its own nearest point of the target: a
//! `point`, a sphere (`center` and `radius`) or a `part`'s surface. The move
//! is `distance`, but never past the target's surface plus `offset`, so a
//! rim can be closed onto a ball without sinking into it. With
//! `proportional`, each vertex around the selection moves along its own
//! line by the falloff share of what its nearest selected vertex moved (and
//! no further than its own goal), so the push fades into the skin around it
//! and a wall already close to the target is not flattened onto it. A negative
//! distance pushes away from the target and has no stop.

use std::collections::BTreeMap;

use crate::deform_ops::closest_on_triangle;
use crate::select::Proportional;
use crate::vec3::{add, length, newell, scale, sub, unit, V3};
use crate::Mesh;

/// What the push aims at.
#[derive(Clone, Debug, PartialEq)]
pub enum PushTarget {
    Point(V3),
    Sphere { center: V3, radius: f64 },
    Part(String),
}

/// What a push did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PushDone {
    /// Vertices that moved at all.
    pub moved: usize,
    /// Selected vertices stopped at the target's surface plus the offset.
    pub reached: usize,
    pub max_move: f64,
    pub mean_move: f64,
}

impl Mesh {
    /// Push the selection (and, with `proportional`, its surroundings) toward
    /// `target`, each vertex along its own line to its nearest target point.
    ///
    /// # Errors
    /// Nothing selected, a distance or offset that is not finite, a sphere
    /// radius under zero, a proportional radius not above zero, or a part
    /// that is unknown or has no faces.
    pub fn push_toward(
        &mut self,
        target: &PushTarget,
        distance: f64,
        offset: f64,
        proportional: Option<Proportional>,
    ) -> Result<PushDone, String> {
        if !distance.is_finite() || !offset.is_finite() {
            return Err("distance and offset are finite world distances".into());
        }
        if self.selection.vertices.is_empty() {
            return Err("nothing is selected".into());
        }
        let mut members = std::collections::BTreeSet::new();
        let mut tris: Vec<([V3; 3], V3)> = Vec::new();
        match target {
            PushTarget::Sphere { radius, .. } if !(*radius >= 0.0 && radius.is_finite()) => {
                return Err("the sphere radius is 0 or more".into());
            }
            PushTarget::Part(name) => {
                members = self.part_vertices(name, true)?;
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
                    return Err(format!("part {name} has no faces"));
                }
            }
            PushTarget::Point(_) | PushTarget::Sphere { .. } => {}
        }
        let weights = self.push_weights(&members, proportional)?;
        // The goal of each vertex: its nearest target point, lifted off the
        // surface by the offset (for a point, held that far short of it).
        let goal = |p: V3| -> Option<V3> {
            match target {
                PushTarget::Point(q) => {
                    let to = sub(*q, p);
                    let d = length(to);
                    if d <= 1e-15 {
                        return None;
                    }
                    Some(add(p, scale(to, (d - offset).max(0.0) / d)))
                }
                PushTarget::Sphere { center, radius } => {
                    let out = unit(sub(p, *center))?;
                    Some(add(*center, scale(out, radius + offset)))
                }
                PushTarget::Part(_) => tris
                    .iter()
                    .map(|(t, n)| (closest_on_triangle(p, *t), *n))
                    .min_by(|a, b| length(sub(a.0, p)).total_cmp(&length(sub(b.0, p))))
                    .map(|(q, n)| add(q, scale(n, offset))),
            }
        };
        let mut done = PushDone::default();
        let mut total = 0.0;
        let mut moves: Vec<(u64, V3)> = Vec::new();
        // The selection first: each takes `distance`, stopped at its goal.
        // Then each neighbour takes its falloff share of what its nearest
        // selected vertex moved, along its own line, stopped at its own goal,
        // so a vertex close to the target is never flattened onto it by a
        // long push meant for the rim.
        let mut steps: BTreeMap<u64, f64> = BTreeMap::new();
        for pass in [true, false] {
            for (&id, &(w, near)) in &weights {
                if near.is_none() != pass {
                    continue;
                }
                let Some(p) = self.model.vertices.get(&id).copied() else {
                    continue;
                };
                let Some(g) = goal(p) else { continue };
                let to = sub(g, p);
                let gap = length(to);
                let Some(dir) = unit(to) else { continue };
                let want = match near {
                    None => distance * w,
                    Some(n) => steps.get(&n).copied().unwrap_or(0.0) * w,
                };
                let step = if want >= 0.0 { want.min(gap) } else { want };
                if near.is_none() {
                    steps.insert(id, step);
                    if want >= gap {
                        done.reached += 1;
                    }
                }
                if step.abs() <= 1e-15 {
                    continue;
                }
                moves.push((id, add(p, scale(dir, step))));
                done.moved += 1;
                done.max_move = done.max_move.max(step.abs());
                total += step.abs();
            }
        }
        for (id, p) in moves {
            self.model.vertices.insert(id, p);
        }
        if done.moved > 0 {
            done.mean_move = total / f64::from(u32::try_from(done.moved).unwrap_or(u32::MAX));
        }
        Ok(done)
    }

    /// Each moving vertex, its weight, and for a neighbour its nearest
    /// selected vertex: the selection at full weight (by its paint freedom),
    /// and with `proportional`, the vertices around it by the falloff. The target part's own vertices never move.
    fn push_weights(
        &self,
        members: &std::collections::BTreeSet<u64>,
        proportional: Option<Proportional>,
    ) -> Result<BTreeMap<u64, (f64, Option<u64>)>, String> {
        let mut weights: BTreeMap<u64, (f64, Option<u64>)> = self
            .selection
            .vertices
            .iter()
            .filter(|v| !members.contains(v))
            .map(|v| (*v, (self.freedom(*v), None)))
            .collect();
        if let Some(prop) = proportional {
            if !(prop.radius > 0.0 && prop.radius.is_finite()) {
                return Err("the proportional radius is above zero".into());
            }
            let reach = prop.connected.then(|| self.linked_to_selection());
            let selected: Vec<(u64, V3)> = self
                .selection
                .vertices
                .iter()
                .filter_map(|v| self.model.vertices.get(v).map(|p| (*v, *p)))
                .collect();
            for (&id, &p) in &self.model.vertices {
                if weights.contains_key(&id)
                    || self.selection.vertices.contains(&id)
                    || members.contains(&id)
                    || reach.as_ref().is_some_and(|r| !r.contains(&id))
                {
                    continue;
                }
                let nearest = selected
                    .iter()
                    .map(|(v, q)| (*v, length(sub(p, *q))))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((v, d)) = nearest.filter(|(_, d)| *d < prop.radius) {
                    weights.insert(
                        id,
                        (
                            prop.falloff.weight(d / prop.radius) * self.freedom(id),
                            Some(v),
                        ),
                    );
                }
            }
        }
        Ok(weights)
    }
}
