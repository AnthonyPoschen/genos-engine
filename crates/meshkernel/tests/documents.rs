//! Native documents: edited by command objects, with a revision, a journal
//! and undo that never reach another document.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::{starting_mesh, Documents};

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn open(docs: &mut Documents, name: &str, spec: &str) -> u64 {
    let mesh = starting_mesh(&json(spec)).unwrap_or_default();
    docs.open(name, mesh).unwrap_or(0)
}

fn run(docs: &mut Documents, name: &str, command: &str) -> Result<Value, String> {
    docs.execute(name, "agent", &json(command), None)
}

fn faces(docs: &mut Documents, name: &str) -> u64 {
    run(docs, name, r#"{"command":"describe"}"#).ok().and_then(|v| v.get("faces").and_then(Value::as_u64)).unwrap_or(0)
}

const CUBE: &str = r#"{"primitive":{"kind":"cuboid","size":[2,2,2]}}"#;

#[test]
fn a_document_opens_from_a_primitive_and_describes_itself() {
    let mut docs = Documents::new();
    assert_eq!(open(&mut docs, "crate", CUBE), 1);
    let said = run(&mut docs, "crate", r#"{"command":"describe"}"#).unwrap_or(Value::Null);
    assert_eq!(said.get("vertices").and_then(Value::as_u64), Some(8));
    assert_eq!(said.get("boundary_loops").and_then(Value::as_u64), Some(0));
    assert_eq!(said.get("failures").and_then(Value::as_array).map(<[Value]>::len), Some(0));
    assert_eq!(docs.revision("crate"), Ok(1), "a read does not move the revision");
    assert_eq!(docs.journal("crate").map(|j| j.len()), Ok(0));
}

#[test]
fn two_documents_are_edited_alternately_and_undo_touches_one() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    open(&mut docs, "b", CUBE);
    let face6 = r#"{"command":"select","by":"ids","mode":"face","faces":[6]}"#;
    run(&mut docs, "a", &format!(r#"[{face6},{{"command":"select_extrude","distance":1}}]"#)).ok();
    run(&mut docs, "b", &format!(r#"[{face6},{{"command":"select_inset","amount":0.5}}]"#)).ok();
    run(&mut docs, "a", r#"[{"command":"select","by":"ids","mode":"edge","edges":[[1,2]]},{"command":"select_loop_cut","position":0.5}]"#).ok();
    // The ring now also runs over the raised panel: 6 more faces, not 4.
    assert_eq!((faces(&mut docs, "a"), faces(&mut docs, "b")), (16, 10));
    assert_eq!((docs.revision("a"), docs.revision("b")), (Ok(3), Ok(2)));
    docs.undo("a", "agent").ok();
    assert_eq!((faces(&mut docs, "a"), faces(&mut docs, "b")), (10, 10));
    assert_eq!((docs.revision("a"), docs.revision("b")), (Ok(4), Ok(2)));
    let journal = docs.journal("a").unwrap_or_default();
    let names: Vec<&str> = journal.iter().flat_map(|e| e.commands.iter().map(String::as_str)).collect();
    assert_eq!(names, ["select", "select_extrude", "select", "select_loop_cut", "undo"]);
}

#[test]
fn a_list_is_one_edit_and_a_refusal_puts_everything_back() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    let ok = r#"[{"command":"select","by":"ids","mode":"face","faces":[6]},{"command":"select_extrude","distance":1},{"command":"select_inset","amount":0.5}]"#;
    let reply = run(&mut docs, "a", ok).unwrap_or(Value::Null);
    assert_eq!(reply.get("replies").and_then(Value::as_array).map(<[Value]>::len), Some(3));
    assert_eq!(docs.revision("a"), Ok(2));
    assert_eq!(docs.journal("a").map(|j| j.len()), Ok(1));
    let bad = r#"[{"command":"select","by":"ids","mode":"face","faces":[1]},{"command":"select_extrude","distance":1},{"command":"select","by":"none"},{"command":"select_delete"}]"#;
    let before = faces(&mut docs, "a");
    let err = run(&mut docs, "a", bad).err().unwrap_or_default();
    assert!(err.contains("command 4") && err.contains("nothing changed"), "{err}");
    assert_eq!(faces(&mut docs, "a"), before);
    assert_eq!(docs.revision("a"), Ok(2));
}

#[test]
fn a_stale_revision_is_refused_with_the_current_one() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    run(&mut docs, "a", r#"{"command":"flip_faces","faces":[1]}"#).ok();
    let err = docs.execute("a", "agent", &json(r#"{"command":"describe"}"#), Some(1)).err().unwrap_or_default();
    assert!(err.contains("revision 2"), "{err}");
}

#[test]
fn primitives_compose_by_add_primitive_then_symmetrize() {
    let mut docs = Documents::new();
    open(&mut docs, "m", "{}");
    assert!(run(&mut docs, "m", r#"{"command":"add_primitive","primitive":{"kind":"grid","width":2,"depth":2,"cells_x":2,"cells_z":2},"at":[1,0,0]}"#).is_ok());
    run(&mut docs, "m", r#"{"command":"symmetrize","axis":"x"}"#).ok();
    let said = run(&mut docs, "m", r#"{"command":"describe"}"#).unwrap_or(Value::Null);
    assert_eq!(said.get("faces").and_then(Value::as_u64), Some(8));
    assert_eq!(said.get("vertices").and_then(Value::as_u64), Some(15));
    assert_eq!(said.get("boundary_loops").and_then(Value::as_u64), Some(1));
}

#[test]
fn add_primitive_still_accepts_position_as_at() {
    let mut docs = Documents::new();
    open(&mut docs, "m", "{}");
    assert!(run(&mut docs, "m", r#"{"command":"add_primitive","primitive":{"kind":"grid","width":2,"depth":2,"cells_x":2,"cells_z":2},"position":[1,0,0]}"#).is_ok());
    let said = run(&mut docs, "m", r#"{"command":"describe"}"#).unwrap_or(Value::Null);
    assert_eq!(said.get("faces").and_then(Value::as_u64), Some(4));
    let err = run(&mut docs, "m", r#"{"command":"add_primitive","primitive":{"kind":"grid","width":1,"depth":1,"cells_x":1,"cells_z":1},"at":[0,0,0],"position":[1,0,0]}"#).err().unwrap_or_default();
    assert!(err.contains("at or position"), "{err}");
}

#[test]
fn read_returns_ids_and_positions() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    let said = run(&mut docs, "a", r#"{"command":"read"}"#).unwrap_or(Value::Null);
    assert_eq!(said.get("vertices").and_then(|v| v.get("1")).and_then(Value::as_array).map(<[Value]>::len), Some(3));
    assert_eq!(said.get("faces").and_then(|f| f.get("6")).and_then(Value::as_array).map(<[Value]>::len), Some(4));
}

#[test]
fn bad_requests_are_refused_by_name() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    assert!(docs.open("a", genos_meshkernel::Mesh::new()).is_err());
    assert!(docs.open("", genos_meshkernel::Mesh::new()).is_err());
    assert!(run(&mut docs, "nope", r#"{"command":"describe"}"#).is_err());
    let typo = run(&mut docs, "a", r#"{"command":"select_extrude","face":[6],"distance":1}"#).err().unwrap_or_default();
    assert!(typo.contains("no field face"), "{typo}");
    let unknown = run(&mut docs, "a", r#"{"command":"bevel"}"#).err().unwrap_or_default();
    assert!(unknown.contains("not a native command"), "{unknown}");
    let undo = run(&mut docs, "a", r#"{"command":"undo"}"#).err().unwrap_or_default();
    assert!(undo.contains("mesh.doc_undo"), "{undo}");
    assert!(run(&mut docs, "a", "[]").is_err());
    assert!(docs.undo("a", "agent").is_err());
    assert!(starting_mesh(&json(r#"{"primitive":{"kind":"torus"}}"#)).is_err());
    assert!(starting_mesh(&json(r#"{"primitive":{"kind":"cuboid"},"import":"x"}"#)).is_err());
    assert!(starting_mesh(&json(r#"{"import":"/nonexistent/project"}"#)).is_err());
    assert!(docs.close("a").is_ok());
    assert!(docs.close("a").is_err());
}

#[test]
fn undo_is_exact_and_bounded() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    let before = run(&mut docs, "a", r#"{"command":"read"}"#).unwrap_or(Value::Null);
    run(&mut docs, "a", r#"[{"command":"select","by":"ids","mode":"vertex","vertices":[1,2]},{"command":"select_move","delta":[0.5,0,0]}]"#).ok();
    docs.undo("a", "agent").ok();
    assert_eq!(run(&mut docs, "a", r#"{"command":"read"}"#).unwrap_or(Value::Null), before);
    for _ in 0..70 {
        run(&mut docs, "a", r#"[{"command":"select","by":"ids","mode":"vertex","vertices":[1]},{"command":"select_move","delta":[0.01,0,0]}]"#).ok();
    }
    let mut undone = 0;
    while docs.undo("a", "agent").is_ok() {
        undone += 1;
    }
    assert_eq!(undone, genos_meshkernel::document::HISTORY);
}

#[test]
fn a_bevel_is_a_command_that_journals_and_undoes() {
    let mut docs = Documents::new();
    open(&mut docs, "crate", CUBE);
    // The same primitive opens with the same ids, so its top face names the rim.
    let twin = starting_mesh(&json(CUBE)).unwrap_or_default();
    let top = twin
        .model
        .faces
        .values()
        .find(|c| c.iter().all(|v| twin.model.vertices.get(v).is_some_and(|p| p[1] > 0.0)))
        .cloned()
        .unwrap_or_default();
    assert_eq!(top.len(), 4);
    let rim: Vec<String> = (0..4).map(|i| format!("[{},{}]", top[i], top[(i + 1) % 4])).collect();
    let pick = format!(r#"{{"command":"select","by":"ids","mode":"edge","edges":[{}]}}"#, rim.join(","));
    let command = format!(r#"[{pick},{{"command":"select_bevel","width":0.25}}]"#);
    let said = run(&mut docs, "crate", &command).ok().and_then(|r| r.get("replies").and_then(Value::as_array).and_then(|r| r.get(1)).cloned()).unwrap_or(Value::Null);
    assert_eq!(said.get("added_faces").and_then(Value::as_array).map(<[Value]>::len), Some(4));
    assert_eq!(faces(&mut docs, "crate"), 10);
    assert_eq!(docs.revision("crate"), Ok(2));
    assert_eq!(docs.journal("crate").map(|j| j[0].commands.clone()), Ok(vec!["select".to_string(), "select_bevel".to_string()]));
    let refused = run(&mut docs, "crate", r#"[{"command":"select","by":"ids","mode":"edge","edges":[[1,2]]},{"command":"select_bevel","width":0.25}]"#);
    assert!(refused.is_err(), "a lone edge has nowhere to end");
    assert_eq!(docs.revision("crate"), Ok(2));
    docs.undo("crate", "agent").ok();
    assert_eq!(faces(&mut docs, "crate"), 6);
}

#[test]
fn seams_unwrap_and_pack_are_commands_that_measure_and_undo() {
    let mut docs = Documents::new();
    open(&mut docs, "box", r#"{"primitive":{"kind":"cuboid","size":[2,2,2]}}"#);
    let edges = run(&mut docs, "box", r#"{"command":"read"}"#).ok().and_then(|v| v.get("faces").cloned()).unwrap_or(Value::Null);
    let faces = if let Value::Object(faces) = edges { faces } else { Vec::new() };
    assert_eq!(faces.len(), 6, "read gives the six faces");
    let mut pairs = std::collections::BTreeSet::new();
    for (_, corners) in &faces {
        let ids: Vec<u64> = corners.as_array().unwrap_or(&[]).iter().filter_map(Value::as_u64).collect();
        for (i, &a) in ids.iter().enumerate() {
            let b = ids[(i + 1) % ids.len()];
            pairs.insert((a.min(b), a.max(b)));
        }
    }
    let list: Vec<String> = pairs.iter().map(|(a, b)| format!("[{a},{b}]")).collect();
    let marked = run(&mut docs, "box", &format!(r#"{{"command":"mark_seams","edges":[{}]}}"#, list.join(","))).unwrap_or(Value::Null);
    assert_eq!(marked.get("seams").and_then(Value::as_array).map(<[Value]>::len), Some(12));
    let islands = run(&mut docs, "box", r#"{"command":"islands"}"#).unwrap_or(Value::Null);
    assert_eq!(islands.get("islands").and_then(Value::as_array).map(<[Value]>::len), Some(6));
    let unwrapped = run(&mut docs, "box", r#"{"command":"unwrap_uvs"}"#).unwrap_or(Value::Null);
    let uv = unwrapped.get("uv").cloned().unwrap_or(Value::Null);
    assert_eq!(unwrapped.get("islands").and_then(Value::as_u64), Some(6));
    assert_eq!(unwrapped.get("unmet").and_then(Value::as_u64), Some(0), "within the limits is the default");
    assert_eq!(unwrapped.get("cuts").and_then(|c| c.get("count")).and_then(Value::as_u64), Some(0));
    assert!(uv.get("stretch_max").and_then(Value::as_f64).is_some_and(|s| (s - 1.0).abs() < 1e-6), "{uv:?}");
    assert!(uv.get("texel_ratio").and_then(Value::as_f64).is_some_and(|s| (s - 1.0).abs() < 1e-6), "{uv:?}");
    let bounded = run(&mut docs, "box", r#"{"command":"unwrap_uvs","within":{"stretch":2,"density_ratio":3}}"#).unwrap_or(Value::Null);
    assert_eq!(bounded.get("unmet").and_then(Value::as_u64), Some(0));
    assert_eq!(bounded.get("cuts").and_then(|c| c.get("count")).and_then(Value::as_u64), Some(0), "a cube cut on every edge needs no more cuts");
    assert!(run(&mut docs, "box", r#"{"command":"unwrap_uvs","within":{"stretchh":2}}"#).is_err_and(|e| e.contains("no field stretchh")));
    assert!(run(&mut docs, "box", r#"{"command":"unwrap_uvs","within":false}"#).is_ok_and(|r| r.get("cuts").is_none()), "false is a plain unwrap: no cuts in the reply");
    let packed = run(&mut docs, "box", r#"{"command":"pack_uvs","gap":0.01}"#).unwrap_or(Value::Null);
    assert_eq!(packed.get("uv").and_then(|u| u.get("out_of_range_faces")).and_then(Value::as_u64), Some(0));
    assert!(packed.get("used").and_then(Value::as_f64).is_some_and(|u| u > 0.3 && u < 1.0));
    assert!(run(&mut docs, "box", r#"{"command":"mark_seams","edges":[[1,99]]}"#).is_err_and(|e| e.contains("not an edge") && e.contains("nothing changed")));
    assert!(docs.undo("box", "agent").is_ok() && docs.undo("box", "agent").is_ok());
    let again = run(&mut docs, "box", r#"{"command":"pack_uvs"}"#);
    assert!(again.is_err_and(|e| e.contains("no face has UVs")), "two undos took the unwrap and the pack back");
}

#[test]
fn a_rounded_bevel_command_reports_the_mesh_check() {
    let mut docs = Documents::new();
    open(&mut docs, "crate", CUBE);
    let twin = starting_mesh(&json(CUBE)).unwrap_or_default();
    let top = twin.model.faces.values().find(|c| c.iter().all(|v| twin.model.vertices.get(v).is_some_and(|p| p[1] > 0.0))).cloned().unwrap_or_default();
    let rim: Vec<String> = (0..4).map(|i| format!("[{},{}]", top[i], top[(i + 1) % 4])).collect();
    let rim = rim.join(",");
    let pick = format!(r#"{{"command":"select","by":"ids","mode":"edge","edges":[{rim}]}}"#);
    let said = run(&mut docs, "crate", &format!(r#"[{pick},{{"command":"select_bevel","width":0.25,"segments":6,"profile":0.5}},{{"command":"check"}}]"#)).unwrap_or(Value::Null);
    let replies = said.get("replies").and_then(Value::as_array).map_or_default(<[Value]>::to_vec);
    assert_eq!(replies.get(1).and_then(|r| r.get("added_faces")).and_then(Value::as_array).map(<[Value]>::len), Some(24));
    let check = replies.get(2).cloned().unwrap_or(Value::Null);
    let topology = check.get("topology").cloned().unwrap_or(Value::Null);
    assert_eq!(check.get("failures").and_then(Value::as_array).map(<[Value]>::len), Some(0), "{check:?}");
    assert_eq!(topology.get("boundary_edges").and_then(Value::as_u64), Some(0));
    assert_eq!(topology.get("faces").and_then(Value::as_u64), Some(30));
    assert!(run(&mut docs, "crate", &format!(r#"[{pick},{{"command":"select_bevel","width":0.1,"segments":0}}]"#)).is_err_and(|e| e.contains("segments")));
    assert!(run(&mut docs, "crate", &format!(r#"[{pick},{{"command":"select_bevel","width":0.1,"profile":2}}]"#)).is_err_and(|e| e.contains("profile")));
}

#[test]
fn unwrap_uvs_on_a_closed_sphere_with_no_seams_cuts_it_and_passes() {
    let mut docs = Documents::new();
    open(&mut docs, "ball", r#"{"primitive":{"kind":"uv_sphere","radius":1,"segments":16,"rings":8}}"#);
    let done = run(&mut docs, "ball", r#"{"command":"unwrap_uvs"}"#).unwrap_or(Value::Null);
    let uv = done.get("uv").cloned().unwrap_or(Value::Null);
    assert_eq!(done.get("unmet").and_then(Value::as_u64), Some(0), "{done:?}");
    assert!(done.get("cuts").and_then(|c| c.get("count")).and_then(Value::as_u64).is_some_and(|n| n > 0), "a closed mesh needs cuts");
    assert!(done.get("cuts").and_then(|c| c.get("sample")).and_then(Value::as_array).is_some_and(|s| !s.is_empty() && s.len() <= 16));
    assert!(uv.get("stretch_p95").and_then(Value::as_f64).is_some_and(|s| s <= 2.0), "{uv:?}");
    assert!(uv.get("texel_ratio").and_then(Value::as_f64).is_some_and(|s| s <= 3.0), "{uv:?}");
    assert_eq!(docs.revision("ball"), Ok(2));
    assert_eq!(docs.journal("ball").map(|j| j.len()), Ok(1), "the cuts and the UVs are one edit");
    docs.undo("ball", "agent").ok();
    let seams = run(&mut docs, "ball", r#"{"command":"seams"}"#).unwrap_or(Value::Null);
    assert_eq!(seams.get("seams").and_then(Value::as_array).map(<[Value]>::len), Some(0), "undo takes the cuts back");
}

#[test]
fn subdivide_is_a_command_that_reports_the_check_journals_and_undoes() {
    let mut docs = Documents::new();
    open(&mut docs, "crate", CUBE);
    let said = run(&mut docs, "crate", r#"{"command":"subdivide","levels":2}"#).unwrap_or(Value::Null);
    // Over 64 ids a list comes as runs: 96 new faces, numbered without a gap.
    let added = said.get("added_faces").cloned().unwrap_or(Value::Null);
    assert_eq!(added.get("count").and_then(Value::as_u64), Some(96), "{added:?}");
    let ranges = added.get("ranges").and_then(Value::as_array).map_or_else(Vec::new, <[Value]>::to_vec);
    assert_eq!(ranges.len(), 1, "{ranges:?}");
    let span: Vec<u64> = ranges[0].as_array().map_or_else(Vec::new, |pair| pair.iter().filter_map(Value::as_u64).collect());
    assert_eq!(span.len(), 2);
    assert_eq!(span[1] - span[0] + 1, 96);
    let check = said.get("check").cloned().unwrap_or(Value::Null);
    assert_eq!(check.get("failures").and_then(Value::as_array).map(<[Value]>::len), Some(0), "{check:?}");
    assert_eq!(check.get("faces").and_then(Value::as_u64), Some(96));
    assert_eq!(docs.journal("crate").map(|j| j[0].commands.clone()), Ok(vec!["subdivide".to_string()]));
    let creased = run(&mut docs, "crate", r#"{"command":"subdivide","creases":[[1,2,3]]}"#);
    assert!(creased.is_err_and(|e| e.contains("not in the mesh")), "ids are new after a subdivision, so 1 to 2 is no longer an edge");
    for bad in [r#"{"command":"subdivide","levels":9}"#, r#"{"command":"subdivide","creases":[[1,2]]}"#, r#"{"command":"subdivide","creases":5}"#] {
        assert!(run(&mut docs, "crate", bad).is_err(), "{bad}");
    }
    docs.undo("crate", "agent").ok();
    assert_eq!(faces(&mut docs, "crate"), 6);
}

#[test]
fn selecting_is_not_an_undo_step() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    let before = run(&mut docs, "a", r#"{"command":"read"}"#).unwrap_or(Value::Null);
    run(&mut docs, "a", r#"[{"command":"select","by":"ids","mode":"vertex","vertices":[1,2]},{"command":"select_move","delta":[0.5,0,0]},{"command":"select","by":"none"}]"#).ok();
    // A render-and-deselect batch after the edit must not use up the undo.
    run(&mut docs, "a", r#"[{"command":"select","by":"all"},{"command":"select","by":"none"}]"#).ok();
    run(&mut docs, "a", r#"{"command":"select","by":"all"}"#).ok();
    assert_eq!(docs.revision("a"), Ok(3), "a selection change is still journaled");
    docs.undo("a", "agent").ok();
    let after = run(&mut docs, "a", r#"{"command":"read"}"#).unwrap_or(Value::Null);
    assert_eq!(after.get("vertices"), before.get("vertices"));
    assert_eq!(docs.undo("a", "agent"), Err("nothing to undo".to_string()));
}

#[test]
fn a_texture_is_checked_when_set_survives_save_and_load_and_null_clears_it() {
    let png = concat!(env!("CARGO_MANIFEST_DIR"), "/../bake/tests/fixtures/materials/base.png");
    let mut docs = Documents::new();
    open(&mut docs, "box", r#"{"primitive":{"kind":"cuboid","size":[1,1,1]}}"#);
    let set = run(&mut docs, "box", &format!(r#"{{"command":"set_texture","path":"{png}"}}"#)).unwrap_or(Value::Null);
    assert_eq!(set.get("texture").and_then(Value::as_str), Some(png), "{set:?}");
    assert!(set.get("width").and_then(Value::as_u64).is_some_and(|w| w > 0), "{set:?}");
    assert_eq!(set.get("unmapped_faces").and_then(Value::as_u64), Some(6), "a fresh cube has no UVs: {set:?}");
    assert!(run(&mut docs, "box", r#"{"command":"set_texture","path":"/no/such.png"}"#).is_err());

    let text = docs.value("box").map_or_else(|_| String::new(), genos_meshkernel::Mesh::save_text);
    let loaded = genos_meshkernel::Mesh::load_text(&text).unwrap_or_default();
    assert_eq!(loaded.texture.as_deref(), Some(png));

    assert!(run(&mut docs, "box", r#"{"command":"set_texture","path":null}"#).is_ok());
    let described = run(&mut docs, "box", r#"{"command":"describe"}"#).unwrap_or(Value::Null);
    assert_eq!(described.get("texture"), Some(&Value::Null), "{described:?}");
}

#[test]
fn save_makes_the_folder_it_needs() {
    let mut docs = Documents::new();
    open(&mut docs, "box", r#"{"primitive":{"kind":"cuboid","size":[1,1,1]}}"#);
    let dir = common::unique_temp_dir();
    let path = dir.join("deep/er/box.json");
    let _ = std::fs::remove_dir_all(&dir);
    let saved = run(&mut docs, "box", &format!(r#"{{"command":"save","path":"{}"}}"#, path.display()));
    assert!(saved.is_ok(), "{saved:?}");
    assert!(path.is_file());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn islands_count_and_summarise() {
    let mut docs = Documents::new();
    open(&mut docs, "box", r#"{"primitive":{"kind":"cuboid","size":[1,1,1]}}"#);
    run(&mut docs, "box", r#"{"command":"mark_seams","edges":[]}"#).ok();
    let all = run(&mut docs, "box", r#"{"command":"islands"}"#).unwrap_or(Value::Null);
    let summary = run(&mut docs, "box", r#"{"command":"islands","summary":true}"#).unwrap_or(Value::Null);
    assert_eq!(all.get("count").and_then(Value::as_u64), summary.get("count").and_then(Value::as_u64));
    let first = summary.get("islands").and_then(Value::as_array).and_then(|i| i.first().cloned()).unwrap_or(Value::Null);
    assert!(first.get("faces").and_then(Value::as_u64).is_some_and(|n| n > 0), "{first:?}");
    assert!(first.get("first").and_then(Value::as_u64).is_some(), "{first:?}");
}

#[test]
fn a_quiet_command_in_a_list_runs_and_replies_empty() {
    let mut docs = Documents::new();
    open(&mut docs, "box", r#"{"primitive":{"kind":"cuboid","size":[1,1,1]}}"#);
    let reply = run(
        &mut docs,
        "box",
        r#"[{"command":"subdivide","levels":1,"quiet":true},{"command":"describe","quiet":false}]"#,
    )
    .unwrap_or(Value::Null);
    let replies = reply.get("replies").and_then(Value::as_array).map_or_else(Vec::new, <[Value]>::to_vec);
    assert_eq!(genos_json::encode(&replies[0]), "{}", "the subdivide ran quietly");
    assert_eq!(replies[1].get("faces").and_then(Value::as_u64), Some(24), "and it ran: {replies:?}");
}

#[test]
fn named_selections_survive_save_and_load() {
    let mut docs = Documents::new();
    open(&mut docs, "box", r#"{"primitive":{"kind":"cuboid","size":[1,1,1]}}"#);
    run(&mut docs, "box", r#"{"command":"select","by":"ids","faces":[1,2]}"#).ok();
    run(&mut docs, "box", r#"{"command":"selection_save","name":"lid"}"#).ok();
    let path = common::unique_temp_dir().join("box.json");
    run(&mut docs, "box", &format!(r#"{{"command":"save","path":"{}"}}"#, path.display())).ok();
    open(&mut docs, "again", "{}");
    run(&mut docs, "again", &format!(r#"{{"command":"load","path":"{}"}}"#, path.display())).ok();
    let loaded = run(&mut docs, "again", r#"{"command":"selection_load","name":"lid"}"#);
    assert!(loaded.is_ok(), "{loaded:?}");
    let faces = docs.value("again").map_or(0, |m| m.selection.faces.len());
    assert_eq!(faces, 2);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(path.with_extension("json.history.json"));
}

/// The face ceiling is a document setting: a subdivision over it is refused
/// with the ceiling named, and raising it lets the same command through.
#[test]
fn the_face_ceiling_is_a_setting_the_refusal_names() {
    let mut docs = Documents::new();
    open(&mut docs, "c", CUBE);
    let read = run(&mut docs, "c", r#"{"command":"mesh_settings"}"#).unwrap_or(Value::Null);
    assert_eq!(read.get("max_faces").and_then(Value::as_u64), Some(10_000_000));
    run(&mut docs, "c", r#"{"command":"set_mesh_settings","max_faces":50}"#).ok();
    let err = run(&mut docs, "c", r#"{"command":"multires_add","levels":2}"#).err().unwrap_or_default();
    assert!(err.contains("96 faces") && err.contains("max_faces setting of 50"), "{err}");
    assert!(run(&mut docs, "c", r#"{"command":"set_mesh_settings","max_faces":0}"#).is_err());
    run(&mut docs, "c", r#"{"command":"set_mesh_settings","max_faces":96}"#).ok();
    assert!(run(&mut docs, "c", r#"{"command":"multires_add","levels":2}"#).is_ok());
    assert_eq!(faces(&mut docs, "c"), 96);
}

#[test]
fn a_radial_array_turns_the_source_about_the_hub_in_one_undo_step() -> Result<(), String> {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    run(&mut docs, "a", r#"{"command":"select","by":"all","mode":"face"}"#)?;
    let before = run(&mut docs, "a", r#"{"command":"read"}"#)?;
    for args in [
        r#""axis":[0,0,0],"pivot":[3,0,0]"#,
        r#""axis":[0,0,1]"#,
        r#""pivot":[3,0,0]"#,
        r#""axis":[0,0,1],"pivot":[3,0,0],"offset":[1,0,0]"#,
    ] {
        assert!(run(&mut docs, "a", &format!(r#"{{"command":"select_array","count":3,{args}}}"#)).is_err());
        assert_eq!(run(&mut docs, "a", r#"{"command":"read"}"#)?, before);
    }
    run(&mut docs, "a", r#"{"command":"select_array","count":3,"axis":[0,0,2],"pivot":[3,0,0]}"#)?;
    assert_eq!(faces(&mut docs, "a"), 24);
    let read = run(&mut docs, "a", r#"{"command":"read"}"#)?;
    let Some(Value::Object(vertices)) = read.get("vertices") else { return Err("missing vertices".into()) };
    for (x, y) in [(0.0, 0.0), (3.0, -3.0), (6.0, 0.0), (3.0, 3.0)] {
        let mut corners = 0;
        for (_, point) in vertices {
            let xyz = point.as_array().ok_or("missing coordinates")?;
            if (xyz[0].as_f64().ok_or("x")? - x).abs() < 1.01 && (xyz[1].as_f64().ok_or("y")? - y).abs() < 1.01 {
                corners += 1;
            }
        }
        assert_eq!(corners, 8, "station at {x}, {y}");
    }
    docs.undo("a", "agent")?;
    assert_eq!(run(&mut docs, "a", r#"{"command":"read"}"#)?, before);
    Ok(())
}
