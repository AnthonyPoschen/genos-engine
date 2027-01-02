//! Open native documents: a [`Mesh`] held in a [`genos_docstore::Store`], so it
//! has a revision, an author journal and undo, edited by command objects.
//!
//! A command is `{"command": "select_extrude", "distance": 1}`, run on the
//! current selection (pick it first with `select`).
//! The store runs a list of them as one edit and undoes exactly; this module
//! says what each command does to a mesh. The record is `docs/systems/mesh-kernel.md`.

use std::path::Path;

use genos_docstore::{Editable, Store};
use genos_json::{array, bool as json_bool, float, int, object, string, Value};
use genos_meshcheck::topology;

use crate::surface::Projection;
use crate::{primitives, Change, Limits, Mesh};

pub use genos_docstore::{history_path, Entry, BATCH, HISTORY, SAVED_UNDO};

mod bake;
mod groups;
mod inspect;
mod light;
mod parts;
pub mod registry;
mod retopo;
mod rig;
mod sculpt;
mod select;
mod select_registry;
mod links_registry;
mod view;
mod fit;
pub(crate) use view::with_clip_sets;
pub use bake::{bake_maps_in_store, bake_maps_with_high};
#[allow(clippy::wildcard_imports, reason = "handlers are split by responsibility only")]
use inspect::*;
#[allow(clippy::wildcard_imports, reason = "handlers are split by responsibility only")]
use parts::*;
use sculpt::run_sculpt;
use select::run_select;

/// The native documents held open, by name.
pub type Documents = Store<Mesh>;

/// Light edits (see [`Editable::light`]) that change nothing: the reads and
/// `save`. A brush stroke and a select are light too (`document/light.rs`).
const LIGHT: [&str; 3] = ["save", "multires_info", "mesh_settings"];

impl Editable for Mesh {
    const KIND: &'static str = "native document";
    type Delta = crate::record::Delta;

    fn run(&mut self, command: &Value) -> Result<(String, Value), String> {
        self.run_with_lookup(command, &|_| None)
    }

    fn run_with_lookup<'a>(
        &mut self,
        command: &Value,
        lookup: &(dyn Fn(&str) -> Option<&'a Self> + 'a),
    ) -> Result<(String, Value), String> {
        if self.record.is_on() {
            // A light edit (see `light`): it adds and removes no ids (or, a
            // live-mirror rebuild, prunes them itself), so there is nothing
            // to prune here.
            return light::run_light(self, command, lookup);
        }
        self.run_heavy(command, lookup)
    }

    /// The brush index kept between strokes stays trusted only while the
    /// vertices and faces are what it was left on. A new or switched sculpt
    /// level builds it here, so the first stroke does not.
    fn settle(&mut self, before: &Self) {
        let changed = self.model.vertices != before.model.vertices || self.model.faces != before.model.faces;
        if self.sculpt_index.trusted() && changed {
            self.sculpt_index.distrust();
        }
        self.live_pairs.settle(changed);
        if let Some(live) = self.live_mirror {
            self.prime_live_pairs(live);
        }
        let level = |m: &Self| m.multires.as_ref().map(|r| (r.levels, r.active));
        if level(self) != level(before) && level(self).is_some_and(|(_, active)| active == crate::multires::Level::High) {
            self.prime_sculpt_index();
        }
    }

    /// Selecting (and saving a selection) is not an undo step of its own.
    fn undoable_change(&self, before: &Self) -> bool {
        !self.same_except_selection(before)
    }

    fn to_text(&self) -> Option<String> {
        Some(self.save_text())
    }

    fn from_text(text: &str) -> Result<Self, String> {
        Self::load_text(text)
    }

    /// `save` and `load` keep the history file beside their path.
    fn saves_to(command: &Value) -> Option<(String, bool)> {
        let load = match command.get("command").and_then(Value::as_str)? {
            "save" => false,
            "load" => true,
            _ => return None,
        };
        Some((command.get("path").and_then(Value::as_str)?.to_owned(), load))
    }

    /// A brush stroke without `refine` (which adds vertices), also under a
    /// group lock, a live mirror or `within`; and, without `within`, a
    /// select, `select_mode`, `selection_save`, `selection_load`, `save` and
    /// the settings and multires reads. (Under a lock or a live mirror the
    /// last four change no vertex, so the lock has nothing to hold.)
    fn light(&self, command: &Value) -> bool {
        let Some(name) = command.get("command").and_then(Value::as_str) else {
            return false;
        };
        let no_scope = command.get("within").is_none();
        match name {
            "brush_stroke" => command.get("refine").is_none(),
            _ => no_scope && (light::SELECTING.contains(&name) || LIGHT.contains(&name)),
        }
    }

    /// A change to only the selection or the saved selections is no undo
    /// step of its own, as for a whole copy ([`Mesh::undoable_change`]).
    fn undoable_delta(delta: &Self::Delta) -> bool {
        delta.is_step()
    }

    fn fold(older: &mut Self::Delta, newer: Self::Delta) {
        older.fold(newer);
    }

    fn begin_record(&mut self) {
        Mesh::begin_record(self);
    }

    fn end_record(&mut self) -> Option<Self::Delta> {
        Mesh::end_record(self)
    }

    fn swap(&mut self, delta: Self::Delta) -> Self::Delta {
        self.swap_delta(delta)
    }

    fn delta_to_text(delta: &Self::Delta) -> Option<String> {
        Some(delta.to_text())
    }

    fn delta_from_text(text: &str) -> Result<Self::Delta, String> {
        crate::record::Delta::from_text(text)
    }
}

impl Mesh {
    /// A command that is not a light edit: under a group lock or live
    /// mirror, the edit is checked against the locked vertices and mirrored.
    fn run_heavy<'a>(
        &mut self,
        command: &Value,
        lookup: &(dyn Fn(&str) -> Option<&'a Self> + 'a),
    ) -> Result<(String, Value), String> {
        let exempt = !registry::lock_subject(command);
        // `within` as a group name or list of names is the per-command lock.
        // `unwrap_uvs` already uses `within` as an object of limits (or false);
        // those values are left on the command and are not a group scope.
        let within = groups::group_scope(command)?;
        let mut weights = if self.active_groups.is_empty() { None } else { Some(self.group_union(&self.active_groups)?) };
        if let Some(names) = &within {
            let only_these = self.group_union(names)?;
            weights = Some(match weights {
                Some(doc) => only_these.into_iter().filter_map(|(v, w)| doc.get(&v).map(|d| (v, w.min(*d)))).collect(),
                None => only_these,
            });
        }
        let named: Vec<&String> = self.active_groups.iter().chain(within.iter().flatten()).collect();
        let mirrors: Vec<crate::group_mirror::Mirror> = named.iter().filter_map(|n| self.group_mirror.get(*n).copied()).collect();
        if mirrors.windows(2).any(|pair| pair[0] != pair[1]) {
            return Err("the active groups are mirrored across different axes or tolerances; use one".into());
        }
        if let (Some(live), true) = (self.live_mirror, command.get("command").and_then(Value::as_str) == Some("multires_add") && weights.is_none()) {
            return self.multires_add_mirrored(live, command, lookup);
        }
        if let Some(live) = self.live_mirror.filter(|_| !exempt) {
            let mut open = weights.take().unwrap_or_else(|| self.model.vertices.keys().map(|v| (*v, 1.0)).collect());
            for v in self.derived_side(live) {
                open.remove(&v);
            }
            weights = Some(open);
        }
        let Some(weights) = weights.filter(|_| !exempt) else {
            let reply = run(self, command, lookup)?;
            self.prune_selection();
            self.prune_groups();
            return Ok(reply);
        };
        let mut plain = command.clone();
        if let Value::Object(pairs) = &mut plain {
            pairs.retain(|(k, _)| k != "within");
        }
        let before = self.clone();
        let outcome = run(self, &plain, lookup).and_then(|mut reply| {
            if let Some(mirror) = mirrors.first() {
                let copied = self.symmetric_edit(&before, *mirror, &weights)?;
                if let Value::Object(pairs) = &mut reply.1 {
                    pairs.push(("mirrored_vertices".into(), size(copied)));
                }
            }
            let held = self.enforce_lock(&before, &weights)?;
            let into: Vec<String> = self.active_groups.iter().chain(within.iter().flatten()).cloned().collect();
            self.admit_new_vertices(&before, &into);
            if held.vertices > 0 {
                if let Value::Object(pairs) = &mut reply.1 {
                    pairs.push(("locked_held".into(), object([("vertices", size(held.vertices)), ("max_distance", float(held.max_distance))])));
                }
            }
            let edited = self.model.vertices != before.model.vertices || self.model.faces != before.model.faces;
            if let Some(live) = self.live_mirror.filter(|_| edited) {
                self.rebuild_live_mirror(live)?;
            }
            Ok(reply)
        });
        match outcome {
            Ok(reply) => {
                self.prune_selection();
                self.prune_groups();
                Ok(reply)
            }
            Err(e) => {
                *self = before;
                Err(e)
            }
        }
    }
}

impl Mesh {
    /// `multires_add` under a live mirror (and no group lock): subdivide both
    /// halves, then make the derived half of the sculpt level the exact
    /// mirror image of the kept half. When the halves match one to one (a
    /// mirrored low mesh), the ids stay, so the level's rest positions and
    /// a stroke's mirror images keep them; otherwise the derived half is
    /// rebuilt. The reply says which (`live_mirror`: `snapped` or `rebuilt`).
    fn multires_add_mirrored<'a>(
        &mut self,
        live: crate::group_mirror::LiveMirror,
        command: &Value,
        lookup: &(dyn Fn(&str) -> Option<&'a Self> + 'a),
    ) -> Result<(String, Value), String> {
        let (label, mut reply) = run(self, command, lookup)?;
        let how = if self.snap_live_mirror(live) {
            "snapped"
        } else {
            self.rebuild_live_mirror(live)?;
            "rebuilt"
        };
        self.prune_selection();
        self.prune_groups();
        if let Value::Object(pairs) = &mut reply {
            pairs.push(("live_mirror".into(), string(how)));
        }
        Ok((label, reply))
    }
}

/// A mesh to open: `{}` is empty, `{"primitive": {...}}` is a primitive and
/// `{"import": "dir or project.json"}` reads a mesh-workbench project.
///
/// # Errors
/// An unknown field, a bad primitive, or a project that does not read.
pub fn starting_mesh(spec: &Value) -> Result<Mesh, String> {
    only(spec, &["primitive", "import"])?;
    match (spec.get("primitive"), spec.get("import")) {
        (Some(_), Some(_)) => Err("give a primitive or an import, not both".into()),
        (Some(primitive), None) => primitive_mesh(primitive, crate::settings::DEFAULT_MAX_FACES),
        (None, Some(path)) => {
            let path = Path::new(path.as_str().ok_or("import is a path")?);
            if crate::save::is_binary_path(path) {
                Mesh::load_file(path)
            } else {
                genos_meshcheck::load(path).map(Mesh::from_model)
            }
        }
        (None, None) => Ok(Mesh::new()),
    }
}

/// `add_primitive {primitive, part?, rotate?, at?}`: build a primitive (as
/// `starting_mesh` does) straight into this mesh, turned by `rotate`
/// (degrees about x, then y, then z) and moved to `at`. Its vertices and
/// faces become the selection and, given `part`, a new part. `position` is
/// the older name for `at`; do not give both.
fn add_primitive(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "primitive", "part", "rotate", "at", "position"])?;
    if command.get("at").is_some() && command.get("position").is_some() {
        return Err("give at or position, not both; at is the name to use".into());
    }
    let spec = command.get("primitive").ok_or("add_primitive needs primitive: {kind, ...}")?;
    let built = primitive_mesh(spec, mesh.settings.max_faces.saturating_sub(mesh.model.faces.len()))?;
    let turn = vec3(command, "rotate", [0.0; 3])?.map(f64::to_radians);
    let at = if command.get("position").is_some() {
        vec3(command, "position", [0.0; 3])?
    } else {
        vec3(command, "at", [0.0; 3])?
    };
    let place = |p: [f64; 3]| {
        let (s, c) = turn[0].sin_cos();
        let p = [p[0], c * p[1] - s * p[2], s * p[1] + c * p[2]];
        let (s, c) = turn[1].sin_cos();
        let p = [c * p[0] + s * p[2], p[1], -s * p[0] + c * p[2]];
        let (s, c) = turn[2].sin_cos();
        [c * p[0] - s * p[1] + at[0], s * p[0] + c * p[1] + at[1], p[2] + at[2]]
    };
    let mut map = std::collections::BTreeMap::new();
    for (v, p) in &built.model.vertices {
        map.insert(*v, mesh.add_vertex(place(*p)));
    }
    let mut faces = Vec::new();
    for corners in built.model.faces.values() {
        faces.push(mesh.add_face(corners.iter().map(|c| map[c]).collect())?);
    }
    let vertices: Vec<u64> = map.values().copied().collect();
    if let Some(part) = command.get("part").and_then(Value::as_str) {
        mesh.add_part(part, None, &vertices, &faces)?;
    }
    // Select the new primitive in whatever mode the selection is in: in edge
    // mode an empty edge set left nothing selected for the next transform.
    let mut edges = std::collections::BTreeSet::new();
    for face in &faces {
        let corners = mesh.face(*face)?.clone();
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            edges.insert([a.min(b), a.max(b)]);
        }
    }
    mesh.apply_selection(crate::select::SetOp::Set, vertices.iter().copied().collect(), edges, faces.iter().copied().collect());
    Ok(object([("vertices", size(vertices.len())), ("faces", size(faces.len()))]))
}

/// `add_template {kind: "head" | "hand", side?, part?, at?, scale?, closed?}`:
/// insert a clean 100%-quad anatomical head or hand template with UVs and
/// named landmark parts/groups into this document.
fn add_template_cmd(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(
        command,
        &["command", "kind", "side", "part", "at", "scale", "closed"],
    )?;
    let kind = crate::templates::Template::parse(text(command, "kind")?)?;
    let side = match command.get("side") {
        None | Some(Value::Null) => crate::templates::Side::Right,
        Some(v) => crate::templates::Side::parse(v.as_str().ok_or("side is left or right")?)?,
    };
    let part = match command.get("part") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_str().ok_or("part is text")?),
    };
    let closed = match command.get("closed") {
        None | Some(Value::Null) => false,
        Some(v) => v.as_bool().ok_or("closed is true or false")?,
    };
    let options = crate::templates::Options {
        kind,
        side,
        closed,
        scale: number(command, "scale", 1.0)?,
        at: vec3(command, "at", [0.0; 3])?,
    };
    let change = mesh.add_template(&options, part)?;
    Ok(object([
        ("vertices", size(change.added_vertices.len())),
        ("faces", size(change.added_faces.len())),
        ("parts", size(mesh.parts.len())),
    ]))
}

fn sections<const N: usize>(
    spec: &Value,
    kind: &str,
    layout: &str,
) -> Result<Vec<[f64; N]>, String> {
    let rows = spec
        .get("sections")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{kind} needs sections"))?;
    let mut sections = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let wrong = || format!("{kind} sections[{i}] needs [{layout}]");
        let fields = row
            .as_array()
            .filter(|fields| fields.len() == N)
            .ok_or_else(wrong)?;
        let mut section = [0.0; N];
        for (value, field) in section.iter_mut().zip(fields) {
            *value = field.as_f64().ok_or_else(wrong)?;
        }
        sections.push(section);
    }
    Ok(sections)
}

fn grid_caps(spec: &Value) -> Result<bool, String> {
    match spec.get("caps") {
        None => Ok(false),
        Some(v) if v.as_str() == Some("grid") => Ok(true),
        Some(_) => Err("caps must be grid or omitted".into()),
    }
}

fn primitive_mesh(spec: &Value, face_budget: usize) -> Result<Mesh, String> {
    let kind = spec
        .get("kind")
        .and_then(Value::as_str)
        .ok_or("a primitive needs kind: cuboid, cylinder, uv_sphere, grid, lathe, loft, tube, strip or prism")?;
    let refinement = refinement_limits(spec, face_budget)?;
    let built = match kind {
        "cuboid" => {
            only(spec, &["kind", "size"])?;
            primitives::cuboid(vec3(spec, "size", [1.0; 3])?)
        }
        "cylinder" => {
            only(spec, &["kind", "radius", "height", "segments"])?;
            primitives::cylinder(
                number(spec, "radius", 0.5)?,
                number(spec, "height", 1.0)?,
                count(spec, "segments", 16)?,
            )
        }
        "uv_sphere" => {
            only(spec, &["kind", "radius", "segments", "rings"])?;
            primitives::uv_sphere(
                number(spec, "radius", 0.5)?,
                count(spec, "segments", 16)?,
                count(spec, "rings", 8)?,
            )
        }
        "grid" => {
            only(spec, &["kind", "width", "depth", "cells_x", "cells_z"])?;
            primitives::grid(
                number(spec, "width", 1.0)?,
                number(spec, "depth", 1.0)?,
                count(spec, "cells_x", 1)?,
                count(spec, "cells_z", 1)?,
            )
        }
        "lathe" => {
            only(spec, &["kind", "profile", "segments", "closed", "caps", "flats", "flat_radius", "min_angle_deg", "triangle_budget"])?;
            let closed = match spec.get("closed") {
                None | Some(Value::Null) => false,
                Some(v) => v.as_bool().ok_or("closed is true or false")?,
            };
            let segments = count(spec, "segments", 24)?;
            let mut profile = points2(spec, "profile")?;
            if spec.get("flats").is_some() || spec.get("flat_radius").is_some() {
                if grid_caps(spec)? || refinement.is_some() {
                    return Err("lathe flats need standard caps and an unrefined profile".into());
                }
                return primitives::lathe_flats(
                    &profile, segments, closed, count(spec, "flats", 0)?,
                    number(spec, "flat_radius", 0.0)?, face_budget,
                );
            }
            if let Some((angle, budget)) = refinement {
                profile = primitives::space_rings(&profile, segments, closed, angle, budget)?;
            }
            primitives::lathe_caps(&profile, segments, closed, grid_caps(spec)?, face_budget)
        }
        "loft" => {
            only(spec, &["kind", "sections", "segments", "caps"])?;
            let rows = sections(spec, "loft", "height, center_x, center_z, radius_x, radius_z")?;
            primitives::loft_caps(&rows, count(spec, "segments", 24)?, grid_caps(spec)?, face_budget)
        }
        "tube" => {
            only(spec, &["kind", "sections", "cuts", "radius", "segments"])?;
            let rows = sections(spec, "tube", "x, y, z, tx, ty, tz")?;
            let cuts = spec.get("cuts").and_then(Value::as_array).ok_or("tube needs cuts")?
                .iter().enumerate().map(|(i, v)| {
                    v.as_u64().and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| format!("tube cuts[{i}] needs a nonnegative whole number"))
                }).collect::<Result<Vec<_>, _>>()?;
            primitives::tube(&rows, &cuts, number(spec, "radius", 0.0)?, count(spec, "segments", 16)?, face_budget)
        }
        "strip" => {
            only(spec, &["kind", "sections", "depth", "bevel"])?;
            let rows = sections(spec, "strip", "ax, ay, bx, by")?;
            primitives::beveled_strip(&rows, number(spec, "depth", 1.0)?, number(spec, "bevel", 0.0)?, face_budget)
        }
        "prism" => {
            only(spec, &["kind", "outline", "depth", "bevel", "segments", "min_angle_deg", "triangle_budget"])?;
            let outline = points2(spec, "outline")?;
            let bevel = number(spec, "bevel", 0.0)?;
            let segments = count(spec, "segments", 2)?;
            if let Some((_, budget)) = refinement {
                let steps = if bevel > 0.0 { u64::from(segments) } else { 0 };
                let sides = u64::try_from(outline.len()).unwrap_or(u64::MAX).saturating_mul(2 + 4 * steps);
                if sides > u64::try_from(budget).unwrap_or(u64::MAX) {
                    return Err(format!("prism sides need {sides} triangles, budget is {budget}"));
                }
            }
            primitives::prism(&outline, number(spec, "depth", 1.0)?, bevel, segments)
        }
        other => Err(format!(
            "{other} is not a primitive; use cuboid, cylinder, uv_sphere, grid, lathe, loft, tube, strip or prism"
        )),
    }?;
    match refinement {
        Some((angle, budget)) => primitives::refined(built, angle, budget),
        None => Ok(built),
    }
}

fn refinement_limits(spec: &Value, face_budget: usize) -> Result<Option<(f64, usize)>, String> {
    if spec.get("min_angle_deg").is_none() && spec.get("triangle_budget").is_none() {
        return Ok(None);
    }
    let angle = number(spec, "min_angle_deg", 0.0)?;
    if !(angle > 0.0 && angle <= 60.0) {
        return Err("min_angle_deg must be above 0 and at most 60".into());
    }
    let budget = count(spec, "triangle_budget", 0)?;
    if budget == 0 {
        return Err("min_angle_deg requires a positive triangle_budget".into());
    }
    Ok(Some((angle, face_budget.min(usize::try_from(budget).unwrap_or(usize::MAX)))))
}

/// A list of `[a, b]` number pairs under `key`.
fn points2(spec: &Value, key: &str) -> Result<Vec<[f64; 2]>, String> {
    let wrong = || format!("{key} is a list of [a, b] number pairs");
    spec.get(key)
        .and_then(Value::as_array)
        .ok_or_else(wrong)?
        .iter()
        .map(|p| match p.as_array() {
            Some([a, b]) => Ok([a.as_f64().ok_or_else(wrong)?, b.as_f64().ok_or_else(wrong)?]),
            _ => Err(wrong()),
        })
        .collect()
}

/// Run one command on the mesh. Returns its name and reply.
fn run<'a>(
    mesh: &mut Mesh,
    command: &Value,
    lookup: &(dyn Fn(&str) -> Option<&'a Mesh> + 'a),
) -> Result<(String, Value), String> {
    let name = command
        .get("command")
        .and_then(Value::as_str)
        .ok_or("a command needs command, its name")?;
    if let Some(entry) = registry::culled(name) {
        return Err(format!("{} is culled; use {}", entry.name, entry.instead));
    }
    if let Some(entry) = registry::get(name) {
        return Ok((name.to_owned(), (entry.handler)(mesh, name, command, lookup)?));
    }
    if let Some(reply) = run_surface(mesh, name, command)? {
        return Ok((name.to_owned(), reply));
    }
    if let Some(reply) = run_parts(mesh, name, command)? {
        return Ok((name.to_owned(), reply));
    }
    if let Some(reply) = run_sculpt(mesh, name, command, lookup)? {
        return Ok((name.to_owned(), reply));
    }
    if let Some(reply) = run_select(mesh, name, command)? {
        return Ok((name.to_owned(), reply));
    }
    if let Some(reply) = retopo::run(mesh, name, command)? {
        return Ok((name.to_owned(), reply));
    }
    if let Some(reply) = bake::run(mesh, name, command)? {
        return Ok((name.to_owned(), reply));
    }
    let reply = match name {
        "describe" => {
            only(command, &["command"])?;
            describe(mesh)
        }
        "read" => {
            only(command, &["command"])?;
            read(mesh)
        }
        "set_texture" => {
            only(command, &["command", "path", "part"])?;
            match command.get("part").filter(|v| !v.is_null()) {
                Some(part) => set_part_texture(mesh, part.as_str().ok_or("part is a part name")?, command.get("path"))?,
                None => set_texture(mesh, command.get("path"))?,
            }
        }
        "add_feature" => {
            only(
                command,
                &["command", "kind", "name", "center", "size", "facing"],
            )?;
            let kind = text(command, "kind")?;
            let name = command
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(kind)
                .to_owned();
            let change = mesh.add_feature(
                crate::features::Feature::parse(kind)?,
                &name,
                vec3(command, "center", [0.0; 3])?,
                number(command, "size", 0.0)?,
                number(command, "facing", 0.0)?,
            )?;
            changed(&change)
        }
        "flip_faces" => flip_faces_cmd(mesh, command)?,
        "subdivide" => subdivide_cmd(mesh, command)?,
        "mesh_settings" => {
            only(command, &["command"])?;
            settings_reply(mesh.settings)
        }
        "set_mesh_settings" => {
            only(command, &["command", "max_faces"])?;
            let mut next = mesh.settings;
            if let Some(value) = command.get("max_faces") {
                let n = value.as_u64().ok_or("max_faces is a whole number")?;
                next.set_key("max_faces", &n.to_string())?;
            }
            mesh.settings = next;
            settings_reply(next)
        }
        "undo" | "redo" => {
            return Err(format!(
                "{name} is not a document command; use the mesh.doc_undo tool ({{\"name\", \"steps\"?, \"redo\"?}})"
            ))
        }
        other => return Err(format!("{other} is not a native command")),
    };
    Ok((name.to_owned(), reply))
}

/// The settings as a command reply: each key and its value.
fn settings_reply(settings: crate::settings::MeshSettings) -> Value {
    object([("max_faces", size(settings.max_faces))])
}

fn flip_faces_cmd(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "faces"])?;
    let faces = if command.get("faces").is_some() {
        ids(command, "faces")?
    } else {
        mesh.selection.faces.iter().copied().collect()
    };
    if faces.is_empty() {
        return Err("flip_faces needs faces, or a face selection".into());
    }
    mesh.flip_faces(&faces)?;
    Ok(object([("flipped", size(faces.len()))]))
}

fn subdivide_cmd(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "levels", "creases", "crease_angle", "sharpness", "parts"])?;
    let mut scope = std::collections::BTreeSet::new();
    if let Some(parts) = command.get("parts") {
        let names = parts.as_array().filter(|a| !a.is_empty()).ok_or("parts must be a nonempty list of part names")?;
        for name in names {
            let vertices = mesh.part_vertices(name.as_str().ok_or("parts must contain part names")?, true)?;
            if vertices.is_empty() {
                return Err("a subdivision part has no vertices".into());
            }
            scope.extend(vertices);
        }
    }
    let levels = usize::try_from(count(command, "levels", 1)?).unwrap_or(usize::MAX);
    let mut creases = Vec::new();
    // `crease_angle`: every edge whose faces turn by more than this many
    // degrees is a crease of `sharpness` (default: sharp through every level).
    if let Some(angle) = command.get("crease_angle").filter(|v| !v.is_null()) {
        let angle = angle.as_f64().filter(|a| (0.0..180.0).contains(a)).ok_or("crease_angle is degrees, 0 to under 180")?;
        let sharpness = number(command, "sharpness", f64::from(u32::try_from(levels).unwrap_or(4)))?;
        if !sharpness.is_finite() || sharpness < 0.0 {
            return Err("sharpness must be finite and nonnegative".into());
        }
        creases.extend(mesh.sharp_edges(angle).into_iter()
            .filter(|[a,b]| scope.is_empty() || (scope.contains(a) && scope.contains(b)))
            .map(|edge| (edge, sharpness)));
    }
    for item in command
        .get("creases")
        .map_or(&[][..], |c| c.as_array().unwrap_or(&[]))
    {
        let parts = item
            .as_array()
            .ok_or("each crease is [vertex, vertex, sharpness]")?;
        let [first, second, sharpness] = parts else {
            return Err("each crease is [vertex, vertex, sharpness]".into());
        };
        let (Some(first), Some(second), Some(sharpness)) =
            (first.as_u64(), second.as_u64(), sharpness.as_f64())
        else {
            return Err("each crease is [vertex, vertex, sharpness]".into());
        };
        creases.push(([first, second], sharpness));
    }
    if command
        .get("creases")
        .is_some_and(|c| c.as_array().is_none())
    {
        return Err("creases is a list of [vertex, vertex, sharpness]".into());
    }
    Ok(checked(&mesh.subdivide_scope(levels, &creases, &scope)?, mesh))
}

/// The commands on UVs, skin and the checks. `None` when `name` is not one of them.
#[expect(
    clippy::too_many_lines,
    reason = "each arm is one command in a dispatch table"
)]
fn run_surface(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
    if let Some(reply) = rig::run(mesh, name, command)? {
        return Ok(Some(reply));
    }
    if let Some(reply) = fit::run_fit(mesh, name, command)? {
        return Ok(Some(reply));
    }
    if let Some(reply) = run_clips(mesh, name, command)? {
        return Ok(Some(reply));
    }
    Ok(Some(match name {
        "check" => {
            only(command, &["command", "triangle_budget", "texture_size"])?;
            let mut options = genos_meshcheck::Options::default();
            if command.get("triangle_budget").is_some() {
                options.triangle_budget = Some(
                    usize::try_from(count(command, "triangle_budget", 0)?).unwrap_or(usize::MAX),
                );
            }
            if command.get("texture_size").is_some() {
                options.texture_size = Some(number(command, "texture_size", 0.0)?);
            }
            let mut report = genos_meshcheck::run(&mesh.model, &options).to_json();
            if !mesh.part_seams.is_empty() {
                let seams = seam_report(mesh);
                let seams_ok = seams.get("ok").and_then(Value::as_bool).unwrap_or(true);
                if let Value::Object(pairs) = &mut report {
                    for (k, v) in pairs.iter_mut() {
                        if k == "ok" && !seams_ok {
                            *v = Value::Bool(false);
                        }
                    }
                    pairs.push(("part_seams".to_owned(), seams.get("seams").cloned().unwrap_or(Value::Null)));
                }
            }
            report
        }
        "evaluate" => {
            only(
                command,
                &[
                    "command",
                    "triangle_budget",
                    "texture_size",
                    "inner",
                    "outer",
                    "face",
                    "body",
                    "separate",
                ],
            )?;
            evaluate_command(mesh, command)?
        }
        "project_uvs" => {
            only(command, &["command", "faces", "part", "projection", "axis", "size", "flip_v"])?;
            let flip_v = match command.get("flip_v") {
                None => false,
                Some(v) => v.as_bool().ok_or("flip_v is true or false")?,
            };
            let faces = if command.get("faces").is_some() {
                ids(command, "faces")?
            } else if let Some(part) = command.get("part").filter(|v| !v.is_null()) {
                // A part's faces, its child parts' too: a machined block
                // projects to one flat island per side.
                let faces = mesh.part_faces(part.as_str().ok_or("part is a part name")?)?;
                if faces.is_empty() {
                    return Err("the part has no whole faces to project".into());
                }
                faces
            } else {
                Vec::new()
            };
            let projection = match command.get("projection").and_then(Value::as_str) {
                Some("box") => Projection::Box,
                Some("planar") => {
                    Projection::Planar(match command.get("axis").and_then(Value::as_str) {
                        Some("x") => 0,
                        Some("y") => 1,
                        Some("z") => 2,
                        _ => return Err("a planar projection needs axis: x, y or z".into()),
                    })
                }
                _ => return Err("projection is box or planar".into()),
            };
            mesh.project_uvs_with_flip(&faces, projection, number(command, "size", 1.0)?, flip_v)?;
            object([(
                "faces",
                size(if faces.is_empty() {
                    mesh.model.faces.len()
                } else {
                    faces.len()
                }),
            )])
        }
        "mark_seams" => {
            only(command, &["command", "edges", "seam", "seam_preset", "part"])?;
            let on = match command.get("seam") {
                None => true,
                Some(v) => v
                    .as_bool()
                    .ok_or("seam is true to mark the edges or false to clear them")?,
            };
            let preset = match command.get("seam_preset") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_str().ok_or("seam_preset is a preset name")?),
            };
            let part = match command.get("part") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_str().ok_or("part is a part name")?),
            };
            if let Some(preset) = preset {
                mesh.mark_seam_preset(preset, part, on)?;
            }
            if command.get("edges").is_some() || preset.is_none() {
                mesh.mark_seams(&edge_pairs(command, "edges")?, on)?;
            }
            seam_list(mesh)
        }
        "seams" => {
            only(command, &["command"])?;
            seam_list(mesh)
        }
        "islands" => {
            only(command, &["command", "faces", "summary"])?;
            let faces = if command.get("faces").is_some() {
                ids(command, "faces")?
            } else {
                Vec::new()
            };
            let islands = mesh.islands(&faces)?;
            let summary = command.get("summary").and_then(Value::as_bool) == Some(true);
            let island = |faces: &Vec<u64>| {
                if summary {
                    object([("faces", size(faces.len())), ("first", faces.first().map_or(Value::Null, |f| id(*f)))])
                } else {
                    id_list(faces)
                }
            };
            object([("count", size(islands.len())), ("islands", array(islands.iter().map(island).collect()))])
        }
        "unwrap_uvs" => {
            only(command, &["command", "faces", "texture_size", "within", "seam_preset", "part"])?;
            let faces = if command.get("faces").is_some() {
                ids(command, "faces")?
            } else {
                Vec::new()
            };
            if let Some(preset) = command.get("seam_preset").filter(|v| !v.is_null()) {
                let preset = preset.as_str().ok_or("seam_preset is a preset name")?;
                let part = match command.get("part") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(v.as_str().ok_or("part is a part name")?),
                };
                mesh.mark_seam_preset(preset, part, true)?;
            }
            let texture = number(command, "texture_size", 1024.0)?;
            // Within the limits unless the command says `within: false`: an agent gets UVs that pass without asking.
            let within = command.get("within");
            if within.and_then(Value::as_bool) == Some(false) {
                let islands = mesh.unwrap_uvs(&faces)?;
                return Ok(Some(object([
                    ("islands", size(islands)),
                    ("uv", uv_measure(mesh, texture)),
                ])));
            }
            let mut limits = Limits::default();
            if let Some(within) = within.filter(|w| w.as_bool() != Some(true)) {
                only(within, &["stretch", "density_ratio"])?;
                limits = Limits {
                    stretch: number(within, "stretch", limits.stretch)?,
                    density_ratio: number(within, "density_ratio", limits.density_ratio)?,
                };
            }
            let done = mesh.unwrap_uvs_within(&faces, limits)?;
            // A count and the first few: a whole character cuts a thousand
            // edges, and `seams` lists them all when they are wanted.
            let cuts = object([
                ("count", size(done.cuts.len())),
                (
                    "sample",
                    array(
                        done.cuts
                            .iter()
                            .take(16)
                            .map(|[a, b]| array(vec![id(*a), id(*b)]))
                            .collect(),
                    ),
                ),
            ]);
            object([
                ("islands", size(done.islands)),
                ("cuts", cuts),
                ("unmet", size(done.unmet)),
                ("uv", uv_measure(mesh, texture)),
            ])
        }
        "pack_uvs" => {
            only(command, &["command", "gap", "texture_size", "weights", "equalize"])?;
            let gap = number(command, "gap", 0.004)?;
            let texture_size = number(command, "texture_size", 1024.0)?;
            let weights = parse_pack_weights(command.get("weights"))?;
            // `equalize`: one texel density for every island before the pack.
            let equalized = if command.get("equalize").and_then(Value::as_bool) == Some(true) { Some(mesh.equalize_uv_density()?) } else { None };
            let packed = mesh.pack_uvs_weighted(gap, &weights, texture_size)?;
            let texel_density = Value::Object(
                packed
                    .texel_density
                    .iter()
                    .map(|(part, density)| (part.clone(), float(*density)))
                    .collect(),
            );
            object([
                ("islands", size(packed.islands)),
                ("equalized", equalized.map_or(Value::Null, float)),
                ("scale", float(packed.scale)),
                ("used", float(packed.used)),
                ("texel_density", texel_density),
                ("uv", uv_measure(mesh, texture_size)),
            ])
        }
        _ => return Ok(None),
    }))
}

fn handle_surface(mesh: &mut Mesh, name: &str, command: &Value, _lookup: &registry::Lookup<'_>) -> Result<Value, String> {
    run_surface(mesh, name, command)?.ok_or_else(|| format!("{name} is not a native command"))
}

const CHECK_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "triangle_budget", ty: registry::ParamType::Integer, required: false },
    registry::Param { name: "texture_size", ty: registry::ParamType::Number, required: false },
];
const EVALUATE_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "triangle_budget", ty: registry::ParamType::Integer, required: false },
    registry::Param { name: "texture_size", ty: registry::ParamType::Number, required: false },
    registry::Param { name: "inner", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "outer", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "face", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "body", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "separate", ty: registry::ParamType::Any, required: false },
];
const PROJECT_UVS_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "faces", ty: registry::ParamType::Ids, required: false },
    registry::Param { name: "part", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "projection", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "axis", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "size", ty: registry::ParamType::Number, required: false },
];
const MARK_SEAMS_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "edges", ty: registry::ParamType::Ids, required: false },
    registry::Param { name: "seam", ty: registry::ParamType::Bool, required: false },
    registry::Param { name: "seam_preset", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "part", ty: registry::ParamType::Text, required: false },
];
const SEAMS_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
];
const ISLANDS_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "faces", ty: registry::ParamType::Ids, required: false },
    registry::Param { name: "summary", ty: registry::ParamType::Bool, required: false },
];
const UNWRAP_UVS_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "faces", ty: registry::ParamType::Ids, required: false },
    registry::Param { name: "texture_size", ty: registry::ParamType::Number, required: false },
    registry::Param { name: "within", ty: registry::ParamType::Any, required: false },
    registry::Param { name: "seam_preset", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "part", ty: registry::ParamType::Text, required: false },
];
const PACK_UVS_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "gap", ty: registry::ParamType::Number, required: false },
    registry::Param { name: "texture_size", ty: registry::ParamType::Number, required: false },
    registry::Param { name: "weights", ty: registry::ParamType::Object, required: false },
    registry::Param { name: "equalize", ty: registry::ParamType::Bool, required: false },
];

/// Surface and UV commands. Shared handler; `unwrap_uvs` `within` is an object or a bool.
pub(super) static SURFACE: &[registry::Command] = &[
    registry::Command { name: "check", params: CHECK_PARAMS, kind: registry::Kind::Read, lock: registry::LockRule::Subject, doc: "Run topology, UV, skin, pose and budget checks.", handler: handle_surface },
    registry::Command { name: "evaluate", params: EVALUATE_PARAMS, kind: registry::Kind::Read, lock: registry::LockRule::Subject, doc: "Score rig fit, deformation, clothing and skin integrity.", handler: handle_surface },
    registry::Command { name: "project_uvs", params: PROJECT_UVS_PARAMS, kind: registry::Kind::Edit, lock: registry::LockRule::Subject, doc: "Assign UVs by planar or box projection.", handler: handle_surface },
    registry::Command { name: "mark_seams", params: MARK_SEAMS_PARAMS, kind: registry::Kind::Edit, lock: registry::LockRule::Subject, doc: "Mark or clear UV seams on edges or a preset.", handler: handle_surface },
    registry::Command { name: "seams", params: SEAMS_PARAMS, kind: registry::Kind::Read, lock: registry::LockRule::Subject, doc: "List the edges still marked as seams.", handler: handle_surface },
    registry::Command { name: "islands", params: ISLANDS_PARAMS, kind: registry::Kind::Read, lock: registry::LockRule::Subject, doc: "Group faces into UV islands cut by seams.", handler: handle_surface },
    registry::Command { name: "unwrap_uvs", params: UNWRAP_UVS_PARAMS, kind: registry::Kind::Edit, lock: registry::LockRule::Subject, doc: "Unwrap islands; within is false, true, or stretch and density limits.", handler: handle_surface },
    registry::Command { name: "pack_uvs", params: PACK_UVS_PARAMS, kind: registry::Kind::Edit, lock: registry::LockRule::Subject, doc: "Pack UV islands into the unit square.", handler: handle_surface },
];


fn handle_clips(mesh: &mut Mesh, name: &str, command: &Value, _lookup: &registry::Lookup<'_>) -> Result<Value, String> {
    run_clips(mesh, name, command)?.ok_or_else(|| format!("{name} is not a native command"))
}

const SET_CLIP_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "name", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "duration", ty: registry::ParamType::Number, required: false },
    registry::Param { name: "tracks", ty: registry::ParamType::Any, required: true },
];
const REMOVE_CLIP_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "name", ty: registry::ParamType::Text, required: true },
];
const CLIPS_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
];
const SAMPLE_CLIP_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "name", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "time", ty: registry::ParamType::Number, required: false },
    registry::Param { name: "loop", ty: registry::ParamType::Bool, required: false },
];

/// Clip commands.
pub(super) static CLIPS: &[registry::Command] = &[
    registry::Command { name: "set_clip", params: SET_CLIP_PARAMS, kind: registry::Kind::Edit, lock: registry::LockRule::Subject, doc: "Write a named animation clip.", handler: handle_clips },
    registry::Command { name: "remove_clip", params: REMOVE_CLIP_PARAMS, kind: registry::Kind::Edit, lock: registry::LockRule::Subject, doc: "Remove a named animation clip.", handler: handle_clips },
    registry::Command { name: "clips", params: CLIPS_PARAMS, kind: registry::Kind::Read, lock: registry::LockRule::Subject, doc: "List animation clips.", handler: handle_clips },
    registry::Command { name: "sample_clip", params: SAMPLE_CLIP_PARAMS, kind: registry::Kind::Read, lock: registry::LockRule::Subject, doc: "Sample a clip at a time.", handler: handle_clips },
];


fn handle_inspect(mesh: &mut Mesh, name: &str, command: &Value, _lookup: &registry::Lookup<'_>) -> Result<Value, String> {
    match name {
        "add_primitive" => add_primitive(mesh, command),
        "add_template" => add_template_cmd(mesh, command),
        "describe" => {
            only(command, &["command"])?;
            Ok(describe(mesh))
        }
        "read" => {
            only(command, &["command"])?;
            Ok(read(mesh))
        }
        "set_texture" => {
            only(command, &["command", "path", "part"])?;
            match command.get("part").filter(|v| !v.is_null()) {
                Some(part) => set_part_texture(mesh, part.as_str().ok_or("part is a part name")?, command.get("path")),
                None => set_texture(mesh, command.get("path")),
            }
        }
        "add_feature" => {
            only(command, &["command", "kind", "name", "center", "size", "facing"])?;
            let kind = text(command, "kind")?;
            let feature_name = command.get("name").and_then(Value::as_str).unwrap_or(kind).to_owned();
            let change = mesh.add_feature(
                crate::features::Feature::parse(kind)?,
                &feature_name,
                vec3(command, "center", [0.0; 3])?,
                number(command, "size", 0.0)?,
                number(command, "facing", 0.0)?,
            )?;
            Ok(changed(&change))
        }
        "flip_faces" => flip_faces_cmd(mesh, command),
        "subdivide" => subdivide_cmd(mesh, command),
        "mesh_settings" => {
            only(command, &["command"])?;
            Ok(settings_reply(mesh.settings))
        }
        "set_mesh_settings" => {
            only(command, &["command", "max_faces"])?;
            let mut next = mesh.settings;
            if let Some(value) = command.get("max_faces") {
                let n = value.as_u64().ok_or("max_faces is a whole number")?;
                next.set_key("max_faces", &n.to_string())?;
            }
            mesh.settings = next;
            Ok(settings_reply(next))
        }
        other => Err(format!("{other} is not a native command")),
    }
}

const ADD_PRIMITIVE_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "primitive", ty: registry::ParamType::Object, required: true },
    registry::Param { name: "part", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "rotate", ty: registry::ParamType::Vec3, required: false },
    registry::Param { name: "at", ty: registry::ParamType::Vec3, required: false },
    registry::Param { name: "position", ty: registry::ParamType::Vec3, required: false },
];
const ADD_TEMPLATE_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "kind", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "side", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "part", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "at", ty: registry::ParamType::Vec3, required: false },
    registry::Param { name: "scale", ty: registry::ParamType::Number, required: false },
    registry::Param { name: "closed", ty: registry::ParamType::Bool, required: false },
];
const COMMAND_ONLY: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
];
const SET_TEXTURE_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "path", ty: registry::ParamType::Any, required: false },
    registry::Param { name: "part", ty: registry::ParamType::Text, required: false },
];
const ADD_FEATURE_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "kind", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "name", ty: registry::ParamType::Text, required: false },
    registry::Param { name: "center", ty: registry::ParamType::Vec3, required: false },
    registry::Param { name: "size", ty: registry::ParamType::Number, required: false },
    registry::Param { name: "facing", ty: registry::ParamType::Number, required: false },
];
const FLIP_FACES_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "faces", ty: registry::ParamType::Ids, required: false },
];
const SUBDIVIDE_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "levels", ty: registry::ParamType::Integer, required: false },
    registry::Param { name: "creases", ty: registry::ParamType::Any, required: false },
    registry::Param { name: "crease_angle", ty: registry::ParamType::Number, required: false },
    registry::Param { name: "sharpness", ty: registry::ParamType::Number, required: false },
    registry::Param { name: "parts", ty: registry::ParamType::Any, required: false },
];
const SET_MESH_SETTINGS_PARAMS: &[registry::Param] = &[
    registry::Param { name: "command", ty: registry::ParamType::Text, required: true },
    registry::Param { name: "max_faces", ty: registry::ParamType::Integer, required: false },
];

/// Document inspect and create commands.
pub(super) static INSPECT: &[registry::Command] = &[
    registry::Command { name: "add_primitive", params: ADD_PRIMITIVE_PARAMS, kind: registry::Kind::Create, lock: registry::LockRule::Subject, doc: "Add a primitive mesh.", handler: handle_inspect },
    registry::Command { name: "add_template", params: ADD_TEMPLATE_PARAMS, kind: registry::Kind::Create, lock: registry::LockRule::Subject, doc: "Add a named template mesh.", handler: handle_inspect },
    registry::Command { name: "describe", params: COMMAND_ONLY, kind: registry::Kind::Read, lock: registry::LockRule::Subject, doc: "Describe the open document.", handler: handle_inspect },
    registry::Command { name: "read", params: COMMAND_ONLY, kind: registry::Kind::Read, lock: registry::LockRule::Subject, doc: "Read the document as JSON.", handler: handle_inspect },
    registry::Command { name: "set_texture", params: SET_TEXTURE_PARAMS, kind: registry::Kind::Edit, lock: registry::LockRule::Subject, doc: "Set the document or part texture.", handler: handle_inspect },
    registry::Command { name: "add_feature", params: ADD_FEATURE_PARAMS, kind: registry::Kind::Create, lock: registry::LockRule::Subject, doc: "Add a named feature.", handler: handle_inspect },
    registry::Command { name: "flip_faces", params: FLIP_FACES_PARAMS, kind: registry::Kind::Edit, lock: registry::LockRule::Subject, doc: "Flip selected or named faces.", handler: handle_inspect },
    registry::Command { name: "subdivide", params: SUBDIVIDE_PARAMS, kind: registry::Kind::Edit, lock: registry::LockRule::Subject, doc: "Subdivide the mesh or named parts.", handler: handle_inspect },
    registry::Command { name: "mesh_settings", params: COMMAND_ONLY, kind: registry::Kind::Read, lock: registry::LockRule::Subject, doc: "Read mesh settings.", handler: handle_inspect },
    registry::Command { name: "set_mesh_settings", params: SET_MESH_SETTINGS_PARAMS, kind: registry::Kind::Edit, lock: registry::LockRule::Subject, doc: "Write mesh settings.", handler: handle_inspect },
];

fn run_clips(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
    Ok(Some(match name {
        "set_clip" => {
            only(command, &["command", "name", "duration", "tracks"])?;
            let name = command.get("name").and_then(Value::as_str).ok_or("set_clip needs name")?;
            mesh.set_clip(name, number(command, "duration", 0.0)?, parse_tracks(command)?)?;
            clip_list(mesh)
        }
        "remove_clip" => {
            only(command, &["command", "name"])?;
            let name = command.get("name").and_then(Value::as_str).ok_or("remove_clip needs name")?;
            mesh.remove_clip(name)?;
            clip_list(mesh)
        }
        "clips" => {
            only(command, &["command"])?;
            clip_list(mesh)
        }
        "sample_clip" => {
            only(command, &["command", "name", "time", "loop"])?;
            let name = command.get("name").and_then(Value::as_str).ok_or("sample_clip needs name")?;
            let time = number(command, "time", 0.0)?;
            let wrap = command.get("loop").and_then(Value::as_bool).unwrap_or(false);
            sampled_reply(mesh, name, time, wrap, &mesh.sample_clip(name, time, wrap)?)
        }
        _ => return Ok(None),
    }))
}

fn parse_tracks(command: &Value) -> Result<Vec<crate::Track>, String> {
    let list = command.get("tracks").and_then(Value::as_array).ok_or("set_clip needs tracks")?;
    list.iter()
        .map(|track| {
            let bone = track.get("bone").and_then(Value::as_str).ok_or("each track is {bone, keys}")?;
            let keys = track.get("keys").and_then(Value::as_array).ok_or("each track is {bone, keys}")?;
            let keys = keys
                .iter()
                .map(|key| {
                    let time = key.get("time").and_then(Value::as_f64).ok_or("each key is {time, rotation, offset?}")?;
                    Ok(crate::Key { time, rotation: vec3(key, "rotation", [0.0; 3])?, offset: crate::clip::offset_of(key)? })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(crate::Track { bone: bone.to_owned(), keys })
        })
        .collect()
}

fn clip_list(mesh: &Mesh) -> Value {
    object([(
        "clips",
        array(
            mesh.clips()
                .into_iter()
                .map(|clip| {
                    object([
                        ("name", string(clip.name.clone())),
                        ("duration", float(clip.duration)),
                        ("bones", array(clip.tracks.iter().map(|t| string(t.bone.clone())).collect())),
                    ])
                })
                .collect(),
        ),
    )])
}

fn sampled_reply(mesh: &Mesh, name: &str, time: f64, wrap: bool, posed: &genos_meshcheck::skin::SkinPose) -> Value {
    let duration = mesh.clips().into_iter().find(|clip| clip.name == name).map_or(0.0, |clip| clip.duration);
    let point = |p: [f64; 3]| array(p.iter().copied().map(float).collect());
    let bones = array(
        mesh.model
            .bones
            .iter()
            .map(|bone| {
                let posed_bone = posed.bones.get(&bone.name);
                let tail = posed_bone.and_then(|b| b.tail).or(bone.tail);
                object([
                    ("name", string(bone.name.clone())),
                    ("position", point(posed_bone.map_or(bone.position, |b| b.position))),
                    ("tail", tail.map_or(Value::Null, point)),
                ])
            })
            .collect(),
    );
    let vertices = array(
        posed
            .vertices
            .iter()
            .map(|(vertex, p)| object([("id", id(*vertex)), ("position", point(*p))]))
            .collect(),
    );
    object([
        ("clip", string(name.to_owned())),
        ("time", float(time)),
        ("loop", json_bool(wrap)),
        ("duration", float(duration)),
        ("bones", bones),
        ("vertices", vertices),
    ])
}

fn seam_list(mesh: &Mesh) -> Value {
    object([(
        "seams",
        array(
            mesh.seams()
                .iter()
                .map(|[a, b]| array(vec![id(*a), id(*b)]))
                .collect(),
        ),
    )])
}

fn parse_pack_weights(value: Option<&Value>) -> Result<std::collections::BTreeMap<String, f64>, String> {
    let mut out = std::collections::BTreeMap::new();
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(out);
    };
    let Value::Object(pairs) = value else {
        return Err("weights is an object mapping part name to positive scale multiplier".into());
    };
    for (part, entry) in pairs {
        let weight = entry
            .as_f64()
            .filter(|w| w.is_finite() && *w > 0.0)
            .ok_or_else(|| format!("weight for part {part} must be a positive number"))?;
        out.insert(part.clone(), weight);
    }
    Ok(out)
}

/// What the UV check says of the mapped faces: stretch (1 keeps shape) and
/// the texel density ratio between the faces, at `texture_size` pixels.
fn uv_measure(mesh: &Mesh, texture_size: f64) -> Value {
    let uv = genos_meshcheck::uv::check(&mesh.model, Some(texture_size));
    let worst = uv.worst.first().map_or(0.0, |f| f.stretch);
    let (ratio, median) = uv
        .density
        .as_ref()
        .map_or((0.0, 0.0), |d| (d.ratio, d.median));
    object([
        ("mapped_faces", size(uv.mapped_faces)),
        ("stretch_mean", float(uv.stretch_mean)),
        ("stretch_p95", float(uv.stretch_p95)),
        ("stretch_max", float(worst)),
        ("texel_ratio", float(ratio)),
        ("texel_median", float(median)),
        ("mirrored_faces", size(uv.mirrored_faces)),
        ("out_of_range_faces", size(uv.out_of_range_faces)),
    ])
}

/// Point the document at a base-colour image, or clear it with `null`. The
/// file is decoded now, so a missing or unreadable image is refused here and
/// not when the document is drawn.
fn set_texture(mesh: &mut Mesh, path: Option<&Value>) -> Result<Value, String> {
    let Some(path) = path.filter(|v| !matches!(v, Value::Null)) else {
        mesh.texture = None;
        return Ok(object([("texture", Value::Null)]));
    };
    let path = path.as_str().ok_or("path is a PNG or JPEG file, or null to clear it")?;
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let image = genos_load::decode_image(&bytes).map_err(|e| format!("{path} is not a PNG or JPEG: {e:?}"))?;
    let unmapped = mesh.model.faces.keys().filter(|f| !mesh.model.uvs.contains_key(f)).count();
    mesh.texture = Some(path.to_owned());
    Ok(object([
        ("texture", string(path.to_owned())),
        ("width", size(usize::try_from(image.width).unwrap_or(usize::MAX))),
        ("height", size(usize::try_from(image.height).unwrap_or(usize::MAX))),
        // A placed document draws the texture only when every face has UVs.
        ("unmapped_faces", size(unmapped)),
    ]))
}

/// `set_texture` with `part`: that part's faces (and its child parts')
/// draw this image, and the normal and ORM maps beside it.
fn set_part_texture(mesh: &mut Mesh, part: &str, path: Option<&Value>) -> Result<Value, String> {
    if !mesh.parts.contains_key(part) {
        return Err(format!("{part} is not a part"));
    }
    let Some(path) = path.filter(|v| !matches!(v, Value::Null)) else {
        mesh.part_textures.remove(part);
        return Ok(object([("part", string(part.to_owned())), ("texture", Value::Null)]));
    };
    let path = path.as_str().ok_or("path is a PNG or JPEG file, or null to clear it")?;
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let image = genos_load::decode_image(&bytes).map_err(|e| format!("{path} is not a PNG or JPEG: {e:?}"))?;
    mesh.part_textures.insert(part.to_owned(), path.to_owned());
    let faces = mesh.face_part_textures();
    let drawn: Vec<u64> = faces.iter().filter(|(_, p)| p.as_str() == path).map(|(f, _)| *f).collect();
    let unmapped = drawn.iter().filter(|f| !mesh.model.uvs.contains_key(f)).count();
    Ok(object([
        ("part", string(part.to_owned())),
        ("texture", string(path.to_owned())),
        ("width", size(usize::try_from(image.width).unwrap_or(usize::MAX))),
        ("height", size(usize::try_from(image.height).unwrap_or(usize::MAX))),
        ("faces", size(drawn.len())),
        // A face draws its part's texture only when every corner has a UV.
        ("unmapped_faces", size(unmapped)),
    ]))
}

fn describe(mesh: &Mesh) -> Value {
    let found = topology::check(&mesh.model);
    let failures: Vec<Value> = found.failures().into_iter().map(string).collect();
    object([
        ("vertices", size(found.vertices)),
        ("faces", size(found.faces)),
        ("triangles", size(found.triangles)),
        ("boundary_loops", size(found.boundary_loops)),
        ("failures", array(failures)),
        ("parts", size(mesh.parts.len())),
        ("texture", mesh.texture.clone().map_or(Value::Null, string)),
        ("part_textures", Value::Object(mesh.part_textures.iter().map(|(k, v)| (k.clone(), string(v.clone()))).collect())),
    ])
}

fn read(mesh: &Mesh) -> Value {
    let point = |p: &[f64; 3]| array(p.iter().map(|c| float(*c)).collect());
    let vertices = mesh
        .model
        .vertices
        .iter()
        .map(|(k, p)| (k.to_string(), point(p)))
        .collect();
    let faces = mesh
        .model
        .faces
        .iter()
        .map(|(k, c)| (k.to_string(), array(c.iter().map(|v| id(*v)).collect())))
        .collect();
    Value::Object(vec![
        ("vertices".into(), Value::Object(vertices)),
        ("faces".into(), Value::Object(faces)),
    ])
}

/// What an operation changed, with the topology check of the mesh it left.
fn checked(change: &Change, mesh: &Mesh) -> Value {
    let found = genos_meshcheck::topology::check(&mesh.model);
    let mut reply = changed(change);
    if let Value::Object(pairs) = &mut reply {
        let failures = found
            .failures()
            .iter()
            .map(|f| Value::String(f.clone()))
            .collect();
        pairs.push((
            "check".to_owned(),
            object([
                ("failures", array(failures)),
                ("boundary_edges", size(found.boundary_edges)),
                ("non_manifold_edges", size(found.non_manifold_edges.len())),
                ("degenerate_faces", size(found.degenerate_faces.len())),
                ("faces", size(found.faces)),
            ]),
        ));
    }
    reply
}

/// The most ids a change reply lists one by one. A longer list (a whole-mesh
/// subdivide, a duplicated sleeve) comes as runs, so a reply stays small.
pub const LISTED_IDS: usize = 64;

fn changed(change: &Change) -> Value {
    object([
        ("added_vertices", id_list(&change.added_vertices)),
        ("removed_vertices", id_list(&change.removed_vertices)),
        ("added_faces", id_list(&change.added_faces)),
        ("removed_faces", id_list(&change.removed_faces)),
    ])
}

/// Up to [`LISTED_IDS`] ids as a list; more as `{count, ranges}`, where
/// `ranges` holds each run of consecutive ids as `[first, last]`.
fn id_list(ids: &[u64]) -> Value {
    if ids.len() <= LISTED_IDS {
        return array(ids.iter().map(|v| id(*v)).collect());
    }
    let mut sorted = ids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut runs: Vec<(u64, u64)> = Vec::new();
    for value in sorted {
        match runs.last_mut() {
            Some((_, last)) if *last + 1 == value => *last = value,
            _ => runs.push((value, value)),
        }
    }
    object([
        ("count", size(ids.len())),
        (
            "ranges",
            array(runs.into_iter().map(|(first, last)| array(vec![id(first), id(last)])).collect()),
        ),
    ])
}

fn size(value: usize) -> Value {
    id(u64::try_from(value).unwrap_or(u64::MAX))
}

fn id(value: u64) -> Value {
    int(i64::try_from(value).unwrap_or(i64::MAX))
}

fn only(value: &Value, known: &[&str]) -> Result<(), String> {
    if let Value::Object(pairs) = value {
        if let Some((key, _)) = pairs.iter().find(|(key, _)| !known.contains(&key.as_str())) {
            return Err(format!("no field {key}; it takes {}", known.join(", ")));
        }
    }
    Ok(())
}

fn number(value: &Value, key: &str, default: f64) -> Result<f64, String> {
    match value.get(key) {
        None => Ok(default),
        Some(v) => v.as_f64().ok_or_else(|| format!("{key} is a number")),
    }
}

fn count(value: &Value, key: &str, default: u32) -> Result<u32, String> {
    match value.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| format!("{key} is a whole number")),
    }
}

fn ids(value: &Value, key: &str) -> Result<Vec<u64>, String> {
    let items = value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{key} is a list of ids"))?;
    items
        .iter()
        .map(|v| v.as_u64().ok_or_else(|| format!("{key} is a list of ids")))
        .collect()
}

fn edge_pairs(value: &Value, key: &str) -> Result<Vec<[u64; 2]>, String> {
    let list = value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{key} is a list of [vertex, vertex] pairs"))?;
    list.iter()
        .map(|pair| {
            match pair
                .as_array()
                .map(|p| p.iter().map(Value::as_i64).collect::<Vec<_>>())
                .as_deref()
            {
                Some([Some(a), Some(b)]) => Ok([
                    u64::try_from(*a).map_err(|_| "vertex ids are not negative")?,
                    u64::try_from(*b).map_err(|_| "vertex ids are not negative")?,
                ]),
                _ => Err(format!("{key} is a list of [vertex, vertex] pairs")),
            }
        })
        .collect()
}

/// A list of `[x, y, z]` points under `key`.
fn point_list(value: &Value, key: &str) -> Result<Vec<[f64; 3]>, String> {
    let list = value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{key} is a list of [x, y, z] points"))?;
    list.iter()
        .map(|p| match p.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
            Some(&[x, y, z]) => Ok([x, y, z]),
            _ => Err(format!("each {key} point is [x, y, z]")),
        })
        .collect()
}

fn vec3(value: &Value, key: &str, default: [f64; 3]) -> Result<[f64; 3], String> {
    let Some(items) = value.get(key) else {
        return Ok(default);
    };
    let list = items
        .as_array()
        .ok_or_else(|| format!("{key} is three numbers"))?;
    match list
        .iter()
        .map(Value::as_f64)
        .collect::<Option<Vec<f64>>>()
        .as_deref()
    {
        Some(&[x, y, z]) => Ok([x, y, z]),
        _ => Err(format!("{key} is three numbers")),
    }
}

fn penetration_json(p: &crate::layers::Penetration) -> Value {
    object([
        ("vertices", size(p.vertices.len())),
        ("max_depth", float((p.max_depth * 1e6).round() / 1e6)),
        (
            "sample",
            array(p.vertices.iter().take(16).map(|v| id(*v)).collect()),
        ),
        ("occluded_faces", size(p.occluded_faces.len())),
    ])
}

fn pair_json(r: &crate::layers::PairReport) -> Value {
    let mut pairs = vec![
        ("inner".to_owned(), string(&r.rest.inner)),
        ("outer".to_owned(), string(&r.rest.outer)),
        ("rest".to_owned(), penetration_json(&r.rest)),
        ("poses".to_owned(), size(r.poses)),
    ];
    if let Some((name, worst)) = &r.worst_pose {
        pairs.push(("worst_pose".to_owned(), string(name)));
        pairs.push(("worst".to_owned(), penetration_json(worst)));
    }
    if let Some((name, worst)) = &r.worst_clip_frame {
        pairs.push(("worst_clip_frame".to_owned(), string(name)));
        pairs.push(("worst_clip".to_owned(), penetration_json(worst)));
    }
    Value::Object(pairs)
}

/// One failing pair in a line: the pair, its rest count and its worst frame.
fn pair_summary_json(r: &crate::layers::PairReport) -> Value {
    let worst = r.worst_clip_frame.as_ref().or(r.worst_pose.as_ref());
    object([
        ("inner", string(&r.rest.inner)),
        ("outer", string(&r.rest.outer)),
        ("rest", size(r.rest.vertices.len())),
        ("worst_frame", worst.map_or(Value::Null, |(name, _)| string(name))),
        ("worst", worst.map_or(Value::Null, |(_, p)| object([("vertices", size(p.vertices.len())), ("max_depth", float((p.max_depth * 1e6).round() / 1e6))]))),
    ])
}

fn slots_json(mesh: &Mesh) -> Value {
    let mut slots: Vec<&crate::layers::Slot> = mesh.slots.values().collect();
    slots.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
    array(slots.into_iter().map(crate::layers::Slot::to_json).collect())
}

/// The scoring window from `window`, `rows` and `bands`.
fn window_of(command: &Value) -> Result<crate::reference::Window, String> {
    let mut window = crate::reference::Window::default();
    if let Some(items) = command.get("window").and_then(Value::as_array) {
        let n: Vec<f64> = items.iter().filter_map(Value::as_f64).collect();
        let [u0, v0, u1, v1] = n[..] else {
            return Err("window is [u0, v0, u1, v1] in figure heights".to_owned());
        };
        if u1 <= u0 || v1 <= v0 {
            return Err("window needs u1 > u0 and v1 > v0".to_owned());
        }
        window.rect = [u0, v0, u1, v1];
    }
    window.rows = usize::try_from(count(command, "rows", 256)?)
        .unwrap_or(256)
        .clamp(8, 2048);
    window.bands = usize::try_from(count(command, "bands", 16)?).unwrap_or(16);
    Ok(window)
}
