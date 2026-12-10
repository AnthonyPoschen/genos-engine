//! Surface sockets (`docs/systems/character-fit.md`): a socket anchored to
//! the mesh surface, on a vertex or on a face at per-corner weights, with an
//! offset in the surface frame there. It follows whatever moves the surface:
//! slot shapes and fit shapes in the worn rest, and skinning and bone
//! correctives in a pose. A pouch socket on a vest moves when the vest's fit
//! shape tightens it.

use std::collections::BTreeMap;

use genos_json::{array, float, int, Value};

use crate::links::Socket;
use crate::vec3::{add, cross, dot, newell, scale, sub, unit, V3};
use crate::Mesh;

/// Where on the surface a socket is anchored.
#[derive(Clone, Debug, PartialEq)]
pub enum Anchor {
    /// A vertex: its position, its area-weighted normal, and the direction
    /// to the corner after it in its lowest-numbered face.
    Vertex(u64),
    /// A face at one weight per corner (they sum to 1): the weighted corner
    /// position, the face normal, and the direction of its first edge.
    Face { face: u64, weights: Vec<f64> },
}

/// A socket's surface anchor and its offset in the surface frame there.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceAnchor {
    pub at: Anchor,
    /// Metres along the frame's tangent, bitangent and normal.
    pub offset: [f64; 3],
}

/// The surface frame at an anchor: a point and three unit axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceFrame {
    pub origin: V3,
    pub tangent: V3,
    pub bitangent: V3,
    pub normal: V3,
}

impl SurfaceAnchor {
    /// `{vertex, offset}` or `{face, bary, offset}`; `offset` only when set.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut pairs: Vec<(&str, Value)> = match &self.at {
            Anchor::Vertex(v) => vec![("vertex", int(i64::try_from(*v).unwrap_or(i64::MAX)))],
            Anchor::Face { face, weights } => vec![("face", int(i64::try_from(*face).unwrap_or(i64::MAX))), ("bary", array(weights.iter().map(|w| float(*w)).collect()))],
        };
        if self.offset.iter().any(|c| c.abs() > 0.0) {
            pairs.push(("offset", array(self.offset.iter().map(|c| float(*c)).collect())));
        }
        Value::Object(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    }

    /// Read `{vertex}` or `{face, bary}`, with an optional `offset`.
    ///
    /// # Errors
    /// Both or neither of vertex and face, or a field is wrong.
    pub fn from_json(value: &Value) -> Result<SurfaceAnchor, String> {
        let Value::Object(pairs) = value else { return Err("surface is {vertex, offset} or {face, bary, offset}".into()) };
        if let Some((key, _)) = pairs.iter().find(|(k, _)| !["vertex", "face", "bary", "offset"].contains(&k.as_str())) {
            return Err(format!("surface has no field {key}; it takes vertex, or face and bary, and offset"));
        }
        let id = |key: &str| value.get(key).filter(|v| !v.is_null()).map(|v| v.as_u64().ok_or_else(|| format!("surface {key} is an id")));
        let at = match (id("vertex").transpose()?, id("face").transpose()?) {
            (Some(v), None) => {
                if value.get("bary").is_some() {
                    return Err("bary goes with face, not vertex".into());
                }
                Anchor::Vertex(v)
            }
            (None, Some(face)) => {
                let weights: Vec<f64> = value
                    .get("bary")
                    .and_then(Value::as_array)
                    .ok_or("a face anchor needs bary: one weight per corner")?
                    .iter()
                    .map(|w| w.as_f64().filter(|w| w.is_finite() && *w >= 0.0).ok_or("bary is weights of 0 or more"))
                    .collect::<Result<_, _>>()?;
                let total: f64 = weights.iter().sum();
                if total <= 0.0 {
                    return Err("bary needs a weight above 0".into());
                }
                Anchor::Face { face, weights: weights.iter().map(|w| w / total).collect() }
            }
            _ => return Err("surface names a vertex or a face, one of them".into()),
        };
        let offset = offset_from(value)?;
        Ok(SurfaceAnchor { at, offset })
    }

    /// The anchor's vertices, each with its share.
    #[must_use]
    pub fn shares(&self, mesh: &Mesh) -> Vec<(u64, f64)> {
        match &self.at {
            Anchor::Vertex(v) => vec![(*v, 1.0)],
            Anchor::Face { face, weights } => mesh.model.faces.get(face).map_or_else(Vec::new, |c| c.iter().copied().zip(weights.iter().copied()).collect()),
        }
    }

    /// Why the anchor does not fit `mesh`, or `None` when it does.
    #[must_use]
    pub fn problem(&self, mesh: &Mesh) -> Option<String> {
        match &self.at {
            Anchor::Vertex(v) => (!mesh.model.vertices.contains_key(v)).then(|| format!("no vertex {v}")),
            Anchor::Face { face, weights } => match mesh.model.faces.get(face) {
                None => Some(format!("no face {face}")),
                Some(c) if c.len() != weights.len() => Some(format!("face {face} has {} corners and bary has {} weights", c.len(), weights.len())),
                Some(_) => None,
            },
        }
    }
}

/// An anchor's `offset`: `[tangent, bitangent, normal]` metres, none when missing.
pub(crate) fn offset_from(value: &Value) -> Result<[f64; 3], String> {
    match value.get("offset").filter(|v| !v.is_null()) {
        None => Ok([0.0; 3]),
        Some(v) => {
            let n: Vec<f64> = v.as_array().ok_or("offset is [tangent, bitangent, normal]")?.iter().filter_map(Value::as_f64).collect();
            let [t, b, n] = n[..] else { return Err("offset is [tangent, bitangent, normal] in metres".into()) };
            Ok([t, b, n])
        }
    }
}

/// The surface frame at `anchor` with the vertices at `positions`.
#[must_use]
pub fn frame(mesh: &Mesh, anchor: &Anchor, positions: &BTreeMap<u64, V3>) -> Option<SurfaceFrame> {
    let (origin, normal, toward) = match anchor {
        Anchor::Vertex(v) => {
            let origin = *positions.get(v)?;
            let mut sum = [0.0; 3];
            let mut first: Option<(u64, u64)> = None;
            for (id, corners) in &mesh.model.faces {
                let Some(at) = corners.iter().position(|c| c == v) else { continue };
                let points: Vec<V3> = corners.iter().filter_map(|c| positions.get(c).copied()).collect();
                if points.len() == corners.len() {
                    sum = add(sum, newell(&points));
                }
                if first.is_none() {
                    first = Some((*id, corners[(at + 1) % corners.len()]));
                }
            }
            (origin, unit(sum)?, *positions.get(&first?.1)?)
        }
        Anchor::Face { face, weights } => {
            let corners = mesh.model.faces.get(face)?;
            let points: Vec<V3> = corners.iter().filter_map(|c| positions.get(c).copied()).collect();
            if points.len() != corners.len() || points.len() != weights.len() || points.len() < 3 {
                return None;
            }
            let origin = points.iter().zip(weights).fold([0.0; 3], |acc, (p, w)| add(acc, scale(*p, *w)));
            let toward = add(origin, sub(points[1], points[0]));
            (origin, unit(newell(&points))?, toward)
        }
    };
    let along = sub(toward, origin);
    let tangent = unit(sub(along, scale(normal, dot(along, normal))))?;
    Some(SurfaceFrame { origin, tangent, bitangent: cross(normal, tangent), normal })
}

/// The frame's axes as the columns of a rotation.
fn basis(f: &SurfaceFrame) -> [[f64; 3]; 3] {
    [0, 1, 2].map(|r| [f.tangent[r], f.bitangent[r], f.normal[r]])
}

fn mat_mul(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    [0, 1, 2].map(|r| [0, 1, 2].map(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

fn transpose(a: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    [0, 1, 2].map(|r| [0, 1, 2].map(|c| a[c][r]))
}

/// `Rz · Ry · Rx` of Euler degrees, as a socket's rotation turns.
fn euler_matrix(degrees: [f64; 3]) -> [[f64; 3]; 3] {
    let [x, y, z] = degrees.map(f64::to_radians);
    let rx = [[1.0, 0.0, 0.0], [0.0, x.cos(), -x.sin()], [0.0, x.sin(), x.cos()]];
    let ry = [[y.cos(), 0.0, y.sin()], [0.0, 1.0, 0.0], [-y.sin(), 0.0, y.cos()]];
    let rz = [[z.cos(), -z.sin(), 0.0], [z.sin(), z.cos(), 0.0], [0.0, 0.0, 1.0]];
    mat_mul(&rz, &mat_mul(&ry, &rx))
}

/// The Euler degrees of a rotation, the inverse of [`euler_matrix`].
#[expect(clippy::many_single_char_names, reason = "the three angles and the matrix")]
fn matrix_euler(m: &[[f64; 3]; 3]) -> [f64; 3] {
    let y = (-m[2][0]).clamp(-1.0, 1.0).asin();
    let (x, z) = if m[2][0].abs() < 1.0 - 1e-9 { (m[2][1].atan2(m[2][2]), m[1][0].atan2(m[0][0])) } else { ((-m[1][2]).atan2(m[1][1]), 0.0) };
    [x, y, z].map(|a| {
        let d = a.to_degrees();
        if d.abs() < 1e-9 {
            0.0
        } else {
            d
        }
    })
}

/// `socket` placed on the surface at `positions` (a worn rest or a pose):
/// its position is the anchor plus the offset in the frame there, its
/// rotation turns as the frame turned from the document's rest, and its
/// bone is the one that skins the anchor most. `None` for a socket with no
/// surface anchor, or one whose anchor is gone or has no frame.
#[must_use]
pub fn place(mesh: &Mesh, socket: &Socket, positions: &BTreeMap<u64, V3>) -> Option<Socket> {
    let anchor = socket.surface.as_ref()?;
    let now = frame(mesh, &anchor.at, positions)?;
    let rest = frame(mesh, &anchor.at, &mesh.model.vertices)?;
    let [t, b, n] = anchor.offset;
    let position = add(now.origin, add(scale(now.tangent, t), add(scale(now.bitangent, b), scale(now.normal, n))));
    let turn = mat_mul(&basis(&now), &transpose(&basis(&rest)));
    let rotation = matrix_euler(&mat_mul(&turn, &euler_matrix(socket.rotation)));
    let bone = binding(mesh, anchor).into_iter().next().map(|(b, _)| b).or_else(|| socket.bone.clone());
    Some(Socket { bone, position, rotation, ..socket.clone() })
}

/// The bones that skin the anchor, heaviest first, with their weights (the
/// anchor's corners' weights mixed by share). Empty on a mesh with no rig.
#[must_use]
pub fn binding(mesh: &Mesh, anchor: &SurfaceAnchor) -> Vec<(String, f64)> {
    mesh.mix_weights(&anchor.shares(mesh)).map_or_else(Vec::new, |list| list.into_iter().map(|i| (i.bone, i.weight)).collect())
}

/// The surface sockets of `worn` placed in a pose: the worn rest with the
/// slot shapes on, skinned by `rotations` (bone name to Euler degrees, as
/// the pose check turns bones), bone correctives included. Sockets with no
/// surface anchor are left out.
#[must_use]
pub fn posed_surface_sockets(mesh: &Mesh, worn: &BTreeMap<String, String>, rotations: &BTreeMap<&str, [f64; 3]>) -> Vec<Socket> {
    let resolved = crate::layers::resolved_sockets(mesh, worn);
    if !resolved.iter().any(|s| s.surface.is_some()) {
        return Vec::new();
    }
    let rest = mesh.worn_rest(&mesh.shape_weights(worn));
    let posed = genos_meshcheck::skin::skin_pose_from(&mesh.model, rest.as_ref(), rotations).vertices;
    resolved.iter().filter_map(|s| place(mesh, s, &posed)).collect()
}

/// Where `point` lies on the faces of `part` (the whole mesh with `None`):
/// the nearest face and its corner weights, the point's projection inside it.
///
/// # Errors
/// An unknown part, or no face to anchor on.
pub fn nearest_anchor(mesh: &Mesh, part: Option<&str>, point: V3) -> Result<Anchor, String> {
    let faces: Vec<u64> = match part {
        Some(p) => mesh.part_faces(p)?,
        None => mesh.model.faces.keys().copied().collect(),
    };
    let mut best: Option<(f64, u64, Vec<f64>)> = None;
    for face in faces {
        let Some(corners) = mesh.model.faces.get(&face) else { continue };
        let points: Vec<V3> = corners.iter().filter_map(|c| mesh.model.vertices.get(c).copied()).collect();
        if points.len() != corners.len() || points.len() < 3 {
            continue;
        }
        for k in 1..points.len() - 1 {
            let (near, [w0, w1, w2]) = closest_on_triangle(point, points[0], points[k], points[k + 1]);
            let dist = crate::vec3::length(sub(point, near));
            if best.as_ref().is_none_or(|(bd, _, _)| dist < *bd) {
                let mut weights = vec![0.0; points.len()];
                weights[0] += w0;
                weights[k] += w1;
                weights[k + 1] += w2;
                best = Some((dist, face, weights));
            }
        }
    }
    best.map(|(_, face, weights)| Anchor::Face { face, weights }).ok_or_else(|| "no face to anchor the socket on".to_owned())
}

/// The point of triangle `abc` nearest `p`, and its barycentric weights.
#[expect(clippy::many_single_char_names, reason = "the closest-point routine in its textbook form")]
pub(crate) fn closest_on_triangle(p: V3, a: V3, b: V3, c: V3) -> (V3, [f64; 3]) {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (add(a, scale(ab, v)), [1.0 - v, v, 0.0]);
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (add(a, scale(ac, w)), [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add(b, scale(sub(c, b), w)), [0.0, 1.0 - w, w]);
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    (add(a, add(scale(ab, v), scale(ac, w))), [1.0 - v - w, v, w])
}
