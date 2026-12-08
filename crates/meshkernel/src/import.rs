//! Bring a saved document into the open one as a new part: a rifle into a
//! character, a helmet onto a head.

use std::collections::BTreeMap;

use genos_meshcheck::model::Influence;

use crate::parts::Part;
use crate::select::Mode;
use crate::{Change, Mesh};

/// What an import brought in.
#[derive(Debug, Default)]
pub struct Imported {
    pub change: Change,
    /// The source's parts, now nested under the new part.
    pub parts: Vec<String>,
    /// Vertices left with no weights: the source's bones are not on this
    /// rig and no `bone` was given.
    pub unweighted: usize,
}

impl Mesh {
    /// Copy `other` in as part `part` (under `parent` when given). The
    /// source's parts come along, nested under `part`, with their colours.
    /// With `bone`, every new vertex follows that bone alone (a rigid prop);
    /// without it, the source's weights are kept where this rig has their
    /// bones. The new faces are selected, ready to move into place.
    ///
    /// # Errors
    /// `part` or one of the source's part names is taken, `parent` is not a
    /// part, `bone` is not a bone, or the source has no vertex.
    pub fn import_document(&mut self, other: &Mesh, part: &str, parent: Option<&str>, bone: Option<&str>) -> Result<Imported, String> {
        if other.model.vertices.is_empty() {
            return Err("the document to import has no vertex".into());
        }
        if self.parts.contains_key(part) {
            return Err(format!("{part} is already a part; name the import"));
        }
        if let Some(clash) = other.parts.keys().find(|name| self.parts.contains_key(*name) || name.as_str() == part) {
            return Err(format!("the imported document has a part {clash}, which this one has too"));
        }
        if let Some(parent) = parent {
            if !self.parts.contains_key(parent) {
                return Err(format!("parent part {parent} does not exist"));
            }
        }
        if let Some(bone) = bone {
            if !self.model.bones.iter().any(|b| b.name == bone) {
                return Err(format!("bone {bone} does not exist"));
            }
        }
        let change = self.append(other);
        let map: BTreeMap<u64, u64> = other.model.vertices.keys().copied().zip(change.added_vertices.iter().copied()).collect();
        self.add_part(part, parent, &change.added_vertices, &[])?;
        for (name, source) in &other.parts {
            let parent = source.parent.clone().unwrap_or_else(|| part.to_owned());
            self.parts.insert(
                name.clone(),
                Part {
                    name: name.clone(),
                    parent: Some(parent),
                    vertices: source.vertices.iter().filter_map(|v| map.get(v).copied()).collect(),
                    relation: source.relation.clone(),
                    color: source.color,
                    material: source.material.clone(),
                },
            );
        }
        let mut unweighted = 0;
        for (old, new) in &map {
            let weights: Option<Vec<Influence>> = match bone {
                Some(bone) => Some(vec![Influence { bone: bone.to_owned(), weight: 1.0 }]),
                None => other
                    .model
                    .weights
                    .get(old)
                    .filter(|list| list.iter().all(|i| self.model.bones.iter().any(|b| b.name == i.bone)))
                    .cloned(),
            };
            match weights {
                Some(list) => {
                    self.model.weights.insert(*new, list);
                }
                None => unweighted += 1,
            }
        }
        self.selection.mode = Mode::Face;
        self.set_selected_faces(change.added_faces.iter().copied().collect());
        Ok(Imported { change, parts: other.parts.keys().cloned().collect(), unweighted })
    }
}
