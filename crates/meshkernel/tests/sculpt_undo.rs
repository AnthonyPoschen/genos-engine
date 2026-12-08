//! Brush strokes are light edits: the undo step keeps the vertices and mask
//! values a stroke changed, not a copy of the sculpt level. Undo and redo
//! stay exact, bit for bit, on a dense level. That holds under a group lock,
//! a mirrored group, `in_groups` and a live mirror too, and each such stroke
//! gives what the whole-copy path gives. A select keeps the selection it
//! changed, and undo puts it back with the edit before it, as a whole copy
//! does.

use genos_json::{parse, Value};
use genos_meshkernel::document::{starting_mesh, Documents};
use genos_meshkernel::Mesh;

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn run(docs: &mut Documents, command: &str) -> Result<Value, String> {
    docs.execute("s", "agent", &json(command), None)
}

/// A sphere with a three-level sculpt level: about 98k faces.
fn opened() -> Documents {
    let mut docs = Documents::new();
    let mesh = starting_mesh(&json(r#"{"primitive":{"kind":"uv_sphere","radius":1,"segments":48,"rings":32}}"#)).unwrap_or_default();
    docs.open("s", mesh).ok();
    run(&mut docs, r#"{"command":"multires_add","levels":3}"#).ok();
    docs
}

/// Every vertex id with its position's bits, and every mask value's bits.
type Bits = (Vec<(u64, [u64; 3])>, Vec<(u64, u64)>);

/// Every vertex id and position, and the mask, as bits.
fn bits(docs: &Documents) -> Bits {
    let mesh = docs.value("s").cloned().unwrap_or_else(|_| Mesh::new());
    (
        mesh.model.vertices.iter().map(|(id, p)| (*id, p.map(f64::to_bits))).collect(),
        mesh.mask.iter().map(|(id, v)| (*id, v.to_bits())).collect(),
    )
}

/// One stroke of each kind, some mirrored, one projected along a view.
fn strokes() -> Vec<String> {
    let kinds = [
        ("draw", "0.004"),
        ("inflate", "0.004"),
        ("smooth", "2.5"),
        ("clay", "0.004"),
        ("clay_strips", "0.004"),
        ("flatten", "0.01"),
        ("crease", "0.004"),
        ("pinch", "0.01"),
        ("grab", "1"),
        ("taubin", "0.5"),
        ("relax", "0.5"),
        ("mask", "0.7"),
    ];
    kinds
        .iter()
        .enumerate()
        .map(|(at, (kind, strength))| {
            let y = 0.9 - 0.15 * f64::from(u32::try_from(at).unwrap_or(0));
            let extra = match at % 3 {
                0 => r#","mirror":"x""#,
                1 => r#","project":{"yaw":30,"pitch":10}"#,
                _ => "",
            };
            format!(
                r#"{{"command":"brush_stroke","kind":"{kind}","path":[[0.3,{y},0.9],[0.45,{y},0.85],[0.6,{y},0.75]],"radius":0.12,"strength":{strength},"seed":{at},"jitter":0.2,"delta":[0,0.03,0.01]{extra}}}"#
            )
        })
        .collect()
}

#[test]
fn strokes_on_a_dense_level_undo_and_redo_bit_for_bit() {
    let mut docs = opened();
    let faces = docs.value("s").map_or(0, |m| m.model.faces.len());
    assert!(faces > 90_000, "{faces} faces");
    let start = bits(&docs);
    let mut after = Vec::new();
    for stroke in strokes() {
        let reply = run(&mut docs, &stroke);
        assert!(reply.as_ref().is_ok_and(|r| r.get("touched").and_then(Value::as_u64).unwrap_or(0) > 0), "{stroke}: {reply:?}");
        after.push(bits(&docs));
    }
    assert_ne!(after[after.len() - 1], start, "the strokes moved something");
    for at in (0..after.len()).rev() {
        assert_eq!(bits(&docs), after[at], "before undo {at}");
        docs.undo("s", "agent").ok();
    }
    assert_eq!(bits(&docs), start, "every stroke undone");
    let count = after.len();
    let redone = docs.step("s", "agent", count, true).unwrap_or(Value::Null);
    assert_eq!(redone.get("steps").and_then(Value::as_u64), u64::try_from(count).ok());
    assert_eq!(bits(&docs), after[count - 1], "every stroke redone");
}

/// After an undo, the brush index the store kept follows the vertices back:
/// the next stroke gives what a fresh document gives without the undone one.
#[test]
fn a_stroke_after_an_undo_matches_a_document_that_never_made_the_undone_one() {
    let all = strokes();
    let mut undone = opened();
    for stroke in &all[..3] {
        run(&mut undone, stroke).ok();
    }
    undone.undo("s", "agent").ok();
    run(&mut undone, &all[4]).ok();
    let mut fresh = opened();
    for stroke in [&all[0], &all[1], &all[4]] {
        run(&mut fresh, stroke).ok();
    }
    assert_eq!(bits(&undone), bits(&fresh));
    assert!(undone.value("s").ok() == fresh.value("s").ok(), "the whole documents match");
}

/// A refused stroke in a list puts back the strokes before it in that list.
#[test]
fn a_refused_list_of_strokes_changes_nothing() {
    let mut docs = opened();
    let start = (bits(&docs), docs.revision("s"));
    let all = strokes();
    let bad = r#"{"command":"brush_stroke","kind":"draw","path":[[0,1,0]],"radius":-1}"#;
    let list = format!("[{},{},{bad}]", all[0], all[3]);
    let err = run(&mut docs, &list).err().unwrap_or_default();
    assert!(err.contains("command 3") && err.contains("nothing changed"), "{err}");
    assert_eq!((bits(&docs), docs.revision("s")), start);
}

/// A save keeps the strokes' deltas in the history file; loading it back
/// undoes them exactly.
#[test]
fn saved_stroke_history_undoes_after_a_load() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("genos-sculpt-undo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok();
    let path = dir.join("s.gmesh");
    let mut docs = opened();
    let start = bits(&docs);
    for stroke in &strokes()[..3] {
        run(&mut docs, stroke).ok();
    }
    let save = format!(r#"{{"command":"save","path":"{}"}}"#, path.display());
    let reply = run(&mut docs, &save).unwrap_or(Value::Null);
    let history = reply.get("history").cloned().unwrap_or(Value::Null);
    assert_eq!(history.get("undo").and_then(Value::as_u64), Some(4), "{history:?}");
    let mut again = Documents::new();
    again.open("s", Mesh::new()).ok();
    let load = format!(r#"{{"command":"load","path":"{}"}}"#, path.display());
    again.execute("s", "agent", &json(&load), None).ok();
    assert_eq!(bits(&again), bits(&docs));
    again.step("s", "agent", 3, false).ok();
    assert_eq!(bits(&again), start);
    std::fs::remove_dir_all(&dir).ok();
}

/// A list with a command that is not light runs the whole-copy path.
fn heavy(command: &str) -> String {
    let list = command.strip_prefix('[').and_then(|c| c.strip_suffix(']')).unwrap_or(command);
    format!(r#"[{list},{{"command":"group","op":"list"}}]"#)
}

/// A few strokes on the +x side of the sphere, one of them across the top.
fn side_strokes() -> Vec<String> {
    let all = strokes();
    vec![
        all[0].clone(),
        all[2].clone(),
        all[4].clone(),
        all[8].clone(),
        r#"{"command":"brush_stroke","kind":"smooth","path":[[0.05,0.99,0.1],[0.3,0.95,0.1]],"radius":0.2,"strength":2}"#.to_owned(),
    ]
}

/// Run `commands` light on `docs`; after each, `same` compares it with the
/// same command run through the whole-copy path on a copy of the document as
/// it was. (A copy, not a second document kept alongside: after a live
/// mirror's rebuild the ids differ, and a brush walks its vertices in id
/// order, so the two would drift by a few ulps.) Then undo every step and
/// redo them, bit for bit.
fn light_matches_whole(docs: &mut Documents, commands: &[String], same: &dyn Fn(&Documents, &Documents) -> bool) {
    let start = bits(docs);
    let mut after = Vec::new();
    for command in commands {
        let mut twin = Documents::new();
        twin.open("s", docs.value("s").cloned().unwrap_or_default()).ok();
        let light = run(docs, command);
        let whole = run(&mut twin, &heavy(command));
        assert_eq!(light.is_ok(), whole.is_ok(), "{command}: {light:?} / {whole:?}");
        assert!(same(docs, &twin), "{command}: the light edit and the whole copy differ");
        // A stroke wholly inside the lock moves nothing and is no step.
        let now = bits(docs);
        if after.last().unwrap_or(&start) != &now {
            after.push(now);
        }
    }
    assert!(after.len() >= 2, "the strokes moved something: {} steps", after.len());
    assert_eq!(saved_deltas(docs), after.len(), "each stroke ran light: its undo step is a delta");
    for at in (0..after.len()).rev() {
        assert_eq!(bits(docs), after[at], "before undo {at}");
        docs.undo("s", "agent").ok();
    }
    assert_eq!(bits(docs), start, "every stroke undone");
    docs.step("s", "agent", after.len(), true).ok();
    assert_eq!(bits(docs), after[after.len() - 1], "every stroke redone");
}

/// The newest undo steps the saved history keeps, oldest first: a light
/// edit's delta text, or `copy` for a whole copy of the document.
fn saved_steps(docs: &mut Documents) -> Vec<String> {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let at = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("genos-light-{}-{at}", std::process::id()));
    std::fs::create_dir_all(&dir).ok();
    let path = dir.join("s.gmesh").display().to_string();
    run(docs, &format!(r#"{{"command":"save","path":"{path}"}}"#)).ok();
    let history = std::fs::read_to_string(genos_meshkernel::document::history_path(&path)).unwrap_or_default();
    std::fs::remove_dir_all(&dir).ok();
    let file = json(&history);
    let undo = file.get("undo").and_then(Value::as_array).map_or_default(<[Value]>::to_vec);
    undo.iter().map(|step| step.get("delta").and_then(Value::as_str).unwrap_or("copy").to_owned()).collect()
}

/// How many of the newest undo steps, in a row, are a light edit's delta.
fn saved_deltas(docs: &mut Documents) -> usize {
    saved_steps(docs).iter().rev().take_while(|s| *s != "copy").count()
}

fn by_id(a: &Documents, b: &Documents) -> bool {
    bits(a) == bits(b)
}

/// The same positions, whatever their ids, and the same face count.
fn same_shape(a: &Documents, b: &Documents) -> bool {
    let shape = |docs: &Documents| {
        let mesh = docs.value("s").cloned().unwrap_or_else(|_| Mesh::new());
        let mut points: Vec<[u64; 3]> = mesh.model.vertices.values().map(|p| p.map(f64::to_bits)).collect();
        points.sort_unstable();
        (points, mesh.model.faces.len())
    };
    shape(a) == shape(b)
}

const TOP: &str = r#"[{"command":"group","op":"set","name":"top","from":{"box":{"min":[-2,0.4,-2],"max":[2,2,2]}}},{"command":"group","op":"soften","name":"top","rings":3}]"#;

#[test]
fn group_locked_strokes_match_the_whole_copy_and_undo_bit_for_bit() {
    let mut docs = opened();
    run(&mut docs, TOP).ok();
    run(&mut docs, r#"{"command":"group","op":"lock","names":["top"]}"#).ok();
    let reply = run(&mut docs, &strokes()[3]).unwrap_or(Value::Null);
    assert!(reply.get("locked_held").is_some(), "the lock held vertices back: {reply:?}");
    docs.undo("s", "agent").ok();
    light_matches_whole(&mut docs, &side_strokes(), &by_id);
}

#[test]
fn in_groups_strokes_match_the_whole_copy_and_undo_bit_for_bit() {
    let mut docs = opened();
    run(&mut docs, TOP).ok();
    let within: Vec<String> = side_strokes().iter().map(|s| s.replace(r#""command":"brush_stroke","#, r#""command":"brush_stroke","in_groups":"top","#)).collect();
    light_matches_whole(&mut docs, &within, &by_id);
}

#[test]
fn mirrored_group_strokes_match_the_whole_copy_and_undo_bit_for_bit() {
    let mut docs = opened();
    run(&mut docs, r#"[{"command":"group","op":"set","name":"top","from":{"box":{"min":[-2,0.4,-2],"max":[2,2,2]}}},{"command":"group","op":"mirror","name":"top","axis":"x"},{"command":"group","op":"lock","names":["top"]}]"#).ok();
    let all = strokes();
    let commands = [all[0].clone(), all[2].clone(), all[3].clone()];
    let reply = run(&mut docs, &commands[1]).unwrap_or(Value::Null);
    assert!(reply.get("mirrored_vertices").and_then(Value::as_u64).unwrap_or(0) > 0, "{reply:?}");
    docs.undo("s", "agent").ok();
    light_matches_whole(&mut docs, &commands, &by_id);
}

/// A sphere with a live mirror on x, then a three-level sculpt level.
fn mirrored() -> Documents {
    let mut docs = Documents::new();
    let mesh = starting_mesh(&json(r#"{"primitive":{"kind":"uv_sphere","radius":1,"segments":48,"rings":32}}"#)).unwrap_or_default();
    docs.open("s", mesh).ok();
    run(&mut docs, r#"{"command":"group","op":"live_mirror","axis":"x"}"#).ok();
    let reply = run(&mut docs, r#"{"command":"multires_add","levels":3}"#).unwrap_or(Value::Null);
    assert_eq!(reply.get("live_mirror").and_then(Value::as_str), Some("snapped"), "{reply:?}");
    docs
}

#[test]
fn live_mirrored_strokes_match_the_whole_copy_and_undo_bit_for_bit() {
    let mut docs = mirrored();
    assert!(docs.value("s").map_or(0, |m| m.model.faces.len()) > 90_000);
    let mut commands = side_strokes();
    // Along the plane: the seam vertices stay on it.
    commands.push(r#"{"command":"brush_stroke","kind":"inflate","path":[[0,0.6,0.8],[0,0.7,0.7]],"radius":0.1,"strength":0.004}"#.to_owned());
    let reply = run(&mut docs, &commands[0]).unwrap_or(Value::Null);
    assert!(reply.get("live_mirrored").and_then(Value::as_u64).unwrap_or(0) > 0, "{reply:?}");
    assert_eq!(reply.get("live_mirror_rebuilt"), Some(&Value::Bool(false)), "{reply:?}");
    docs.undo("s", "agent").ok();
    light_matches_whole(&mut docs, &commands, &same_shape);
}

/// Every vertex has a vertex at exactly its mirror image across x.
fn mirror_exact(docs: &Documents) -> bool {
    let mesh = docs.value("s").cloned().unwrap_or_else(|_| Mesh::new());
    let points: std::collections::HashSet<[u64; 3]> = mesh.model.vertices.values().map(|p| p.map(f64::to_bits)).collect();
    mesh.model.vertices.values().all(|p| p[0] == 0.0 || points.contains(&[(-p[0]).to_bits(), p[1].to_bits(), p[2].to_bits()]))
}

/// A stroke that pulls seam vertices off the plane, or kept vertices across
/// it, is clipped at the plane: the faces stay, the halves stay exact, and
/// the step is a delta that undoes bit for bit.
#[test]
fn a_live_mirrored_stroke_across_the_plane_is_clipped_and_undoes_exactly() {
    let mut docs = mirrored();
    let faces = |d: &Documents| d.value("s").map_or(0, |m| m.model.faces.len());
    let before = (faces(&docs), bits(&docs));
    let commands = [
        r#"{"command":"brush_stroke","kind":"grab","path":[[0,0.6,0.8]],"radius":0.1,"strength":1,"delta":[0.2,0,0]}"#,
        r#"{"command":"brush_stroke","kind":"grab","path":[[0.05,0.5,0.85]],"radius":0.1,"strength":1,"delta":[-0.3,0,0]}"#,
    ];
    let mut after = Vec::new();
    for (command, kind) in commands.iter().zip(["off_plane", "across"]) {
        let reply = run(&mut docs, command).unwrap_or(Value::Null);
        assert_eq!(reply.get("live_mirror_rebuilt"), Some(&Value::Bool(false)), "{reply:?}");
        let clipped = reply.get("live_mirror_clipped").and_then(|c| c.get(kind)).and_then(Value::as_u64).unwrap_or(0);
        assert!(clipped > 0, "{kind}: {reply:?}");
        assert!(mirror_exact(&docs), "{kind}: the halves stay exact");
        assert_eq!(faces(&docs), before.0, "{kind}: the faces stay");
        after.push(bits(&docs));
    }
    assert_eq!(saved_deltas(&mut docs), 2);
    docs.step("s", "agent", 2, false).ok();
    assert_eq!(bits(&docs), before.1);
    docs.step("s", "agent", 2, true).ok();
    assert_eq!(bits(&docs), after[1]);
}

/// Pairs found by position miss a kept vertex whose image two vertices
/// share. A stroke that moves one keeps the whole document, rebuilds the
/// derived half, and undoes exactly.
#[test]
fn a_kept_vertex_with_no_image_rebuilds_and_undoes_exactly() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("genos-no-image-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok();
    let path = dir.join("s.gmesh").display().to_string();
    let mut docs = Documents::new();
    docs.open("s", starting_mesh(&json(r#"{"primitive":{"kind":"uv_sphere","radius":1,"segments":16,"rings":8}}"#)).unwrap_or_default()).ok();
    let cube = r#"{"command":"add_primitive","primitive":{"kind":"cuboid","size":[0.3,0.3,0.3]},"at":[0.6,0,0]}"#;
    let setup = run(&mut docs, &format!(r#"[{{"command":"group","op":"live_mirror","axis":"x"}},{cube},{cube},{{"command":"save","path":"{path}"}}]"#));
    assert!(setup.is_ok(), "{setup:?}");
    let mut loaded = Documents::new();
    loaded.open("s", Mesh::new()).ok();
    run(&mut loaded, &format!(r#"{{"command":"load","path":"{path}"}}"#)).ok();
    std::fs::remove_dir_all(&dir).ok();
    let before = bits(&loaded);
    let stroke = r#"{"command":"brush_stroke","kind":"draw","path":[[0.75,0,0]],"radius":0.3,"strength":0.01,"on_surface":false}"#;
    let reply = run(&mut loaded, stroke).unwrap_or(Value::Null);
    assert_eq!(reply.get("live_mirror_rebuilt"), Some(&Value::Bool(true)), "{reply:?}");
    assert!(mirror_exact(&loaded));
    let after = bits(&loaded);
    loaded.undo("s", "agent").ok();
    assert_eq!(bits(&loaded), before);
    loaded.step("s", "agent", 1, true).ok();
    assert_eq!(bits(&loaded), after);
}

/// The selection, the saved selections and the positions, as bits.
fn state(docs: &Documents) -> String {
    let mesh = docs.value("s").cloned().unwrap_or_else(|_| Mesh::new());
    format!("{:?} {:?} {:?} {:?}", bits(docs), mesh.selection, mesh.saved_selections, docs.revision("s"))
}

#[test]
fn selects_undo_with_the_edit_before_them_as_a_whole_copy_does() {
    let (mut docs, mut twin) = (opened(), opened());
    let all = strokes();
    let commands = [
        r#"{"command":"select","by":"sphere","center":[0.3,0.5,0.8],"radius":0.3}"#.to_owned(),
        all[0].clone(),
        r#"{"command":"select","by":"sphere","op":"add","center":[-0.3,0.5,0.8],"radius":0.2}"#.to_owned(),
        r#"{"command":"selection_save","name":"front"}"#.to_owned(),
        all[1].clone(),
        r#"{"command":"select_mode","mode":"face"}"#.to_owned(),
        r#"[{"command":"select","by":"none"},{"command":"selection_load","name":"front"}]"#.to_owned(),
        all[2].clone(),
        r#"{"command":"select","by":"grow"}"#.to_owned(),
    ];
    let start = bits(&docs);
    for command in &commands {
        let light = run(&mut docs, command);
        let whole = run(&mut twin, &heavy(command));
        assert!(light.is_ok() && whole.is_ok(), "{command}: {light:?} / {whole:?}");
        assert_eq!(state(&docs), state(&twin), "{command}");
    }
    let saved = saved_steps(&mut docs);
    let first = saved.len().saturating_sub(3);
    assert!(
        saved[first..].iter().all(|s| s != "copy") && saved[first].lines().any(|l| l.starts_with("s ") || l.starts_with("n ")),
        "the selects ran light and folded into the first stroke's delta: {:?}",
        saved.iter().map(|s| s.lines().filter(|l| !l.starts_with("p ")).map(|l| l.chars().take(40).collect::<String>()).collect::<Vec<_>>()).collect::<Vec<_>>()
    );
    let steps = 3;
    for at in 0..steps {
        docs.undo("s", "agent").ok();
        twin.undo("s", "agent").ok();
        assert_eq!(state(&docs), state(&twin), "undo {at}");
    }
    assert_eq!(bits(&docs), start, "three undos take back the three strokes, and the selects with them");
    for _ in 0..steps {
        docs.step("s", "agent", 1, true).ok();
        twin.step("s", "agent", 1, true).ok();
        assert_eq!(state(&docs), state(&twin), "redo");
    }
}

/// The saved history keeps a select's delta, and a load undoes it.
#[test]
fn saved_select_history_undoes_after_a_load() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("genos-select-undo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok();
    let path = dir.join("s.gmesh");
    let mut docs = opened();
    run(&mut docs, &strokes()[0]).ok();
    run(&mut docs, r#"[{"command":"select","by":"sphere","center":[0.3,0.5,0.8],"radius":0.3},{"command":"selection_save","name":"front"}]"#).ok();
    run(&mut docs, &strokes()[1]).ok();
    run(&mut docs, &format!(r#"{{"command":"save","path":"{}"}}"#, path.display())).ok();
    let mut again = Documents::new();
    again.open("s", Mesh::new()).ok();
    again.execute("s", "agent", &json(&format!(r#"{{"command":"load","path":"{}"}}"#, path.display())), None).ok();
    again.step("s", "agent", 3, false).ok();
    docs.step("s", "agent", 3, false).ok();
    let mesh = again.value("s").cloned().unwrap_or_default();
    assert!(mesh.saved_selections.is_empty() && mesh.selection.vertices.is_empty(), "{:?}", mesh.selection);
    assert_eq!(bits(&again), bits(&docs));
    std::fs::remove_dir_all(&dir).ok();
}
