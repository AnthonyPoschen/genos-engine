//! Read-only checks for local faults hidden by whole-mesh scores.
use super::{count, id, number, only, points2, size, text, vec3, Mesh};
use crate::shade::Camera;
use crate::vec3::{add, cross, dot, length, lerp, newell, scale, sub, unit, V3};
use genos_json::{array, float, object, string, Value};
use genos_meshcheck::model::{Influence, Model};
use genos_meshcheck::skin::skin_pose_moved_from;
use std::collections::BTreeMap;

type Positions = BTreeMap<u64, V3>;

// A rigid cuff can track the shin perfectly while the transition below it
// collapses. Keep the extrema relative to rest, with the frame to inspect.
struct EdgeRange {
    edges: Vec<([u64; 2], f64)>,
    shortest: Option<(f64, [u64; 2], f64)>,
    longest: Option<(f64, [u64; 2], f64)>,
}

impl EdgeRange {
    fn new(mesh: &Mesh, rest: &Positions) -> Self {
        let edges = mesh
            .edges_among(&rest.keys().copied().collect())
            .into_iter()
            .filter_map(|[a, b]| {
                let len = length(sub(rest[&a], rest[&b]));
                (len > 1e-12).then_some(([a, b], len))
            })
            .collect();
        Self {
            edges,
            shortest: None,
            longest: None,
        }
    }
    fn sample(&mut self, posed: &Positions, time: f64) {
        for &([a, b], len) in &self.edges {
            let ratio = length(sub(posed[&a], posed[&b])) / len;
            if self.shortest.is_none_or(|(r, _, _)| ratio < r) {
                self.shortest = Some((ratio, [a, b], time));
            }
            if self.longest.is_none_or(|(r, _, _)| ratio > r) {
                self.longest = Some((ratio, [a, b], time));
            }
        }
    }
    fn report(&self) -> Value {
        let entry = |(ratio, [a, b], time): (f64, [u64; 2], f64)| {
            object([
                ("ratio", float(ratio)),
                ("edge", array(vec![id(a), id(b)])),
                ("time", float(time)),
            ])
        };
        object([
            ("count", size(self.edges.len())),
            ("min", self.shortest.map_or(Value::Null, entry)),
            ("max", self.longest.map_or(Value::Null, entry)),
        ])
    }
}

fn point(p: V3) -> Value {
    array(p.into_iter().map(float).collect())
}

fn samples(command: &Value) -> Result<u32, String> {
    let n = count(command, "samples", 33)?;
    if !(3..=257).contains(&n) {
        return Err("samples must be between 3 and 257, including the endpoints".into());
    }
    Ok(n)
}

fn rest_box(mesh: &Mesh, part: &str, cmd: &Value) -> Result<Positions, String> {
    let lo = vec3(cmd, "min", [f64::MIN; 3])?;
    let hi = vec3(cmd, "max", [f64::MAX; 3])?;
    if (0..3).any(|k| lo[k] > hi[k]) {
        return Err("min must not exceed max".into());
    }
    let worn = mesh.worn_rest(&mesh.shape_weights(&BTreeMap::new()));
    let mut rest = BTreeMap::new();
    for v in mesh.part_vertices(part, true)? {
        let p = worn.get(&v).ok_or_else(|| format!("missing vertex {v}"))?;
        if (0..3).all(|k| (lo[k]..=hi[k]).contains(&p[k])) {
            if mesh.model.weights.get(&v).is_none_or(Vec::is_empty) {
                return Err(format!("vertex {v} has no skin weights"));
            }
            rest.insert(v, *p);
        }
    }
    Ok(rest)
}

/// Compare the actual skin to the same worn points following a single bone.
/// Only the selected vertices enter the skinning loop, including correctives.
pub(super) fn attachment_drift(mesh: &Mesh, cmd: &Value) -> Result<Value, String> {
    only(cmd, &["command", "part", "bone", "clip", "min", "max", "samples"])?;
    let part = text(cmd, "part")?;
    let bone = text(cmd, "bone")?;
    let name = text(cmd, "clip")?;
    let n = samples(cmd)?;
    if !mesh.model.bones.iter().any(|b| b.name == bone) {
        return Err(format!("no bone {bone}"));
    }
    let rest = rest_box(mesh, part, cmd)?;
    let (&first, _) = rest
        .first_key_value()
        .ok_or("no vertices of this part in the rest box")?;
    let mut edges = EdgeRange::new(mesh, &rest);
    let linked;
    let clip = if let Some(embedded) = mesh.clips.get(name) {
        embedded
    } else {
        let (mut copy, _, problems) = super::with_clip_sets(mesh);
        linked = copy.clips.remove(name).ok_or_else(|| match problems.first() {
            Some(reason) => format!("cannot resolve clip {name}: {reason}"),
            None => format!("no clip {name}"),
        })?;
        &linked
    };
    if clip.duration <= 0.0 {
        return Err("attachment_drift needs a clip of positive duration".into());
    }
    // Use the ordinary clip sampler's hierarchy and offsets in both runs.
    // The reference has no pose correctives, only a rigid attachment.
    let anchor = Influence {
        bone: bone.to_owned(),
        weight: 1.0,
    };
    let rigid = Model {
        bones: mesh.model.bones.clone(),
        weights: rest.keys().map(|&v| (v, vec![anchor.clone()])).collect(),
        ..Model::default()
    };
    let mut worst = (0.0, 0.0, first, rest[&first], rest[&first]);
    let mut peaks = vec![0.0_f64; rest.len()];
    let mut travel = 0.0_f64;
    for step in 0..n {
        let at = clip.duration * f64::from(step) / f64::from(n - 1);
        let (turns, offsets) = clip.pose_at(at);
        let actual = skin_pose_moved_from(&mesh.model, &rest, &turns, &offsets);
        let target = skin_pose_moved_from(&rigid, &rest, &turns, &offsets);
        edges.sample(&actual.vertices, at);
        for ((&v, &p), peak) in actual.vertices.iter().zip(&mut peaks) {
            let q = target.vertices[&v];
            travel = travel.max(length(sub(q, rest[&v])));
            let drift = length(sub(p, q));
            *peak = peak.max(drift);
            if drift > worst.0 || (step == 0 && v == first) {
                worst = (drift, at, v, p, q);
            }
        }
    }
    peaks.sort_by(f64::total_cmp);
    let (max, time, vertex, actual, expected) = worst;
    let weights = mesh.model.weights[&vertex]
        .iter()
        .map(|w| object([("bone", string(&w.bone)), ("weight", float(w.weight))]));
    Ok(object([
        ("part", string(part)),
        ("bone", string(bone)),
        ("clip", string(name)),
        ("samples", id(u64::from(n))),
        ("vertices", size(rest.len())),
        ("step_seconds", float(clip.duration / f64::from(n - 1))),
        ("reference_travel", float(travel)),
        ("edge_ratios", edges.report()),
        ("p95", float(peaks[peaks.len() - 1 - peaks.len() / 20])),
        ("max", float(max)),
        ("time", float(time)),
        ("vertex", id(vertex)),
        ("rest", point(rest[&vertex])),
        ("actual", point(actual)),
        ("expected", point(expected)),
        ("weights", array(weights.collect())),
    ]))
}

/// Local geometric mean density for a square atlas. Measure one face at a
/// time, so two separate islands cannot inflate the apparent resolution.
fn density(mesh: &Mesh, face: u64, side: u32) -> Option<f64> {
    let corners = mesh.model.faces.get(&face)?;
    let uv = mesh.model.uvs.get(&face)?;
    let mut world = Vec::new();
    let mut map = Vec::new();
    for v in corners {
        world.push(*mesh.model.vertices.get(v)?);
        let [s, t] = *uv.get(v)?;
        map.push([s, t, 0.0]);
    }
    let area = length(newell(&world));
    (area > 0.0).then(|| f64::from(side) * (length(newell(&map)) / area).sqrt())
}

/// Cast a line of view rays. Compare slopes on each side of a sample. A gap
/// in the silhouette splits the trace, never a chord across empty space.
pub(super) fn surface_profile(mesh: &Mesh, cmd: &Value) -> Result<Value, String> {
    only(
        cmd,
        &[
            "command",
            "line",
            "part",
            "samples",
            "center",
            "yaw",
            "pitch",
            "texture_size",
        ],
    )?;
    let n = samples(cmd)?;
    let side = count(cmd, "texture_size", 0)?;
    if side == 0 && cmd.get("texture_size").is_some() {
        return Err("texture_size must be positive".into());
    }
    let camera = Camera {
        center: vec3(cmd, "center", [0.0; 3])?,
        yaw: number(cmd, "yaw", 0.0)?,
        pitch: number(cmd, "pitch", 0.0)?,
        extent: 1.0,
    };
    let (right, up, toward) = camera.axes();
    let plane = |[x, y]: [f64; 2]| add(camera.center, add(scale(right, x), scale(up, y)));
    let line = points2(cmd, "line")?;
    let &[start, end] = line.as_slice() else {
        return Err("line needs two [right, up] positions".into());
    };
    let (a, b) = (plane(start), plane(end));
    let across = unit(cross(sub(b, a), toward)).ok_or("line endpoints must differ")?;
    let mut faces = if cmd.get("part").is_some() {
        mesh.part_faces(text(cmd, "part")?)?
    } else {
        mesh.model.faces.keys().copied().collect()
    };
    // Cull once against the plane of the rays rather than scanning every
    // triangle for every sample. Keep faces touching the plane from either side.
    faces.retain(|f| {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for v in &mesh.model.faces[f] {
            let d = dot(across, sub(mesh.model.vertices[v], a));
            lo = lo.min(d);
            hi = hi.max(d);
        }
        lo <= 1e-10 && hi >= -1e-10
    });
    let (origin, dir) = mesh.ray_toward(a, toward).ok_or("invalid view direction")?;
    let hits: Vec<_> = (0..n)
        .map(|i| {
            let p = lerp(a, b, f64::from(i) / f64::from(n - 1));
            mesh.raycast_faces(add(origin, sub(p, a)), dir, faces.iter().copied())
        })
        .collect();
    let mut peak = None;
    let mut density_samples = Vec::new();
    for (i, hit) in hits.iter().enumerate() {
        let Some(h) = hit else { continue };
        if side > 0 {
            density_samples.extend(density(mesh, h.face, side));
        }
        if i == 0 || i + 1 == hits.len() {
            continue;
        }
        let (Some(prev), Some(next)) = (&hits[i - 1], &hits[i + 1]) else {
            continue;
        };
        let incoming = sub(h.point, prev.point);
        let outgoing = sub(next.point, h.point);
        let turn = length(cross(incoming, outgoing))
            .atan2(dot(incoming, outgoing))
            .to_degrees();
        if peak.is_none_or(|(angle, _)| turn > angle) {
            peak = Some((turn, h));
        }
    }
    let (angle, h) = peak.ok_or("line needs three consecutive hits on the surface")?;
    density_samples.sort_by(f64::total_cmp);
    let count = density_samples.len();
    let median = if count == 0 {
        Value::Null
    } else {
        float(f64::midpoint(
            density_samples[(count - 1) / 2],
            density_samples[count / 2],
        ))
    };
    Ok(object([
        ("samples", size(hits.len())),
        ("hits", size(hits.iter().flatten().count())),
        ("step", float(length(sub(b, a)) / f64::from(n - 1))),
        ("max_turn_degrees", float(angle)),
        ("point", point(h.point)),
        ("face", id(h.face)),
        ("part", h.part.clone().map_or(Value::Null, string)),
        ("mapped_samples", size(count)),
        ("median_texels_per_unit", median),
    ]))
}
