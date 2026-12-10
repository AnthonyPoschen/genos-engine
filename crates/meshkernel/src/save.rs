//! Save a document to a file and load it back, so a server restart doesn't
//! lose work. Everything the mesh holds is kept: the model with its UVs,
//! objects and rig, animation clips, seams, parts, the selection and the named selections, clothing slots, reference
//! silhouettes, and a multires level with the other level and its rest
//! positions. The journal (undo history) is not kept.

use std::collections::{BTreeMap, BTreeSet};

use genos_json::{array, encode, float, object, parse, string, Value};
use genos_meshcheck::model::{Bone, BoneDriver, CorrectiveShape, Driver, Influence, Object};

use crate::group_mirror::{LiveMirror, Mirror};
use crate::layers::Slot;
use crate::multires::{Level, Multires};
use crate::parts::{Part, Relation};
use crate::reference::{Reference, View};
use crate::select::{Mode, Selection};
use crate::Mesh;

const FORMAT: &str = "genos-mesh-document";
const VERSION: i64 = 1;

fn id(value: u64) -> Value {
    genos_json::int(i64::try_from(value).unwrap_or(i64::MAX))
}

fn ids(values: impl IntoIterator<Item = u64>) -> Value {
    array(values.into_iter().map(id).collect())
}

fn floats(values: &[f64]) -> Value {
    array(values.iter().map(|x| float(*x)).collect())
}

fn hex(bytes: &[u8]) -> Value {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    string(out)
}

fn optional(value: Option<&str>) -> Value {
    value.map_or(Value::Null, string)
}

fn point_list(map: &BTreeMap<u64, [f64; 3]>) -> Value {
    array(
        map.iter()
            .map(|(i, p)| array(vec![id(*i), float(p[0]), float(p[1]), float(p[2])]))
            .collect(),
    )
}

fn color_value(color: Option<[f64; 3]>) -> Value {
    color.map_or(Value::Null, |c| array(c.iter().map(|v| float(*v)).collect()))
}

fn parts_value(mesh: &Mesh) -> Vec<Value> {
    mesh
        .parts
        .values()
        .map(|p| {
            let relation = match &p.relation {
                Relation::Unique => object([("kind", string("unique"))]),
                Relation::Mirrored { of, axis, w } => object([
                    ("kind", string("mirrored")),
                    ("of", string(of.clone())),
                    ("axis", id(u64::try_from(*axis).unwrap_or(0))),
                    ("w", float(*w)),
                ]),
                Relation::Instance { of } => {
                    object([("kind", string("instance")), ("of", string(of.clone()))])
                }
            };
            object([
                ("name", string(p.name.clone())),
                ("parent", optional(p.parent.as_deref())),
                ("vertices", ids(p.vertices.iter().copied())),
                ("relation", relation),
                ("color", color_value(p.color)),
                ("material", p.material.as_ref().map_or(Value::Null, crate::parts::MaterialRef::to_json)),
            ])
        })
        .collect()
}

fn parts_from(value: &Value, mesh: &mut Mesh) -> Result<(), String> {
    for p in list(value, "parts")? {
        let r = p.get("relation").ok_or("a part has a relation")?;
        let relation = match text(r, "kind")?.as_str() {
            "unique" => Relation::Unique,
            "mirrored" => Relation::Mirrored {
                of: text(r, "of")?,
                axis: size_of(r, "axis")?,
                w: r.get("w").map_or(Ok(0.0), number)?,
            },
            "instance" => Relation::Instance { of: text(r, "of")? },
            other => return Err(format!("unknown part relation {other}")),
        };
        let name = text(p, "name")?;
        let material = p
            .get("material")
            .filter(|v| !v.is_null())
            .map(crate::parts::MaterialRef::from_json)
            .transpose()
            .map_err(|e| format!("part {name}: material: {e}"))?;
        mesh.parts.insert(
            name.clone(),
            Part {
                name,
                parent: maybe_text(p, "parent"),
                vertices: id_list(p.get("vertices").ok_or("a part has vertices")?)?
                    .into_iter()
                    .collect(),
                relation,
                color: color_from(p.get("color"))?,
                material,
            },
        );
    }
    Ok(())
}

pub(crate) fn selection_value(s: &Selection) -> Value {
    let mode = match s.mode {
        Mode::Vertex => "vertex",
        Mode::Edge => "edge",
        Mode::Face => "face",
    };
    object([
        ("mode", string(mode)),
        ("vertices", ids(s.vertices.iter().copied())),
        ("edges", array(s.edges.iter().map(|e| ids(e.iter().copied())).collect())),
        ("faces", ids(s.faces.iter().copied())),
    ])
}

pub(crate) fn selection_from(s: &Value) -> Result<Selection, String> {
    Ok(Selection {
        mode: match text(s, "mode")?.as_str() {
            "vertex" => Mode::Vertex,
            "edge" => Mode::Edge,
            _ => Mode::Face,
        },
        vertices: id_list(s.get("vertices").ok_or("no selected vertices")?)?.into_iter().collect(),
        edges: list(s, "edges")?.iter().map(edge).collect::<Result<BTreeSet<_>, _>>()?,
        faces: id_list(s.get("faces").ok_or("no selected faces")?)?.into_iter().collect(),
    })
}

fn mesh_value(mesh: &Mesh) -> Value {
    // Every field is named, so a new one does not compile until it is
    // handled. A field bound to `_` is written below by a helper that reads
    // `mesh`. Clips went unsaved while their doc comment said they were kept.
    let Mesh {
        model: m,
        seams,
        clips: _,
        parts: _,
        part_seams: _,
        selection,
        slots: _,
        references,
        multires,
        mask: _,
        saved_selections,
        groups: _,
        active_groups: _,
        group_mirror: _,
        live_mirror: _,
        checkpoints: _,
        current_checkpoint: _,
        regions: _,
        feature_lines: _,
        subject,
        texture: _,
        part_textures: _, // written below with the texture
        links: _, // saved beside the mesh by save_text
        settings: _, // a session value; not saved
        sculpt_index: _, // rebuilt on demand; not saved
        record: _, // only while the store records an edit
        live_pairs: _, // rebuilt on demand; not saved
        next_vertex,
        next_face,
    } = mesh;
    let parts = parts_value(mesh);
    let references = references
        .iter()
        .map(|(name, r)| {
            object([
                ("name", string(name.clone())),
                (
                    "view",
                    string(match r.view {
                        View::Front => "front",
                        View::Side => "side",
                    }),
                ),
                ("path", string(r.path.clone())),
                ("source", string(r.source.clone())),
                ("licence", string(r.licence.clone())),
                ("width", id(u64::try_from(r.width).unwrap_or(0))),
                ("height", id(u64::try_from(r.height).unwrap_or(0))),
                ("cells", hex(&r.cells)),
                ("luma", hex(&r.luma)),
            ])
        })
        .collect();
    let multires = multires.as_ref().map_or(Value::Null, |mr| {
        object([
            ("levels", id(u64::try_from(mr.levels).unwrap_or(0))),
            (
                "active",
                string(match mr.active {
                    Level::Low => "low",
                    Level::High => "high",
                }),
            ),
            ("other", mesh_value(&mr.other)),
            ("rest", point_list(&mr.rest)),
        ])
    });
    let mut out = model_value(m);
    if let Value::Object(pairs) = &mut out {
        pairs.extend([
            ("seams".to_owned(), array(seams.iter().map(|e| ids(e.iter().copied())).collect())),
            ("parts".to_owned(), array(parts)),
            ("part_seams".to_owned(), part_seams_value(mesh)),
            ("selection".to_owned(), selection_value(selection)),
            (
                "saved_selections".to_owned(),
                array(saved_selections.iter().map(|(name, s)| object([("name", string(name.clone())), ("selection", selection_value(s))])).collect()),
            ),
            ("slots".to_owned(), slots_value(mesh)),
            ("references".to_owned(), array(references)),
            ("multires".to_owned(), multires),
            ("mask".to_owned(), mask_value(mesh)),
            ("groups".to_owned(), groups_value(mesh)),
            ("checkpoints".to_owned(), checkpoints_value(mesh)),
            ("current_checkpoint".to_owned(), current_value(mesh)),
            ("regions".to_owned(), crate::regions::regions_value(mesh)), ("feature_lines".to_owned(), crate::feature_lines::features_value(mesh)), ("subject".to_owned(), subject.as_ref().map_or(Value::Null, crate::subject::Subject::to_value)),
            ("texture".to_owned(), mesh.texture_value()),
            ("part_textures".to_owned(), Value::Object(mesh.part_textures.iter().map(|(k, v)| (k.clone(), string(v.clone()))).collect())),
            ("clips".to_owned(), crate::clip::clips_value(mesh)),
            ("next_vertex".to_owned(), id(*next_vertex)),
            ("next_face".to_owned(), id(*next_face)),
        ]);
    }
    out
}

fn current_value(mesh: &Mesh) -> Value {
    mesh.current_checkpoint.as_deref().map_or(Value::Null, string)
}

/// The checkpoints: each one's log entry and its snapshot.
fn checkpoints_value(mesh: &Mesh) -> Value {
    array(
        mesh.checkpoints
            .iter()
            .map(|(name, c)| {
                object([
                    ("name", string(name)),
                    ("parent", c.parent.as_deref().map_or(Value::Null, string)),
                    ("note", string(&c.note)),
                    ("score", c.score.map_or(Value::Null, float)),
                    ("order", id(c.order)),
                    ("mesh", c.mesh.as_ref().map_or(Value::Null, |m| mesh_value(m))),
                ])
            })
            .collect(),
    )
}

/// The checkpoints, absent from files saved before they were kept.
fn checkpoints_from(value: &Value, mesh: &mut Mesh) -> Result<(), String> {
    if value.get("checkpoints").is_some() {
        for c in list(value, "checkpoints")? {
            let optional = |key: &str| c.get(key).and_then(Value::as_str).map(str::to_owned);
            mesh.checkpoints.insert(
                text(c, "name")?,
                crate::checkpoint::Checkpoint {
                    mesh: match c.get("mesh") {
                        None | Some(Value::Null) => None,
                        Some(m) => Some(std::sync::Arc::new(mesh_from(m)?)),
                    },
                    parent: optional("parent"),
                    note: optional("note").unwrap_or_default(),
                    score: c.get("score").and_then(Value::as_f64),
                    order: c.get("order").map_or(Ok(0), whole)?,
                },
            );
        }
    }
    mesh.current_checkpoint = value
        .get("current_checkpoint")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Ok(())
}

fn groups_value(mesh: &Mesh) -> Value {
    let axis = |a: usize| id(u64::try_from(a).unwrap_or(0));
    let list = array(
        mesh.groups
            .iter()
            .map(|(name, g)| {
                let flag = mesh.group_mirror.get(name).map_or(Value::Null, |m| array(vec![axis(m.axis), float(m.tolerance)]));
                array(vec![
                    string(name.clone()),
                    array(g.iter().map(|(v, w)| array(vec![id(*v), float(*w)])).collect()),
                    flag,
                ])
            })
            .collect(),
    );
    let live = mesh.live_mirror.map_or(Value::Null, |l| array(vec![axis(l.axis), Value::Bool(l.keep_positive), float(l.weld)]));
    object([
        ("list", list),
        ("active", array(mesh.active_groups.iter().map(|n| string(n.clone())).collect())),
        ("live_mirror", live),
    ])
}

/// Groups and the active set, absent from files saved before they existed.
fn groups_from(value: &Value, mesh: &mut Mesh) -> Result<(), String> {
    let Some(state) = value.get("groups") else { return Ok(()) };
    for entry in list(state, "list")? {
        let r = entry.as_array().ok_or("a group is [name, [[vertex, weight]], mirror]")?;
        let name = r.first().and_then(Value::as_str).ok_or("a group has a name")?;
        let mut g = BTreeMap::new();
        for pair in r.get(1).and_then(Value::as_array).ok_or("a group lists its vertices")? {
            let [vertex, weight] = pair.as_array().ok_or("a group entry is [vertex, weight]")? else {
                return Err("a group entry is [vertex, weight]".into());
            };
            g.insert(whole(vertex)?, number(weight)?);
        }
        mesh.groups.insert(name.to_owned(), g);
        if let Some([axis, tolerance]) = r.get(2).and_then(Value::as_array) {
            let axis = usize::try_from(whole(axis)?).map_err(|e| e.to_string())?;
            mesh.group_mirror.insert(name.to_owned(), Mirror { axis, tolerance: number(tolerance)? });
        }
    }
    if let Some([axis, keep, weld]) = state.get("live_mirror").and_then(Value::as_array) {
        mesh.live_mirror = Some(LiveMirror {
            axis: usize::try_from(whole(axis)?).map_err(|e| e.to_string())?,
            keep_positive: keep.as_bool().unwrap_or(true),
            weld: number(weld)?,
        });
    }
    if let Some(names) = state.get("active").and_then(Value::as_array) {
        mesh.active_groups = names.iter().filter_map(Value::as_str).map(str::to_owned).collect();
    }
    Ok(())
}

fn mask_value(mesh: &Mesh) -> Value {
    array(
        mesh.mask
            .iter()
            .map(|(v, m)| array(vec![id(*v), float(*m)]))
            .collect(),
    )
}

/// The mask, absent from files saved before it existed.
fn mask_from(value: &Value, mesh: &mut Mesh) -> Result<(), String> {
    if value.get("mask").is_some() {
        for pair in list(value, "mask")? {
            let r = row(pair, 2)?;
            mesh.mask.insert(whole(&r[0])?, number(&r[1])?);
        }
    }
    Ok(())
}

fn slots_value(mesh: &Mesh) -> Value {
    array(mesh.slots.values().map(Slot::to_json).collect())
}

fn model_value(m: &genos_meshcheck::Model) -> Value {
    object([
        ("vertices", point_list(&m.vertices)),
        (
            "faces",
            array(
                m.faces
                    .iter()
                    .map(|(i, c)| array(vec![id(*i), ids(c.iter().copied())]))
                    .collect(),
            ),
        ),
        (
            "uvs",
            array(
                m.uvs
                    .iter()
                    .flat_map(|(f, corners)| {
                        corners.iter().map(move |(v, uv)| {
                            array(vec![id(*f), id(*v), float(uv[0]), float(uv[1])])
                        })
                    })
                    .collect(),
            ),
        ),
        (
            "objects",
            array(
                m.objects
                    .iter()
                    .map(|(i, o)| {
                        array(vec![
                            id(*i),
                            string(o.name.clone()),
                            ids(o.vertices.iter().copied()),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "bones",
            array(
                m.bones
                    .iter()
                    .map(|b| {
                        object([
                            ("name", string(b.name.clone())),
                            ("parent", optional(b.parent.as_deref())),
                            ("position", floats(&b.position)),
                            ("tail", b.tail.map_or(Value::Null, |t| floats(&t))),
                            ("dqs_blend", float(b.dqs_blend)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "weights",
            array(
                m.weights
                    .iter()
                    .map(|(v, list)| {
                        array(vec![
                            id(*v),
                            array(
                                list.iter()
                                    .map(|i| array(vec![string(i.bone.clone()), float(i.weight)]))
                                    .collect(),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "correctives",
            array(
                m.correctives
                    .iter()
                    .map(|c| match &c.driver {
                        Driver::Bone(d) => object([
                            ("name", string(c.name.clone())),
                            ("bone", string(d.bone.clone())),
                            ("axis", floats(&d.axis)),
                            ("trigger_deg", float(d.trigger_deg)),
                            ("falloff_deg", float(d.falloff_deg)),
                            ("deltas", point_list(&c.deltas)),
                        ]),
                        Driver::Slots => object([
                            ("name", string(c.name.clone())),
                            ("driver", string("slots")),
                            ("deltas", point_list(&c.deltas)),
                        ]),
                    })
                    .collect(),
            ),
        ),
    ])
}

fn list<'a>(value: &'a Value, key: &str) -> Result<&'a [Value], String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{key} is missing or not a list"))
}

fn text(value: &Value, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{key} is missing or not text"))
}

fn maybe_text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn whole(value: &Value) -> Result<u64, String> {
    value
        .as_u64()
        .ok_or_else(|| "an id is a whole number".to_owned())
}

fn number(value: &Value) -> Result<f64, String> {
    value
        .as_f64()
        .ok_or_else(|| "a coordinate is a number".to_owned())
}

fn row(value: &Value, len: usize) -> Result<&[Value], String> {
    value
        .as_array()
        .filter(|a| a.len() == len)
        .ok_or_else(|| format!("expected a list of {len}"))
}

fn id_list(value: &Value) -> Result<Vec<u64>, String> {
    value
        .as_array()
        .ok_or("ids are a list")?
        .iter()
        .map(whole)
        .collect()
}

fn three(value: &Value) -> Result<[f64; 3], String> {
    let r = row(value, 3)?;
    Ok([number(&r[0])?, number(&r[1])?, number(&r[2])?])
}

fn points(value: &Value, key: &str) -> Result<BTreeMap<u64, [f64; 3]>, String> {
    list(value, key)?
        .iter()
        .map(|p| {
            let r = row(p, 4)?;
            Ok((
                whole(&r[0])?,
                [number(&r[1])?, number(&r[2])?, number(&r[3])?],
            ))
        })
        .collect()
}

fn bytes(value: &Value, key: &str) -> Result<Vec<u8>, String> {
    let s = text(value, key)?;
    (0..s.len() / 2)
        .map(|i| {
            s.get(i * 2..i * 2 + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or_else(|| format!("{key} is not hex"))
        })
        .collect()
}

fn size_of(value: &Value, key: &str) -> Result<usize, String> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| format!("{key} is a whole number"))
}

fn edge(value: &Value) -> Result<[u64; 2], String> {
    let r = row(value, 2)?;
    Ok([whole(&r[0])?, whole(&r[1])?])
}

fn mesh_from(value: &Value) -> Result<Mesh, String> {
    let mut mesh = Mesh::new();
    model_from(value, &mut mesh.model)?;
    extras_from(value, &mut mesh)?;
    Ok(mesh)
}

fn model_from(value: &Value, m: &mut genos_meshcheck::Model) -> Result<(), String> {
    m.vertices = points(value, "vertices")?;
    for f in list(value, "faces")? {
        let r = row(f, 2)?;
        m.faces.insert(whole(&r[0])?, id_list(&r[1])?);
    }
    for uv in list(value, "uvs")? {
        let r = row(uv, 4)?;
        m.uvs
            .entry(whole(&r[0])?)
            .or_default()
            .insert(whole(&r[1])?, [number(&r[2])?, number(&r[3])?]);
    }
    for o in list(value, "objects")? {
        let r = row(o, 3)?;
        let name = r[1].as_str().ok_or("an object name is text")?.to_owned();
        m.objects.insert(
            whole(&r[0])?,
            Object {
                name,
                vertices: id_list(&r[2])?,
            },
        );
    }
    for b in list(value, "bones")? {
        let dqs_blend = match b.get("dqs_blend") {
            None | Some(Value::Null) => 1.0,
            Some(v) => number(v)?.clamp(0.0, 1.0),
        };
        m.bones.push(Bone {
            name: text(b, "name")?,
            parent: maybe_text(b, "parent"),
            position: three(b.get("position").ok_or("a bone has a position")?)?,
            tail: match b.get("tail") {
                None | Some(Value::Null) => None,
                Some(t) => Some(three(t)?),
            },
            dqs_blend,
        });
    }
    for w in list(value, "weights")? {
        let r = row(w, 2)?;
        let influences = r[1]
            .as_array()
            .ok_or("weights are a list")?
            .iter()
            .map(|i| {
                let pair = row(i, 2)?;
                Ok(Influence {
                    bone: pair[0].as_str().ok_or("a weight names a bone")?.to_owned(),
                    weight: number(&pair[1])?,
                })
            })
            .collect::<Result<_, String>>()?;
        m.weights.insert(whole(&r[0])?, influences);
    }
    if value.get("correctives").is_some() {
        for c in list(value, "correctives")? {
            let driver = match c.get("driver").and_then(Value::as_str) {
                Some("slots") => Driver::Slots,
                None | Some("bone") => Driver::Bone(BoneDriver {
                    bone: text(c, "bone")?,
                    axis: three(c.get("axis").ok_or("a corrective shape has an axis")?)?,
                    trigger_deg: number(c.get("trigger_deg").ok_or("a corrective shape has trigger_deg")?)?,
                    falloff_deg: c.get("falloff_deg").map_or(Ok(0.0), number)?,
                }),
                Some(other) => return Err(format!("a corrective shape's driver is bone or slots, not {other}")),
            };
            m.correctives.push(CorrectiveShape { name: text(c, "name")?, driver, deltas: points(c, "deltas")? });
        }
    }
    Ok(())
}

fn color_from(value: Option<&Value>) -> Result<Option<[f64; 3]>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(c) => {
            let c = row(c, 3)?;
            Ok(Some([number(&c[0])?, number(&c[1])?, number(&c[2])?]))
        }
    }
}

fn extras_from(value: &Value, mesh: &mut Mesh) -> Result<(), String> {
    mesh.seams = list(value, "seams")?.iter().map(edge).collect::<Result<_, _>>()?;
    parts_from(value, mesh)?;
    part_seams_from(value, mesh)?;
    mesh.selection = selection_from(value.get("selection").ok_or("no selection")?)?;
    // A document saved before named selections were kept has none.
    for saved in value.get("saved_selections").and_then(Value::as_array).map_or(&[][..], |l| l) {
        let selection = selection_from(saved.get("selection").ok_or("a saved selection has a selection")?)?;
        mesh.saved_selections.insert(text(saved, "name")?, selection);
    }
    for s in list(value, "slots")? {
        let slot = Slot::from_json(s)?;
        mesh.slots.insert(slot.name.clone(), slot);
    }
    for r in list(value, "references")? {
        mesh.references.insert(
            text(r, "name")?,
            std::sync::Arc::new(Reference {
                view: if text(r, "view")? == "side" {
                    View::Side
                } else {
                    View::Front
                },
                path: text(r, "path")?,
                source: text(r, "source")?,
                licence: text(r, "licence")?,
                width: size_of(r, "width")?,
                height: size_of(r, "height")?,
                cells: bytes(r, "cells")?,
                luma: bytes(r, "luma")?,
            }),
        );
    }
    mesh.multires = match value.get("multires") {
        None | Some(Value::Null) => None,
        Some(mr) => Some(Multires {
            levels: size_of(mr, "levels")?,
            active: Level::parse(&text(mr, "active")?)?,
            other: Box::new(mesh_from(
                mr.get("other").ok_or("multires has no other level")?,
            )?),
            rest: points(mr, "rest")?,
        }),
    };
    mask_from(value, mesh)?;
    groups_from(value, mesh)?;
    checkpoints_from(value, mesh)?;
    crate::regions::regions_from(value, mesh)?;
    crate::feature_lines::features_from(value, mesh)?; mesh.subject = value.get("subject").filter(|v| v.get("primary_ref").is_some()).map(crate::subject::Subject::from_value);
    match value.get("texture") {
        None | Some(Value::Null) => mesh.texture = None,
        Some(t) => {
            let found = genos_assets::AssetRef::from_json(t).or_else(|_| t.as_str().map(genos_assets::AssetRef::path).ok_or("texture is a path"))?;
            mesh.texture = Some(found.path);
            mesh.links.texture_key = found.key;
        }
    }
    mesh.part_textures = match value.get("part_textures") {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(Value::Object(pairs)) => pairs.iter().map(|(k, v)| v.as_str().map(|p| (k.clone(), p.to_owned())).ok_or_else(|| format!("part_textures.{k} is a path"))).collect::<Result<_, String>>()?,
        Some(_) => return Err("part_textures is an object of part name to image path".into()),
    };
    crate::clip::clips_from(value, mesh)?;
    mesh.next_vertex = value.get("next_vertex").map_or(Ok(1), whole)?;
    mesh.next_face = value.get("next_face").map_or(Ok(1), whole)?;
    mesh.keep_ids_ahead();
    Ok(())
}

/// True when `path` ends in `.gmesh` (case-insensitive).
#[must_use]
pub fn is_binary_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gmesh"))
}

impl Mesh {
    /// The whole document as JSON text.
    #[must_use]
    pub fn save_text(&self) -> String {
        let mut pairs = vec![("format".to_owned(), string(FORMAT)), ("version".to_owned(), genos_json::int(VERSION))];
        pairs.extend(self.links.fields());
        pairs.push(("mesh".to_owned(), mesh_value(self)));
        encode(&Value::Object(pairs))
    }

    /// A document read back from [`Mesh::save_text`].
    ///
    /// # Errors
    /// Not JSON, another format or a newer version, or a malformed field.
    pub fn load_text(text_in: &str) -> Result<Mesh, String> {
        let root = parse(text_in)?;
        if root.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err(format!("not a {FORMAT} file"));
        }
        if root
            .get("version")
            .and_then(Value::as_i64)
            .is_none_or(|v| v > VERSION)
        {
            return Err(format!("this reads {FORMAT} version {VERSION} and older"));
        }
        let texture_key = |m: &Mesh| m.links.texture_key.clone();
        let mut mesh = mesh_from(root.get("mesh").ok_or("no mesh in the file")?)?;
        let key = texture_key(&mesh);
        mesh.links = crate::links::Links::from_document(&root)?;
        mesh.links.texture_key = key;
        Ok(mesh)
    }

    /// The whole document in the deterministic binary `.gmesh` format.
    #[must_use]
    pub fn save_binary(&self) -> Vec<u8> {
        crate::binary::encode_mesh(self)
    }

    /// A document read back from [`Mesh::save_binary`] or [`crate::binary::encode_model`].
    ///
    /// # Errors
    /// Invalid magic, unsupported version, or truncated/malformed payload.
    pub fn load_binary(bytes_in: &[u8]) -> Result<Mesh, String> {
        crate::binary::decode_mesh(bytes_in)
    }

    /// Save the document to `path`, choosing binary `.gmesh` when `path` ends
    /// in `.gmesh` and JSON text otherwise. Returns the number of bytes written.
    ///
    /// # Errors
    /// Parent directories cannot be created or the file cannot be written.
    pub fn save_file(&self, path: &std::path::Path) -> Result<usize, String> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("could not make {}: {e}", dir.display()))?;
        }
        let key = self.key_for_save(path)?;
        if is_binary_path(path) {
            // Stream to a file beside the target, then move it over the
            // target: no copy of the file is held in memory, and a failed
            // write leaves the old file as it was.
            let mut part = path.as_os_str().to_owned();
            part.push(".part");
            let part = std::path::PathBuf::from(part);
            let fail = |e: std::io::Error| {
                let _ = std::fs::remove_file(&part);
                format!("could not write {}: {e}", path.display())
            };
            let file = std::fs::File::create(&part).map_err(fail)?;
            let mut sink = std::io::BufWriter::new(file);
            let bytes = crate::binary::write_mesh(self, key.as_ref(), &mut sink).map_err(fail)?;
            drop(sink);
            std::fs::rename(&part, path).map_err(fail)?;
            Ok(bytes)
        } else {
            let text_out = match &key {
                None => self.save_text(),
                Some(key) => genos_assets::key::set_json_key(&self.save_text(), key)?,
            };
            std::fs::write(path, &text_out)
                .map_err(|e| format!("could not write {}: {e}", path.display()))?;
            Ok(text_out.len())
        }
    }

    /// Load a document from `path`. Files ending in `.gmesh` or starting with
    /// the `GMESH001` magic header decode as binary; all other files decode as
    /// JSON text.
    ///
    /// # Errors
    /// The file cannot be read or fails binary/JSON decoding.
    pub fn load_file(path: &std::path::Path) -> Result<Mesh, String> {
        let data = std::fs::read(path)
            .map_err(|e| format!("could not read {}: {e}", path.display()))?;
        if is_binary_path(path) || crate::binary::has_magic(&data) {
            return Self::load_binary(&data);
        }
        let text_in = std::str::from_utf8(&data)
            .map_err(|e| format!("could not read {} as UTF-8: {e}", path.display()))?;
        Self::load_text(text_in)
    }
}

fn part_seams_value(mesh: &Mesh) -> Value {
    array(
        mesh.part_seams
            .values()
            .map(|seam| {
                object([
                    ("name", string(seam.name.clone())),
                    ("sides", array(seam.sides.iter().map(|x| string(x.clone())).collect())),
                    ("ring", ids(seam.ring.iter().copied())),
                ])
            })
            .collect(),
    )
}

/// Part seams, when the file has them (older files do not).
fn part_seams_from(value: &Value, mesh: &mut Mesh) -> Result<(), String> {
    if let Some(Value::Array(seams)) = value.get("part_seams") {
        for seam in seams {
            let sides = list(seam, "sides")?;
            let side = |k: usize| {
                sides
                    .get(k)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or("a part seam has two sides")
            };
            let name = text(seam, "name")?;
            mesh.part_seams.insert(
                name.clone(),
                crate::part_seams::PartSeam {
                    name,
                    sides: [side(0)?, side(1)?],
                    ring: id_list(seam.get("ring").ok_or("a part seam has a ring")?)?,
                },
            );
        }
    }
    Ok(())
}
