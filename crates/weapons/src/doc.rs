//! The parts of a saved mesh document (`genos-mesh-document` JSON) that the
//! mechanism needs: vertices, faces, parts, bones and sockets.

use std::collections::{BTreeMap, BTreeSet};

use genos_json::Value;

/// One socket.
#[derive(Clone, Debug, PartialEq)]
pub struct Socket {
    pub name: String,
    pub bone: Option<String>,
    pub position: [f64; 3],
}

/// The mesh, read for the mechanism.
#[derive(Clone, Debug, Default)]
pub struct MeshDoc {
    pub key: Option<String>,
    pub vertices: BTreeMap<u64, [f64; 3]>,
    pub faces: Vec<Vec<u64>>,
    /// Part name to (parent, own vertex ids).
    pub parts: BTreeMap<String, (Option<String>, BTreeSet<u64>)>,
    pub bones: Vec<(String, Option<String>, [f64; 3])>,
    pub sockets: Vec<Socket>,
}

fn point(v: &Value) -> Option<[f64; 3]> {
    match v.as_array()? {
        [x, y, z] => Some([x.as_f64()?, y.as_f64()?, z.as_f64()?]),
        _ => None,
    }
}

impl MeshDoc {
    /// Read the document text.
    ///
    /// # Errors
    /// It is not a mesh document.
    pub fn parse(text: &str) -> Result<MeshDoc, String> {
        let doc = genos_json::parse(text)?;
        let mesh = doc.get("mesh").ok_or("a mesh document has a mesh")?;
        let mut out = MeshDoc { key: doc.get("key").and_then(Value::as_str).map(str::to_owned), ..MeshDoc::default() };
        for v in mesh.get("vertices").and_then(Value::as_array).ok_or("mesh.vertices")? {
            if let Some([id, x, y, z]) = v.as_array() {
                if let (Some(id), Some(x), Some(y), Some(z)) = (id.as_u64(), x.as_f64(), y.as_f64(), z.as_f64()) {
                    out.vertices.insert(id, [x, y, z]);
                }
            }
        }
        for f in mesh.get("faces").and_then(Value::as_array).ok_or("mesh.faces")? {
            if let Some([_, corners]) = f.as_array() {
                out.faces.push(corners.as_array().map_or(&[][..], |c| c).iter().filter_map(Value::as_u64).collect());
            }
        }
        for p in mesh.get("parts").and_then(Value::as_array).map_or(&[][..], |l| l) {
            let Some(name) = p.get("name").and_then(Value::as_str) else { continue };
            let parent = p.get("parent").and_then(Value::as_str).map(str::to_owned);
            let verts = p.get("vertices").and_then(Value::as_array).map_or(&[][..], |l| l).iter().filter_map(Value::as_u64).collect();
            out.parts.insert(name.to_owned(), (parent, verts));
        }
        for b in mesh.get("bones").and_then(Value::as_array).map_or(&[][..], |l| l) {
            let Some(name) = b.get("name").and_then(Value::as_str) else { continue };
            let parent = b.get("parent").and_then(Value::as_str).map(str::to_owned);
            out.bones.push((name.to_owned(), parent, b.get("position").and_then(point).unwrap_or([0.0; 3])));
        }
        for s in doc.get("sockets").and_then(Value::as_array).map_or(&[][..], |l| l) {
            let Some(name) = s.get("name").and_then(Value::as_str) else { continue };
            out.sockets.push(Socket {
                name: name.to_owned(),
                bone: s.get("bone").and_then(Value::as_str).map(str::to_owned),
                position: s.get("position").and_then(point).unwrap_or([0.0; 3]),
            });
        }
        Ok(out)
    }

    /// The vertices of `part` and of its child parts.
    #[must_use]
    pub fn part_vertices(&self, part: &str) -> BTreeSet<u64> {
        let mut out = BTreeSet::new();
        let mut todo = vec![part.to_owned()];
        while let Some(name) = todo.pop() {
            if let Some((_, own)) = self.parts.get(&name) {
                out.extend(own.iter().copied());
            }
            todo.extend(self.parts.iter().filter(|(_, (parent, _))| parent.as_deref() == Some(name.as_str())).map(|(n, _)| n.clone()));
        }
        out
    }

    /// The triangles of the faces whose corners are all in `vertices`.
    #[must_use]
    pub fn triangles(&self, vertices: &BTreeSet<u64>) -> Vec<[[f64; 3]; 3]> {
        let mut out = Vec::new();
        for f in &self.faces {
            if f.len() < 3 || !f.iter().all(|v| vertices.contains(v)) {
                continue;
            }
            let at = |v: &u64| self.vertices.get(v).copied().unwrap_or([0.0; 3]);
            for k in 1..f.len() - 1 {
                out.push([at(&f[0]), at(&f[k]), at(&f[k + 1])]);
            }
        }
        out
    }

    #[must_use]
    pub fn socket(&self, name: &str) -> Option<&Socket> {
        self.sockets.iter().find(|s| s.name == name)
    }
}
