//! The native modelling kernel, first set: primitives and the editing
//! operations that need no solver (delete, flip, move, weld, mirror, extrude,
//! inset).
//!
//! A [`Mesh`] is the checks' [`Model`] plus counters that hand out ids and
//! never reuse one, so an id an agent or a journal holds names the same
//! vertex or face for the life of the mesh. Every operation returns a
//! [`Change`] naming what it added and removed, which is what a journal
//! entry needs, and leaves a closed, consistently wound mesh closed and
//! consistently wound; `genos-meshcheck`'s topology check is the gate.
//! The record is `docs/systems/mesh-kernel.md`.

mod arap;
mod cylinder_inset;
mod autoseam;
pub mod bake_maps;
pub mod binary;
pub mod build_asset;
pub mod material_bake;
pub mod finish;
mod finish_bake;
pub mod edge_field;
mod bevel;
pub(crate) mod bvh;
pub mod clip;
mod cleanup_ops;
mod clothing_ops;
mod solidify;
pub use clothing_ops::SmoothMode;
mod cut;
pub mod checkpoint;
mod curve_smooth;
pub mod deform_ops;
pub mod detail_metric;
mod detail_ops;
pub mod document;
mod edit;
mod extrude;
pub mod face_measure;
pub mod features;
pub mod fit;
pub mod frame_ops;
pub mod import;
pub mod junk;
pub mod landmarks;
pub mod lid;
pub mod layers;
pub mod limit_draw;
pub mod links;
mod local_subdivide;
pub mod loop_profile;
pub mod loop_report;
pub mod loop_bridge;
pub mod region_remesh;
pub mod retopo;
mod outline_loop;
mod surface_path;
mod knife;
mod layer_slide;
pub mod nostril;
mod outline_patch;
pub mod trace;
pub mod edge_snap;
pub mod feature_lines;
pub mod outer_skin;
pub mod bitmap_font;
mod bone_heat;
pub mod band_smooth;
pub mod biharmonic;
pub mod conform_warp;
pub mod contour_deviation;
pub mod outline_fit;
pub mod ripple;
pub mod silhouette;
pub mod subject;
pub mod knife_project;
pub mod poles;
pub use outline_patch::{Inner, OutlinePatch};
pub use layer_slide::Layer;
pub use knife::Groove;
pub mod regions;
pub mod rings;
mod fade;
pub mod grid_fill;
pub mod group_mirror;
pub mod groups;
pub mod mask;
pub mod multires;
mod pack;
pub mod part_seams;
pub mod parts;
pub mod polish_features;
pub mod primitives;
pub mod probe;
pub mod project_all;
pub mod push_toward;
pub mod raster;
pub mod record;
pub mod reference;
pub mod save;
pub(crate) mod sculpt_index;
pub mod select;
pub mod settings;
pub mod shade;
pub mod slot_effects;
pub mod skin;
mod solve;
mod sparse;
mod sculpt_brushes;
mod subdivide;
pub mod surface;
pub mod surface_socket;
pub mod surface_quality;
pub mod templates;
pub mod tip;
pub mod feature_compare;
pub mod import_parts;
pub mod views;
pub mod warp_scope;
pub mod voxel_remesh;
pub mod wear_checks;
mod unwrap;
mod vec3;

use std::collections::{BTreeMap, BTreeSet};

pub use autoseam::{Limits, Unwrap};
pub use genos_meshcheck::Model;
pub use pack::Pack;
pub use clip::{Clip, Key, Track};
pub use parts::{MaterialRef, Part, PartSummary, Relation};
pub use unwrap::Edge;

/// What one operation added and removed, in ids.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub added_vertices: Vec<u64>,
    pub removed_vertices: Vec<u64>,
    pub added_faces: Vec<u64>,
    pub removed_faces: Vec<u64>,
}

/// A mesh being edited.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    pub model: Model,
    /// Edges the surface is cut along for unwrapping.
    seams: BTreeSet<[u64; 2]>,
    /// Named animation clips; sampled, not written into the rest mesh.
    clips: BTreeMap<String, Clip>,
    /// Agent-named parts, keyed by name, nested by each part's parent.
    pub parts: BTreeMap<String, parts::Part>,
    /// Named rings that two parts (or a part and the root) share.
    pub part_seams: BTreeMap<String, part_seams::PartSeam>,
    /// What the agent has selected; journaled with every other edit.
    pub selection: select::Selection,
    /// Clothing slots, inside to outside.
    pub slots: BTreeMap<String, layers::Slot>,
    /// Reference silhouettes to align and score against, by name.
    /// Shared, so undo-history copies of the document do not copy them.
    pub references: BTreeMap<String, std::sync::Arc<reference::Reference>>,
    /// A sculpt level over this mesh, or the low mesh under it.
    pub multires: Option<multires::Multires>,
    /// The paint mask: 0 (free, the default) to 1 (protected) per vertex.
    pub mask: BTreeMap<u64, f64>,
    /// Selections saved by name (`selection_save`), for this session.
    pub saved_selections: BTreeMap<String, select::Selection>,
    /// Vertex groups by name (`group`): overlapping sets with a weight 0..1.
    pub groups: BTreeMap<String, BTreeMap<u64, f64>>,
    /// The groups an edit may touch; everything else is locked. Empty: no lock.
    pub active_groups: Vec<String>,
    /// Groups flagged to stand for both sides across an axis.
    pub group_mirror: BTreeMap<String, group_mirror::Mirror>,
    /// The doc-level live mirror: one half authored, the other derived.
    pub live_mirror: Option<group_mirror::LiveMirror>,
    /// Named snapshots to try an edit and go back (`checkpoint`).
    pub checkpoints: BTreeMap<String, checkpoint::Checkpoint>,
    /// The checkpoint the document last saved or went back to.
    pub current_checkpoint: Option<String>,
    /// Named regions with their reference crop and detail inventory.
    pub regions: BTreeMap<String, regions::Region>,
    /// Edges that carry a crease on purpose (`features`).
    pub feature_lines: BTreeSet<[u64; 2]>,
    /// The one subject the model is built from, and its primary reference.
    pub subject: Option<subject::Subject>,
    /// Base-colour image (PNG or JPEG path) a placed document draws through
    /// its UVs (`set_texture`). `None` draws the part colours.
    pub texture: Option<String>,
    /// A base-colour image per part (`set_texture` with `part`): the faces
    /// of that part and of its child parts draw it through their UVs, with
    /// the normal and ORM maps found beside it, in place of `texture`. A
    /// child part's own entry wins over its parent's. The key is the part
    /// name.
    pub part_textures: BTreeMap<String, String>,
    /// The asset key, skeleton, clip sets and own actions (ADR 0047).
    pub links: links::Links,
    /// The ceilings an edit must stay under (`set_mesh_settings`). Not saved.
    pub settings: settings::MeshSettings,
    /// The brush index kept between strokes.
    pub(crate) sculpt_index: sculpt_index::IndexCache,
    /// What a light edit changes, while the document store records one.
    pub(crate) record: record::Recorder,
    /// The live mirror's kept-to-image pairs, kept between strokes.
    pub(crate) live_pairs: group_mirror::LivePairs,
    next_vertex: u64,
    next_face: u64,
}

impl Default for Mesh {
    fn default() -> Self {
        Self::new()
    }
}

impl Mesh {
    /// Equal in everything but the selection and saved selections.
    #[must_use]
    pub fn same_except_selection(&self, other: &Self) -> bool {
        self.model == other.model
            && self.seams == other.seams
            && self.clips == other.clips
            && self.parts == other.parts
            && self.part_seams == other.part_seams
            && self.slots == other.slots
            && self.references == other.references
            && self.multires == other.multires
            && self.mask == other.mask
            && self.groups == other.groups
            && self.active_groups == other.active_groups
            && self.group_mirror == other.group_mirror
            && self.live_mirror == other.live_mirror
            && self.checkpoints == other.checkpoints
            && self.current_checkpoint == other.current_checkpoint
            && self.regions == other.regions
            && self.feature_lines == other.feature_lines
            && self.texture == other.texture
            && self.part_textures == other.part_textures
            && self.links == other.links
            && self.settings == other.settings
            && self.next_vertex == other.next_vertex
            && self.next_face == other.next_face
    }

    /// An empty mesh. The first vertex and face are id 1.
    #[must_use]
    pub fn new() -> Self {
        Self::from_model(Model::default())
    }

    /// Raise the id counters past every vertex and face id, so a new vertex
    /// or face never takes an id that is already in use. A loaded file can
    /// hold counters below its own ids after an outside edit of its JSON.
    pub(crate) fn keep_ids_ahead(&mut self) {
        let after = |last: Option<&u64>| last.map_or(1, |id| id + 1);
        self.next_vertex = self.next_vertex.max(after(self.model.vertices.keys().next_back()));
        self.next_face = self.next_face.max(after(self.model.faces.keys().next_back()));
    }

    /// Edit `model`. New ids start after its highest.
    #[must_use]
    pub fn from_model(model: Model) -> Self {
        let after = |last: Option<&u64>| last.map_or(1, |id| id + 1);
        Self {
            next_vertex: after(model.vertices.keys().next_back()),
            next_face: after(model.faces.keys().next_back()),
            model,
            seams: BTreeSet::new(),
            clips: BTreeMap::new(),
            parts: BTreeMap::new(),
            part_seams: BTreeMap::new(),
            selection: select::Selection::default(),
            saved_selections: BTreeMap::new(),
            groups: BTreeMap::new(),
            active_groups: Vec::new(),
            group_mirror: BTreeMap::new(),
            live_mirror: None,
            checkpoints: BTreeMap::new(),
            current_checkpoint: None,
            regions: BTreeMap::new(),
            feature_lines: BTreeSet::new(),
            subject: None,
            texture: None,
            part_textures: BTreeMap::new(),
            links: links::Links::default(),
            settings: settings::MeshSettings::default(),
            sculpt_index: sculpt_index::IndexCache::default(),
            record: record::Recorder::default(),
            live_pairs: group_mirror::LivePairs::default(),
            slots: BTreeMap::new(),
            references: BTreeMap::new(),
            multires: None,
            mask: BTreeMap::new(),
        }
    }

    pub fn add_vertex(&mut self, position: [f64; 3]) -> u64 {
        let id = self.next_vertex;
        self.next_vertex += 1;
        self.model.vertices.insert(id, position);
        id
    }

    /// Add a face over existing vertices, wound counter-clockwise from the
    /// outside.
    ///
    /// # Errors
    /// Fewer than three corners, a repeated corner, or a corner that is not a vertex.
    pub fn add_face(&mut self, corners: Vec<u64>) -> Result<u64, String> {
        let distinct: BTreeSet<_> = corners.iter().collect();
        if corners.len() < 3 || distinct.len() != corners.len() {
            return Err("a face needs three or more different corners".into());
        }
        if let Some(missing) = corners
            .iter()
            .find(|id| !self.model.vertices.contains_key(id))
        {
            return Err(format!("vertex {missing} does not exist"));
        }
        Ok(self.push_face(corners))
    }

    /// Copy `other` in, with every id moved up so none collides. Returns what was added.
    pub fn append(&mut self, other: &Mesh) -> Change {
        let mut change = Change::default();
        let mut vertex_ids = std::collections::BTreeMap::new();
        for (&id, &position) in &other.model.vertices {
            let new = self.add_vertex(position);
            vertex_ids.insert(id, new);
            change.added_vertices.push(new);
        }
        for (&id, corners) in &other.model.faces {
            let mapped: Vec<u64> = corners
                .iter()
                .filter_map(|c| vertex_ids.get(c).copied())
                .collect();
            let new = self.push_face(mapped);
            if let Some(uvs) = other.model.uvs.get(&id) {
                let moved = uvs
                    .iter()
                    .filter_map(|(v, uv)| vertex_ids.get(v).map(|n| (*n, *uv)))
                    .collect();
                self.model.uvs.insert(new, moved);
            }
            change.added_faces.push(new);
        }
        change
    }

    pub(crate) fn push_face(&mut self, corners: Vec<u64>) -> u64 {
        let id = self.next_face;
        self.next_face += 1;
        self.model.faces.insert(id, corners);
        id
    }

    /// A new vertex at `position` that skins like `source`.
    pub(crate) fn clone_vertex(&mut self, source: u64, position: [f64; 3]) -> u64 {
        let id = self.add_vertex(position);
        if let Some(weights) = self.model.weights.get(&source).cloned() {
            self.model.weights.insert(id, weights);
        }
        self.inherit_vertex(source, id);
        id
    }

    pub(crate) fn position(&self, id: u64) -> Result<[f64; 3], String> {
        self.model
            .vertices
            .get(&id)
            .copied()
            .ok_or_else(|| format!("vertex {id} does not exist"))
    }

    pub(crate) fn face(&self, id: u64) -> Result<&Vec<u64>, String> {
        self.model
            .faces
            .get(&id)
            .ok_or_else(|| format!("face {id} does not exist"))
    }

    pub(crate) fn corner_points(&self, corners: &[u64]) -> Result<Vec<[f64; 3]>, String> {
        corners.iter().map(|&id| self.position(id)).collect()
    }

    /// Remove the candidates no face uses any more, with their weights and
    /// object memberships. Returns the ones removed.
    pub(crate) fn drop_loose(&mut self, candidates: impl IntoIterator<Item = u64>) -> Vec<u64> {
        let used: BTreeSet<u64> = self.model.faces.values().flatten().copied().collect();
        let mut gone = Vec::new();
        for id in candidates {
            if !used.contains(&id) && self.model.vertices.remove(&id).is_some() {
                self.forget_vertex(id);
                gone.push(id);
            }
        }
        gone.sort_unstable();
        gone.dedup();
        gone
    }

    pub(crate) fn forget_vertex(&mut self, id: u64) {
        self.model.weights.remove(&id);
        for shape in &mut self.model.correctives {
            shape.deltas.remove(&id);
        }
        for object in self.model.objects.values_mut() {
            object.vertices.retain(|v| *v != id);
        }
        self.forget_part_vertex(id);
    }
}
