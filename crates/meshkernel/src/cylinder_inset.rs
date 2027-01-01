//! Offset an outward-facing panel in local arc-length and axial coordinates.
//! Each boundary corner has its own chart so no global seam can split a panel.
use crate::vec3::{add, cross, dot, length, scale, sub, unit, V3};
use crate::{Change, Mesh};
use std::collections::BTreeMap;

struct Boundary<'a> {
    prev: &'a BTreeMap<u64, u64>,
    next: &'a BTreeMap<u64, u64>,
    rim_faces: &'a [u64],
}

impl Mesh {
    fn round_cylinder(
        &mut self,
        rounds: u32,
        outline: &Boundary<'_>,
        radius: f64,
        axis: V3,
        radial: &impl Fn(V3) -> V3,
    ) -> Result<(), String> {
        let Boundary {
            prev,
            next,
            rim_faces,
        } = *outline;
        if rounds > 8 {
            return Err("cylinder round_outline takes up to eight passes".into());
        }
        // Round before computing miters. Both sides of the zero-height extrusion
        // must follow the same outline, including when a panel crosses the seam.
        for _ in 0..rounds {
            let mut rounded = BTreeMap::new();
            for (&id, &b) in next {
                let a = prev.get(&id).ok_or("open cylinder outline")?;
                let p = self.position(id)?;
                let r = radial(p);
                let normal = scale(r, 1.0 / radius);
                let tangent = cross(axis, normal);
                let mut turn = 0.0;
                let mut rise = 0.0;
                for other in [*a, b] {
                    let q = self.position(other)?;
                    if (length(radial(q)) - radius).abs() > radius * 1e-6 {
                        return Err("cylinder selection needs one constant radius".into());
                    }
                    turn += arc(normal, tangent, radial(q))?;
                    rise += dot(axis, sub(q, p));
                }
                let (sin, cos) = (turn * 0.25).sin_cos();
                let outward = add(scale(normal, cos), scale(tangent, sin));
                let center = add(sub(p, r), scale(axis, rise * 0.25));
                rounded.insert(id, add(center, scale(outward, radius)));
            }
            for &face in rim_faces {
                let rim = self.face(face)?;
                let (outer, inner) = (rim[0], rim[3]);
                self.model.vertices.insert(outer, rounded[&inner]);
                self.model.vertices.insert(inner, rounded[&inner]);
            }
        }
        Ok(())
    }

    pub(crate) fn cylinder_inset(
        &mut self,
        width: f64,
        relief: f64,
        rounds: u32,
        origin: V3,
        axis: V3,
    ) -> Result<Change, String> {
        let axis = unit(axis).ok_or("cylinder needs a nonzero axis")?;
        if !width.is_finite() || width <= 0.0 {
            return Err("cylinder thickness must be positive".into());
        }
        let radial = |p: V3| {
            let d = sub(p, origin);
            sub(d, scale(axis, dot(d, axis)))
        };
        let change = self.extrude_selection(0.0, Some([0.0; 3]))?;
        let mut prev = BTreeMap::new();
        let mut next = BTreeMap::new();
        for &id in &change.added_faces {
            let &[_, _, b, a] = self.face(id)?.as_slice() else {
                return Err("expected a quad rim".into());
            };
            if prev.insert(b, a).is_some() || next.insert(a, b).is_some() {
                return Err("cylinder needs disjoint simple outlines".into());
            }
        }
        let first = next.keys().next().ok_or("cylinder needs a boundary")?;
        let radius = length(radial(self.position(*first)?));
        if radius <= 1e-12 || radius + relief <= 1e-12 {
            return Err("cylinder radius must stay positive".into());
        }
        for &face in &self.selection.faces {
            let normal = self.face_normal(face).ok_or("degenerate cylinder face")?;
            for &v in self.face(face)? {
                if dot(radial(self.position(v)?), normal) <= 0.0 {
                    return Err("cylinder requires outward facing side faces".into());
                }
            }
        }
        let outline = Boundary {
            prev: &prev,
            next: &next,
            rim_faces: &change.added_faces,
        };
        self.round_cylinder(rounds, &outline, radius, axis, &radial)?;
        let mut moves = Vec::new();
        for &id in &self.selection.vertices {
            let p = self.position(id)?;
            let r = radial(p);
            if (length(r) - radius).abs() > radius * 1e-6 {
                return Err("cylinder selection needs one constant radius".into());
            }
            let normal = scale(r, 1.0 / radius);
            let tangent = cross(axis, normal);
            let direction = |other: u64| -> Result<V3, String> {
                let q = self.position(other)?;
                let s = radial(q);
                let angle = arc(normal, tangent, s)?;
                unit([angle * radius, dot(sub(q, p), axis), 0.0])
                    .ok_or_else(|| "collapsed cylinder edge".into())
            };
            let mut offset = [0.0; 3];
            if let Some(&b) = next.get(&id) {
                let a = prev.get(&id).ok_or("open cylinder outline")?;
                let incoming = scale(direction(*a)?, -1.0);
                let outgoing = direction(b)?;
                let divisor = 1.0 + dot(incoming, outgoing);
                if divisor < 1e-8 {
                    return Err("reversed cylinder outline".into());
                }
                offset = scale(
                    cross([0.0, 0.0, 1.0], add(incoming, outgoing)),
                    width / divisor,
                );
            }
            if offset[0].abs() >= radius * std::f64::consts::PI {
                return Err("cylinder inset wraps too far".into());
            }
            let (sin, cos) = (offset[0] / radius).sin_cos();
            let outward = add(scale(normal, cos), scale(tangent, sin));
            let center = add(sub(p, r), scale(axis, offset[1]));
            let target = add(center, scale(outward, radius + relief));
            if !target.iter().all(|v| v.is_finite()) {
                return Err("invalid cylinder coordinates".into());
            }
            moves.push((id, target));
        }
        for (id, p) in moves {
            self.model.vertices.insert(id, p);
        }
        self.check_inset_rim(&change.added_faces)?;
        Ok(change)
    }
}

fn arc(normal: V3, tangent: V3, radial: V3) -> Result<f64, String> {
    let angle = dot(tangent, radial).atan2(dot(normal, radial));
    if angle.abs() >= std::f64::consts::PI - 1e-9 {
        return Err("ambiguous cylinder arc".into());
    }
    Ok(angle)
}
