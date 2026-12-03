//! Read a source directory back into a [`SourceAsset`](crate::SourceAsset).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use genos_load::{hex, sha256, AlphaMode, ChannelPath, Interpolation, Sampler, Support};

use crate::error::{bad, io_err, SourceError};
use crate::model::{
    validate, KeptJson, MapSlot, SlotRef, SourceAsset, SourceChannel, SourceClip, SourceInstance,
    SourceJoint, SourceMaterial, SourceMesh, SourceNote, SourcePrimitive, SourceRig, SourceTexture,
    GSRC_VERSION,
};
use crate::text::{
    is_hash, logical_lines, parse_f32, parse_f32s, parse_i32, parse_u32, parse_usize, relative_path,
};

const GBUF_MAGIC: &[u8; 4] = b"GBUF";
const GBUF_VERSION: u32 = 1;
const GBUF_NORMAL: u32 = 1;
const GBUF_TANGENT: u32 = 2;
const GBUF_SKIN: u32 = 4;

struct Listed {
    path: String,
    bytes: Vec<u8>,
}

/// Load `dir/asset.gsrc` and every file it names.
///
/// # Errors
///
/// A missing file, a hash mismatch, a bad record, or a document that fails [`validate`].
pub fn read_dir(dir: &Path) -> Result<SourceAsset, SourceError> {
    let manifest_path = dir.join("asset.gsrc");
    let manifest = read_to_string(&manifest_path)?;
    let lines = logical_lines(&manifest)?;
    let mut cursor = lines.into_iter();
    let header = cursor.next().ok_or_else(|| bad("empty manifest"))?;
    if header.first().map(String::as_str) != Some("gsrc")
        || header.get(1).map(String::as_str) != Some("1")
        || header.len() != 2
    {
        return Err(bad("gsrc header"));
    }
    if GSRC_VERSION != 1 {
        return Err(bad("version"));
    }
    let name_line = cursor.next().ok_or_else(|| bad("name"))?;
    if name_line.first().map(String::as_str) != Some("name") || name_line.len() != 2 {
        return Err(bad("name"));
    }
    let mut asset = SourceAsset {
        name: name_line[1].clone(),
        ..SourceAsset::default()
    };
    let mut files: BTreeMap<String, Listed> = BTreeMap::new();
    let mut pending_instance: Option<SourceInstance> = None;
    for line in cursor {
        let kind = line
            .first()
            .map(String::as_str)
            .ok_or_else(|| bad("line"))?;
        if let Some(instance) = pending_instance.take() {
            if kind != "transform" {
                return Err(bad("transform"));
            }
            asset.instances.push(finish_instance(instance, &line)?);
            continue;
        }
        match kind {
            "buffer" | "mesh" | "weights" | "material" | "texture" | "rig" | "clip" | "kept" => {
                let listed = load_listed(dir, &line)?;
                if files.contains_key(&listed.path) {
                    return Err(bad(format!("duplicate {}", listed.path)));
                }
                apply_record(&mut asset, &line, &listed, &files)?;
                files.insert(listed.path.clone(), listed);
            }
            "instance" => pending_instance = Some(start_instance(&line)?),
            "note" => asset.notes.push(parse_note(&line)?),
            "skin-note" => {
                if line.len() != 2 {
                    return Err(bad("skin-note"));
                }
                asset.skin_notes.push(line[1].clone());
            }
            "transform" => return Err(bad("transform")),
            other => return Err(bad(format!("manifest {other}"))),
        }
    }
    if pending_instance.is_some() {
        return Err(bad("transform"));
    }
    validate(&asset)?;
    Ok(asset)
}

fn apply_record(
    asset: &mut SourceAsset,
    line: &[String],
    listed: &Listed,
    files: &BTreeMap<String, Listed>,
) -> Result<(), SourceError> {
    match line.first().map(String::as_str) {
        Some("buffer") => Ok(()),
        Some("mesh") => {
            let id = word(line, 1)?;
            asset.meshes.push(decode_mesh(id, &listed.bytes, files)?);
            Ok(())
        }
        Some("weights") => {
            let id = word(line, 1)?;
            let mesh = asset
                .meshes
                .iter_mut()
                .find(|mesh| mesh.id == id)
                .ok_or_else(|| bad("weights mesh"))?;
            decode_weights(mesh, &listed.bytes)?;
            Ok(())
        }
        Some("material") => {
            asset
                .materials
                .push(decode_material(word(line, 1)?, &listed.bytes)?);
            Ok(())
        }
        Some("texture") => {
            if line.len() != 6 {
                return Err(bad("texture"));
            }
            let width = parse_u32(&line[2])?;
            let height = parse_u32(&line[3])?;
            asset.textures.push(SourceTexture {
                id: line[1].clone(),
                width,
                height,
                rgba: listed.bytes.clone(),
            });
            Ok(())
        }
        Some("rig") => {
            asset.rigs.push(decode_rig(word(line, 1)?, &listed.bytes)?);
            Ok(())
        }
        Some("clip") => {
            asset
                .clips
                .push(decode_clip(word(line, 1)?, &listed.bytes)?);
            Ok(())
        }
        Some("kept") => {
            if line.len() != 4 {
                return Err(bad("kept"));
            }
            let json = String::from_utf8(listed.bytes.clone()).map_err(|_| bad("kept utf-8"))?;
            asset.kept.push(KeptJson {
                path: line[1].clone(),
                json,
            });
            Ok(())
        }
        _ => Err(bad("record")),
    }
}

fn load_listed(dir: &Path, line: &[String]) -> Result<Listed, SourceError> {
    let kind = word(line, 0)?;
    let (path, hash) = match kind {
        "buffer" => {
            if line.len() != 3 {
                return Err(bad("buffer"));
            }
            (line[1].as_str(), line[2].as_str())
        }
        "texture" => {
            if line.len() != 6 {
                return Err(bad("texture"));
            }
            (line[4].as_str(), line[5].as_str())
        }
        "kept" => {
            if line.len() != 4 {
                return Err(bad("kept"));
            }
            (line[2].as_str(), line[3].as_str())
        }
        "mesh" | "weights" | "material" | "rig" | "clip" => {
            if line.len() != 4 {
                return Err(bad(kind));
            }
            (line[2].as_str(), line[3].as_str())
        }
        _ => return Err(bad("record")),
    };
    if !is_hash(hash) {
        return Err(bad("hash"));
    }
    let rel = relative_path(path)?;
    let bytes = std::fs::read(safe_join(dir, &rel)).map_err(|err| io_err(&rel, err))?;
    let got = hex(&sha256(&bytes));
    if got != hash {
        return Err(bad(format!("hash {rel}")));
    }
    Ok(Listed { path: rel, bytes })
}

fn safe_join(dir: &Path, rel: &str) -> PathBuf {
    dir.join(rel)
}

fn word(line: &[String], index: usize) -> Result<&str, SourceError> {
    line.get(index)
        .map(String::as_str)
        .ok_or_else(|| bad("truncated line"))
}

fn start_instance(line: &[String]) -> Result<SourceInstance, SourceError> {
    if line.len() < 2 {
        return Err(bad("instance"));
    }
    let mut instance = SourceInstance {
        mesh: line[1].clone(),
        rig: None,
        node: None,
        transform: [0.0; 16],
    };
    let mut at = 2;
    while at < line.len() {
        match line[at].as_str() {
            "rig" => {
                instance.rig = Some(word(line, at + 1)?.to_owned());
                at += 2;
            }
            "node" => {
                instance.node = Some(word(line, at + 1)?.to_owned());
                at += 2;
            }
            _ => return Err(bad("instance")),
        }
    }
    Ok(instance)
}

fn finish_instance(
    mut instance: SourceInstance,
    line: &[String],
) -> Result<SourceInstance, SourceError> {
    if line.first().map(String::as_str) != Some("transform") || line.len() != 17 {
        return Err(bad("transform"));
    }
    let values = parse_f32s(&line[1..])?;
    let mut transform = [0.0; 16];
    for (slot, value) in transform.iter_mut().zip(values) {
        *slot = value;
    }
    instance.transform = transform;
    Ok(instance)
}

fn parse_note(line: &[String]) -> Result<SourceNote, SourceError> {
    if line.len() != 4 {
        return Err(bad("note"));
    }
    let support = match line[1].as_str() {
        "used" => Support::Used,
        "loaded-unsupported" => Support::LoadedUnsupported,
        _ => return Err(bad("note support")),
    };
    Ok(SourceNote {
        support,
        path: line[2].clone(),
        feature: line[3].clone(),
    })
}

fn text_of(bytes: &[u8]) -> Result<String, SourceError> {
    String::from_utf8(bytes.to_vec()).map_err(|_| bad("utf-8"))
}

fn decode_mesh(
    id: &str,
    bytes: &[u8],
    files: &BTreeMap<String, Listed>,
) -> Result<SourceMesh, SourceError> {
    let lines = logical_lines(&text_of(bytes)?)?;
    let mut cursor = lines.into_iter();
    let header = cursor.next().ok_or_else(|| bad("gmesh"))?;
    if header != ["gmesh".to_owned(), "1".to_owned()] {
        return Err(bad("gmesh"));
    }
    let mut name = None;
    let mut primitives = Vec::new();
    let mut lines: Vec<Vec<String>> = cursor.collect();
    if lines
        .first()
        .and_then(|line| line.first())
        .map(String::as_str)
        == Some("name")
    {
        let name_line = lines.remove(0);
        if name_line.len() != 2 {
            return Err(bad("gmesh name"));
        }
        name = Some(name_line[1].clone());
    }
    while !lines.is_empty() {
        primitives.push(take_primitive(&mut lines, files)?);
    }
    Ok(SourceMesh {
        id: id.to_owned(),
        name,
        primitives,
    })
}

fn take_primitive(
    lines: &mut Vec<Vec<String>>,
    files: &BTreeMap<String, Listed>,
) -> Result<SourcePrimitive, SourceError> {
    let header = lines.first().ok_or_else(|| bad("primitive"))?.clone();
    if header.first().map(String::as_str) != Some("primitive") || header.len() != 2 {
        return Err(bad("primitive"));
    }
    lines.remove(0);
    let material_line = lines.first().ok_or_else(|| bad("material"))?.clone();
    if material_line.first().map(String::as_str) != Some("material") || material_line.len() != 2 {
        return Err(bad("material"));
    }
    lines.remove(0);
    let material = match material_line[1].as_str() {
        "none" => None,
        other => Some(other.to_owned()),
    };
    let next = lines.first().ok_or_else(|| bad("primitive body"))?;
    if next.first().map(String::as_str) == Some("buffer") {
        if next.len() != 2 {
            return Err(bad("buffer"));
        }
        let path = relative_path(&next[1])?;
        let bytes = files
            .get(&path)
            .map(|listed| listed.bytes.as_slice())
            .ok_or_else(|| bad(format!("buffer {path}")))?;
        lines.remove(0);
        let mut primitive = decode_gbuf(bytes)?;
        primitive.id.clone_from(&header[1]);
        primitive.material = material;
        return Ok(primitive);
    }
    let attrs = lines.first().ok_or_else(|| bad("attrs"))?.clone();
    if attrs.first().map(String::as_str) != Some("attrs") {
        return Err(bad("attrs"));
    }
    lines.remove(0);
    let fields = parse_attrs(&attrs[1..])?;
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uv_sets: Vec<Vec<[f32; 2]>> = fields.uvs.iter().map(|_| Vec::new()).collect();
    let mut tangents = Vec::new();
    while lines
        .first()
        .and_then(|line| line.first())
        .map(String::as_str)
        == Some("v")
    {
        let line = lines.remove(0);
        let values = parse_f32s(line.get(1..).ok_or_else(|| bad("vertex"))?)?;
        if values.len() != fields.width {
            return Err(bad("vertex"));
        }
        let mut at = 0;
        positions.push(take3(&values, &mut at)?);
        if fields.normal {
            normals.push(take3(&values, &mut at)?);
        }
        for set in &mut uv_sets {
            set.push(take2(&values, &mut at)?);
        }
        if fields.tangent {
            tangents.push(take4(&values, &mut at)?);
        }
    }
    let mut indices = Vec::new();
    while lines
        .first()
        .and_then(|line| line.first())
        .map(String::as_str)
        == Some("tri")
    {
        let line = lines.remove(0);
        if line.len() != 4 {
            return Err(bad("tri"));
        }
        indices.push(parse_u32(&line[1])?);
        indices.push(parse_u32(&line[2])?);
        indices.push(parse_u32(&line[3])?);
    }
    let mut uvs = Vec::new();
    let mut next_set = 0u32;
    for (slot, set_index) in fields.uvs.iter().enumerate() {
        while next_set < *set_index {
            uvs.push(Vec::new());
            next_set += 1;
        }
        let set = uv_sets.get(slot).ok_or_else(|| bad("uv"))?.clone();
        uvs.push(set);
        next_set += 1;
    }
    Ok(SourcePrimitive {
        id: header[1].clone(),
        material,
        positions,
        normals,
        uvs,
        tangents,
        indices,
        joints: Vec::new(),
        weights: Vec::new(),
    })
}

struct Attrs {
    normal: bool,
    tangent: bool,
    uvs: Vec<u32>,
    width: usize,
}

fn parse_attrs(words: &[String]) -> Result<Attrs, SourceError> {
    if words.first().map(String::as_str) != Some("position") {
        return Err(bad("attrs"));
    }
    let mut attrs = Attrs {
        normal: false,
        tangent: false,
        uvs: Vec::new(),
        width: 3,
    };
    for word in words.iter().skip(1) {
        match word.as_str() {
            "normal" => {
                attrs.normal = true;
                attrs.width += 3;
            }
            "tangent" => {
                attrs.tangent = true;
                attrs.width += 4;
            }
            other => {
                let Some(index) = other.strip_prefix("uv") else {
                    return Err(bad("attrs"));
                };
                let set = parse_u32(index)?;
                if set > 7 {
                    return Err(bad("uv set"));
                }
                attrs.uvs.push(set);
                attrs.width += 2;
            }
        }
    }
    Ok(attrs)
}

fn take3(values: &[f32], at: &mut usize) -> Result<[f32; 3], SourceError> {
    Ok([
        take_f(values, at)?,
        take_f(values, at)?,
        take_f(values, at)?,
    ])
}

fn take2(values: &[f32], at: &mut usize) -> Result<[f32; 2], SourceError> {
    Ok([take_f(values, at)?, take_f(values, at)?])
}

fn take4(values: &[f32], at: &mut usize) -> Result<[f32; 4], SourceError> {
    Ok([
        take_f(values, at)?,
        take_f(values, at)?,
        take_f(values, at)?,
        take_f(values, at)?,
    ])
}

fn take_f(values: &[f32], at: &mut usize) -> Result<f32, SourceError> {
    let value = values.get(*at).copied().ok_or_else(|| bad("vertex"))?;
    *at += 1;
    Ok(value)
}

fn decode_weights(mesh: &mut SourceMesh, bytes: &[u8]) -> Result<(), SourceError> {
    let lines = logical_lines(&text_of(bytes)?)?;
    let mut cursor = lines.into_iter();
    let header = cursor.next().ok_or_else(|| bad("gwgt"))?;
    if header != ["gwgt".to_owned(), "1".to_owned()] {
        return Err(bad("gwgt"));
    }
    let mut current: Option<String> = None;
    for line in cursor {
        match line.first().map(String::as_str) {
            Some("primitive") if line.len() == 2 => current = Some(line[1].clone()),
            Some("v") if line.len() == 10 => {
                let id = current.as_deref().ok_or_else(|| bad("weights primitive"))?;
                let primitive = mesh
                    .primitives
                    .iter_mut()
                    .find(|primitive| primitive.id == id)
                    .ok_or_else(|| bad("weights primitive"))?;
                if !primitive.joints.is_empty()
                    && primitive.joints.len() == primitive.positions.len()
                {
                    return Err(bad("weights already set"));
                }
                let index = parse_u32(&line[1])?;
                let expect = u32::try_from(primitive.joints.len()).map_err(|_| bad("vertex"))?;
                if index != expect {
                    return Err(bad("weight order"));
                }
                let mut joints = [0u16; 4];
                for (slot, word) in joints.iter_mut().zip(line.iter().skip(2).take(4)) {
                    let value = parse_u32(word)?;
                    *slot = u16::try_from(value).map_err(|_| bad("joint"))?;
                }
                let weights = [
                    parse_f32(&line[6])?,
                    parse_f32(&line[7])?,
                    parse_f32(&line[8])?,
                    parse_f32(&line[9])?,
                ];
                primitive.joints.push(joints);
                primitive.weights.push(weights);
            }
            _ => return Err(bad("weights")),
        }
    }
    for primitive in &mesh.primitives {
        if !primitive.joints.is_empty() && primitive.joints.len() != primitive.positions.len() {
            return Err(bad("weight count"));
        }
    }
    Ok(())
}

struct Cur<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cur<'_> {
    fn take(&mut self, count: usize) -> Result<&[u8], SourceError> {
        let end = self.at.checked_add(count).ok_or_else(|| bad("gbuf"))?;
        let slice = self.bytes.get(self.at..end).ok_or_else(|| bad("gbuf"))?;
        self.at = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32, SourceError> {
        let bytes = self.take(4)?;
        let array: [u8; 4] = bytes.try_into().map_err(|_| bad("gbuf"))?;
        Ok(u32::from_le_bytes(array))
    }

    fn f32(&mut self) -> Result<f32, SourceError> {
        Ok(f32::from_bits(self.u32()?))
    }

    fn u16(&mut self) -> Result<u16, SourceError> {
        let bytes = self.take(2)?;
        let array: [u8; 2] = bytes.try_into().map_err(|_| bad("gbuf"))?;
        Ok(u16::from_le_bytes(array))
    }
}

fn decode_gbuf(bytes: &[u8]) -> Result<SourcePrimitive, SourceError> {
    let mut cur = Cur { bytes, at: 0 };
    if cur.take(4)? != GBUF_MAGIC {
        return Err(bad("gbuf magic"));
    }
    if cur.u32()? != GBUF_VERSION {
        return Err(bad("gbuf version"));
    }
    let flags = cur.u32()?;
    let uv_mask = cur.u32()?;
    let vertices = cur.u32()?;
    let index_count = cur.u32()?;
    let vertex_count = usize::try_from(vertices).map_err(|_| bad("gbuf"))?;
    let mut positions = Vec::with_capacity(vertex_count);
    let mut normals = Vec::new();
    let mut tangents = Vec::new();
    let mut set_indices = Vec::new();
    for bit in 0..8 {
        if uv_mask & (1u32 << bit) != 0 {
            set_indices.push(bit);
        }
    }
    let mut uv_columns: Vec<Vec<[f32; 2]>> = set_indices.iter().map(|_| Vec::new()).collect();
    let mut joints = Vec::new();
    let mut weights = Vec::new();
    for _ in 0..vertex_count {
        positions.push([cur.f32()?, cur.f32()?, cur.f32()?]);
        if flags & GBUF_NORMAL != 0 {
            normals.push([cur.f32()?, cur.f32()?, cur.f32()?]);
        }
        for column in &mut uv_columns {
            column.push([cur.f32()?, cur.f32()?]);
        }
        if flags & GBUF_TANGENT != 0 {
            tangents.push([cur.f32()?, cur.f32()?, cur.f32()?, cur.f32()?]);
        }
        if flags & GBUF_SKIN != 0 {
            joints.push([cur.u16()?, cur.u16()?, cur.u16()?, cur.u16()?]);
            weights.push([cur.f32()?, cur.f32()?, cur.f32()?, cur.f32()?]);
        }
    }
    let mut indices = Vec::new();
    for _ in 0..index_count {
        indices.push(cur.u32()?);
    }
    if cur.at != bytes.len() {
        return Err(bad("gbuf trailing"));
    }
    let mut uvs = Vec::new();
    let mut next = 0u32;
    for (slot, set_index) in set_indices.iter().enumerate() {
        while next < *set_index {
            uvs.push(Vec::new());
            next += 1;
        }
        uvs.push(uv_columns.get(slot).ok_or_else(|| bad("uv"))?.clone());
        next += 1;
    }
    Ok(SourcePrimitive {
        id: String::new(),
        material: None,
        positions,
        normals,
        uvs,
        tangents,
        indices,
        joints,
        weights,
    })
}

fn decode_material(id: &str, bytes: &[u8]) -> Result<SourceMaterial, SourceError> {
    let lines = logical_lines(&text_of(bytes)?)?;
    let mut cursor = lines.into_iter();
    let header = cursor.next().ok_or_else(|| bad("gpbr"))?;
    if header != ["gpbr".to_owned(), "1".to_owned()] {
        return Err(bad("gpbr"));
    }
    let mut material = SourceMaterial {
        id: id.to_owned(),
        name: None,
        albedo: [1.0; 4],
        metallic: 1.0,
        roughness: 1.0,
        emissive: [0.0; 3],
        emissive_strength: 1.0,
        alpha: AlphaMode::Opaque,
        double_sided: false,
        slots: Vec::new(),
    };
    let mut saw_albedo = false;
    for line in cursor {
        match line.first().map(String::as_str) {
            Some("name") if line.len() == 2 => material.name = Some(line[1].clone()),
            Some("albedo") if line.len() == 5 => {
                material.albedo = array4(&parse_f32s(&line[1..])?)?;
                saw_albedo = true;
            }
            Some("metallic") if line.len() == 2 => material.metallic = parse_f32(&line[1])?,
            Some("roughness") if line.len() == 2 => material.roughness = parse_f32(&line[1])?,
            Some("emissive") if line.len() == 4 => {
                let values = parse_f32s(&line[1..])?;
                material.emissive = [values[0], values[1], values[2]];
            }
            Some("emissive_strength") if line.len() == 2 => {
                material.emissive_strength = parse_f32(&line[1])?;
            }
            Some("alpha") => material.alpha = parse_alpha(&line)?,
            Some("double_sided") if line.len() == 2 => {
                material.double_sided = parse_bool(&line[1])?;
            }
            Some("slot") if line.len() == 3 && line[2] == "factor" => {
                material.slots.push(SlotRef {
                    slot: MapSlot::parse(&line[1])?,
                    texture: None,
                    set: 0,
                    scale: 1.0,
                    sampler: Sampler::default(),
                });
            }
            Some("slot") if line.len() == 5 => material.slots.push(SlotRef {
                slot: MapSlot::parse(&line[1])?,
                texture: Some(line[2].clone()),
                set: parse_u32(&line[3])?,
                scale: parse_f32(&line[4])?,
                sampler: Sampler::default(),
            }),
            Some("sampler") if line.len() == 6 => {
                let slot = MapSlot::parse(&line[1])?;
                let target = material
                    .slots
                    .iter_mut()
                    .find(|item| item.slot == slot)
                    .ok_or_else(|| bad("sampler slot"))?;
                target.sampler = Sampler {
                    mag_filter: parse_u32(&line[2])?,
                    min_filter: parse_u32(&line[3])?,
                    wrap_s: parse_u32(&line[4])?,
                    wrap_t: parse_u32(&line[5])?,
                };
            }
            _ => return Err(bad("gpbr line")),
        }
    }
    if !saw_albedo {
        return Err(bad("albedo"));
    }
    Ok(material)
}

fn array4(values: &[f32]) -> Result<[f32; 4], SourceError> {
    Ok([
        *values.first().ok_or_else(|| bad("albedo"))?,
        *values.get(1).ok_or_else(|| bad("albedo"))?,
        *values.get(2).ok_or_else(|| bad("albedo"))?,
        *values.get(3).ok_or_else(|| bad("albedo"))?,
    ])
}

fn parse_alpha(line: &[String]) -> Result<AlphaMode, SourceError> {
    match (line.get(1).map(String::as_str), line.len()) {
        (Some("opaque"), 2) => Ok(AlphaMode::Opaque),
        (Some("blend"), 2) => Ok(AlphaMode::Blend),
        (Some("mask"), 3) => Ok(AlphaMode::Mask(parse_f32(&line[2])?)),
        _ => Err(bad("alpha")),
    }
}

fn parse_bool(text: &str) -> Result<bool, SourceError> {
    match text {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(bad("bool")),
    }
}

fn decode_rig(id: &str, bytes: &[u8]) -> Result<SourceRig, SourceError> {
    let lines = logical_lines(&text_of(bytes)?)?;
    let mut cursor = lines.into_iter();
    let header = cursor.next().ok_or_else(|| bad("grig"))?;
    if header != ["grig".to_owned(), "1".to_owned()] {
        return Err(bad("grig"));
    }
    let mut name = None;
    let mut joints = Vec::new();
    let mut notes = Vec::new();
    let mut lines: Vec<Vec<String>> = cursor.collect();
    if lines
        .first()
        .and_then(|line| line.first())
        .map(String::as_str)
        == Some("name")
    {
        let name_line = lines.remove(0);
        if name_line.len() != 2 {
            return Err(bad("rig name"));
        }
        name = Some(name_line[1].clone());
    }
    while lines
        .first()
        .and_then(|line| line.first())
        .map(String::as_str)
        == Some("joint")
    {
        joints.push(take_joint(&mut lines, joints.len())?);
    }
    for line in lines {
        if line.first().map(String::as_str) != Some("note") || line.len() != 2 {
            return Err(bad("rig note"));
        }
        notes.push(line[1].clone());
    }
    Ok(SourceRig {
        id: id.to_owned(),
        name,
        joints,
        notes,
    })
}

fn take_joint(lines: &mut Vec<Vec<String>>, index: usize) -> Result<SourceJoint, SourceError> {
    let header = lines.remove(0);
    if header.len() != 5 || parse_usize(&header[1])? != index {
        return Err(bad("joint"));
    }
    let translation = labeled3(lines, "t")?;
    let rotation = labeled4(lines, "r")?;
    let scale = labeled3(lines, "s")?;
    let inverse_bind = labeled16(lines, "bind")?;
    let ancestor = labeled16(lines, "ancestor")?;
    Ok(SourceJoint {
        name: header[2].clone(),
        parent: parse_i32(&header[3])?,
        node: parse_usize(&header[4])?,
        translation,
        rotation,
        scale,
        inverse_bind,
        ancestor,
    })
}

fn labeled3(lines: &mut Vec<Vec<String>>, label: &str) -> Result<[f32; 3], SourceError> {
    let line = lines.first().ok_or_else(|| bad(label))?.clone();
    if line.first().map(String::as_str) != Some(label) || line.len() != 4 {
        return Err(bad(label));
    }
    lines.remove(0);
    let values = parse_f32s(&line[1..])?;
    Ok([values[0], values[1], values[2]])
}

fn labeled4(lines: &mut Vec<Vec<String>>, label: &str) -> Result<[f32; 4], SourceError> {
    let line = lines.first().ok_or_else(|| bad(label))?.clone();
    if line.first().map(String::as_str) != Some(label) || line.len() != 5 {
        return Err(bad(label));
    }
    lines.remove(0);
    array4(&parse_f32s(&line[1..])?)
}

fn labeled16(lines: &mut Vec<Vec<String>>, label: &str) -> Result<[f32; 16], SourceError> {
    let line = lines.first().ok_or_else(|| bad(label))?.clone();
    if line.first().map(String::as_str) != Some(label) || line.len() != 17 {
        return Err(bad(label));
    }
    lines.remove(0);
    let values = parse_f32s(&line[1..])?;
    let mut out = [0.0; 16];
    for (slot, value) in out.iter_mut().zip(values) {
        *slot = value;
    }
    Ok(out)
}

fn decode_clip(id: &str, bytes: &[u8]) -> Result<SourceClip, SourceError> {
    let lines = logical_lines(&text_of(bytes)?)?;
    let mut name = None;
    let mut rig = None;
    let mut duration = None;
    let mut animation = None;
    let mut channels = Vec::new();
    let mut current: Option<SourceChannel> = None;
    let mut header = true;
    for line in lines {
        let kind = line
            .first()
            .map(String::as_str)
            .ok_or_else(|| bad("gclip"))?;
        if header {
            if kind == "gclip" {
                if line != ["gclip".to_owned(), "1".to_owned()] {
                    return Err(bad("gclip"));
                }
                continue;
            }
            match kind {
                "name" if line.len() == 2 => name = Some(line[1].clone()),
                "rig" if line.len() == 2 => rig = Some(line[1].clone()),
                "duration" if line.len() == 2 => duration = Some(parse_f32(&line[1])?),
                "animation" if line.len() == 2 => animation = Some(parse_usize(&line[1])?),
                "channel" => header = false,
                _ => return Err(bad("gclip")),
            }
            if kind != "channel" {
                continue;
            }
        }
        match kind {
            "channel" if line.len() == 4 => {
                if let Some(channel) = current.take() {
                    channels.push(channel);
                }
                current = Some(SourceChannel {
                    joint: u16::try_from(parse_u32(&line[1])?).map_err(|_| bad("joint"))?,
                    path: parse_path(&line[2])?,
                    interpolation: parse_interpolation(&line[3])?,
                    times: Vec::new(),
                    values: Vec::new(),
                });
            }
            "k" => {
                let channel = current.as_mut().ok_or_else(|| bad("key"))?;
                let stride = channel.path.stride();
                if line.len() != stride + 2 {
                    return Err(bad("key"));
                }
                channel.times.push(parse_f32(&line[1])?);
                for word in line.iter().skip(2) {
                    channel.values.push(parse_f32(word)?);
                }
            }
            _ => return Err(bad("gclip")),
        }
    }
    if let Some(channel) = current {
        channels.push(channel);
    }
    Ok(SourceClip {
        id: id.to_owned(),
        name: name.ok_or_else(|| bad("clip name"))?,
        rig: rig.ok_or_else(|| bad("clip rig"))?,
        duration: duration.ok_or_else(|| bad("duration"))?,
        animation: animation.ok_or_else(|| bad("animation"))?,
        channels,
    })
}

fn parse_path(text: &str) -> Result<ChannelPath, SourceError> {
    match text {
        "translation" => Ok(ChannelPath::Translation),
        "rotation" => Ok(ChannelPath::Rotation),
        "scale" => Ok(ChannelPath::Scale),
        _ => Err(bad("channel path")),
    }
}

fn parse_interpolation(text: &str) -> Result<Interpolation, SourceError> {
    match text {
        "linear" => Ok(Interpolation::Linear),
        "step" => Ok(Interpolation::Step),
        _ => Err(bad("interpolation")),
    }
}

fn read_to_string(path: &Path) -> Result<String, SourceError> {
    std::fs::read_to_string(path).map_err(|err| io_err(path.display(), err))
}
