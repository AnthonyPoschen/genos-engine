//! Checks over a mesh asset. Each finding has a code, the path to the thing
//! that is wrong and a sentence, so an agent can turn it into an edit.

use std::collections::{BTreeMap, BTreeSet};

use genos_json::{array, object, string, Value};

use crate::model::{Attach, Form, GeometryMode, Layer, MeshAsset};

/// What the host says exists. A `None` list is unknown: the checks that need
/// it are reported as not checked.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub meshes: Option<BTreeSet<String>>,
    pub materials: Option<BTreeSet<String>>,
    pub textures: Option<BTreeSet<String>>,
    pub clips: Option<BTreeSet<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub code: &'static str,
    pub path: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub findings: Vec<Finding>,
    /// Checks that needed the host to say what exists, and it did not.
    pub not_checked: Vec<&'static str>,
}

impl Report {
    fn add(&mut self, code: &'static str, path: String, message: String) {
        self.findings.push(Finding { code, path, message });
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        let findings = self.findings.iter().map(|f| object([("code", string(f.code)), ("path", string(f.path.clone())), ("message", string(f.message.clone()))]));
        object([("findings", array(findings.collect())), ("not_checked", array(self.not_checked.iter().map(|c| string(*c)).collect()))])
    }
}

/// Run every check.
#[must_use]
pub fn check(asset: &MeshAsset, known: &Known) -> Report {
    let mut report = Report::default();
    levels(asset, &mut report);
    slots(asset, &mut report);
    rig(asset, &mut report);
    collision(asset, &mut report);
    assembly(asset, &mut report);
    clips(asset, &mut report);
    references(asset, known, &mut report);
    report
}

fn levels(asset: &MeshAsset, report: &mut Report) {
    if asset.parts.is_empty() {
        report.add("no_parts", "parts".into(), "the asset has no parts, so nothing draws".into());
    }
    let mut sorted: Vec<_> = asset.lods.iter().collect();
    sorted.sort_by_key(|l| l.level);
    let require_base = match asset.geometry_mode {
        GeometryMode::Discrete => true,
        GeometryMode::Virtual => !sorted.is_empty(),
    };
    if require_base && sorted.first().map(|l| l.level) != Some(0) {
        report.add("lod_missing_base", "lods".into(), "there is no level 0, the full mesh".into());
    }
    let parts: BTreeSet<&str> = asset.parts.iter().map(|p| p.name.as_str()).collect();
    for (i, lod) in sorted.iter().enumerate() {
        let path = format!("lods/{}", lod.level);
        if !(lod.keeps > 0.0 && lod.keeps <= 1.0) {
            report.add("lod_keeps_range", path.clone(), format!("level {} keeps {} of the triangles; it keeps above 0 and at most 1", lod.level, lod.keeps));
        }
        if lod.level == 0 && (lod.keeps - 1.0).abs() > 1e-9 {
            report.add("lod_base_not_full", path.clone(), "level 0 is the full mesh and keeps 1".into());
        }
        for part in lod.meshes.keys().filter(|p| !parts.contains(p.as_str())) {
            report.add("lod_part_unknown", format!("{path}/meshes/{part}"), format!("level {} has a mesh for part {part}, which the asset does not have", lod.level));
        }
        let Some(previous) = i.checked_sub(1).and_then(|j| sorted.get(j)) else { continue };
        if lod.level != previous.level + 1 {
            report.add("lod_gap", path.clone(), format!("level {} follows level {}; the levels run without a gap", lod.level, previous.level));
        }
        if lod.keeps >= previous.keeps {
            report.add("lod_keeps_not_falling", path.clone(), format!("level {} keeps {}, no fewer than level {} ({})", lod.level, lod.keeps, previous.level, previous.keeps));
        }
        if lod.distance <= previous.distance {
            report.add("lod_distance_not_rising", path, format!("level {} takes over at {} m, no farther than level {} ({} m)", lod.level, lod.distance, previous.level, previous.distance));
        }
    }
}

fn slots(asset: &MeshAsset, report: &mut Report) {
    for slot in &asset.slots {
        if slot.material.is_none() && slot.maps.is_empty() {
            report.add("slot_empty", format!("slots/{}", slot.name), format!("slot {} has no material and no texture map", slot.name));
        }
    }
    let names: BTreeSet<&str> = asset.slots.iter().map(|s| s.name.as_str()).collect();
    for part in asset.parts.iter().filter(|p| !names.contains(p.slot.as_str())) {
        report.add("part_slot_unknown", format!("parts/{}", part.name), format!("part {} uses slot {}, which the asset does not have", part.name, part.slot));
    }
    let used: BTreeSet<&str> = asset.parts.iter().map(|p| p.slot.as_str()).collect();
    for slot in asset.slots.iter().filter(|s| !used.contains(s.name.as_str())) {
        report.add("slot_unused", format!("slots/{}", slot.name), format!("no part uses slot {}", slot.name));
    }
}

fn rig(asset: &MeshAsset, report: &mut Report) {
    let mut parent_of: BTreeMap<&str, Option<&str>> = BTreeMap::new();
    for bone in &asset.rig {
        if parent_of.insert(bone.name.as_str(), bone.parent.as_deref()).is_some() {
            report.add("bone_duplicate", format!("rig/{}", bone.name), format!("the rig has two bones named {}", bone.name));
        }
    }
    for bone in &asset.rig {
        if let Some(parent) = bone.parent.as_deref().filter(|p| !parent_of.contains_key(p)) {
            report.add("bone_parent_missing", format!("rig/{}", bone.name), format!("bone {} has parent {parent}, which is not in the rig", bone.name));
        }
    }
    let mut reported: BTreeSet<&str> = BTreeSet::new();
    for bone in &asset.rig {
        let mut seen = BTreeSet::new();
        let mut at = Some(bone.name.as_str());
        while let Some(name) = at {
            if !seen.insert(name) {
                let members = cycle_from(name, &parent_of);
                if members.iter().all(|m| reported.insert(m)) {
                    let first = members.iter().min().copied().unwrap_or(name);
                    report.add("bone_cycle", format!("rig/{first}"), format!("bones {} are each other's ancestors", members.join(", ")));
                }
                break;
            }
            at = parent_of.get(name).copied().flatten();
        }
    }
}

/// The bones on the cycle that `start` is on, in walk order.
fn cycle_from<'a>(start: &'a str, parent_of: &BTreeMap<&'a str, Option<&'a str>>) -> Vec<&'a str> {
    let mut members = vec![start];
    let mut at = parent_of.get(start).copied().flatten();
    while let Some(name) = at.filter(|n| *n != start) {
        members.push(name);
        at = parent_of.get(name).copied().flatten();
    }
    members
}

fn collision(asset: &MeshAsset, report: &mut Report) {
    let bones: BTreeSet<&str> = asset.rig.iter().map(|b| b.name.as_str()).collect();
    let parts: BTreeSet<&str> = asset.parts.iter().map(|p| p.name.as_str()).collect();
    for shape in &asset.collision {
        let path = format!("collision/{}", shape.name);
        if let Attach::Bone(bone) = &shape.attach {
            if !bones.contains(bone.as_str()) {
                report.add("shape_bone_missing", path.clone(), format!("shape {} is attached to bone {bone}, which is not in the rig", shape.name));
            }
        }
        let sized = match &shape.form {
            Form::Box { half } => half.iter().all(|h| *h > 0.0),
            Form::Sphere { radius } => *radius > 0.0,
            Form::Capsule { radius, half_height } => *radius > 0.0 && *half_height > 0.0,
            Form::Hull { points } => {
                if points.len() < 4 {
                    report.add("hull_points", path.clone(), format!("hull {} has {} points; a solid needs at least 4", shape.name, points.len()));
                }
                true
            }
            Form::Part { part } => {
                if !parts.contains(part.as_str()) {
                    report.add("shape_part_unknown", path.clone(), format!("shape {} uses the mesh of part {part}, which the asset does not have", shape.name));
                }
                true
            }
        };
        if !sized {
            report.add("shape_size", path.clone(), format!("shape {} has a size that is not above zero", shape.name));
        }
        if shape.layer == Layer::Trigger && shape.senses.is_empty() {
            report.add("trigger_senses_nothing", path, format!("trigger {} lists no tag that may set it off", shape.name));
        }
    }
    if asset.geometry_mode == GeometryMode::Virtual {
        for shape in &asset.collision {
            if !is_simple_form(&shape.form) {
                report.add(
                    "virtual_collision_raw_mesh",
                    format!("collision/{}", shape.name),
                    format!("virtual-geometry shape {} uses raw render part mesh; use a simple collision shape", shape.name),
                );
            }
        }
        if !asset.collision.iter().any(|s| is_simple_form(&s.form)) {
            report.add(
                "virtual_collision_missing",
                "collision".into(),
                "virtual-geometry assets require at least one simple collision shape (box, sphere, capsule or hull)".into(),
            );
        }
    }
}

fn is_simple_form(form: &Form) -> bool {
    match form {
        Form::Box { .. } | Form::Sphere { .. } | Form::Capsule { .. } | Form::Hull { .. } => true,
        Form::Part { .. } => false,
    }
}

fn assembly(asset: &MeshAsset, report: &mut Report) {
    let parts: BTreeSet<&str> = asset.parts.iter().map(|p| p.name.as_str()).collect();
    let bones: BTreeSet<&str> = asset.rig.iter().map(|b| b.name.as_str()).collect();
    for (index, item) in asset.assembly.iter().enumerate() {
        let path = if item.name.is_empty() {
            report.add("assembly_name_empty", format!("assembly/{index}"), "assembly part has an empty name".into());
            format!("assembly/{index}")
        } else {
            format!("assembly/{}", item.name)
        };
        let finite = item.position.iter().all(|v| v.is_finite())
            && item.rotation.iter().all(|v| v.is_finite())
            && item.scale.iter().all(|v| v.is_finite());
        if finite {
            if item.scale.contains(&0.0) {
                report.add("assembly_scale_zero", path.clone(), format!("assembly part {} has a zero scale component", item.name));
            }
            let rot_len_sq: f32 = item.rotation.iter().map(|v| v * v).sum();
            if rot_len_sq <= 1e-12 {
                report.add("assembly_rotation_zero", path.clone(), format!("assembly part {} has a zero-length rotation quaternion", item.name));
            }
        } else {
            report.add("assembly_transform_non_finite", path.clone(), format!("assembly part {} has a non-finite transform", item.name));
        }
        if !parts.contains(item.part.as_str()) {
            report.add(
                "assembly_part_unknown",
                path.clone(),
                format!("assembly part {} references part {}, which the asset does not have", item.name, item.part),
            );
        }
        if let Some(bone) = item.bone.as_deref().filter(|b| !bones.contains(b)) {
            report.add(
                "assembly_bone_missing",
                path,
                format!("assembly part {} is attached to bone {bone}, which is not in the rig", item.name),
            );
        }
    }
}

fn clips(asset: &MeshAsset, report: &mut Report) {
    let bones: BTreeSet<&str> = asset.rig.iter().map(|b| b.name.as_str()).collect();
    for clip in &asset.clips {
        let path = format!("clips/{}", clip.name);
        if asset.rig.is_empty() {
            report.add("clip_no_rig", path.clone(), format!("clip {} needs a rig and the asset has none", clip.name));
        } else {
            for bone in clip.bones.iter().filter(|b| !bones.contains(b.as_str())) {
                report.add("clip_bone_missing", path.clone(), format!("clip {} keys bone {bone}, which is not in the rig", clip.name));
            }
        }
        let lasts = clip.duration > 0.0;
        if !lasts {
            report.add("clip_duration", path, format!("clip {} lasts {} s; it lasts above zero", clip.name, clip.duration));
        }
    }
}

/// The checks that need the host to say what exists.
fn references(asset: &MeshAsset, known: &Known, report: &mut Report) {
    let mut meshes: Vec<(String, String)> = asset.parts.iter().map(|p| (format!("parts/{}", p.name), p.mesh.clone())).collect();
    for lod in &asset.lods {
        meshes.extend(lod.meshes.iter().map(|(part, mesh)| (format!("lods/{}/meshes/{part}", lod.level), mesh.clone())));
    }
    let materials: Vec<(String, String)> = asset.slots.iter().filter_map(|s| s.material.as_ref().map(|m| (format!("slots/{}", s.name), m.clone()))).collect();
    let textures: Vec<(String, String)> = asset.slots.iter().flat_map(|s| s.maps.iter().map(move |(k, t)| (format!("slots/{}/maps/{}", s.name, k.name()), t.clone()))).collect();
    let clips: Vec<(String, String)> = asset.clips.iter().map(|c| (format!("clips/{}", c.name), c.source.clone())).collect();
    exist("mesh_unknown", "meshes", known.meshes.as_ref(), &meshes, report);
    exist("material_unknown", "materials", known.materials.as_ref(), &materials, report);
    exist("texture_unknown", "textures", known.textures.as_ref(), &textures, report);
    exist("clip_unknown", "clips", known.clips.as_ref(), &clips, report);
}

/// Each `(path, id)` must be in `known`; with no list the check is not done, and says so.
fn exist(code: &'static str, what: &'static str, known: Option<&BTreeSet<String>>, wanted: &[(String, String)], report: &mut Report) {
    if wanted.is_empty() {
        return;
    }
    let Some(known) = known else {
        report.not_checked.push(what);
        return;
    };
    for (path, id) in wanted.iter().filter(|(_, id)| !known.contains(id)) {
        report.add(code, path.clone(), format!("{id} is not in the {what} the host knows"));
    }
}
