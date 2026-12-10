//! Deterministic, versioned binary mesh format (`*.gmesh`).
//!
//! Layout:
//! - 8-byte magic: `GMESH001`
//! - 4-byte little-endian format version (`3`; versions 1 and 2 still read)
//! - 4-byte little-endian flags (bit 0: mesh document extras present)
//! - Model payload (vertices, faces, UVs, objects, bones, weights)
//! - Optional Mesh document extras (seams, parts, part seams, selections,
//!   slots, references, multires, mask, groups, mirrors, checkpoints, clips,
//!   feature lines, texture, regions, subject, id counters).
//!
//! Version 2 writes each slot as its JSON form (ADR 0047 options), and the
//! document's references (key, skeleton, clip sets, own actions, texture key)
//! in the auxiliary JSON. A version 1 slot of part alternatives reads as one
//! part option per part, and a version 1 file has no references.
//!
//! A slot shape (a corrective shape driven by slot options) is written as a
//! corrective record with an empty bone name, a zero axis and zero angles.
//! No bone has an empty name, so an older reader sees a shape that never
//! fires, and the layout stays version 2.
//!
//! Sorted id sequences are delta-varint encoded; coordinates, UVs, weights and
//! normals are stored as raw little-endian IEEE 754 `f64` values for bit-exact
//! lossless round-trips.
//!
//! [`write_mesh`] streams the bytes to a writer through a 1 MiB buffer, so a
//! save of a sculpt level of millions of faces holds no copy of the file in
//! memory.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use genos_json::{encode, object, parse, Value};
use genos_meshcheck::model::{Bone, BoneDriver, CorrectiveShape, Driver, Influence, Object};
use genos_meshcheck::Model;

use crate::checkpoint::Checkpoint;
use crate::clip::{Clip, Key, Track};
use crate::group_mirror::{LiveMirror, Mirror};
use crate::layers::Slot;
use crate::multires::{Level, Multires};
use crate::part_seams::PartSeam;
use crate::parts::{Part, Relation};
use crate::reference::{Reference, View};
use crate::select::{Mode, Selection};
use crate::Mesh;

/// Magic header identifying a binary `.gmesh` file.
pub const MAGIC: [u8; 8] = *b"GMESH001";
/// Current `.gmesh` binary format version.
pub const VERSION: u32 = 3;

const FLAG_MESH_EXTRAS: u32 = 1;

/// True when `bytes` begins with the `GMESH001` binary magic header.
#[must_use]
pub fn has_magic(bytes: &[u8]) -> bool {
    bytes.len() >= MAGIC.len() && bytes[..MAGIC.len()] == MAGIC
}

/// Where the encoder puts its bytes: a buffer that is the whole output, or a
/// buffer flushed to a writer each time it fills. The first write error is
/// kept, and later bytes are dropped.
pub(crate) struct Out<'a> {
    buf: Vec<u8>,
    sink: Option<&'a mut dyn std::io::Write>,
    error: Option<std::io::Error>,
    written: usize,
}

/// How much a streamed [`Out`] holds before it writes.
const CHUNK: usize = 1 << 20;

impl<'a> Out<'a> {
    fn memory(capacity: usize) -> Self {
        Self { buf: Vec::with_capacity(capacity), sink: None, error: None, written: 0 }
    }

    fn stream(sink: &'a mut dyn std::io::Write) -> Self {
        Self { buf: Vec::with_capacity(CHUNK), sink: Some(sink), error: None, written: 0 }
    }

    fn push(&mut self, byte: u8) {
        self.buf.push(byte);
        self.spill();
    }

    fn extend_from_slice(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
        self.spill();
    }

    fn spill(&mut self) {
        if self.buf.len() >= CHUNK {
            self.flush();
        }
    }

    fn flush(&mut self) {
        let Some(sink) = self.sink.as_mut() else { return };
        if self.error.is_none() {
            match sink.write_all(&self.buf) {
                Ok(()) => self.written += self.buf.len(),
                Err(e) => self.error = Some(e),
            }
        }
        self.buf.clear();
    }

    /// The bytes written in all, or the first error.
    fn finish(mut self) -> std::io::Result<usize> {
        self.flush();
        if let Some(sink) = self.sink.as_mut() {
            if self.error.is_none() {
                if let Err(e) = sink.flush() {
                    self.error = Some(e);
                }
            }
        }
        self.error.map_or(Ok(self.written), Err)
    }
}

/// Encode a standalone [`Model`] into deterministic `.gmesh` bytes.
#[must_use]
pub fn encode_model(model: &Model) -> Vec<u8> {
    let mut out = Out::memory(estimate_model_bytes(model) + 16);
    out.extend_from_slice(&MAGIC);
    write_u32(&mut out, VERSION);
    write_u32(&mut out, 0);
    write_model(&mut out, model);
    out.buf
}

/// Decode a [`Model`] from `.gmesh` bytes (accepts both model-only and full
/// mesh-document `.gmesh` files).
///
/// # Errors
/// Returns an error when the magic, version, or payload is invalid or truncated.
pub fn decode_model(bytes: &[u8]) -> Result<Model, String> {
    let mut reader = Reader::new(bytes);
    let _flags = reader.read_header()?;
    reader.read_model()
}

/// Encode a full [`Mesh`] document into deterministic `.gmesh` bytes.
#[must_use]
pub fn encode_mesh(mesh: &Mesh) -> Vec<u8> {
    let mut out = Out::memory(estimate_model_bytes(&mesh.model) + 256);
    write_mesh_header(&mut out);
    write_mesh_body(&mut out, mesh, None);
    out.buf
}

/// Stream a full [`Mesh`] document as `.gmesh` bytes to `sink`, the same
/// bytes [`encode_mesh`] gives. `key`, when given, is written as the
/// document's asset key in place of the one it holds. Returns the byte count.
///
/// # Errors
/// A write to `sink` fails.
pub fn write_mesh(mesh: &Mesh, key: Option<&genos_assets::key::Key>, sink: &mut dyn std::io::Write) -> std::io::Result<usize> {
    let mut out = Out::stream(sink);
    write_mesh_header(&mut out);
    write_mesh_body(&mut out, mesh, key);
    out.finish()
}

fn write_mesh_header(out: &mut Out<'_>) {
    out.extend_from_slice(&MAGIC);
    write_u32(out, VERSION);
    write_u32(out, FLAG_MESH_EXTRAS);
}

/// Decode a full [`Mesh`] document from `.gmesh` bytes.
///
/// # Errors
/// Returns an error when the magic, version, or payload is invalid or truncated.
pub fn decode_mesh(bytes: &[u8]) -> Result<Mesh, String> {
    let mut reader = Reader::new(bytes);
    let flags = reader.read_header()?;
    if flags & FLAG_MESH_EXTRAS == 0 {
        let model = reader.read_model()?;
        return Ok(Mesh::from_model(model));
    }
    reader.read_mesh_body()
}

fn estimate_model_bytes(model: &Model) -> usize {
    model.vertices.len().saturating_mul(26)
        + model.faces.len().saturating_mul(16)
        + model.uvs.len().saturating_mul(64)
}

fn write_u8(out: &mut Out<'_>, value: u8) {
    out.push(value);
}

fn write_u32(out: &mut Out<'_>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_u64(out: &mut Out<'_>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_f64(out: &mut Out<'_>, value: f64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_var_u64(out: &mut Out<'_>, mut value: u64) {
    loop {
        let low = u8::try_from(value & 0x7f).unwrap_or(0);
        value >>= 7;
        if value == 0 {
            out.push(low);
            break;
        }
        out.push(low | 0x80);
    }
}

fn write_len(out: &mut Out<'_>, len: usize) {
    write_var_u64(out, u64::try_from(len).unwrap_or(u64::MAX));
}

fn write_str(out: &mut Out<'_>, text: &str) {
    write_len(out, text.len());
    out.extend_from_slice(text.as_bytes());
}

fn write_opt_str(out: &mut Out<'_>, text: Option<&str>) {
    match text {
        None => write_u8(out, 0),
        Some(s) => {
            write_u8(out, 1);
            write_str(out, s);
        }
    }
}

fn write_bytes(out: &mut Out<'_>, data: &[u8]) {
    write_len(out, data.len());
    out.extend_from_slice(data);
}

fn write_vec3(out: &mut Out<'_>, v: [f64; 3]) {
    write_f64(out, v[0]);
    write_f64(out, v[1]);
    write_f64(out, v[2]);
}

fn write_opt_vec3(out: &mut Out<'_>, v: Option<[f64; 3]>) {
    match v {
        None => write_u8(out, 0),
        Some(p) => {
            write_u8(out, 1);
            write_vec3(out, p);
        }
    }
}

fn write_point_map(out: &mut Out<'_>, points: &BTreeMap<u64, [f64; 3]>) {
    write_len(out, points.len());
    let mut prev = 0_u64;
    for (&id, &pos) in points {
        write_var_u64(out, id.saturating_sub(prev));
        prev = id;
        write_vec3(out, pos);
    }
}

fn write_id_set(out: &mut Out<'_>, ids: &BTreeSet<u64>) {
    write_len(out, ids.len());
    let mut prev = 0_u64;
    for &id in ids {
        write_var_u64(out, id.saturating_sub(prev));
        prev = id;
    }
}

fn write_edge_set(out: &mut Out<'_>, edges: &BTreeSet<[u64; 2]>) {
    write_len(out, edges.len());
    for &[a, b] in edges {
        write_var_u64(out, a);
        write_var_u64(out, b);
    }
}

fn write_selection(out: &mut Out<'_>, sel: &Selection) {
    let mode = match sel.mode {
        Mode::Vertex => 0_u8,
        Mode::Edge => 1_u8,
        Mode::Face => 2_u8,
    };
    write_u8(out, mode);
    write_id_set(out, &sel.vertices);
    write_edge_set(out, &sel.edges);
    write_id_set(out, &sel.faces);
}

fn write_model(out: &mut Out<'_>, m: &Model) {
    write_point_map(out, &m.vertices);

    write_len(out, m.faces.len());
    let mut prev_face = 0_u64;
    for (&face_id, corners) in &m.faces {
        write_var_u64(out, face_id.saturating_sub(prev_face));
        prev_face = face_id;
        write_len(out, corners.len());
        for &c in corners {
            write_var_u64(out, c);
        }
    }

    write_len(out, m.uvs.len());
    let mut prev_uv_face = 0_u64;
    for (&face_id, corners) in &m.uvs {
        write_var_u64(out, face_id.saturating_sub(prev_uv_face));
        prev_uv_face = face_id;
        write_len(out, corners.len());
        let mut prev_v = 0_u64;
        for (&vert_id, &uv) in corners {
            write_var_u64(out, vert_id.saturating_sub(prev_v));
            prev_v = vert_id;
            write_f64(out, uv[0]);
            write_f64(out, uv[1]);
        }
    }

    write_len(out, m.objects.len());
    let mut prev_obj = 0_u64;
    for (&obj_id, obj) in &m.objects {
        write_var_u64(out, obj_id.saturating_sub(prev_obj));
        prev_obj = obj_id;
        write_str(out, &obj.name);
        write_len(out, obj.vertices.len());
        for &v in &obj.vertices {
            write_var_u64(out, v);
        }
    }

    write_len(out, m.bones.len());
    for bone in &m.bones {
        write_str(out, &bone.name);
        write_opt_str(out, bone.parent.as_deref());
        write_vec3(out, bone.position);
        write_opt_vec3(out, bone.tail);
        write_f64(out, bone.dqs_blend);
    }

    let mut bone_names: Vec<&str> = Vec::new();
    let mut bone_index: BTreeMap<&str, u64> = BTreeMap::new();
    for influences in m.weights.values() {
        for inf in influences {
            if !bone_index.contains_key(inf.bone.as_str()) {
                let idx = u64::try_from(bone_names.len()).unwrap_or(u64::MAX);
                bone_names.push(inf.bone.as_str());
                bone_index.insert(inf.bone.as_str(), idx);
            }
        }
    }
    write_len(out, bone_names.len());
    for name in &bone_names {
        write_str(out, name);
    }
    write_len(out, m.weights.len());
    let mut prev_w = 0_u64;
    for (&vert_id, influences) in &m.weights {
        write_var_u64(out, vert_id.saturating_sub(prev_w));
        prev_w = vert_id;
        write_len(out, influences.len());
        for inf in influences {
            let idx = bone_index.get(inf.bone.as_str()).copied().unwrap_or(0);
            write_var_u64(out, idx);
            write_f64(out, inf.weight);
        }
    }

    write_len(out, m.correctives.len());
    for shape in &m.correctives {
        write_str(out, &shape.name);
        match &shape.driver {
            Driver::Bone(driver) => {
                write_str(out, &driver.bone);
                write_vec3(out, driver.axis);
                write_f64(out, driver.trigger_deg);
                write_f64(out, driver.falloff_deg);
            }
            Driver::Slots => {
                write_str(out, "");
                write_vec3(out, [0.0; 3]);
                write_f64(out, 0.0);
                write_f64(out, 0.0);
            }
        }
        write_len(out, shape.deltas.len());
        let mut prev_v = 0_u64;
        for (&vert_id, &delta) in &shape.deltas {
            write_var_u64(out, vert_id.saturating_sub(prev_v));
            prev_v = vert_id;
            write_vec3(out, delta);
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "writes every Mesh document section sequentially in one pass"
)]
fn write_mesh_body(out: &mut Out<'_>, mesh: &Mesh, key: Option<&genos_assets::key::Key>) {
    // Exhaustive destructure so adding a field to Mesh requires updating binary.rs.
    let Mesh {
        model,
        seams,
        clips,
        parts,
        part_seams,
        selection,
        slots,
        references,
        multires,
        mask,
        saved_selections,
        groups,
        active_groups,
        group_mirror,
        live_mirror,
        checkpoints,
        current_checkpoint,
        regions: _,
        feature_lines,
        subject,
        texture,
        part_textures: _, // in the auxiliary JSON
        links,
        settings: _, // a session value; not saved
        sculpt_index: _,
        record: _, // only while the store records an edit
        live_pairs: _, // rebuilt on demand; not saved
        next_vertex,
        next_face,
    } = mesh;

    write_model(out, model);
    write_edge_set(out, seams);

    write_len(out, clips.len());
    for clip in clips.values() {
        write_str(out, &clip.name);
        write_f64(out, clip.duration);
        write_len(out, clip.tracks.len());
        for track in &clip.tracks {
            write_str(out, &track.bone);
            write_len(out, track.keys.len());
            for key in &track.keys {
                write_f64(out, key.time);
                write_vec3(out, key.rotation);
                write_vec3(out, key.offset);
            }
        }
    }

    write_len(out, parts.len());
    for part in parts.values() {
        write_str(out, &part.name);
        write_opt_str(out, part.parent.as_deref());
        write_id_set(out, &part.vertices);
        match &part.relation {
            Relation::Unique => write_u8(out, 0),
            Relation::Mirrored { of, axis, w } => {
                write_u8(out, 1);
                write_str(out, of);
                write_len(out, *axis);
                write_f64(out, *w);
            }
            Relation::Instance { of } => {
                write_u8(out, 2);
                write_str(out, of);
            }
        }
        write_opt_vec3(out, part.color);
    }

    write_len(out, part_seams.len());
    for seam in part_seams.values() {
        write_str(out, &seam.name);
        write_str(out, &seam.sides[0]);
        write_str(out, &seam.sides[1]);
        write_len(out, seam.ring.len());
        for &v in &seam.ring {
            write_var_u64(out, v);
        }
    }

    write_selection(out, selection);

    write_len(out, saved_selections.len());
    for (name, sel) in saved_selections {
        write_str(out, name);
        write_selection(out, sel);
    }

    write_len(out, slots.len());
    for slot in slots.values() {
        write_str(out, &encode(&slot.to_json()));
    }

    write_len(out, references.len());
    for (name, r) in references {
        write_str(out, name);
        write_u8(
            out,
            match r.view {
                View::Front => 0,
                View::Side => 1,
            },
        );
        write_str(out, &r.path);
        write_str(out, &r.source);
        write_str(out, &r.licence);
        write_len(out, r.width);
        write_len(out, r.height);
        write_bytes(out, &r.cells);
        write_bytes(out, &r.luma);
    }

    match multires {
        None => write_u8(out, 0),
        Some(mr) => {
            write_u8(out, 1);
            write_len(out, mr.levels);
            write_u8(
                out,
                match mr.active {
                    Level::Low => 0,
                    Level::High => 1,
                },
            );
            write_point_map(out, &mr.rest);
            write_mesh_body(out, &mr.other, None);
        }
    }

    write_len(out, mask.len());
    let mut prev_m = 0_u64;
    for (&v, &w) in mask {
        write_var_u64(out, v.saturating_sub(prev_m));
        prev_m = v;
        write_f64(out, w);
    }

    write_len(out, groups.len());
    for (name, g) in groups {
        write_str(out, name);
        write_len(out, g.len());
        let mut prev_g = 0_u64;
        for (&v, &w) in g {
            write_var_u64(out, v.saturating_sub(prev_g));
            prev_g = v;
            write_f64(out, w);
        }
    }

    write_len(out, active_groups.len());
    for name in active_groups {
        write_str(out, name);
    }

    write_len(out, group_mirror.len());
    for (name, m) in group_mirror {
        write_str(out, name);
        write_len(out, m.axis);
        write_f64(out, m.tolerance);
    }

    match live_mirror {
        None => write_u8(out, 0),
        Some(l) => {
            write_u8(out, 1);
            write_len(out, l.axis);
            write_u8(out, u8::from(l.keep_positive));
            write_f64(out, l.weld);
        }
    }

    write_len(out, checkpoints.len());
    for (name, cp) in checkpoints {
        write_str(out, name);
        write_opt_str(out, cp.parent.as_deref());
        write_str(out, &cp.note);
        match cp.score {
            None => write_u8(out, 0),
            Some(s) => {
                write_u8(out, 1);
                write_f64(out, s);
            }
        }
        write_u64(out, cp.order);
        match &cp.mesh {
            None => write_u8(out, 0),
            Some(m) => {
                write_u8(out, 1);
                write_mesh_body(out, m, None);
            }
        }
    }
    write_opt_str(out, current_checkpoint.as_deref());

    write_edge_set(out, feature_lines);
    write_opt_str(out, texture.as_deref());

    let aux = object([
        (
            "links",
            Value::Object(match key {
                Some(key) => crate::links::Links { key: Some(key.clone()), ..links.clone() }.fields(),
                None => links.fields(),
            }),
        ),
        ("texture_key", links.texture_key.as_ref().map_or(Value::Null, |k| genos_json::string(k.as_str()))),
        ("part_textures", Value::Object(mesh.part_textures.iter().map(|(k, v)| (k.clone(), genos_json::string(v.as_str()))).collect())),
        (
            "part_materials",
            Value::Object(parts.values().filter_map(|p| p.material.as_ref().map(|m| (p.name.clone(), m.to_json()))).collect()),
        ),
        ("regions", crate::regions::regions_value(mesh)),
        (
            "subject",
            subject
                .as_ref()
                .map_or(Value::Null, crate::subject::Subject::to_value),
        ),
    ]);
    let aux_json = encode(&aux);
    write_str(out, &aux_json);

    write_u64(out, *next_vertex);
    write_u64(out, *next_face);
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    /// The format version the header named.
    version: u32,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, version: VERSION }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_slice(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or("gmesh truncated (length overflow)")?;
        if end > self.data.len() {
            return Err("gmesh truncated".into());
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_slice(1)?[0])
    }

    fn read_u32(&mut self) -> Result<u32, String> {
        let bytes: [u8; 4] = self
            .read_slice(4)?
            .try_into()
            .map_err(|_| "gmesh truncated")?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn read_u64(&mut self) -> Result<u64, String> {
        let bytes: [u8; 8] = self
            .read_slice(8)?
            .try_into()
            .map_err(|_| "gmesh truncated")?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn read_f64(&mut self) -> Result<f64, String> {
        let bytes: [u8; 8] = self
            .read_slice(8)?
            .try_into()
            .map_err(|_| "gmesh truncated")?;
        Ok(f64::from_le_bytes(bytes))
    }

    fn read_var_u64(&mut self) -> Result<u64, String> {
        let mut result = 0_u64;
        let mut shift = 0_u32;
        loop {
            let byte = self.read_u8()?;
            let chunk = u64::from(byte & 0x7f);
            if shift >= 64 || (shift == 63 && chunk > 1) {
                return Err("gmesh varint overflow".into());
            }
            result |= chunk << shift;
            if byte & 0x80 == 0 {
                return Ok(result);
            }
            shift += 7;
        }
    }

    fn read_len(&mut self) -> Result<usize, String> {
        let n = self.read_var_u64()?;
        usize::try_from(n).map_err(|_| "gmesh length exceeds platform size".to_owned())
    }

    fn read_str(&mut self) -> Result<String, String> {
        let len = self.read_len()?;
        let bytes = self.read_slice(len)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|e| format!("gmesh invalid utf-8: {e}"))
    }

    fn read_opt_str(&mut self) -> Result<Option<String>, String> {
        match self.read_u8()? {
            0 => Ok(None),
            1 => Ok(Some(self.read_str()?)),
            other => Err(format!("gmesh invalid option tag {other}")),
        }
    }

    fn read_bytes(&mut self) -> Result<Vec<u8>, String> {
        let len = self.read_len()?;
        Ok(self.read_slice(len)?.to_vec())
    }

    fn read_vec3(&mut self) -> Result<[f64; 3], String> {
        Ok([self.read_f64()?, self.read_f64()?, self.read_f64()?])
    }

    fn read_opt_vec3(&mut self) -> Result<Option<[f64; 3]>, String> {
        match self.read_u8()? {
            0 => Ok(None),
            1 => Ok(Some(self.read_vec3()?)),
            other => Err(format!("gmesh invalid option tag {other}")),
        }
    }

    fn read_header(&mut self) -> Result<u32, String> {
        let magic = self.read_slice(MAGIC.len())?;
        if magic != MAGIC {
            return Err("not a GMESH001 binary mesh file".into());
        }
        let version = self.read_u32()?;
        if version == 0 || version > VERSION {
            return Err(format!(
                "unsupported gmesh version {version} (max supported is {VERSION})"
            ));
        }
        self.version = version;
        self.read_u32()
    }

    fn read_point_map(&mut self) -> Result<BTreeMap<u64, [f64; 3]>, String> {
        let count = self.read_len()?;
        let mut map = BTreeMap::new();
        let mut prev = 0_u64;
        for _ in 0..count {
            let delta = self.read_var_u64()?;
            let id = prev.checked_add(delta).ok_or("gmesh vertex id overflow")?;
            prev = id;
            let pos = self.read_vec3()?;
            map.insert(id, pos);
        }
        Ok(map)
    }

    fn read_id_set(&mut self) -> Result<BTreeSet<u64>, String> {
        let count = self.read_len()?;
        let mut set = BTreeSet::new();
        let mut prev = 0_u64;
        for _ in 0..count {
            let delta = self.read_var_u64()?;
            let id = prev.checked_add(delta).ok_or("gmesh id overflow")?;
            prev = id;
            set.insert(id);
        }
        Ok(set)
    }

    fn read_edge_set(&mut self) -> Result<BTreeSet<[u64; 2]>, String> {
        let count = self.read_len()?;
        let mut set = BTreeSet::new();
        for _ in 0..count {
            set.insert([self.read_var_u64()?, self.read_var_u64()?]);
        }
        Ok(set)
    }

    fn read_selection(&mut self) -> Result<Selection, String> {
        let mode = match self.read_u8()? {
            0 => Mode::Vertex,
            1 => Mode::Edge,
            2 => Mode::Face,
            other => return Err(format!("gmesh unknown selection mode {other}")),
        };
        Ok(Selection {
            mode,
            vertices: self.read_id_set()?,
            edges: self.read_edge_set()?,
            faces: self.read_id_set()?,
        })
    }

    fn read_model(&mut self) -> Result<Model, String> {
        let mut model = Model {
            vertices: self.read_point_map()?,
            ..Model::default()
        };

        let face_count = self.read_len()?;
        let mut prev_face = 0_u64;
        for _ in 0..face_count {
            let delta = self.read_var_u64()?;
            let face_id = prev_face
                .checked_add(delta)
                .ok_or("gmesh face id overflow")?;
            prev_face = face_id;
            let n = self.read_len()?;
            let mut corners = Vec::with_capacity(n.min(self.remaining()));
            for _ in 0..n {
                corners.push(self.read_var_u64()?);
            }
            model.faces.insert(face_id, corners);
        }

        let uv_face_count = self.read_len()?;
        let mut prev_uv_face = 0_u64;
        for _ in 0..uv_face_count {
            let delta = self.read_var_u64()?;
            let face_id = prev_uv_face
                .checked_add(delta)
                .ok_or("gmesh uv face id overflow")?;
            prev_uv_face = face_id;
            let n = self.read_len()?;
            let mut corners = BTreeMap::new();
            let mut prev_v = 0_u64;
            for _ in 0..n {
                let dv = self.read_var_u64()?;
                let v = prev_v.checked_add(dv).ok_or("gmesh uv vert id overflow")?;
                prev_v = v;
                let u = self.read_f64()?;
                let w = self.read_f64()?;
                corners.insert(v, [u, w]);
            }
            model.uvs.insert(face_id, corners);
        }

        let obj_count = self.read_len()?;
        let mut prev_obj = 0_u64;
        for _ in 0..obj_count {
            let delta = self.read_var_u64()?;
            let obj_id = prev_obj
                .checked_add(delta)
                .ok_or("gmesh object id overflow")?;
            prev_obj = obj_id;
            let name = self.read_str()?;
            let n = self.read_len()?;
            let mut vertices = Vec::with_capacity(n.min(self.remaining()));
            for _ in 0..n {
                vertices.push(self.read_var_u64()?);
            }
            model.objects.insert(obj_id, Object { name, vertices });
        }

        let bone_count = self.read_len()?;
        model.bones.reserve(bone_count.min(self.remaining()));
        for _ in 0..bone_count {
            model.bones.push(Bone {
                name: self.read_str()?,
                parent: self.read_opt_str()?,
                position: self.read_vec3()?,
                tail: self.read_opt_vec3()?,
                dqs_blend: self.read_f64()?.clamp(0.0, 1.0),
            });
        }

        let table_len = self.read_len()?;
        let mut bone_names = Vec::with_capacity(table_len.min(self.remaining()));
        for _ in 0..table_len {
            bone_names.push(self.read_str()?);
        }

        let weight_count = self.read_len()?;
        let mut prev_w = 0_u64;
        for _ in 0..weight_count {
            let delta = self.read_var_u64()?;
            let vert_id = prev_w
                .checked_add(delta)
                .ok_or("gmesh weight vert id overflow")?;
            prev_w = vert_id;
            let n = self.read_len()?;
            let mut influences = Vec::with_capacity(n.min(self.remaining()));
            for _ in 0..n {
                let bone_idx = self.read_len()?;
                let bone = bone_names
                    .get(bone_idx)
                    .ok_or("gmesh bone table index out of range")?
                    .clone();
                let weight = self.read_f64()?;
                influences.push(Influence { bone, weight });
            }
            model.weights.insert(vert_id, influences);
        }

        model.correctives = self.read_correctives()?;
        Ok(model)
    }

    fn read_correctives(&mut self) -> Result<Vec<CorrectiveShape>, String> {
        let corrective_count = self.read_len()?;
        let mut out = Vec::with_capacity(corrective_count.min(self.remaining()));
        for _ in 0..corrective_count {
            let name = self.read_str()?;
            let bone = self.read_str()?;
            let axis = self.read_vec3()?;
            let trigger_deg = self.read_f64()?;
            let falloff_deg = self.read_f64()?;
            let delta_count = self.read_len()?;
            let mut deltas = BTreeMap::new();
            let mut prev_v = 0_u64;
            for _ in 0..delta_count {
                let dv = self.read_var_u64()?;
                let vert_id = prev_v
                    .checked_add(dv)
                    .ok_or("gmesh corrective vert id overflow")?;
                prev_v = vert_id;
                deltas.insert(vert_id, self.read_vec3()?);
            }
            // An empty bone name is a slot shape (no bone can have it).
            let driver = if bone.is_empty() { Driver::Slots } else { Driver::Bone(BoneDriver { bone, axis, trigger_deg, falloff_deg }) };
            out.push(CorrectiveShape { name, driver, deltas });
        }
        Ok(out)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "reads every Mesh document section sequentially in one pass"
    )]
    fn read_mesh_body(&mut self) -> Result<Mesh, String> {
        let model = self.read_model()?;
        let mut mesh = Mesh::from_model(model);

        mesh.seams = self.read_edge_set()?;

        let clip_count = self.read_len()?;
        for _ in 0..clip_count {
            let name = self.read_str()?;
            let duration = self.read_f64()?;
            let track_count = self.read_len()?;
            let mut tracks = Vec::with_capacity(track_count.min(self.remaining()));
            for _ in 0..track_count {
                let bone = self.read_str()?;
                let key_count = self.read_len()?;
                let mut keys = Vec::with_capacity(key_count.min(self.remaining()));
                for _ in 0..key_count {
                    let time = self.read_f64()?;
                    let rotation = self.read_vec3()?;
                    let offset = if self.version >= 3 { self.read_vec3()? } else { [0.0; 3] };
                    keys.push(Key { time, rotation, offset });
                }
                tracks.push(Track { bone, keys });
            }
            mesh.clips.insert(
                name.clone(),
                Clip {
                    name,
                    duration,
                    tracks,
                },
            );
        }

        let part_count = self.read_len()?;
        for _ in 0..part_count {
            let name = self.read_str()?;
            let parent = self.read_opt_str()?;
            let vertices = self.read_id_set()?;
            let relation = match self.read_u8()? {
                0 => Relation::Unique,
                1 => Relation::Mirrored {
                    of: self.read_str()?,
                    axis: self.read_len()?,
                    w: self.read_f64()?,
                },
                2 => Relation::Instance {
                    of: self.read_str()?,
                },
                other => return Err(format!("gmesh unknown part relation {other}")),
            };
            let color = self.read_opt_vec3()?;
            mesh.parts.insert(
                name.clone(),
                Part {
                    name,
                    parent,
                    vertices,
                    relation,
                    color,
                    material: None,
                },
            );
        }

        let seam_count = self.read_len()?;
        for _ in 0..seam_count {
            let name = self.read_str()?;
            let side_a = self.read_str()?;
            let side_b = self.read_str()?;
            let ring_len = self.read_len()?;
            let mut ring = Vec::with_capacity(ring_len.min(self.remaining()));
            for _ in 0..ring_len {
                ring.push(self.read_var_u64()?);
            }
            mesh.part_seams.insert(
                name.clone(),
                PartSeam {
                    name,
                    sides: [side_a, side_b],
                    ring,
                },
            );
        }

        mesh.selection = self.read_selection()?;

        let saved_sel_count = self.read_len()?;
        for _ in 0..saved_sel_count {
            let name = self.read_str()?;
            let sel = self.read_selection()?;
            mesh.saved_selections.insert(name, sel);
        }

        let slot_count = self.read_len()?;
        for _ in 0..slot_count {
            if self.version >= 2 {
                let slot = Slot::from_json(&parse(&self.read_str()?)?)?;
                mesh.slots.insert(slot.name.clone(), slot);
                continue;
            }
            let name = self.read_str()?;
            let order = self.read_u32()?;
            let alt_count = self.read_len()?;
            let mut alternatives = Vec::with_capacity(alt_count.min(self.remaining()));
            for _ in 0..alt_count {
                alternatives.push(self.read_str()?);
            }
            let active = self.read_opt_str()?;
            mesh.slots.insert(name.clone(), Slot::of_parts(&name, order, &alternatives, active));
        }

        let ref_count = self.read_len()?;
        for _ in 0..ref_count {
            let name = self.read_str()?;
            let view = match self.read_u8()? {
                0 => View::Front,
                1 => View::Side,
                other => return Err(format!("gmesh unknown reference view {other}")),
            };
            let path = self.read_str()?;
            let source = self.read_str()?;
            let licence = self.read_str()?;
            let width = self.read_len()?;
            let height = self.read_len()?;
            let cells = self.read_bytes()?;
            let luma = self.read_bytes()?;
            mesh.references.insert(
                name,
                Arc::new(Reference {
                    view,
                    path,
                    source,
                    licence,
                    width,
                    height,
                    cells,
                    luma,
                }),
            );
        }

        mesh.multires = match self.read_u8()? {
            0 => None,
            1 => {
                let levels = self.read_len()?;
                let active = match self.read_u8()? {
                    0 => Level::Low,
                    1 => Level::High,
                    other => return Err(format!("gmesh unknown multires level {other}")),
                };
                let rest = self.read_point_map()?;
                let other = Box::new(self.read_mesh_body()?);
                Some(Multires {
                    levels,
                    active,
                    other,
                    rest,
                })
            }
            other => return Err(format!("gmesh invalid multires tag {other}")),
        };

        let mask_count = self.read_len()?;
        let mut prev_m = 0_u64;
        for _ in 0..mask_count {
            let dv = self.read_var_u64()?;
            let v = prev_m.checked_add(dv).ok_or("gmesh mask id overflow")?;
            prev_m = v;
            mesh.mask.insert(v, self.read_f64()?);
        }

        let group_count = self.read_len()?;
        for _ in 0..group_count {
            let name = self.read_str()?;
            let entry_count = self.read_len()?;
            let mut g = BTreeMap::new();
            let mut prev_g = 0_u64;
            for _ in 0..entry_count {
                let dv = self.read_var_u64()?;
                let v = prev_g.checked_add(dv).ok_or("gmesh group id overflow")?;
                prev_g = v;
                g.insert(v, self.read_f64()?);
            }
            mesh.groups.insert(name, g);
        }

        let active_count = self.read_len()?;
        mesh.active_groups
            .reserve(active_count.min(self.remaining()));
        for _ in 0..active_count {
            mesh.active_groups.push(self.read_str()?);
        }

        let gm_count = self.read_len()?;
        for _ in 0..gm_count {
            let name = self.read_str()?;
            let axis = self.read_len()?;
            let tolerance = self.read_f64()?;
            mesh.group_mirror.insert(name, Mirror { axis, tolerance });
        }

        mesh.live_mirror = match self.read_u8()? {
            0 => None,
            1 => Some(LiveMirror {
                axis: self.read_len()?,
                keep_positive: self.read_u8()? != 0,
                weld: self.read_f64()?,
            }),
            other => return Err(format!("gmesh invalid live_mirror tag {other}")),
        };

        let cp_count = self.read_len()?;
        for _ in 0..cp_count {
            let name = self.read_str()?;
            let parent = self.read_opt_str()?;
            let note = self.read_str()?;
            let score = match self.read_u8()? {
                0 => None,
                1 => Some(self.read_f64()?),
                other => return Err(format!("gmesh invalid score tag {other}")),
            };
            let order = self.read_u64()?;
            let cp_mesh = match self.read_u8()? {
                0 => None,
                1 => Some(Arc::new(self.read_mesh_body()?)),
                other => return Err(format!("gmesh invalid checkpoint mesh tag {other}")),
            };
            mesh.checkpoints.insert(
                name,
                Checkpoint {
                    mesh: cp_mesh,
                    parent,
                    note,
                    score,
                    order,
                },
            );
        }
        mesh.current_checkpoint = self.read_opt_str()?;

        mesh.feature_lines = self.read_edge_set()?;
        mesh.texture = self.read_opt_str()?;

        let aux_json = self.read_str()?;
        let aux = parse(&aux_json)?;
        if let Some(links) = aux.get("links") {
            mesh.links = crate::links::Links::from_document(links)?;
        }
        mesh.links.texture_key = aux.get("texture_key").and_then(Value::as_str).map(genos_assets::Key::parse).transpose()?;
        if let Some(Value::Object(pairs)) = aux.get("part_materials") {
            for (name, value) in pairs {
                let material = crate::parts::MaterialRef::from_json(value).map_err(|e| format!("gmesh part {name}: material: {e}"))?;
                mesh.parts.get_mut(name).ok_or_else(|| format!("gmesh part_materials names {name}, which is not a part"))?.material = Some(material);
            }
        }
        if let Some(Value::Object(pairs)) = aux.get("part_textures") {
            for (name, value) in pairs {
                let path = value.as_str().ok_or_else(|| format!("gmesh part_textures.{name} is a path"))?;
                mesh.part_textures.insert(name.clone(), path.to_owned());
            }
        }
        crate::regions::regions_from(&aux, &mut mesh)?;
        mesh.subject = aux
            .get("subject")
            .filter(|v| v.get("primary_ref").is_some())
            .map(crate::subject::Subject::from_value);

        mesh.next_vertex = self.read_u64()?;
        mesh.next_face = self.read_u64()?;
        mesh.keep_ids_ahead();

        Ok(mesh)
    }
}
