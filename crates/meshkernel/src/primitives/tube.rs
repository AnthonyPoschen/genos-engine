use crate::vec3::{add, cross, dot, hermite_offset, length, scale, sub, unit, V3};
use crate::Mesh;
use std::f64::consts::TAU;

#[derive(Clone, Copy)]
struct Section {
    center: V3,
    tangent: V3,
}

impl Section {
    fn read([x, y, z, tx, ty, tz]: [f64; 6], i: usize) -> Result<Self, String> {
        let center = [x, y, z];
        let magnitude = tx.abs().max(ty.abs()).max(tz.abs());
        let tangent = unit([tx / magnitude, ty / magnitude, tz / magnitude]);
        if !center.into_iter().all(f64::is_finite) {
            return Err(format!("tube sections[{i}] needs a finite center"));
        }
        Ok(Self {
            center,
            tangent: tangent
                .ok_or_else(|| format!("tube sections[{i}] needs a finite nonzero tangent"))?,
        })
    }

    // Hermite interpolation with endpoint speeds equal to the chord length.
    fn sample(self, end: Self, t: f64) -> Result<Self, String> {
        let chord = sub(end.center, self.center);
        let a = scale(self.tangent, length(chord));
        let b = scale(end.tangent, length(chord));
        let u = 1.0 - t;
        let offset = hermite_offset(chord, a, b, t);
        let velocity = add(
            scale(chord, 6.0 * t * u),
            add(scale(a, u * (1.0 - 3.0 * t)), scale(b, t * (3.0 * t - 2.0))),
        );
        Ok(Self {
            center: add(self.center, offset),
            tangent: unit(velocity).ok_or("tube curve has a stationary point")?,
        })
    }

    fn transport(self, next: Self, radial: V3, radius: f64) -> Option<V3> {
        let delta = sub(next.center, self.center);
        let clearance = radius * length(cross(self.tangent, next.tangent));
        if dot(delta, self.tangent) <= clearance || dot(delta, next.tangent) <= clearance {
            return None;
        }
        // Rotate by the shortest arc between the two ring normals.
        let bisector = add(self.tangent, next.tangent);
        let k = dot(radial, next.tangent) / (1.0 + dot(self.tangent, next.tangent));
        unit(sub(radial, scale(bisector, k)))
    }

    fn ring(
        self,
        mesh: &mut Mesh,
        radial: V3,
        radius: f64,
        segments: u32,
    ) -> Result<Vec<u64>, String> {
        let side = cross(radial, self.tangent);
        let mut ring = Vec::new();
        let mut previous = add(self.center, scale(radial, radius));
        for i in 1..=segments {
            let (s, c) = (TAU * f64::from(i % segments) / f64::from(segments)).sin_cos();
            let p = add(
                self.center,
                add(scale(radial, radius * c), scale(side, radius * s)),
            );
            let area = dot(
                cross(sub(p, self.center), sub(previous, self.center)),
                self.tangent,
            );
            if !area.is_finite() || area <= 0.0 {
                return Err("tube ring collapsed, check radius and center coordinates".into());
            }
            ring.push(mesh.add_vertex(previous));
            previous = p;
        }
        Ok(ring)
    }
}

/// Sweep a capped circular tube along [x,y,z,tx,ty,tz] sections.
/// Each span gets its own count of additional rings. Keep distant spans clear.
///
/// # Errors
/// Refuses invalid dimensions, backwards tangents, folded rings and excess faces.
pub fn tube(
    sections: &[[f64; 6]],
    cuts: &[u32],
    radius: f64,
    segments: u32,
    face_budget: usize,
) -> Result<Mesh, String> {
    if sections.len() < 2 || cuts.len() != sections.len() - 1 {
        return Err("tube needs at least two sections and one cuts entry per span".into());
    }
    if !radius.is_finite() || radius <= 0.0 || segments < 3 {
        return Err("tube needs a positive finite radius and at least 3 segments".into());
    }
    let faces = cuts.iter().fold(2u64, |n, &cuts| {
        n.saturating_add((u64::from(cuts) + 1) * u64::from(segments))
    });
    if faces > u64::try_from(face_budget).unwrap_or(u64::MAX) {
        return Err(format!(
            "tube needs {faces} faces, only {face_budget} remain under max_faces"
        ));
    }
    let mut mesh = Mesh::new();
    let mut prev = Section::read(sections[0], 0)?;
    let axis = if prev.tangent[1].abs() < 0.9 {
        [0., 1., 0.]
    } else {
        [1., 0., 0.]
    };
    let mut radial = unit(cross(prev.tangent, axis)).ok_or("tube needs a valid first tangent")?;
    let mut rings = vec![prev.ring(&mut mesh, radial, radius, segments)?];
    for (i, &cuts) in cuts.iter().enumerate() {
        let start = prev;
        let end = Section::read(sections[i + 1], i + 1)?;
        let chord = sub(end.center, start.center);
        if !length(chord).is_finite()
            || dot(chord, start.tangent) <= 0.0
            || dot(chord, end.tangent) <= 0.0
        {
            return Err(format!(
                "tube span {i} needs distinct centers and forward tangents"
            ));
        }
        for j in 0..=cuts {
            let next = if j == cuts {
                end
            } else {
                start.sample(end, f64::from(j + 1) / (f64::from(cuts) + 1.0))?
            };
            radial = prev.transport(next, radial, radius).ok_or_else(|| {
                format!("tube rings fold in span {i}, reduce radius or change tangents")
            })?;
            rings.push(next.ring(&mut mesh, radial, radius, segments)?);
            prev = next;
        }
    }
    Ok(super::join_rings(mesh, &rings, segments, false, false))
}
