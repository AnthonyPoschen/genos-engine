//! Write a source asset to canonical files. The same asset encodes to the same bytes.

use genos_load::{hex, sha256, AlphaMode, ChannelPath, Interpolation, Sampler, Support};

use std::collections::BTreeSet;
use std::path::Path;

use crate::error::{bad, io_err, SourceError};
use crate::model::{
    prepared, SourceAsset, SourceChannel, SourceClip, SourceJoint, SourceMaterial, SourceMesh,
    SourcePrimitive, SourceRig, GSRC_VERSION, TEXT_VERTEX_MAX,
};
use crate::text::{format_f32, format_f32s, join_line, quote};

type Files = Vec<(String, Vec<u8>)>;

const GBUF_MAGIC: &[u8; 4] = b"GBUF";
const GBUF_VERSION: u32 = 1;
const GBUF_NORMAL: u32 = 1;
const GBUF_TANGENT: u32 = 2;
const GBUF_SKIN: u32 = 4;

/// Every file of `asset`, `asset.gsrc` first, paths using `/`.
///
/// # Errors
///
/// The asset failed validation, or a length does not fit in `u32`.
pub fn encode_files(asset: &SourceAsset) -> Result<Files, SourceError> {
    let asset = prepared(asset)?;
    let mut files: Files = Vec::new();

    for mesh in &asset.meshes {
        let (text, blobs) = encode_mesh(mesh)?;
        files.extend(blobs);
        files.push((format!("meshes/{}.gmesh", mesh.id), text.into_bytes()));
        if let Some(weights) = encode_weights(mesh)? {
            files.push((format!("weights/{}.gwgt", mesh.id), weights.into_bytes()));
        }
    }
    for material in &asset.materials {
        let text = encode_material(material);
        files.push((format!("materials/{}.gpbr", material.id), text.into_bytes()));
    }
    for texture in &asset.textures {
        files.push((
            format!("textures/{}.rgba", texture.id),
            texture.rgba.clone(),
        ));
    }
    for rig in &asset.rigs {
        files.push((
            format!("rigs/{}.grig", rig.id),
            encode_rig(rig).into_bytes(),
        ));
    }
    for clip in &asset.clips {
        files.push((
            format!("clips/{}.gclip", clip.id),
            encode_clip(clip).into_bytes(),
        ));
    }
    for (index, kept) in asset.kept.iter().enumerate() {
        let bytes = kept.json.as_bytes().to_vec();
        let number = u32::try_from(index).map_err(|_| bad("kept"))?;
        files.push((format!("kept/k{number}.json"), bytes));
    }

    let manifest = encode_manifest(&asset, &files)?;
    files.insert(0, ("asset.gsrc".to_owned(), manifest.into_bytes()));
    Ok(files)
}

fn encode_manifest(asset: &SourceAsset, files: &Files) -> Result<String, SourceError> {
    let mut text = String::new();
    text.push_str(&join_line(&["gsrc", &GSRC_VERSION.to_string()]));
    text.push_str(&join_line(&["name", &quote(&asset.name)]));
    for (path, bytes) in files {
        let hash = hex(&sha256(bytes));
        if path.starts_with("buffers/") {
            text.push_str(&join_line(&["buffer", path, &hash]));
        }
    }
    for mesh in &asset.meshes {
        let path = format!("meshes/{}.gmesh", mesh.id);
        text.push_str(&file_line("mesh", &mesh.id, &path, files)?);
        let weights = format!("weights/{}.gwgt", mesh.id);
        if files.iter().any(|(have, _)| have == &weights) {
            text.push_str(&file_line("weights", &mesh.id, &weights, files)?);
        }
    }
    for material in &asset.materials {
        let path = format!("materials/{}.gpbr", material.id);
        text.push_str(&file_line("material", &material.id, &path, files)?);
    }
    for texture in &asset.textures {
        let path = format!("textures/{}.rgba", texture.id);
        text.push_str(&join_line(&[
            "texture",
            &texture.id,
            &texture.width.to_string(),
            &texture.height.to_string(),
            &path,
            &hex(&sha256(&texture.rgba)),
        ]));
    }
    for rig in &asset.rigs {
        let path = format!("rigs/{}.grig", rig.id);
        text.push_str(&file_line("rig", &rig.id, &path, files)?);
    }
    for clip in &asset.clips {
        let path = format!("clips/{}.gclip", clip.id);
        text.push_str(&file_line("clip", &clip.id, &path, files)?);
    }
    for (index, kept) in asset.kept.iter().enumerate() {
        let number = u32::try_from(index).map_err(|_| bad("kept"))?;
        let path = format!("kept/k{number}.json");
        text.push_str(&file_line_quoted("kept", &kept.path, &path, files)?);
    }
    for instance in &asset.instances {
        let mut words = vec!["instance".to_owned(), instance.mesh.clone()];
        if let Some(rig) = &instance.rig {
            words.push("rig".to_owned());
            words.push(rig.clone());
        }
        if let Some(node) = &instance.node {
            words.push("node".to_owned());
            words.push(quote(node));
        }
        text.push_str(&join_line(&words));
        text.push_str(&join_line(&[
            "transform".to_owned(),
            format_f32s(&instance.transform),
        ]));
    }
    for note in &asset.notes {
        let support = match note.support {
            Support::Used => "used",
            Support::LoadedUnsupported => "loaded-unsupported",
        };
        text.push_str(&join_line(&[
            "note",
            support,
            &quote(&note.path),
            &quote(&note.feature),
        ]));
    }
    for note in &asset.skin_notes {
        text.push_str(&join_line(&["skin-note", &quote(note)]));
    }
    Ok(text)
}

fn file_line(kind: &str, id: &str, path: &str, files: &Files) -> Result<String, SourceError> {
    let bytes = files
        .iter()
        .find(|(have, _)| have == path)
        .map(|(_, bytes)| bytes.as_slice())
        .ok_or_else(|| bad(format!("missing {path}")))?;
    Ok(join_line(&[kind, id, path, &hex(&sha256(bytes))]))
}

fn file_line_quoted(
    kind: &str,
    label: &str,
    path: &str,
    files: &Files,
) -> Result<String, SourceError> {
    let bytes = files
        .iter()
        .find(|(have, _)| have == path)
        .map(|(_, bytes)| bytes.as_slice())
        .ok_or_else(|| bad(format!("missing {path}")))?;
    Ok(join_line(&[
        kind,
        &quote(label),
        path,
        &hex(&sha256(bytes)),
    ]))
}

fn encode_mesh(mesh: &SourceMesh) -> Result<(String, Files), SourceError> {
    let mut text = String::new();
    text.push_str(&join_line(&["gmesh", "1"]));
    if let Some(name) = &mesh.name {
        text.push_str(&join_line(&["name", &quote(name)]));
    }
    let mut blobs = Vec::new();
    for primitive in &mesh.primitives {
        text.push_str(&join_line(&["primitive", &primitive.id]));
        match &primitive.material {
            Some(material) => text.push_str(&join_line(&["material", material])),
            None => text.push_str(&join_line(&["material", "none"])),
        }
        if primitive.positions.len() > TEXT_VERTEX_MAX {
            let bytes = encode_gbuf(primitive)?;
            let path = format!("buffers/{}_{}.gbuf", mesh.id, primitive.id);
            text.push_str(&join_line(&["buffer", &path]));
            blobs.push((path, bytes));
        } else {
            text.push_str(&encode_attrs(primitive));
            for vertex in 0..primitive.positions.len() {
                text.push_str(&join_line(&["v", &vertex_fields(primitive, vertex)]));
            }
            for triangle in primitive.indices.as_chunks::<3>().0 {
                let [a, b, c] = triangle;
                text.push_str(&join_line(&[
                    "tri",
                    &a.to_string(),
                    &b.to_string(),
                    &c.to_string(),
                ]));
            }
        }
    }
    Ok((text, blobs))
}

fn encode_attrs(primitive: &SourcePrimitive) -> String {
    let mut words = vec!["attrs".to_owned(), "position".to_owned()];
    if !primitive.normals.is_empty() {
        words.push("normal".to_owned());
    }
    for (index, set) in primitive.uvs.iter().enumerate() {
        if !set.is_empty() {
            words.push(format!("uv{index}"));
        }
    }
    if !primitive.tangents.is_empty() {
        words.push("tangent".to_owned());
    }
    join_line(&words)
}

fn vertex_fields(primitive: &SourcePrimitive, vertex: usize) -> String {
    let mut values = Vec::new();
    values.extend(primitive.positions[vertex]);
    if !primitive.normals.is_empty() {
        values.extend(primitive.normals[vertex]);
    }
    for set in &primitive.uvs {
        if !set.is_empty() {
            values.extend(set[vertex]);
        }
    }
    if !primitive.tangents.is_empty() {
        values.extend(primitive.tangents[vertex]);
    }
    format_f32s(&values)
}

fn encode_weights(mesh: &SourceMesh) -> Result<Option<String>, SourceError> {
    let skinned = mesh.primitives.iter().any(|primitive| {
        primitive.positions.len() <= TEXT_VERTEX_MAX && !primitive.joints.is_empty()
    });
    if !skinned {
        return Ok(None);
    }
    let mut text = join_line(&["gwgt", "1"]);
    for primitive in &mesh.primitives {
        if primitive.positions.len() > TEXT_VERTEX_MAX || primitive.joints.is_empty() {
            continue;
        }
        text.push_str(&join_line(&["primitive", &primitive.id]));
        for (index, (joints, weights)) in
            primitive.joints.iter().zip(&primitive.weights).enumerate()
        {
            let at = u32::try_from(index).map_err(|_| bad("vertex"))?;
            let mut words = vec!["v".to_owned(), at.to_string()];
            for joint in joints {
                words.push(joint.to_string());
            }
            for weight in weights {
                words.push(format_f32(*weight));
            }
            text.push_str(&join_line(&words));
        }
    }
    Ok(Some(text))
}

fn encode_gbuf(primitive: &SourcePrimitive) -> Result<Vec<u8>, SourceError> {
    let mut flags = 0u32;
    if !primitive.normals.is_empty() {
        flags |= GBUF_NORMAL;
    }
    if !primitive.tangents.is_empty() {
        flags |= GBUF_TANGENT;
    }
    if !primitive.joints.is_empty() {
        flags |= GBUF_SKIN;
    }
    let mut uv_mask = 0u32;
    for (index, set) in primitive.uvs.iter().enumerate() {
        if !set.is_empty() {
            let bit = u32::try_from(index).map_err(|_| bad("uv sets"))?;
            uv_mask |= 1u32 << bit;
        }
    }
    let vertices = u32::try_from(primitive.positions.len()).map_err(|_| bad("vertices"))?;
    let indices = u32::try_from(primitive.indices.len()).map_err(|_| bad("indices"))?;
    let mut out = Vec::new();
    out.extend_from_slice(GBUF_MAGIC);
    push_u32(&mut out, GBUF_VERSION);
    push_u32(&mut out, flags);
    push_u32(&mut out, uv_mask);
    push_u32(&mut out, vertices);
    push_u32(&mut out, indices);
    for vertex in 0..primitive.positions.len() {
        for value in primitive.positions[vertex] {
            push_f32(&mut out, value);
        }
        if flags & GBUF_NORMAL != 0 {
            for value in primitive.normals[vertex] {
                push_f32(&mut out, value);
            }
        }
        for set in &primitive.uvs {
            if !set.is_empty() {
                for value in set[vertex] {
                    push_f32(&mut out, value);
                }
            }
        }
        if flags & GBUF_TANGENT != 0 {
            for value in primitive.tangents[vertex] {
                push_f32(&mut out, value);
            }
        }
        if flags & GBUF_SKIN != 0 {
            for joint in primitive.joints[vertex] {
                out.extend_from_slice(&joint.to_le_bytes());
            }
            for weight in primitive.weights[vertex] {
                push_f32(&mut out, weight);
            }
        }
    }
    for index in &primitive.indices {
        push_u32(&mut out, *index);
    }
    Ok(out)
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_le_bytes());
}

/// Every material names base colour, normal, ORM (or the split maps), and emissive.
/// A missing map is the factor default, not an invented image.
fn pbr_defaults(material: &SourceMaterial) -> Vec<crate::model::SlotRef> {
    use crate::model::{MapSlot, SlotRef};
    let mut slots = material.slots.clone();
    let factor = |kind: MapSlot| SlotRef {
        slot: kind,
        texture: None,
        set: 0,
        scale: 1.0,
        sampler: Sampler::default(),
    };
    let missing = |slots: &[SlotRef], kind: MapSlot| !slots.iter().any(|slot| slot.slot == kind);
    if missing(&slots, MapSlot::Albedo) {
        slots.push(factor(MapSlot::Albedo));
    }
    if missing(&slots, MapSlot::Normal) {
        slots.push(factor(MapSlot::Normal));
    }
    let orm = !missing(&slots, MapSlot::Orm)
        || !missing(&slots, MapSlot::MetallicRoughness)
        || !missing(&slots, MapSlot::Occlusion);
    if !orm {
        slots.push(factor(MapSlot::Orm));
    }
    if missing(&slots, MapSlot::Emissive) {
        slots.push(factor(MapSlot::Emissive));
    }
    slots.sort_by_key(|slot| slot.slot.order());
    slots
}

fn encode_material(material: &SourceMaterial) -> String {
    let mut text = join_line(&["gpbr", "1"]);
    if let Some(name) = &material.name {
        text.push_str(&join_line(&["name", &quote(name)]));
    }
    text.push_str(&join_line(&["albedo", &format_f32s(&material.albedo)]));
    text.push_str(&join_line(&["metallic", &format_f32(material.metallic)]));
    text.push_str(&join_line(&["roughness", &format_f32(material.roughness)]));
    text.push_str(&join_line(&["emissive", &format_f32s(&material.emissive)]));
    text.push_str(&join_line(&[
        "emissive_strength",
        &format_f32(material.emissive_strength),
    ]));
    text.push_str(&match material.alpha {
        AlphaMode::Opaque => join_line(&["alpha", "opaque"]),
        AlphaMode::Mask(cutoff) => join_line(&["alpha", "mask", &format_f32(cutoff)]),
        AlphaMode::Blend => join_line(&["alpha", "blend"]),
    });
    text.push_str(&join_line(&[
        "double_sided",
        if material.double_sided {
            "true"
        } else {
            "false"
        },
    ]));
    for slot in &pbr_defaults(material) {
        match &slot.texture {
            None => text.push_str(&join_line(&["slot", slot.slot.name(), "factor"])),
            Some(texture) => text.push_str(&join_line(&[
                "slot",
                slot.slot.name(),
                texture,
                &slot.set.to_string(),
                &format_f32(slot.scale),
            ])),
        }
        if slot.sampler != Sampler::default() {
            text.push_str(&join_line(&[
                "sampler",
                slot.slot.name(),
                &slot.sampler.mag_filter.to_string(),
                &slot.sampler.min_filter.to_string(),
                &slot.sampler.wrap_s.to_string(),
                &slot.sampler.wrap_t.to_string(),
            ]));
        }
    }
    text
}

fn encode_rig(rig: &SourceRig) -> String {
    let mut text = join_line(&["grig", "1"]);
    if let Some(name) = &rig.name {
        text.push_str(&join_line(&["name", &quote(name)]));
    }
    for (index, joint) in rig.joints.iter().enumerate() {
        text.push_str(&encode_joint(index, joint));
    }
    for note in &rig.notes {
        text.push_str(&join_line(&["note", &quote(note)]));
    }
    text
}

fn encode_joint(index: usize, joint: &SourceJoint) -> String {
    let mut text = join_line(&[
        "joint",
        &index.to_string(),
        &quote(&joint.name),
        &joint.parent.to_string(),
        &joint.node.to_string(),
    ]);
    text.push_str(&join_line(&["t", &format_f32s(&joint.translation)]));
    text.push_str(&join_line(&["r", &format_f32s(&joint.rotation)]));
    text.push_str(&join_line(&["s", &format_f32s(&joint.scale)]));
    text.push_str(&join_line(&["bind", &format_f32s(&joint.inverse_bind)]));
    text.push_str(&join_line(&["ancestor", &format_f32s(&joint.ancestor)]));
    text
}

fn encode_clip(clip: &SourceClip) -> String {
    let mut text = join_line(&["gclip", "1"]);
    text.push_str(&join_line(&["name", &quote(&clip.name)]));
    text.push_str(&join_line(&["rig", &clip.rig]));
    text.push_str(&join_line(&["duration", &format_f32(clip.duration)]));
    text.push_str(&join_line(&["animation", &clip.animation.to_string()]));
    for channel in &clip.channels {
        text.push_str(&encode_channel(channel));
    }
    text
}

fn encode_channel(channel: &SourceChannel) -> String {
    let path = match channel.path {
        ChannelPath::Translation => "translation",
        ChannelPath::Rotation => "rotation",
        ChannelPath::Scale => "scale",
    };
    let interpolation = match channel.interpolation {
        Interpolation::Linear => "linear",
        Interpolation::Step => "step",
    };
    let mut text = join_line(&["channel", &channel.joint.to_string(), path, interpolation]);
    let stride = channel.path.stride();
    for (index, time) in channel.times.iter().enumerate() {
        let start = index * stride;
        let values = &channel.values[start..start + stride];
        let mut words = vec!["k".to_owned(), format_f32(*time)];
        for value in values {
            words.push(format_f32(*value));
        }
        text.push_str(&join_line(&words));
    }
    text
}

/// Write `asset` into `dir`, replacing the files this format owns.
///
/// # Errors
///
/// [`encode_files`] failed, or a directory could not be created or written.
pub fn write_dir(dir: &Path, asset: &SourceAsset) -> Result<(), SourceError> {
    let files = encode_files(asset)?;
    std::fs::create_dir_all(dir).map_err(|err| io_err(dir.display(), err))?;
    let mut keep = BTreeSet::new();
    for (rel, bytes) in &files {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| io_err(parent.display(), err))?;
        }
        std::fs::write(&path, bytes).map_err(|err| io_err(rel, err))?;
        keep.insert(rel.clone());
    }
    for folder in [
        "meshes",
        "materials",
        "textures",
        "rigs",
        "clips",
        "weights",
        "buffers",
        "kept",
    ] {
        let root = dir.join(folder);
        if !root.is_dir() {
            continue;
        }
        let entries = std::fs::read_dir(&root).map_err(|err| io_err(folder, err))?;
        for entry in entries {
            let entry = entry.map_err(|err| io_err(folder, err))?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                return Err(bad("file name"));
            };
            let rel = format!("{folder}/{name}");
            if !keep.contains(&rel) && entry.path().is_file() {
                std::fs::remove_file(entry.path()).map_err(|err| io_err(&rel, err))?;
            }
        }
    }
    Ok(())
}
