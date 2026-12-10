//! Slots: named layers in a fixed inside-to-outside order, each with one or
//! more options and one active (ADR 0047). An option shows parts of this
//! mesh, another mesh, or a material over the slot's parts; an optional slot
//! can show none. All share the one rig. The layer
//! check finds inner vertices that poke through an outer layer, and the fix
//! pushes them back in along their normals with a minimum gap.
//!
//! Coverage is partial by design: an inner vertex only counts against an
//! outer layer when that layer is within `reach` of it along its normal, so a
//! shirt may show around a vest without being reported. Nor does it count
//! when a surface of the inner part lies between the vertex and the outer
//! layer behind it (the back of an eye behind a lens).

use std::collections::{BTreeMap, BTreeSet};

use genos_assets::AssetRef;
use genos_json::{array, bool as json_bool, int, object, string, Value};

use crate::bvh::{triangles_from_faces, TriBvh};
use crate::vec3::{add, dot, newell, scale, unit, V3};
use crate::Mesh;

/// How far along the ray the own-surface test starts, past the faces that
/// meet at the vertex (a folded quad's other triangle can lie a hair below it).
const SELF_SKIP: f64 = 1e-4;

/// Two faces round a vertex that turn further than this from each other
/// (cos 95 degrees) make it a rim vertex: the edge of a two-sided panel,
/// whose mean normal runs along the panel instead of out of a surface.
const RIM_COS: f64 = -0.087;

/// What an option shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Parts of this mesh.
    Parts(Vec<String>),
    /// Another mesh asset.
    Mesh(AssetRef),
    /// A material over the slot's parts.
    Material(AssetRef),
}

/// One choice for a slot.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotOption {
    pub name: String,
    pub target: Target,
    /// Clip sets added to the mesh's actions while this option is active.
    pub clip_sets: Vec<AssetRef>,
    /// Regions (parts of this mesh) the option hides while it is equipped:
    /// boots hide the feet. See `docs/systems/slot-hides-and-shapes.md`.
    pub hides: Vec<String>,
    /// Slot shapes the option drives, with a weight 0 to 1 each: a helmet
    /// folds the ears flat (`ear_tuck`).
    pub shapes: BTreeMap<String, f64>,
    /// Sockets the option gives the character while it is worn, or puts in
    /// place of the character's own of the same name (a plate carrier's
    /// `shoulder_pocket_r` on its face). See [`resolved_sockets`].
    pub sockets: Vec<crate::links::Socket>,
}

impl SlotOption {
    /// An option that shows one part of this mesh, named for it.
    #[must_use]
    pub fn part(name: &str) -> SlotOption {
        SlotOption { name: name.to_owned(), target: Target::Parts(vec![name.to_owned()]), clip_sets: Vec::new(), hides: Vec::new(), shapes: BTreeMap::new(), sockets: Vec::new() }
    }

    /// The effects of no option: no parts, nothing hidden or shaped.
    #[must_use]
    pub fn none() -> SlotOption {
        SlotOption { name: "none".to_owned(), target: Target::Parts(Vec::new()), clip_sets: Vec::new(), hides: Vec::new(), shapes: BTreeMap::new(), sockets: Vec::new() }
    }

    /// Whether the option hides, shapes and gives nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.hides.is_empty() && self.shapes.is_empty() && self.sockets.is_empty()
    }

    /// `{hides, shapes, sockets}`, each only when set: a slot's `none`.
    #[must_use]
    pub fn effects_json(&self) -> Value {
        let mut out = self.to_json();
        if let Value::Object(pairs) = &mut out {
            pairs.retain(|(k, _)| matches!(k.as_str(), "hides" | "shapes" | "sockets"));
        }
        out
    }

    /// A slot's `none`: `{hides, shapes, sockets}`.
    ///
    /// # Errors
    /// Another field, or a field is wrong.
    pub fn none_from_json(value: &Value) -> Result<SlotOption, String> {
        if let Value::Object(pairs) = value {
            if let Some((key, _)) = pairs.iter().find(|(k, _)| !["hides", "shapes", "sockets"].contains(&k.as_str())) {
                return Err(format!("none has no field {key}; it takes hides, shapes and sockets"));
            }
        } else {
            return Err("none is an object of hides, shapes and sockets".into());
        }
        let sockets = match value.get("sockets").filter(|v| !v.is_null()) {
            Some(v) => crate::links::sockets_from(Some(v)).map_err(|e| format!("sockets: {e}"))?,
            None => Vec::new(),
        };
        Ok(SlotOption { hides: hides_from(value.get("hides"))?, shapes: shapes_from(value.get("shapes"))?, sockets, ..SlotOption::none() })
    }

    /// The parts of this mesh the option shows; none for a mesh or a material.
    #[must_use]
    pub fn parts(&self) -> &[String] {
        match &self.target {
            Target::Parts(parts) => parts,
            Target::Mesh(_) | Target::Material(_) => &[],
        }
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        let target = match &self.target {
            Target::Parts(parts) => ("parts", array(parts.iter().cloned().map(string).collect())),
            Target::Mesh(r) => ("mesh", r.to_json()),
            Target::Material(r) => ("material", r.to_json()),
        };
        let mut fields = vec![("name", string(self.name.clone())), target, ("clip_sets", array(self.clip_sets.iter().map(AssetRef::to_json).collect()))];
        // Written only when set, so a document without them saves as before.
        if !self.hides.is_empty() {
            fields.push(("hides", array(self.hides.iter().cloned().map(string).collect())));
        }
        if !self.shapes.is_empty() {
            fields.push(("shapes", Value::Object(self.shapes.iter().map(|(k, w)| (k.clone(), genos_json::float(*w))).collect())));
        }
        if !self.sockets.is_empty() {
            fields.push(("sockets", array(self.sockets.iter().map(crate::links::Socket::to_json).collect())));
        }
        Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    }

    /// `{name, parts | mesh | material, clip_sets, hides, shapes, sockets}` (`sockets` as the document's own).
    ///
    /// # Errors
    /// A field is missing or wrong, or the option has more or less than one target.
    pub fn from_json(value: &Value) -> Result<SlotOption, String> {
        if let Value::Object(pairs) = value {
            if let Some((key, _)) = pairs.iter().find(|(k, _)| !["name", "parts", "mesh", "material", "clip_sets", "hides", "shapes", "sockets"].contains(&k.as_str())) {
                return Err(format!("an option has no field {key}; it takes name, parts, mesh, material, clip_sets, hides, shapes and sockets"));
            }
        }
        let name = value.get("name").and_then(Value::as_str).filter(|n| !n.is_empty() && *n != "none").ok_or("an option needs a name, and none is kept for no option")?.to_owned();
        let found: Vec<&str> = ["parts", "mesh", "material"].into_iter().filter(|k| value.get(k).is_some_and(|v| !v.is_null())).collect();
        let target = match found.as_slice() {
            ["parts"] => Target::Parts(
                value
                    .get("parts")
                    .and_then(Value::as_array)
                    .ok_or_else(|| format!("option {name}: parts is a list of part names"))?
                    .iter()
                    .map(|p| p.as_str().map(str::to_owned).ok_or_else(|| format!("option {name}: parts is a list of part names")))
                    .collect::<Result<_, _>>()?,
            ),
            ["mesh"] => Target::Mesh(AssetRef::from_json(value.get("mesh").ok_or("mesh")?).map_err(|e| format!("option {name} mesh: {e}"))?),
            ["material"] => Target::Material(AssetRef::from_json(value.get("material").ok_or("material")?).map_err(|e| format!("option {name} material: {e}"))?),
            _ => return Err(format!("option {name} needs one of parts, mesh or material")),
        };
        let clip_sets = genos_assets::anim::refs_from(value.get("clip_sets"), &format!("option {name} clip_sets"))?;
        let hides = hides_from(value.get("hides")).map_err(|e| format!("option {name}: {e}"))?;
        let shapes = shapes_from(value.get("shapes")).map_err(|e| format!("option {name}: {e}"))?;
        let sockets = match value.get("sockets").filter(|v| !v.is_null()) {
            Some(v) => crate::links::sockets_from(Some(v)).map_err(|e| format!("option {name} sockets: {e}"))?,
            None => Vec::new(),
        };
        Ok(SlotOption { name, target, clip_sets, hides, shapes, sockets })
    }
}

/// `hides`: a list of region (part) names; missing or null is none.
///
/// # Errors
/// Not a list of names.
pub fn hides_from(value: Option<&Value>) -> Result<Vec<String>, String> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            let mut out: Vec<String> = Vec::new();
            for item in items {
                let name = item.as_str().filter(|n| !n.is_empty()).ok_or("hides is a list of part names")?;
                if !out.iter().any(|h| h == name) {
                    out.push(name.to_owned());
                }
            }
            Ok(out)
        }
        Some(_) => Err("hides is a list of part names".into()),
    }
}

/// `shapes`: an object of slot shape name to weight, 0 to 1; missing or null is none.
///
/// # Errors
/// Not an object of names to weights in 0..=1.
pub fn shapes_from(value: Option<&Value>) -> Result<BTreeMap<String, f64>, String> {
    match value {
        None | Some(Value::Null) => Ok(BTreeMap::new()),
        Some(Value::Object(pairs)) => {
            let mut out = BTreeMap::new();
            for (name, weight) in pairs {
                let w = weight.as_f64().filter(|w| (0.0..=1.0).contains(w)).ok_or_else(|| format!("shape {name}: the weight is a number from 0 to 1"))?;
                if name.is_empty() {
                    return Err("a shape needs a name".into());
                }
                out.insert(name.clone(), w);
            }
            Ok(out)
        }
        Some(_) => Err("shapes is an object of slot shape name to weight, for example {\"ear_tuck\": 1}".into()),
    }
}

/// One slot.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub name: String,
    /// Inside to outside: the body is 0, an undershirt 1, a vest 3.
    pub order: u32,
    /// Whether the slot can show no option.
    pub optional: bool,
    pub options: Vec<SlotOption>,
    /// The option shown, by name. Saved as the slot's default.
    pub active: Option<String>,
    /// What the slot does while it wears nothing (`none`): the hides, slot
    /// shapes and sockets of no option. A vest's fit to the bare body
    /// (`vest_fit_bare`) is a shape the top slot drives with nothing on.
    /// Saved as `none` only when set.
    pub none: Option<SlotOption>,
}

impl Slot {
    /// A slot of part options, one per part, as slots were before options.
    #[must_use]
    pub fn of_parts(name: &str, order: u32, parts: &[String], active: Option<String>) -> Slot {
        Slot { name: name.to_owned(), order, optional: false, options: parts.iter().map(|p| SlotOption::part(p)).collect(), active, none: None }
    }

    #[must_use]
    pub fn option(&self, name: &str) -> Option<&SlotOption> {
        self.options.iter().find(|o| o.name == name)
    }

    /// The option a choice wears: `None` (the active one is none) or
    /// `none` gives the slot's [`Slot::none`] effects, a name its option.
    #[must_use]
    pub fn worn_option(&self, choice: Option<&str>) -> Option<&SlotOption> {
        match choice {
            None | Some("none") => self.none.as_ref(),
            Some(name) => self.option(name),
        }
    }

    /// The option `name` names, or the `none` effects for `none`, to edit.
    pub fn option_mut(&mut self, name: &str) -> Option<&mut SlotOption> {
        if name == "none" {
            return Some(self.none.get_or_insert_with(SlotOption::none));
        }
        self.options.iter_mut().find(|o| o.name == name)
    }

    /// Every part of this mesh any option shows.
    #[must_use]
    pub fn all_parts(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for part in self.options.iter().flat_map(|o| o.parts().iter()) {
            if !out.contains(part) {
                out.push(part.clone());
            }
        }
        out
    }

    /// The parts of this mesh the active option shows.
    #[must_use]
    pub fn active_parts(&self) -> &[String] {
        self.active.as_deref().and_then(|a| self.option(a)).map_or(&[], SlotOption::parts)
    }

    /// `{name, order, optional, default, options}`, and `none` when set.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut out = object([
            ("name", string(self.name.clone())),
            ("order", int(i64::from(self.order))),
            ("optional", json_bool(self.optional)),
            ("default", self.active.clone().map_or(Value::Null, string)),
            ("options", array(self.options.iter().map(SlotOption::to_json).collect())),
        ]);
        if let (Value::Object(pairs), Some(none)) = (&mut out, self.none.as_ref().filter(|n| !n.is_empty())) {
            pairs.push(("none".to_owned(), none.effects_json()));
        }
        out
    }

    /// The `options` form, or the old `alternatives` (part names) and `active`.
    ///
    /// # Errors
    /// A field is wrong.
    pub fn from_json(value: &Value) -> Result<Slot, String> {
        let name = value.get("name").and_then(Value::as_str).ok_or("a slot needs a name")?.to_owned();
        let order = u32::try_from(value.get("order").and_then(Value::as_u64).unwrap_or(0)).map_err(|e| e.to_string())?;
        let optional = match value.get("optional") {
            None | Some(Value::Null) => false,
            Some(v) => v.as_bool().ok_or("optional is true or false")?,
        };
        let active = match value.get("default").or_else(|| value.get("active")) {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_str().ok_or("default names an option")?.to_owned()),
        };
        let options = match (value.get("options"), value.get("alternatives")) {
            (Some(list), None) => list.as_array().ok_or("options is a list")?.iter().map(SlotOption::from_json).collect::<Result<Vec<_>, _>>()?,
            (None, Some(list)) => list
                .as_array()
                .ok_or("alternatives is a list of part names")?
                .iter()
                .map(|p| p.as_str().map(SlotOption::part).ok_or_else(|| "alternatives is a list of part names".to_owned()))
                .collect::<Result<Vec<_>, _>>()?,
            (None, None) => Vec::new(),
            (Some(_), Some(_)) => return Err(format!("slot {name}: give options, or the older alternatives, not both")),
        };
        let none = match value.get("none").filter(|v| !v.is_null()) {
            Some(v) => Some(SlotOption::none_from_json(v).map_err(|e| format!("slot {name} none: {e}"))?),
            None => None,
        };
        Ok(Slot { name, order, optional, options, active, none })
    }

    /// Every reference the slot's options hold.
    pub fn refs_mut(&mut self) -> impl Iterator<Item = &mut AssetRef> {
        self.options.iter_mut().flat_map(|o| {
            let target = match &mut o.target {
                Target::Mesh(r) | Target::Material(r) => Some(r),
                Target::Parts(_) => None,
            };
            target.into_iter().chain(o.clip_sets.iter_mut())
        })
    }
}

/// One pair across the rest pose and every sampled pose.
#[derive(Clone, Debug, PartialEq)]
pub struct PairReport {
    pub rest: Penetration,
    /// Poses checked besides rest.
    pub poses: usize,
    /// The sampled pose with the most penetrating vertices, and its result.
    pub worst_pose: Option<(String, Penetration)>,
    /// Of those, the worst clip frame (`clip@time`): what a player sees,
    /// where a stress pose is only a bone turned past where a clip takes it.
    pub worst_clip_frame: Option<(String, Penetration)>,
}

/// Which poses a posed layer check judges besides rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Poses {
    /// The one-bone stress poses and every clip key.
    All,
    /// Every clip key: the frames a player sees.
    Clips,
    /// None: rest only.
    Rest,
}

/// What the layer check found for one inner, outer pair.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Penetration {
    pub inner: String,
    pub outer: String,
    /// Inner vertices outside the outer layer where it covers them.
    pub vertices: Vec<u64>,
    pub max_depth: f64,
    /// Inner faces the outer layer covers on every corner, which can be culled.
    pub occluded_faces: Vec<u64>,
}

/// The mesh as the active options wear it, for the layer check.
struct WornView<'a> {
    rest: std::borrow::Cow<'a, BTreeMap<u64, V3>>,
    hidden: BTreeSet<u64>,
}

struct PairAcc {
    rest: Penetration,
    covered: BTreeSet<u64>,
    worst: Option<(String, Penetration)>,
    worst_clip: Option<(String, Penetration)>,
}

/// The character's sockets with what it wears: its own, then each slot's
/// worn option (the one in `worn`, else the active one; `none` or an unknown
/// option gives the slot's `none` effects, if any) from the inside out, an
/// option's socket taking the place of one of the same name. So the
/// outermost worn layer that gives a socket wins (a plate carrier's
/// `shoulder_pocket_r` over the coat's over the body's), and taking it off
/// gives the one under it back. A surface socket then takes its place on the
/// worn rest surface (slot shapes and fit shapes on), with its bone the one
/// that skins its anchor most. The result depends only on the document and
/// the slot choices, which a game replicates; slots of the same order go by
/// name.
#[must_use]
pub fn resolved_sockets(mesh: &Mesh, worn: &BTreeMap<String, String>) -> Vec<crate::links::Socket> {
    let mut out = mesh.links.sockets.clone();
    let mut slots: Vec<&Slot> = mesh.slots.values().collect();
    slots.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
    for slot in slots {
        let chosen = slot.worn_option(worn.get(&slot.name).map(String::as_str).or(slot.active.as_deref()));
        for socket in chosen.map_or(&[][..], |o| &o.sockets[..]) {
            out.retain(|s| s.name != socket.name);
            out.push(socket.clone());
        }
    }
    if out.iter().any(|s| s.surface.is_some()) {
        let rest = mesh.worn_rest(&mesh.shape_weights(worn));
        for socket in &mut out {
            if let Some(placed) = crate::surface_socket::place(mesh, socket, rest.as_ref()) {
                *socket = placed;
            }
        }
    }
    out
}

impl Mesh {
    /// Add or replace a slot. A slot that is not optional and names no
    /// active option takes its first.
    ///
    /// # Errors
    /// An empty name, two options with one name, a part option naming a part
    /// that is not on the mesh, or an active option that is not one of the options.
    pub fn set_slot(&mut self, mut slot: Slot) -> Result<(), String> {
        if slot.name.is_empty() {
            return Err("a slot needs a name".into());
        }
        for (i, option) in slot.options.iter().enumerate() {
            if slot.options[..i].iter().any(|o| o.name == option.name) {
                return Err(format!("slot {} has two options named {}", slot.name, option.name));
            }
            if let Some(missing) = option.parts().iter().find(|p| !self.parts.contains_key(*p)) {
                return Err(format!("no part named {missing}"));
            }
            self.check_option_effects(&slot.name, option)?;
        }
        if let Some(none) = &slot.none {
            self.check_option_effects(&slot.name, none)?;
        }
        for option in slot.options.iter_mut().chain(slot.none.iter_mut()) {
            for socket in &mut option.sockets {
                *socket = self.anchored_socket(socket.clone()).map_err(|e| format!("slot {} option {}: {e}", slot.name, option.name))?;
            }
        }
        if let Some(active) = &slot.active {
            if slot.option(active).is_none() {
                return Err(format!("{active} is not an option of slot {}", slot.name));
            }
        } else if !slot.optional {
            slot.active = slot.options.first().map(|o| o.name.clone());
        }
        self.slots.insert(slot.name.clone(), slot);
        Ok(())
    }

    /// Drop the slot `name`. Its parts stay on the mesh.
    ///
    /// # Errors
    /// No slot of that name.
    pub fn remove_slot(&mut self, name: &str) -> Result<(), String> {
        self.slots.remove(name).map(|_| ()).ok_or_else(|| format!("no slot named {name}"))
    }

    /// Make `option` the active option of `slot`; `none` clears an optional slot.
    ///
    /// # Errors
    /// Unknown slot, an option that is not one of its options, or `none` on a
    /// slot that is not optional.
    pub fn set_active(&mut self, slot: &str, option: &str) -> Result<(), String> {
        let s = self
            .slots
            .get_mut(slot)
            .ok_or_else(|| format!("no slot named {slot}"))?;
        if option == "none" {
            if !s.optional {
                return Err(format!("slot {slot} is not optional; choose one of its options"));
            }
            s.active = None;
            return Ok(());
        }
        if s.option(option).is_none() {
            return Err(format!("{option} is not an option of slot {slot}"));
        }
        s.active = Some(option.to_owned());
        Ok(())
    }

    /// The parts the active options show, inside to outside, ties by slot name.
    #[must_use]
    pub fn active_layers(&self) -> Vec<(u32, String)> {
        let mut out: Vec<(u32, String)> = self
            .slots
            .values()
            .flat_map(|s| s.active_parts().iter().map(move |p| (s.order, p.clone())))
            .collect();
        out.sort();
        out
    }

    pub(crate) fn part_faces(&self, part: &str) -> Result<Vec<u64>, String> {
        let vertices = self.part_vertices(part, true)?;
        Ok(self
            .model
            .faces
            .iter()
            .filter(|(_, c)| !c.is_empty() && c.iter().all(|v| vertices.contains(v)))
            .map(|(id, _)| *id)
            .collect())
    }

    fn outer_bvh(&self, outer: &str, positions: &BTreeMap<u64, V3>) -> Result<TriBvh, String> {
        let outer_faces = self.part_faces(outer)?;
        Ok(TriBvh::build(triangles_from_faces(self, &outer_faces, positions)))
    }

    /// As `outer_bvh`, without the faces the equipped options hide: a hidden
    /// region covers nothing.
    fn shown_bvh(&self, outer: &str, positions: &BTreeMap<u64, V3>, worn: &WornView<'_>) -> Result<TriBvh, String> {
        if worn.hidden.is_empty() {
            return self.outer_bvh(outer, positions);
        }
        let mut faces = self.part_faces(outer)?;
        faces.retain(|f| !worn.hidden.contains(f));
        Ok(TriBvh::build(triangles_from_faces(self, &faces, positions)))
    }

    /// The vertices of `inner` that a shown face uses, or `None` when
    /// nothing is hidden: a hidden region cannot fail.
    fn shown_vertices(&self, inner: &str, worn: &WornView<'_>) -> Result<Option<BTreeSet<u64>>, String> {
        if worn.hidden.is_empty() {
            return Ok(None);
        }
        let faces = self.part_faces(inner)?;
        Ok(Some(faces.iter().filter(|f| !worn.hidden.contains(f)).filter_map(|f| self.model.faces.get(f)).flatten().copied().collect()))
    }

    /// The mesh as the active options wear it: rest positions with slot
    /// shapes on, and the hidden faces.
    fn worn_view(&self) -> WornView<'_> {
        let none = BTreeMap::new();
        WornView { rest: self.worn_rest(&self.shape_weights(&none)), hidden: self.hidden_faces(&none) }
    }

    /// Check one inner part against one outer part, at `positions` (the rest
    /// pose, or a sampled pose). `reach` is how far along the normal the outer
    /// layer counts as covering.
    ///
    /// # Errors
    /// An unknown part.
    pub fn penetration(
        &self,
        inner: &str,
        outer: &str,
        reach: f64,
        positions: &BTreeMap<u64, V3>,
    ) -> Result<Penetration, String> {
        let bvh = self.outer_bvh(outer, positions)?;
        self.scan_with_bvh(inner, outer, reach, positions, &bvh, None).map(|(found, _)| found)
    }

    /// As [`Mesh::penetration`], reusing a prebuilt `outer_bvh`, judging only
    /// the inner vertices in `only` when it is given, and also returning the
    /// inner vertices the outer layer covers there.
    fn scan_with_bvh(
        &self,
        inner: &str,
        outer: &str,
        reach: f64,
        positions: &BTreeMap<u64, V3>,
        outer_bvh: &TriBvh,
        only: Option<&BTreeSet<u64>>,
    ) -> Result<(Penetration, BTreeSet<u64>), String> {
        if reach.is_nan() || reach <= 0.0 {
            return Err(format!("reach is how far behind an inner vertex the outer layer is looked for, above 0; got {reach}"));
        }
        let mut inner_vertices = self.part_vertices(inner, true)?;
        if let Some(only) = only {
            inner_vertices.retain(|v| only.contains(v));
        }
        let normals = self.normals_posed(&inner_vertices, positions);
        let ray_limit = reach * (1.0 + 1e-9) + 1e-9;
        let mut vertices = Vec::new();
        let mut penetrating = BTreeSet::new();
        let mut covered = BTreeSet::new();
        let mut max_depth = 0.0_f64;
        // Built on the first candidate only: most pairs have none.
        let mut inner_bvh: Option<TriBvh> = None;
        for (v, n) in &normals {
            let Some(&p) = positions.get(v) else { continue };
            let ahead = outer_bvh.ray_hit(p, *n, ray_limit).map_or(f64::INFINITY, |h| h.t);
            let behind = outer_bvh
                .ray_hit(p, scale(*n, -1.0), ray_limit)
                .map_or(f64::INFINITY, |h| h.t);
            let mut through = behind <= reach && behind < ahead;
            if through {
                // The outer layer behind a vertex is only through it when no
                // surface of the inner part lies between them: the back of an
                // eye looks through the eye's own front at the lens, a hand
                // through its own palm at the hip it hangs beside.
                if inner_bvh.is_none() {
                    inner_bvh = Some(self.outer_bvh(inner, positions)?);
                }
                let back = scale(*n, -1.0);
                let start = add(p, scale(back, SELF_SKIP));
                let own = inner_bvh.as_ref().and_then(|b| b.ray_hit(start, back, behind - 2.0 * SELF_SKIP));
                through = own.is_none();
            }
            if through {
                vertices.push(*v);
                penetrating.insert(*v);
                max_depth = max_depth.max(behind);
                covered.insert(*v);
            } else if ahead <= reach {
                covered.insert(*v);
            }
        }
        if !vertices.is_empty() {
            // A rim vertex is through only when it is also through along the
            // normal of each face round it: the carrier's panel edge beside a
            // pouch has a mean normal along the panel, and a ray along it met
            // the pouch's side 37 mm away.
            let around = self.vertex_face_normals(&penetrating, positions);
            let through_along = |p: V3, n: V3| {
                let ahead = outer_bvh.ray_hit(p, n, ray_limit).map_or(f64::INFINITY, |h| h.t);
                let behind = outer_bvh.ray_hit(p, scale(n, -1.0), ray_limit).map_or(f64::INFINITY, |h| h.t);
                (behind <= reach && behind < ahead).then_some(behind)
            };
            vertices.retain(|v| {
                let faces = around.get(v).map_or(&[][..], Vec::as_slice);
                let rim = faces.iter().enumerate().any(|(i, a)| faces[i + 1..].iter().any(|b| dot(*a, *b) < RIM_COS));
                let keep = !rim || positions.get(v).is_some_and(|&p| faces.iter().all(|f| through_along(p, *f).is_some()));
                if !keep {
                    penetrating.remove(v);
                    covered.remove(v);
                }
                keep
            });
            max_depth = vertices
                .iter()
                .filter_map(|v| Some((positions.get(v)?, normals.get(v)?)))
                .filter_map(|(&p, &n)| through_along(p, n))
                .fold(0.0, f64::max);
        }
        let occluded_faces = self
            .part_faces(inner)?
            .into_iter()
            .filter(|f| {
                self.model.faces.get(f).is_some_and(|c| {
                    c.iter()
                        .all(|v| covered.contains(v) && !penetrating.contains(v))
                })
            })
            .collect();
        let found = Penetration {
            inner: inner.to_owned(),
            outer: outer.to_owned(),
            vertices,
            max_depth,
            occluded_faces,
        };
        Ok((found, covered))
    }

    /// The unit normal of each face round each of `vertices`, at `positions`.
    fn vertex_face_normals(&self, vertices: &BTreeSet<u64>, positions: &BTreeMap<u64, V3>) -> BTreeMap<u64, Vec<V3>> {
        let mut out: BTreeMap<u64, Vec<V3>> = BTreeMap::new();
        for corners in self.model.faces.values() {
            if !corners.iter().any(|c| vertices.contains(c)) {
                continue;
            }
            let points: Vec<V3> = corners.iter().filter_map(|c| positions.get(c).copied()).collect();
            let Some(n) = unit(newell(&points)) else { continue };
            for c in corners.iter().filter(|c| vertices.contains(c)) {
                out.entry(*c).or_default().push(n);
            }
        }
        out
    }

    /// Every active inner, outer pair at rest, as the active options wear
    /// the mesh: slot shapes on, hidden regions neither judged nor covering.
    ///
    /// # Errors
    /// An active part that no longer exists.
    pub fn layer_check(&self, reach: f64) -> Result<Vec<Penetration>, String> {
        let layers = self.active_layers();
        let worn = self.worn_view();
        let rest = worn.rest.as_ref();
        let mut bvhs: BTreeMap<String, TriBvh> = BTreeMap::new();
        for (_, outer) in layers.iter().skip(1) {
            if !bvhs.contains_key(outer) {
                bvhs.insert(outer.clone(), self.shown_bvh(outer, rest, &worn)?);
            }
        }
        let mut out = Vec::new();
        for (i, (_, inner)) in layers.iter().enumerate() {
            let shown = self.shown_vertices(inner, &worn)?;
            for (_, outer) in layers.iter().skip(i + 1) {
                let bvh = &bvhs[outer];
                let (mut found, _) = self.scan_with_bvh(inner, outer, reach, rest, bvh, shown.as_ref())?;
                found.occluded_faces.retain(|f| !worn.hidden.contains(f));
                out.push(found);
            }
        }
        Ok(out)
    }

    /// Every active pair at rest and in the poses `poses` names: each
    /// one-bone stress pose (`genos_meshcheck::skin::sampled_poses`) and
    /// every key of every clip (named `clip@time`).
    ///
    /// In a pose only the inner vertices the outer layer covers at rest are
    /// judged. A sleeve outside the vest at rest, where the arm hangs past
    /// the armhole, lies against the vest's side when the arm comes down;
    /// that is the outfit worn, not the sleeve through the vest.
    ///
    /// As [`Mesh::layer_check`], the mesh is judged as the active options
    /// wear it: slot shapes on before skinning, hidden regions left out.
    ///
    /// # Errors
    /// An active part that no longer exists.
    pub fn layer_check_posed(&self, reach: f64, poses: Poses) -> Result<Vec<PairReport>, String> {
        let wanted = poses;
        let worn = self.worn_view();
        let rest_positions = worn.rest.as_ref();
        let mut poses = if wanted == Poses::All { genos_meshcheck::skin::sampled_poses_from(&self.model, rest_positions) } else { Vec::new() };
        let stress = poses.len();
        if wanted != Poses::Rest {
            poses.extend(self.clip_frames());
        }
        let layers = self.active_layers();
        let mut rest_bvhs: BTreeMap<String, TriBvh> = BTreeMap::new();
        for (_, outer) in layers.iter().skip(1) {
            if !rest_bvhs.contains_key(outer) {
                rest_bvhs.insert(outer.clone(), self.shown_bvh(outer, rest_positions, &worn)?);
            }
        }
        let mut pairs: Vec<PairAcc> = Vec::new();
        for (i, (_, inner)) in layers.iter().enumerate() {
            let shown = self.shown_vertices(inner, &worn)?;
            for (_, outer) in layers.iter().skip(i + 1) {
                let (mut rest, covered) = self.scan_with_bvh(inner, outer, reach, rest_positions, &rest_bvhs[outer], shown.as_ref())?;
                rest.occluded_faces.retain(|f| !worn.hidden.contains(f));
                pairs.push(PairAcc { rest, covered, worst: None, worst_clip: None });
            }
        }
        for (k, (name, positions)) in poses.iter().enumerate() {
            let mut pose_bvhs: BTreeMap<String, TriBvh> = BTreeMap::new();
            for acc in &mut pairs {
                if acc.covered.is_empty() {
                    continue;
                }
                if !pose_bvhs.contains_key(&acc.rest.outer) {
                    pose_bvhs.insert(acc.rest.outer.clone(), self.shown_bvh(&acc.rest.outer, positions, &worn)?);
                }
                let (found, _) = self.scan_with_bvh(&acc.rest.inner, &acc.rest.outer, reach, positions, &pose_bvhs[&acc.rest.outer], Some(&acc.covered))?;
                if found.vertices.is_empty() {
                    continue;
                }
                if k >= stress {
                    keep_worst(&mut acc.worst_clip, name, &found);
                }
                keep_worst(&mut acc.worst, name, &found);
            }
        }
        Ok(pairs
            .into_iter()
            .map(|acc| PairReport {
                rest: acc.rest,
                poses: poses.len(),
                worst_pose: acc.worst,
                worst_clip_frame: acc.worst_clip,
            })
            .collect())
    }

    /// Push each inner vertex that pokes through `outer` back inside along
    /// its normal, to `gap` under the outer surface. Returns how many moved.
    ///
    /// # Errors
    /// Unknown parts, or a gap that is negative.
    pub fn push_inside(
        &mut self,
        inner: &str,
        outer: &str,
        reach: f64,
        gap: f64,
    ) -> Result<usize, String> {
        if gap.is_nan() || gap < 0.0 {
            return Err("the gap cannot be negative".into());
        }
        for (a, b) in [(inner, outer), (outer, inner)] {
            if self.part_is_within(b, a) {
                return Err(format!("{b} is {a} or inside it, so {a} would be pushed into itself; name the leaf parts"));
            }
        }
        let bvh = self.outer_bvh(outer, &self.model.vertices)?;
        let (found, _) = self.scan_with_bvh(inner, outer, reach, &self.model.vertices, &bvh, None)?;
        let inner_vertices: BTreeSet<u64> = found.vertices.iter().copied().collect();
        let normals = self.normals_at(&inner_vertices);
        let mut moved = 0;
        for (v, n) in normals {
            let Some(&p) = self.model.vertices.get(&v) else {
                continue;
            };
            if let Some(hit) = bvh.ray_hit(p, scale(n, -1.0), f64::INFINITY) {
                self.model
                    .vertices
                    .insert(v, add(p, scale(n, -(hit.t + gap))));
                moved += 1;
            }
        }
        Ok(moved)
    }
}

/// Keep `found` in `worst` when it has more penetrating vertices, or as many
/// and deeper.
fn keep_worst(worst: &mut Option<(String, Penetration)>, name: &str, found: &Penetration) {
    let better = worst.as_ref().is_none_or(|(_, w)| {
        (found.vertices.len(), found.max_depth) > (w.vertices.len(), w.max_depth)
    });
    if better {
        *worst = Some((name.to_owned(), found.clone()));
    }
}
