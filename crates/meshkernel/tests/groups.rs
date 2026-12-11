#![allow(clippy::panic, reason = "a refusal that was not refused is the failure")]
#![allow(clippy::float_cmp, reason = "a locked vertex must be bit-identical, not close")]
#![allow(clippy::map_unwrap_or, reason = "reply digging reads clearest this way")]
//! Vertex groups: named, overlapping, weighted sets; the kernel-enforced lock
//! outside the active groups; islands; stitch; `hidden_by`; both mirror modes.

use std::collections::BTreeMap;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

fn run(docs: &mut Documents, command: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(command).unwrap_or(Value::Null), None).map(|r| r.get("reply").cloned().unwrap_or(r))
}

fn mesh(docs: &Documents) -> Mesh {
    docs.value("g").cloned().unwrap_or_default()
}

fn sphere() -> Documents {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 24, 16).unwrap_or_default()).ok();
    docs
}

fn bits(mesh: &Mesh) -> BTreeMap<u64, [u64; 3]> {
    mesh.model.vertices.iter().map(|(v, p)| (*v, p.map(f64::to_bits))).collect()
}

fn number(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

const TOP: &str = r#"{"command":"group","op":"set","name":"top","from":{"box":{"min":[-1,0.1,-1],"max":[1,1,1]}}}"#;

#[test]
fn every_mutating_command_leaves_locked_vertices_bit_identical_or_refuses() {
    let commands = [
        r#"{"command":"select_smooth","factor":0.5,"repeat":5}"#,
        r#"{"command":"select_smooth","mode":"taubin","repeat":5}"#,
        r#"{"command":"select_smooth","tangential":true,"repeat":5}"#,
        r#"{"command":"select_smooth","mode":"band","low":0.05,"high":0.3}"#,
        r#"{"command":"select_shrink_fatten","distance":0.02}"#,
        r#"{"command":"select_move","delta":[0,0.05,0]}"#,
        r#"{"command":"select_scale","factor":1.2}"#,
        r#"{"command":"select_rotate","axis":"y","degrees":20}"#,
        r#"{"command":"select_randomize","amount":0.01,"seed":1}"#,
        r#"{"command":"select_cast","shape":"sphere","factor":0.5}"#,
        r#"{"command":"select_shear","factor":0.3,"axis":"x","along":"y"}"#,
        r#"{"command":"brush_stroke","kind":"inflate","path":[[0,0,0.5]],"radius":0.4,"strength":0.01}"#,
        r#"{"command":"brush_stroke","kind":"smooth","path":[[0,0.1,0.5],[0.2,0.1,0.45]],"radius":0.3,"strength":1}"#,
        r#"{"command":"select_delete"}"#,
        r#"{"command":"select_subdivide"}"#,
        r#"{"command":"select_extrude","distance":0.05,"direction":[0,1,0]}"#,
        r#"{"command":"select_inset","thickness":0.01}"#,
        r#"{"command":"region_remesh","length":0.15,"iterations":2}"#,
        r#"{"command":"symmetrize","axis":"x"}"#,
        r#"{"command":"select_weld","distance":0.2}"#,
        r#"{"command":"subdivide"}"#,
    ];
    let (mut applied, mut refused) = (0, 0);
    for command in commands {
        let mut docs = sphere();
        run(&mut docs, TOP).ok();
        run(&mut docs, r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"all"},{"command":"group","op":"lock","names":["top"]}]"#).ok();
        let before = mesh(&docs);
        let reply = run(&mut docs, command);
        let after = mesh(&docs);
        match reply {
            Ok(_) => {
                applied += 1;
                for (v, old) in bits(&before) {
                    let locked = before.groups["top"].get(&v).copied().unwrap_or(0.0) <= 0.0;
                    if locked {
                        assert_eq!(bits(&after).get(&v), Some(&old), "{command}: locked vertex {v} moved or vanished");
                    }
                }
            }
            Err(e) => {
                refused += 1;
                assert_eq!(bits(&before), bits(&after), "{command} failed ({e}) but changed vertices");
                assert_eq!(before.model.faces, after.model.faces, "{command} failed ({e}) but changed faces");
            }
        }
    }
    assert!(applied >= 8, "too few commands ran for the sweep to mean anything: {applied} applied, {refused} refused");
    assert!(refused >= 3, "no topology command was refused: {refused}");
}

#[test]
fn a_refused_topology_edit_names_the_lock_and_changes_nothing() {
    let mut docs = sphere();
    run(&mut docs, TOP).ok();
    run(&mut docs, r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"all"},{"command":"group","op":"lock","names":["top"]}]"#).ok();
    let before = mesh(&docs);
    let Err(e) = run(&mut docs, r#"{"command":"select_delete"}"#) else { panic!("deleting locked vertices was allowed") };
    assert!(e.contains("locked"), "{e}");
    assert_eq!(bits(&before), bits(&mesh(&docs)));
    assert!(run(&mut docs, r#"{"command":"group","op":"unlock"}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"select_delete"}"#).is_ok(), "unlock is an explicit command and frees the edit");
}

#[test]
fn within_scopes_one_command_and_falloff_never_leaks_past_the_group() {
    let mut docs = sphere();
    run(&mut docs, TOP).ok();
    let before = mesh(&docs);
    let reply = run(&mut docs, r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"all"},{"command":"select_move","delta":[0,0.2,0],"proportional":{"radius":0.5},"within":"top"}]"#);
    assert!(reply.is_ok(), "{reply:?}");
    let after = mesh(&docs);
    for (v, p) in &before.model.vertices {
        let moved = after.model.vertices.get(v).is_some_and(|q| q.map(f64::to_bits) != p.map(f64::to_bits));
        assert_eq!(moved, p[1] >= 0.1, "vertex {v} at y {}: moved {moved}", p[1]);
    }
}

#[test]
fn a_soft_border_fades_an_edit_across_the_weighted_rim() {
    let mut docs = sphere();
    run(&mut docs, TOP).ok();
    let soft = run(&mut docs, r#"{"command":"group","op":"soften","name":"top","rings":3}"#);
    assert!(soft.is_ok(), "{soft:?}");
    let before = mesh(&docs);
    assert!(number(&run(&mut docs, r#"{"command":"group","op":"info","name":"top"}"#).unwrap_or(Value::Null), "soft_vertices") > 0.0);
    run(&mut docs, r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"all"},{"command":"select_move","delta":[0,0.1,0],"within":"top"}]"#).ok();
    let after = mesh(&docs);
    let (mut full, mut partial) = (0, 0);
    for (v, w) in &before.groups["top"] {
        let dy = after.model.vertices[v][1] - before.model.vertices[v][1];
        assert!((dy - 0.1 * w).abs() < 1e-9, "weight {w} moved {dy}");
        if *w >= 1.0 { full += 1 } else if *w > 0.0 { partial += 1 }
    }
    assert!(full > 0 && partial > 0, "{full} full, {partial} partial");
}

#[test]
fn a_stray_far_vertex_is_reported_as_an_island_and_cleanup_drops_it() {
    let mut docs = sphere();
    run(&mut docs, TOP).ok();
    let bottom = mesh(&docs).model.vertices.iter().filter(|(_, p)| p[1] < -0.45).map(|(v, _)| *v).next().unwrap_or(0);
    run(&mut docs, &format!(r#"{{"command":"group","op":"add","name":"top","from":{{"ids":[{bottom}]}}}}"#)).ok();
    let info = run(&mut docs, r#"{"command":"group","op":"info","name":"top"}"#).unwrap_or(Value::Null);
    assert_eq!(number(&info, "components"), 2.0, "{info:?}");
    let islands = info.get("islands").and_then(Value::as_array).map(<[Value]>::to_vec).unwrap_or_default();
    assert_eq!(islands.len(), 1, "{info:?}");
    assert_eq!(number(&islands[0], "vertices"), 1.0);
    assert!(number(&islands[0], "distance_from_main") > 0.3, "{info:?}");
    let clean = run(&mut docs, r#"{"command":"group","op":"cleanup","name":"top","min_vertices":4}"#).unwrap_or(Value::Null);
    assert_eq!(number(&clean, "components"), 1.0, "{clean:?}");
    assert_eq!(number(&clean, "dropped"), 1.0, "{clean:?}");
}

#[test]
fn groups_overlap_nest_and_are_saved_with_the_document() {
    let mut docs = sphere();
    run(&mut docs, TOP).ok();
    run(&mut docs, r#"{"command":"group","op":"set","name":"cap","from":{"box":{"min":[-1,0.3,-1],"max":[1,1,1]}}}"#).ok();
    let info = run(&mut docs, r#"{"command":"group","op":"info","name":"cap"}"#).unwrap_or(Value::Null);
    let overlaps = info.get("overlaps").and_then(Value::as_array).map(<[Value]>::to_vec).unwrap_or_default();
    assert!(overlaps.iter().any(|o| o.get("group").and_then(Value::as_str) == Some("top")), "{info:?}");
    run(&mut docs, r#"{"command":"group","op":"lock","names":["cap"]}"#).ok();
    let text = mesh(&docs).save_text();
    let back = Mesh::load_text(&text).unwrap_or_default();
    assert_eq!(back.groups, mesh(&docs).groups);
    assert_eq!(back.active_groups, vec!["cap".to_owned()]);
}

#[test]
fn stitch_relaxes_only_the_border_strip_along_the_surface() {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(1.0, 1.0, 12, 12).unwrap_or_default()).ok();
    run(&mut docs, r#"{"command":"group","op":"set","name":"inner","from":{"sphere":{"center":[0,0,0],"radius":0.22}}}"#).ok();
    run(&mut docs, r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"group","name":"inner"},{"command":"select_move","delta":[0.05,0,0.02]}]"#).ok();
    let before = mesh(&docs);
    let strip = run(&mut docs, r#"{"command":"group","op":"stitch","name":"inner","rings":1,"factor":0.5,"repeat":20}"#);
    assert!(strip.as_ref().is_ok_and(|s| number(s, "moved") > 0.0), "{strip:?}");
    let after = mesh(&docs);
    let inner = &before.groups["inner"];
    let rim: Vec<u64> = inner.keys().copied().filter(|v| after.model.vertices[v] != before.model.vertices[v]).collect();
    assert!(rim.len() > 3);
    let mut far = 0;
    for (v, p) in &before.model.vertices {
        assert!(after.model.vertices[v][1].abs() < 1e-9, "the relax left the plane at {v}");
        if p[0].hypot(p[2]) > 0.45 {
            far += 1;
            assert_eq!(bits(&before).get(v), bits(&after).get(v), "a vertex far from the border moved: {v}");
        }
    }
    assert!(far > 20);
}

#[test]
fn hidden_by_finds_the_skin_a_part_swallows() {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(2.0, 2.0, 40, 40).unwrap_or_default()).ok();
    let skin = mesh(&docs).model.vertices.len();
    assert!(skin > 0);
    run(&mut docs, r#"{"command":"add_primitive","primitive":{"kind":"uv_sphere","radius":0.3,"segments":24,"rings":16}}"#).ok();
    let all = mesh(&docs);
    let ball: Vec<String> = all.model.vertices.keys().skip(skin).map(ToString::to_string).collect();
    run(&mut docs, &format!(r#"{{"command":"add_part","name":"ball","vertices":[{}]}}"#, ball.join(","))).ok();
    run(&mut docs, r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"hidden_by","name":"ball"}]"#).ok();
    let after = mesh(&docs);
    assert!(!after.selection.faces.is_empty());
    for f in &after.selection.faces {
        let corners = &after.model.faces[f];
        let n = f64::from(u32::try_from(corners.len()).unwrap_or(1));
        let (cx, cz) = corners.iter().fold((0.0, 0.0), |(x, z), v| (x + after.model.vertices[v][0] / n, z + after.model.vertices[v][2] / n));
        assert!(cx.hypot(cz) < 0.31, "a face outside the ball was taken at {cx},{cz}");
    }
}

fn sym_group(docs: &mut Documents) {
    run(docs, r#"{"command":"group","op":"set","name":"side","from":{"box":{"min":[0.1,-1,-1],"max":[1,1,1]}}}"#).ok();
    run(docs, r#"{"command":"group","op":"mirror","name":"side","axis":"x","tolerance":1e-6}"#).ok();
}

#[test]
fn symmetric_editing_applies_one_side_to_both_exactly() {
    let mut docs = sphere();
    sym_group(&mut docs);
    let summary = run(&mut docs, r#"{"command":"group","op":"info","name":"side"}"#).unwrap_or(Value::Null);
    assert!(summary.get("mirror").is_some_and(|m| number(m, "pairs") > 0.0 && number(m, "pair_match_max") < 1e-9), "{summary:?}");
    run(&mut docs, r#"[{"command":"group","op":"lock","names":["side"]},{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[0.1,-1,-1],"max":[1,1,1]}]"#).ok();
    let before = mesh(&docs);
    let reply = run(&mut docs, r#"{"command":"select_move","delta":[0.02,0.03,0.01]}"#);
    assert!(reply.is_ok(), "{reply:?}");
    let after = mesh(&docs);
    let found = after.pair_match(&after.model.vertices.keys().copied().collect(), 0, 1e-6);
    assert!(found.unmatched.is_empty() && found.max < 1e-9, "{found:?}");
    let left_moved = before.model.vertices.iter().filter(|(v, p)| p[0] < -0.1 && after.model.vertices[v] != **p).count();
    assert!(left_moved > 0, "the far side did not follow");
}

#[test]
fn symmetric_editing_refuses_the_whole_edit_and_lists_what_blocks_it() {
    let mut docs = sphere();
    sym_group(&mut docs);
    let stray = mesh(&docs).model.vertices.iter().find(|(_, p)| p[0] > 0.3).map(|(v, _)| *v).unwrap_or(0);
    run(&mut docs, &format!(r#"{{"command":"select","by":"ids","mode":"vertex","vertices":[{stray}]}}"#)).ok();
    run(&mut docs, r#"{"command":"select_move","delta":[0.01,0,0]}"#).ok();
    run(&mut docs, r#"[{"command":"group","op":"lock","names":["side"]},{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[0.1,-1,-1],"max":[1,1,1]}]"#).ok();
    let before = mesh(&docs);
    let Err(e) = run(&mut docs, r#"{"command":"select_move","delta":[0,0.05,0]}"#) else { panic!("an unmatched mirror was applied") };
    assert!(e.contains("whole edit") && e.contains("no mirror partner"), "{e}");
    assert_eq!(bits(&before), bits(&mesh(&docs)), "half an edit was applied");
    let Err(e) = run(&mut docs, r#"{"command":"select_subdivide"}"#) else { panic!("a topology edit went through a mirrored group") };
    assert!(e.contains("position edits only"), "{e}");
}

#[test]
fn a_mirrored_edit_onto_a_locked_partner_is_refused_atomically() {
    let mut docs = sphere();
    sym_group(&mut docs);
    run(&mut docs, r#"{"command":"group","op":"set","name":"right_only","from":{"box":{"min":[0.1,-1,-1],"max":[1,1,1]}}}"#).ok();
    run(&mut docs, r#"[{"command":"group","op":"lock","names":["side"]},{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[0.1,-1,-1],"max":[1,1,1]}]"#).ok();
    let before = mesh(&docs);
    let Err(e) = run(&mut docs, r#"{"command":"select_move","delta":[0,0.05,0],"within":"right_only"}"#) else { panic!("moved onto a locked partner") };
    assert!(e.contains("locked"), "{e}");
    assert_eq!(bits(&before), bits(&mesh(&docs)));
}

#[test]
fn live_mirror_keeps_the_derived_half_exact_until_apply() {
    let mut docs = sphere();
    assert!(run(&mut docs, r#"{"command":"group","op":"live_mirror","axis":"x","keep":"+"}"#).is_ok());
    let everything = |m: &Mesh| m.model.vertices.keys().copied().collect();
    let edit_right = r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[0.1,-1,-1],"max":[1,1,1]},{"command":"select_move","delta":[0.02,0.05,0]}]"#;
    assert!(run(&mut docs, edit_right).is_ok());
    let m = mesh(&docs);
    let found = m.pair_match(&everything(&m), 0, 1e-9);
    assert!(found.unmatched.is_empty() && found.max < 1e-9, "{found:?}");
    let count = m.model.vertices.len();
    let top_of_left = |m: &Mesh| m.model.vertices.values().filter(|p| p[0] < -0.1).map(|p| p[1]).fold(f64::MIN, f64::max);
    let before_left = top_of_left(&m);
    // An edit aimed at the derived half cannot stick: it stays the mirror.
    let edit_left = r#"[{"command":"select","by":"box","min":[-1,-1,-1],"max":[-0.1,1,1]},{"command":"select_move","delta":[0,0.3,0]}]"#;
    run(&mut docs, edit_left).ok();
    let m = mesh(&docs);
    let found = m.pair_match(&everything(&m), 0, 1e-9);
    assert!(found.max < 1e-9 && m.model.vertices.len() == count, "{found:?}");
    assert!((top_of_left(&m) - before_left).abs() < 1e-9, "the derived half took a direct edit");
    assert!(run(&mut docs, r#"{"command":"group","op":"apply"}"#).is_ok());
    run(&mut docs, edit_left).ok();
    let m = mesh(&docs);
    assert!(m.pair_match(&everything(&m), 0, 0.4).max > 0.05, "after apply the halves should be free to differ");
}

/// A sculpt level added under a live mirror keeps the mirror: the derived
/// half is the exact image of the kept half, and the level's ids stay, so
/// its rest positions cover every vertex.
#[test]
fn a_sculpt_level_added_under_a_live_mirror_is_its_exact_mirror() {
    let mut docs = sphere();
    run(&mut docs, r#"{"command":"group","op":"live_mirror","axis":"x"}"#).ok();
    let reply = run(&mut docs, r#"{"command":"multires_add","levels":1}"#).unwrap_or(Value::Null);
    assert_eq!(reply.get("live_mirror").and_then(Value::as_str), Some("snapped"), "{reply:?}");
    let m = mesh(&docs);
    let all = m.model.vertices.keys().copied().collect();
    let found = m.pair_match(&all, 0, 1e-12);
    assert!(found.unmatched.is_empty() && found.max == 0.0, "{found:?}");
    let rest = m.multires.as_ref().map(|r| r.rest.keys().copied().collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(rest, m.model.vertices.keys().copied().collect::<Vec<_>>());
}

#[test]
fn a_subdivide_inside_a_lock_admits_new_vertices_to_the_group() {
    let mut docs = sphere();
    run(&mut docs, TOP).ok();
    run(&mut docs, r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"group","name":"top"},{"command":"group","op":"lock","names":["top"]}]"#).ok();
    let before = mesh(&docs);
    let n_verts = before.model.vertices.len();
    let n_group = before.groups["top"].len();
    let reply = run(&mut docs, r#"{"command":"select_subdivide"}"#);
    assert!(reply.is_ok(), "subdivide inside a lock was refused: {reply:?}");
    let after = mesh(&docs);
    assert!(after.model.vertices.len() > n_verts, "no vertices were added");
    let admitted = after.groups["top"].len();
    assert!(admitted > n_group, "new vertices were not added to the group ({n_group} -> {admitted})");
    for (v, old) in bits(&before) {
        if before.groups["top"].get(&v).copied().unwrap_or(0.0) <= 0.0 {
            assert_eq!(bits(&after).get(&v), Some(&old), "locked vertex {v} moved or vanished");
        }
    }
    // A follow-up edit within the group can move the new verts.
    let mid = mesh(&docs);
    run(&mut docs, r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"group","name":"top"},{"command":"select_move","delta":[0,0.05,0]}]"#).ok();
    let done = mesh(&docs);
    let moved_new = mid.model.vertices.keys().filter(|v| !before.model.vertices.contains_key(v)).filter(|v| mid.model.vertices[v] != done.model.vertices[v]).count();
    assert!(moved_new > 0, "new vertices were in the group but a later edit could not move them");
}

#[test]
fn group_info_reports_regular_grid_aspect_and_a_known_dent() {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(2.0, 2.0, 24, 24).unwrap_or_default()).ok();
    run(
        &mut docs,
        r#"{"command":"group","op":"set","name":"patch","from":{"box":{"min":[-0.6,-1,-0.6],"max":[0.6,1,0.6]}}}"#,
    )
    .ok();
    let flat = run(&mut docs, r#"{"command":"group","op":"info","name":"patch"}"#).unwrap_or(Value::Null);
    assert!(number(&flat, "aspect_p50") < 1.05, "regular grid aspect_p50 {}", number(&flat, "aspect_p50"));
    assert!(number(&flat, "aspect_p95") < 1.15, "regular grid aspect_p95 {}", number(&flat, "aspect_p95"));
    assert!(number(&flat, "skew_p50_deg") < 2.0, "regular grid skew_p50 {}", number(&flat, "skew_p50_deg"));
    assert!(number(&flat, "skew_p95_deg") < 5.0, "regular grid skew_p95 {}", number(&flat, "skew_p95_deg"));
    assert!(number(&flat, "inside_offset_max") < 1e-6, "flat patch should have no dent {}", number(&flat, "inside_offset_max"));

    run(
        &mut docs,
        r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[-0.35,-1,-0.35],"max":[0.35,1,0.35]},{"command":"select_move","delta":[0,-0.05,0]}]"#,
    )
    .ok();
    let dented = run(&mut docs, r#"{"command":"group","op":"info","name":"patch"}"#).unwrap_or(Value::Null);
    let depth = number(&dented, "inside_offset_max");
    assert!((depth - 0.05).abs() < 0.008, "inside_offset_max should be the 0.05 dent, got {depth}");
    assert!(number(&dented, "inside_offset_p95") > 0.01, "p95 should see the dent {}", number(&dented, "inside_offset_p95"));

    let quality = run(&mut docs, r#"{"command":"surface_quality","group":"patch"}"#).unwrap_or(Value::Null);
    assert!((number(&quality, "inside_offset_max") - depth).abs() < 1e-12, "surface_quality group should echo the same dent {quality:?}");
    assert!(quality.get("aspect_p50").is_some(), "surface_quality group should echo aspect {quality:?}");
}

#[test]
fn an_edit_that_only_touches_locked_vertices_is_refused_naming_the_groups() {
    // Before: select_move on a fully locked selection replied ok with
    // locked_held and changed nothing, which reads as an edit that was made.
    let lock_top = r#"{"command":"group","op":"lock","names":["top"]}"#;
    let select_bottom = r#"{"command":"select","by":"box","min":[-1,-1,-1],"max":[1,0,1]}"#;
    let select_top = r#"{"command":"select","by":"box","min":[-1,0.15,-1],"max":[1,1,1]}"#;
    let mut docs = sphere();
    run(&mut docs, TOP).ok();
    run(&mut docs, lock_top).ok();
    run(&mut docs, r#"{"command":"select_mode","mode":"vertex"}"#).ok();
    let before = mesh(&docs);

    // Held: the selection is all outside the lock, and the move is refused by name.
    run(&mut docs, select_bottom).ok();
    for edit in [
        r#"{"command":"select_move","delta":[0,0.1,0]}"#,
        r#"{"command":"brush_stroke","kind":"inflate","path":[[0,-0.5,0]],"radius":0.1,"strength":0.05,"on_surface":false}"#,
    ] {
        let Err(e) = run(&mut docs, edit) else { panic!("a fully locked edit replied ok: {edit}") };
        assert!(e.contains("top") && e.contains("locked"), "the refusal names the group: {e}");
        assert_eq!(bits(&before), bits(&mesh(&docs)), "a refused edit changes nothing: {edit}");
    }

    // Not refused: the same edit inside the group, and a whole-mesh edit that moves
    // some vertices inside the group and holds the rest (reported as locked_held).
    run(&mut docs, select_top).ok();
    let inside = run(&mut docs, r#"{"command":"select_move","delta":[0,0.05,0]}"#);
    assert!(inside.is_ok(), "an edit inside the group is not refused: {inside:?}");
    run(&mut docs, r#"{"command":"select","by":"all"}"#).ok();
    let reply = run(&mut docs, r#"{"command":"select_move","delta":[0,0.01,0]}"#).unwrap_or(Value::Null);
    assert!(reply.get("locked_held").is_some(), "a partly held edit still reports what was held: {reply:?}");
}
