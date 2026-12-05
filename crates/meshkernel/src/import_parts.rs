//! Copy named parts from another document: their vertices, the faces whose
//! corners all lie in the part, and the part itself under the same name.

use std::collections::BTreeMap;

use crate::Mesh;

/// One imported part: its name and the vertex and face counts copied.
pub type Imported = (String, usize, usize);

impl Mesh {
    /// Copy each part in `names` from `from` (its own vertices, not its
    /// children's) with its faces, as a new part of the same name.
    ///
    /// # Errors
    /// A name that `from` lacks or that this mesh already uses; nothing is
    /// copied then.
    pub fn import_parts(&mut self, from: &Mesh, names: &[String]) -> Result<Vec<Imported>, String> {
        for name in names {
            if !from.parts.contains_key(name) {
                return Err(format!("the source has no part {name}"));
            }
            if self.parts.contains_key(name) {
                return Err(format!("{name} is already a part here"));
            }
        }
        let mut out = Vec::new();
        for name in names {
            let vertices = from.part_vertices(name, false)?;
            let mut map: BTreeMap<u64, u64> = BTreeMap::new();
            for v in &vertices {
                if let Some(p) = from.model.vertices.get(v) {
                    map.insert(*v, self.add_vertex(*p));
                }
            }
            let mut faces = 0;
            for corners in from.model.faces.values() {
                if corners.is_empty() || !corners.iter().all(|c| map.contains_key(c)) {
                    continue;
                }
                self.add_face(corners.iter().map(|c| map[c]).collect())?;
                faces += 1;
            }
            let ids: Vec<u64> = map.values().copied().collect();
            self.add_part(name, None, &ids, &[])?;
            out.push((name.clone(), ids.len(), faces));
        }
        Ok(out)
    }
}
