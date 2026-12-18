//! The mesh viewer: the Open mesh button, the panel's overlays and check
//! list, a live edit landing in the picture, and that it only reads.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use genos_editor_dock::{Editor, EditorInput, EditorKey, MeshSource};
use genos_scene::{Floor, MeshSnapshot, Model, Scene, SnapshotBone, SnapshotCheck, SnapshotCheckpoint, SnapshotClip, SnapshotPose, SnapshotSlot, Vec3, DOCUMENT_SOURCE};

const VIEW: [f32; 2] = [1280.0, 720.0];
/// The fake document is shared, so the tests that move it take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn turn() -> std::sync::MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
/// The revision of the fake document `box`. Revision 2 has one more face.
static REVISION: AtomicU64 = AtomicU64::new(1);

fn names() -> Vec<String> {
    vec!["box".to_owned(), "other".to_owned()]
}

/// Whether the fake document `later` exists yet.
static LATER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn revision(name: &str) -> Option<u64> {
    if name == "later" {
        return LATER.load(Ordering::SeqCst).then_some(1);
    }
    (name == "box").then(|| REVISION.load(Ordering::SeqCst)).or_else(|| (name == "other").then_some(1))
}

fn snapshot(name: &str) -> Result<MeshSnapshot, String> {
    let at = revision(name).ok_or_else(|| format!("{name} is not an open mesh document"))?;
    let mut faces = vec![vec![0, 1, 2, 3]];
    if at >= 2 {
        faces.push(vec![4, 5, 6, 7]);
        faces.push(vec![0, 1, 5, 4]);
    }
    let positions = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
    ];
    Ok(MeshSnapshot {
        name: name.to_owned(),
        kind: "native".into(),
        revision: at,
        weights: vec![Some((0, 0.9)); positions.len()],
        positions,
        faces,
        seams: vec![[0, 1]],
        bones: vec![SnapshotBone { name: "root".into(), head: [0.5, 0.0, 0.5], tail: Some([0.5, 1.0, 0.5]), parent: None }],
        checks: vec![
            SnapshotCheck { name: "topology".into(), ok: at >= 2, detail: "boundary loops".into() },
            SnapshotCheck { name: "skin".into(), ok: true, detail: "ok".into() },
        ],
        // One slot, "cover", worn as "lid" (face 0), "cap" (face 1 when it exists), or
        // "helmet": the cap, hiding the region "side" (face 2) and lifting vertex 0 by its shape "lift".
        slots: vec![SnapshotSlot {
            name: "cover".into(),
            order: 1,
            options: vec!["lid".into(), "cap".into(), "helmet".into()],
            option_parts: vec![vec!["lid".into()], vec!["cap".into()], vec!["cap".into()]],
            optional: false,
            active: Some("lid".into()),
            option_hides: vec![Vec::new(), Vec::new(), vec!["side".into()]],
            option_shapes: vec![Vec::new(), Vec::new(), vec![("lift".into(), 1.0)]],
            option_notes: vec![String::new(), String::new(), "assets/meshes/visor.json does not load".into()],
            none_hides: Vec::new(),
            none_shapes: Vec::new(),
        }],
        part_faces: [("lid".to_owned(), vec![0]), ("cap".to_owned(), if at >= 2 { vec![1] } else { Vec::new() }), ("side".to_owned(), if at >= 2 { vec![2] } else { Vec::new() })].into_iter().collect(),
        slot_shapes: [("lift".to_owned(), vec![(0, [0.0, 0.5, 0.0])])].into_iter().collect(),
        clips: vec![SnapshotClip { name: "rise".into(), duration: 2.0 }],
        // Checkpoint "one" is revision 1 and "two" revision 2; "old" was pruned.
        checkpoints: [("old", false), ("one", true), ("two", true)]
            .into_iter()
            .map(|(point, kept)| SnapshotCheckpoint { name: point.into(), note: String::new(), current: (point == "two") == (at >= 2) && point != "old", kept })
            .collect(),
        ..MeshSnapshot::default()
    })
}

/// The clip "rise" lifts every vertex and bone by its time in metres.
fn pose(name: &str, clip: &str, time: f32) -> Result<SnapshotPose, String> {
    let rest = snapshot(name)?;
    if clip != "rise" {
        return Err(format!("{name} has no clip {clip}"));
    }
    let lift = |p: [f32; 3]| [p[0], p[1] + time, p[2]];
    let bones = rest.bones.into_iter().map(|bone| SnapshotBone { head: lift(bone.head), tail: bone.tail.map(lift), ..bone }).collect();
    Ok(SnapshotPose { positions: rest.positions.iter().copied().map(lift).collect(), bones, bone_dual_quats: Vec::new(), limit_lines: Vec::new() })
}

fn files() -> Vec<String> {
    vec!["saved/later.json".to_owned()]
}

/// Opening the saved file brings the document "later" into being.
fn open_file(path: &str) -> Result<String, String> {
    if path != "saved/later.json" {
        return Err(format!("{path} is not a saved document"));
    }
    LATER.store(true, Ordering::SeqCst);
    Ok("later".into())
}

/// Going back to "one" or "two" makes that revision current.
fn checkpoint(name: &str, point: &str) -> Result<(), String> {
    let at = match (name, point) {
        ("box", "one") => 1,
        ("box", "two") => 2,
        _ => return Err(format!("{name} has no kept checkpoint {point}")),
    };
    REVISION.store(at, Ordering::SeqCst);
    Ok(())
}

/// The fake weapon's wear, in thousandths: the Weapon drawer's finish slider sets it.
static WEAR: AtomicU32 = AtomicU32::new(350);
static FINISH_WRITES: AtomicU32 = AtomicU32::new(0);

/// Only "box" holds a weapon: a state with a finish, and `wear` sets it.
fn weapon(doc: &str, args: &genos_json::Value) -> Result<genos_json::Value, String> {
    if doc != "box" {
        return Err("no weapon".into());
    }
    if args.get("wear").is_some() || args.get("dirt").is_some() {
        FINISH_WRITES.fetch_add(1, Ordering::SeqCst);
    }
    if let Some(w) = args.get("wear").and_then(genos_json::Value::as_f64) {
        WEAR.store(format!("{:.0}", (w * 1000.0).clamp(0.0, 1000.0)).parse().unwrap_or(0), Ordering::SeqCst);
    }
    let wear = f64::from(WEAR.load(Ordering::SeqCst)) / 1000.0;
    genos_json::parse(&format!(r#"{{"weapon":"gun","mag":30,"capacity":30,"chamber":"loaded","bolt":"forward","selector":"safe","reload":"none","roles":[],"finish":{{"wear":{wear},"dirt":0.4,"source":"set"}}}}"#))
}

const SOURCE: MeshSource = MeshSource { names, revision, snapshot, pose, files, open_file, checkpoint, anim, wear, weapon };

/// The fake source has no held meshes; choosing an option changes nothing it
/// poses. It knows the documents it names.
fn wear(doc: &str, _: &str, _: &str) -> Result<(), String> {
    if names().iter().any(|n| n == doc) {
        Ok(())
    } else {
        Err(format!("{doc} is not an open native mesh"))
    }
}

/// The fake animator's one parameter, `speed` 0 to 6, as f32 bits.
static SPEED: AtomicU32 = AtomicU32::new(0x3F80_0000);

fn anim(_: &str, set: Option<(&str, f32)>) -> Vec<(String, f32, f32, f32)> {
    if let Some(("speed", value)) = set {
        SPEED.store(value.to_bits(), Ordering::SeqCst);
    }
    vec![("speed".to_owned(), f32::from_bits(SPEED.load(Ordering::SeqCst)), 0.0, 6.0)]
}

fn model(name: &str, source: &str) -> Model {
    Model {
        name: name.to_owned(),
        asset: String::new(),
        source: source.to_owned(),
        translation: [1.0, 0.0, 1.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        vertices: 8,
        submeshes: 1,
        triangles: 12,
        materials: Vec::new(),
        clips: Vec::new(),
        joints: Vec::new(),
        skeleton: String::new(),
        center: [1.0, 0.5, 1.0],
        half: [0.5; 3],
    }
}

#[test]
fn the_clips_drawer_slides_an_animator_parameter_by_where_it_is_pressed() {
    let _turn = turn();
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    editor.drive(r#"{"do":"viewer_view","drawer":"clips"}"#).expect("drawer");
    let row = editor.viewer_row_pixel("speed").expect("the parameter's slider row");
    click(&mut editor, row, 0);
    let at_start = f32::from_bits(SPEED.load(Ordering::SeqCst));
    click(&mut editor, [row[0] + 80.0, row[1]], 0);
    let further = f32::from_bits(SPEED.load(Ordering::SeqCst));
    assert!(at_start < 0.5, "pressed at the slider's start the speed is near its min: {at_start}");
    assert!(further > at_start + 0.5, "pressed further along it is higher: {further}");
    let label = editor.viewer_row_pixel(&format!("speed {further:.2}"));
    assert!(label.is_some(), "the row shows the value");
}

#[test]
fn the_weapon_drawer_slides_the_finish_wear_by_where_it_is_pressed() {
    let _turn = turn();
    WEAR.store(350, Ordering::SeqCst);
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    editor.drive(r#"{"do":"viewer_view","drawer":"weapon"}"#).expect("drawer");
    let row = editor.viewer_row_pixel("wear 0.35").expect("the finish's wear row shows the value");
    assert!(editor.viewer_row_pixel("Finish (set)").is_some(), "the finish heading names where the values come from");
    click(&mut editor, [row[0] + 120.0, row[1]], 0);
    let wear = f64::from(WEAR.load(Ordering::SeqCst)) / 1000.0;
    assert!(wear > 0.5, "pressed far along the slider the wear goes up: {wear}");
    click(&mut editor, [row[0] - 40.0, row[1]], 0);
    let lower = f64::from(WEAR.load(Ordering::SeqCst)) / 1000.0;
    assert!(lower < wear, "pressed nearer its start it goes down: {lower}");
}

#[test]
fn a_finish_drag_tracks_the_original_slider_and_sends_each_change_once() {
    let _turn = turn();
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    editor.drive(r#"{"do":"viewer_view","drawer":"weapon"}"#).expect("drawer");
    let [start, y] = editor.viewer_row_pixel("wear ").expect("wear");
    let other_y = editor.viewer_row_pixel("dirt ").expect("dirt")[1];
    FINISH_WRITES.store(0, Ordering::SeqCst);
    for tick in 0..5 {
        frame(&mut editor, [start, y], true, tick * 16);
    }
    assert_eq!(FINISH_WRITES.load(Ordering::SeqCst), 1, "holding still must not reapply a finish");
    frame(&mut editor, [start + 80.0, other_y], true, 80);
    frame(&mut editor, [start + 80.01, other_y], true, 88);
    let live = WEAR.load(Ordering::SeqCst);
    assert_eq!(FINISH_WRITES.load(Ordering::SeqCst), 2, "one value step despite subpixel movement");
    assert!(live > 0 && live < 1000, "the first slider still moves while crossing another row");
    frame(&mut editor, [VIEW[0] - 1.0, other_y], false, 96);
    assert_eq!(WEAR.load(Ordering::SeqCst), 1000, "release outside the track clamps to the end");
    frame(&mut editor, [start, y], false, 112);
    assert_eq!(FINISH_WRITES.load(Ordering::SeqCst), 3);
}

fn editor() -> Editor {
    let floor = Floor { position: Vec3::ZERO, half_x: 6.0, half_z: 6.0, color: [0.6; 3] };
    let mut scene = Scene::from_lists(floor, Vec::new(), Vec::new(), Vec::new());
    scene.spawn_model(model("box", &format!("{DOCUMENT_SOURCE}box"))).expect("placed");
    scene.spawn_model(model("crate", "gltf")).expect("cooked");
    let mut editor = Editor::new();
    editor.open_scene(scene);
    editor.set_viewport(VIEW);
    editor.set_mesh_source(SOURCE);
    editor
}

fn viewer(editor: &Editor) -> genos_json::Value {
    genos_json::parse(&editor.inspect()).expect("json").get("viewer").expect("viewer").clone()
}

fn frame(editor: &mut Editor, at: [f32; 2], left: bool, now_ms: u64) {
    editor.input(&EditorInput { x: at[0], y: at[1], buttons: [left, false, false], now_ms, ..EditorInput::default() }).expect("input");
}

#[test]
fn a_mesh_backed_object_has_an_open_mesh_button_and_a_cooked_one_does_not() {
    let mut editor = editor();
    editor.drive(r#"{"do":"select_name","name":"crate"}"#).expect("select");
    editor.run("inspect").expect("inspect");
    assert!(editor.bill_pixel("Open mesh").is_none());
    editor.drive(r#"{"do":"select_name","name":"box"}"#).expect("select");
    editor.run("inspect").expect("inspect");
    let at = editor.bill_pixel("Open mesh").expect("a button");
    assert_eq!(viewer(&editor).get("open").and_then(genos_json::Value::as_bool), Some(false));
    frame(&mut editor, at, true, 0);
    frame(&mut editor, at, false, 30);
    finish_open(&mut editor);
    assert_eq!(editor.viewer_document(), Some("box"));
    let state = viewer(&editor);
    assert_eq!(state.get("doc").and_then(genos_json::Value::as_str), Some("box"));
    assert_eq!(state.get("vertices").and_then(genos_json::Value::as_i64), Some(8));
}

#[test]
fn the_panel_draws_strokes_for_each_overlay_and_lists_the_checks() {
    let _turn = turn();
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    let count = |editor: &mut Editor| editor.paint().strokes.len();
    editor.drive(r#"{"do":"viewer_view","bones":false,"seams":false,"weights":false,"wire":false}"#).expect("view");
    let solid = count(&mut editor);
    editor.drive(r#"{"do":"viewer_view","wire":true}"#).expect("wire");
    let wire = count(&mut editor);
    editor.drive(r#"{"do":"viewer_view","seams":true}"#).expect("seams");
    let seams = count(&mut editor);
    editor.drive(r#"{"do":"viewer_view","weights":true}"#).expect("weights");
    let weights = count(&mut editor);
    assert!(wire > 0 && seams > wire && weights > seams, "{solid} {wire} {seams} {weights}");
    editor.drive(r#"{"do":"viewer_view","bones":true,"selected_bone":"root"}"#).expect("bones");
    let state = viewer(&editor);
    assert_eq!(state.get("fullscreen").and_then(genos_json::Value::as_bool), Some(true));
    assert_eq!(state.get("selected_bone").and_then(genos_json::Value::as_str), Some("root"));
    assert!(fill_count(&mut editor) > 0, "bones fill in over the picture");
    let state = viewer(&editor);
    let checks = state.get("checks").and_then(genos_json::Value::as_array).expect("checks");
    assert_eq!(checks.len(), 2);
    assert_eq!(checks[0].get("ok").and_then(genos_json::Value::as_bool), Some(false));
}

fn finish_checks(editor: &mut Editor) -> genos_json::Value {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let _ = editor.paint();
        let state = viewer(editor);
        if text_of(&state, "checks_status").as_deref() != Some("pending") {
            return state;
        }
        assert!(std::time::Instant::now() < deadline, "mesh checks did not finish");
        std::thread::yield_now();
    }
}

#[test]
fn mesh_checks_wait_for_the_drawer_and_discard_an_old_revision() {
    use std::sync::{mpsc, Mutex};
    use std::time::Duration;

    static GATE: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>> = Mutex::new(None);
    static RUNS: AtomicU32 = AtomicU32::new(0);
    fn check(name: &str, revision: u64) -> Result<Vec<SnapshotCheck>, String> {
        RUNS.fetch_add(1, Ordering::SeqCst);
        assert_eq!(name, "box");
        if revision == 1 {
            let (started, release) = GATE.lock().expect("gate").take().expect("one request");
            started.send(()).expect("start");
            release.recv_timeout(Duration::from_secs(5)).map_err(|error| error.to_string())?;
        }
        Ok(vec![SnapshotCheck { name: "topology".into(), ok: false, detail: format!("revision {revision}") }])
    }

    let _turn = turn();
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    editor.set_viewer_gpu(true);
    editor.set_mesh_checks(check);
    editor.open_viewer("box").expect("open");
    let _ = editor.paint();
    assert_eq!(text_of(&viewer(&editor), "checks_status").as_deref(), Some("deferred"));
    assert_eq!(RUNS.load(Ordering::SeqCst), 0);
    let (begin, started) = mpsc::channel();
    let (release, block) = mpsc::channel();
    *GATE.lock().expect("gate") = Some((begin, block));
    click(&mut editor, [VIEW[0] - 112.0, 18.0], 0);
    let _ = editor.paint();
    started.recv_timeout(Duration::from_secs(5)).expect("drawer requests checks");
    REVISION.store(2, Ordering::SeqCst);
    assert!(!editor.paint().rects.is_empty());
    assert_eq!(text_of(&viewer(&editor), "checks_status").as_deref(), Some("pending"));
    release.send(()).expect("release old check");
    let state = finish_checks(&mut editor);
    assert_eq!(text_of(&state, "checks_status").as_deref(), Some("ready"));
    let rows = state.get("checks").and_then(genos_json::Value::as_array).expect("checks");
    assert_eq!(rows.len(), 2, "preserve immediate rows without duplicates");
    assert_eq!(text_of(&rows[0], "detail").as_deref(), Some("revision 2"));
    assert_eq!(rows[0].get("ok").and_then(genos_json::Value::as_bool), Some(false));
    assert_eq!(text_of(&rows[1], "name").as_deref(), Some("skin"));
    for open in [false, true] {
        editor.drive(&format!(r#"{{"do":"viewer_view","checks":{open}}}"#)).expect("toggle");
        let _ = finish_checks(&mut editor);
    }
    assert_eq!(RUNS.load(Ordering::SeqCst), 2);
}

#[test]
fn viewer_reports_checker_errors_and_leaves_non_native_checks_alone() {
    let _turn = turn();
    let mut editor = editor();
    editor.set_mesh_source(MeshSource {
        snapshot: |name| {
            let mut data = snapshot(name)?;
            if name == "other" {
                data.kind = "asset".into();
            }
            Ok(data)
        },
        ..SOURCE
    });
    editor.set_mesh_checks(|_, _| Err("mesh unavailable".into()));
    let show = genos_json::parse(r#"{"do":"viewer_view","checks":true}"#).expect("request");
    editor.open_viewer("box").expect("open");
    let reply = editor.viewer_call(&show).expect("show");
    assert_eq!(text_of(&reply, "checks_status").as_deref(), Some("pending"));
    let failed = finish_checks(&mut editor);
    assert_eq!(text_of(&failed, "checks_status").as_deref(), Some("error"));
    assert_eq!(text_of(&failed, "checks_error").as_deref(), Some("mesh unavailable"));
    editor.open_viewer("other").expect("open");
    let reply = editor.viewer_call(&show).expect("show");
    assert_eq!(text_of(&reply, "checks_status").as_deref(), Some("ready"));
    assert_eq!(reply.get("checks_error"), Some(&genos_json::Value::Null));
}

#[test]
fn an_edit_that_lands_while_the_viewer_is_open_shows_the_next_frame() {
    let _turn = turn();
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    let before = editor.paint();
    assert_eq!(viewer(&editor).get("updates").and_then(genos_json::Value::as_i64), Some(0));
    REVISION.store(2, Ordering::SeqCst);
    let after = editor.paint();
    let state = viewer(&editor);
    assert_eq!(state.get("revision").and_then(genos_json::Value::as_i64), Some(2));
    assert_eq!(state.get("faces").and_then(genos_json::Value::as_i64), Some(3));
    assert_eq!(state.get("updates").and_then(genos_json::Value::as_i64), Some(1));
    assert!(before.strokes != after.strokes || sketch(&before.rects) != sketch(&after.rects), "the picture changed");
    REVISION.store(1, Ordering::SeqCst);
}

#[test]
fn the_panel_orbits_with_a_drag_and_closes_and_leaves_the_scene_alone() {
    let _turn = turn();
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    let scene = editor.scene().clone();
    let camera = editor.camera();
    editor.open_viewer("box").expect("open");
    let yaw = viewer(&editor).get("yaw").and_then(genos_json::Value::as_f64).expect("yaw");
    // The picture is the whole window.
    let content = editor.paint().viewport;
    let at = [content.x + content.w * 0.5, content.y + content.h * 0.5];
    frame(&mut editor, at, true, 0);
    frame(&mut editor, [at[0] + 40.0, at[1]], true, 20);
    frame(&mut editor, [at[0] + 40.0, at[1]], false, 40);
    let turned = viewer(&editor).get("yaw").and_then(genos_json::Value::as_f64).expect("yaw");
    assert!((turned - yaw - 0.4).abs() < 1.0e-3, "{yaw} {turned}");
    assert_eq!(editor.camera(), camera, "the scene camera did not move");
    assert!(*editor.scene() == scene, "the viewer wrote nothing");
    editor.close_viewer();
    assert!(editor.viewer_document().is_none());
}

#[test]
fn opening_a_document_that_is_not_open_is_an_error_and_the_next_button_steps_documents() {
    let mut editor = editor();
    assert!(editor.open_viewer("ghost").is_err());
    editor.open_viewer("box").expect("open");
    editor.drive(r#"{"do":"viewer_step"}"#).expect("next");
    assert_eq!(editor.viewer_document(), Some("other"));
    let mut bare = Editor::new();
    assert!(bare.open_viewer("box").is_err());
}

#[test]
fn a_viewer_asked_for_with_wait_opens_when_the_document_appears() {
    let _turn = turn();
    LATER.store(false, Ordering::SeqCst);
    let mut editor = editor();
    editor.drive(r#"{"do":"open_viewer","doc":"later","wait":true,"metallic":1.0,"solid":false,"selected_bone":"root"}"#).expect("waits");
    assert!(editor.viewer_document().is_none());
    assert_eq!(viewer(&editor).get("waiting_for").and_then(genos_json::Value::as_str), Some("later"));
    let _ = editor.paint();
    assert!(editor.viewer_document().is_none(), "still not there");
    LATER.store(true, Ordering::SeqCst);
    let _ = editor.paint();
    assert_eq!(editor.viewer_document(), Some("later"));
    let state = viewer(&editor);
    assert_eq!(state.get("metallic").and_then(genos_json::Value::as_f64), Some(1.0), "the view settings came with it");
    assert_eq!(state.get("solid").and_then(genos_json::Value::as_bool), Some(false));
    assert_eq!(state.get("selected_bone").and_then(genos_json::Value::as_str), Some("root"));
    assert!(editor.drive(r#"{"do":"open_viewer","doc":"never"}"#).is_err(), "without wait it is an error");
    LATER.store(false, Ordering::SeqCst);
}

#[test]
fn a_view_request_aims_at_a_point_and_comes_close_for_a_detail_shot() {
    let _turn = turn();
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    let fitted = viewer(&editor).get("distance").and_then(genos_json::Value::as_f64).expect("distance");
    editor.drive(r#"{"do":"viewer_view","fit":true,"target":[0.25,-0.5,1],"distance":0.01}"#).expect("view");
    let shown = viewer(&editor);
    let target: Vec<f64> = shown.get("target").and_then(genos_json::Value::as_array).expect("target").iter().filter_map(genos_json::Value::as_f64).collect();
    assert_eq!(target, [0.25, -0.5, 1.0], "the fit runs first, then the target moves the orbit centre");
    let close = shown.get("distance").and_then(genos_json::Value::as_f64).expect("distance");
    assert!(close < fitted * 0.2, "a request comes closer than the wheel: {close} against a fit of {fitted}");
    assert!(editor.drive(r#"{"do":"viewer_view","target":[1,2]}"#).is_err(), "a target is three numbers");
}

#[test]
fn a_fit_leaves_a_margin_around_the_mesh_in_a_short_panel() {
    let _turn = turn();
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    editor.set_viewport([640.0, 360.0]);
    editor.open_viewer("box").expect("open");
    editor.drive(r#"{"do":"viewer_view","bones":true,"seams":true,"weights":false,"wire":true}"#).expect("view");
    let paint = editor.paint();
    let [x, y, w, h] = editor.viewer_picture_box().expect("picture");
    let inset = 4.0;
    let inside = |px: f32, py: f32| px >= x && px <= x + w && py >= y && py <= y + h;
    let near_edge = |px: f32, py: f32| {
        (px - x).abs() < inset || (px - (x + w)).abs() < inset || (py - y).abs() < inset || (py - (y + h)).abs() < inset
    };
    let strokes: Vec<_> = paint
        .strokes
        .iter()
        .filter(|s| inside(s.a[0], s.a[1]) || inside(s.b[0], s.b[1]))
        .collect();
    assert!(!strokes.is_empty(), "the mesh is drawn in the picture at {x} {y} {w} {h}");
    let tight = strokes.iter().filter(|s| near_edge(s.a[0], s.a[1]) || near_edge(s.b[0], s.b[1])).count();
    assert_eq!(tight, 0, "the fit left a margin; {} strokes, {tight} on the edge", strokes.len());
}

/// Rectangles as numbers, to compare two pictures.
fn sketch(rects: &[genos_ui::Paint]) -> Vec<[f32; 7]> {
    rects.iter().map(|r| [r.x, r.y, r.w, r.h, r.color[0], r.color[1], r.color[2]]).collect()
}

/// Rectangles the panel's fill drew: the ones inside the picture's area that are not panel chrome.
fn fill_count(editor: &mut Editor) -> usize {
    let paint = editor.paint();
    paint.rects.iter().filter(|rect| rect.w <= 150.0 && rect.h > 2.9 && rect.h < 3.1).count()
}

fn number(editor: &Editor, field: &str) -> i64 {
    viewer(editor).get(field).and_then(genos_json::Value::as_i64).expect("number")
}

#[test]
fn the_fill_is_drawn_again_only_when_what_it_shows_changes() {
    let _turn = turn();
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    assert!(fill_count(&mut editor) > 0, "the box is filled in");
    assert_eq!(number(&editor, "renders"), 1);
    let _ = editor.paint();
    assert_eq!(number(&editor, "renders"), 1, "a still view costs nothing");
    editor.drive(r#"{"do":"viewer_view","yaw":1.3}"#).expect("orbit");
    let _ = editor.paint();
    assert_eq!(number(&editor, "renders"), 2, "a new angle draws again");
    REVISION.store(2, Ordering::SeqCst);
    let _ = editor.paint();
    assert_eq!(number(&editor, "renders"), 3, "a new revision draws again");
    editor.drive(r#"{"do":"viewer_view","metallic":1.0,"roughness":0.2,"base_color":[0.9,0.6,0.2]}"#).expect("material");
    let _ = editor.paint();
    assert_eq!(number(&editor, "renders"), 4, "a new material draws again");
    REVISION.store(1, Ordering::SeqCst);
}

#[test]
fn the_solid_switch_trades_the_fill_for_the_strokes_and_the_material_changes_the_colours() {
    let _turn = turn();
    REVISION.store(2, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    let plastic = editor.paint();
    editor.drive(r#"{"do":"viewer_view","metallic":1.0,"roughness":0.25}"#).expect("metal");
    let metal = editor.paint();
    assert_ne!(sketch(&plastic.rects), sketch(&metal.rects), "metal reads differently from plastic");
    editor.drive(r#"{"do":"viewer_view","solid":false,"bones":false,"wire":false}"#).expect("strokes");
    let strokes = editor.paint();
    assert_eq!(fill_count(&mut editor), 0, "no fill with Solid off");
    assert!(strokes.strokes.is_empty(), "Solid off leaves no face-edge strokes");
    editor.drive(r#"{"do":"viewer_view","wire":true}"#).expect("wire");
    let wire = editor.paint();
    assert!(!wire.strokes.is_empty(), "Wire still draws the edges");
    assert!(editor.drive(r#"{"do":"viewer_view","base_color":[1,2]}"#).is_err());
    REVISION.store(1, Ordering::SeqCst);
}

#[test]
fn opening_a_mesh_during_play_restores_the_editor_camera_before_the_viewer_takes_it() -> Result<(), String> {
    let _turn = turn();
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    let camera = editor.camera();
    editor.set_play_available(true);
    editor.run("play")?;
    editor.look_from(genos_scene::Vec3::ZERO, 1., 0.);
    editor.open_viewer("box")?;
    assert!(!editor.playing());
    assert!(editor.run("play").is_err());
    editor.close_viewer();
    assert_eq!(editor.camera(), camera);
    Ok(())
}

#[test]
fn escape_closes_the_view_and_restores_the_camera_and_the_selection() {
    let _turn = turn();
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    editor.drive(r#"{"do":"select_name","name":"box"}"#).expect("select");
    let selection = editor.selection();
    let camera = editor.camera();
    editor.open_viewer("box").expect("open");
    assert_eq!(viewer(&editor).get("fullscreen").and_then(genos_json::Value::as_bool), Some(true));
    let paint = editor.paint();
    assert!((paint.viewport.w - VIEW[0]).abs() < 1.0 && (paint.viewport.h - VIEW[1]).abs() < 1.0);
    editor.input(&EditorInput { keys: vec![EditorKey::Clear], ..EditorInput::default() }).expect("esc");
    assert!(editor.viewer_document().is_none());
    assert_eq!(editor.camera(), camera, "the scene camera came back");
    assert_eq!(editor.selection(), selection);
    editor.run("inspect").expect("inspect");
    assert!(editor.bill_pixel("Open mesh").is_some(), "the selection came back");
}

#[test]
fn a_selected_bone_is_named_in_inspect() {
    let _turn = turn();
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    editor.drive(r#"{"do":"viewer_view","bones":true,"names":true,"selected_bone":"root"}"#).expect("view");
    let state = viewer(&editor);
    assert_eq!(state.get("names").and_then(genos_json::Value::as_bool), Some(true));
    assert_eq!(state.get("selected_bone").and_then(genos_json::Value::as_str), Some("root"));
    assert!(editor.drive(r#"{"do":"viewer_view","selected_bone":"ghost"}"#).is_err());
}

fn text_of(state: &genos_json::Value, key: &str) -> Option<String> {
    state.get(key).and_then(genos_json::Value::as_str).map(str::to_owned)
}

fn number_of(state: &genos_json::Value, key: &str) -> Option<f64> {
    state.get(key).and_then(genos_json::Value::as_f64)
}

/// Press and release at `at`.
fn click(editor: &mut Editor, at: [f32; 2], now_ms: u64) {
    frame(editor, at, true, now_ms);
    frame(editor, at, false, now_ms + 30);
}

#[test]
fn wearing_an_option_hides_its_regions_and_puts_its_slot_shapes_on_the_rest_pose() {
    let _turn = turn();
    REVISION.store(2, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    let shown = |editor: &Editor| number_of(&viewer(editor), "shown_faces");
    let rest_y = |editor: &Editor| editor.viewer_state().map(|s| s.rest_positions[0][1]);
    assert_eq!(shown(&editor), Some(2.0), "the lid and the side");
    assert_eq!(rest_y(&editor), Some(0.0));
    editor.drive(r#"{"do":"viewer_view","wear":{"cover":"helmet"}}"#).expect("wear");
    assert_eq!(shown(&editor), Some(1.0), "the helmet shows the cap and hides the side");
    assert_eq!(rest_y(&editor), Some(0.5), "its shape lifts vertex 0 before skinning");
    assert_eq!(editor.viewer_state().map(|s| s.snapshot.positions[0][1]), Some(0.5), "the picture draws the worn rest");
    let slot = viewer(&editor).get("slots").and_then(genos_json::Value::as_array).and_then(|s| s.first()).cloned().expect("a slot");
    let hides = slot.get("hides").and_then(genos_json::Value::as_array).map(|h| h.iter().filter_map(genos_json::Value::as_str).map(str::to_owned).collect::<Vec<_>>());
    assert_eq!(hides, Some(vec!["side".to_owned()]));
    assert_eq!(slot.get("shapes").and_then(|s| s.get("lift")).and_then(genos_json::Value::as_f64), Some(1.0));
    editor.drive(r#"{"do":"viewer_view","hide_slots":["cover"]}"#).expect("hide");
    assert_eq!(rest_y(&editor), Some(0.0), "a hidden slot drives no shape");
    editor.drive(r#"{"do":"viewer_view","wear":{"cover":"cap"}}"#).expect("wear");
    assert_eq!(shown(&editor), Some(2.0), "the cap hides nothing");
    assert_eq!(rest_y(&editor), Some(0.0));
}

#[test]
fn the_slots_drawer_hides_a_slot_and_shows_another_alternative_without_editing_the_document() {
    let _turn = turn();
    REVISION.store(2, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    let shown = |editor: &Editor| number_of(&viewer(editor), "shown_faces");
    assert_eq!(shown(&editor), Some(2.0), "of three faces, the cap the slot does not wear is hidden");
    editor.drive(r#"{"do":"viewer_view","drawer":"slots"}"#).expect("drawer");
    let renders = number_of(&viewer(&editor), "renders");
    let row = editor.viewer_row_pixel("cover: lid").expect("the slot's row");
    click(&mut editor, row, 0);
    assert_eq!(shown(&editor), Some(1.0), "hiding the slot hides the lid it wears");
    let _ = editor.paint();
    assert_ne!(number_of(&viewer(&editor), "renders"), renders, "the fill is drawn again");
    let cap = editor.viewer_row_pixel("( ) cap").expect("the cap's row");
    click(&mut editor, cap, 100);
    let state = viewer(&editor);
    let slot = state.get("slots").and_then(genos_json::Value::as_array).and_then(|s| s.first()).cloned().expect("a slot");
    assert_eq!(text_of(&slot, "wearing").as_deref(), Some("cap"));
    assert_eq!(text_of(&slot, "active").as_deref(), Some("lid"), "the document still wears the lid");
    assert_eq!(slot.get("shown").and_then(genos_json::Value::as_bool), Some(true), "picking an alternative shows the slot");
    assert_eq!(shown(&editor), Some(2.0));
    assert!(editor.drive(r#"{"do":"viewer_view","wear":{"cover":"hat"}}"#).is_err(), "only an alternative of the slot");
    let rows: Vec<String> = viewer(&editor).get("rows").and_then(genos_json::Value::as_array).expect("rows").iter().filter_map(genos_json::Value::as_str).map(str::to_owned).collect();
    assert!(rows.iter().any(|r| r.trim() == "! assets/meshes/visor.json does not load"), "an option that cannot be drawn says why: {rows:?}");
    let note = slot.get("notes").and_then(|n| n.get("helmet")).and_then(genos_json::Value::as_str);
    assert_eq!(note, Some("assets/meshes/visor.json does not load"));
}

#[test]
fn the_clips_drawer_plays_a_clip_and_a_held_time_poses_the_picture() {
    let _turn = turn();
    REVISION.store(1, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    editor.drive(r#"{"do":"viewer_view","drawer":"clips"}"#).expect("drawer");
    let row = editor.viewer_row_pixel("rise").expect("the clip's row");
    click(&mut editor, row, 0);
    let state = viewer(&editor);
    assert_eq!(text_of(&state, "clip").as_deref(), Some("rise"));
    assert_eq!(state.get("playing").and_then(genos_json::Value::as_bool), Some(true));
    editor.drive(r#"{"do":"viewer_view","clip":"rise","time":1.5,"play":false}"#).expect("hold");
    let state = viewer(&editor);
    assert_eq!(state.get("playing").and_then(genos_json::Value::as_bool), Some(false));
    assert_eq!(number_of(&state, "time"), Some(1.5));
    let centre_y = |editor: &Editor| viewer(editor).get("shown_centre").and_then(genos_json::Value::as_array).and_then(|c| c.get(1)).and_then(genos_json::Value::as_f64).expect("centre");
    let renders = number_of(&viewer(&editor), "renders");
    let _ = editor.paint();
    assert_ne!(number_of(&viewer(&editor), "renders"), renders, "a new pose draws the fill again");
    let lifted = centre_y(&editor);
    editor.drive(r#"{"do":"viewer_view","clip":null}"#).expect("rest");
    assert_eq!(viewer(&editor).get("clip"), Some(&genos_json::Value::Null));
    assert!((lifted - centre_y(&editor) - 1.5).abs() < 1e-4, "held at 1.5 s the box is 1.5 m up: {lifted} against {}", centre_y(&editor));
    assert!(editor.drive(r#"{"do":"viewer_view","clip":"jump"}"#).is_err(), "a clip the document does not have");
}

#[test]
fn meshes_in_settings_reopens_the_document_without_waiting_for_its_snapshot() {
    let _turn = turn();
    let mut editor = editor();
    editor.prepare_mesh_on_open(|_| std::thread::current().id());
    editor.run("settings").expect("settings");
    let meshes = editor.debug_widgets().into_iter().find(|w| w.text == "Meshes").expect("Meshes");
    click(&mut editor, meshes.centre(), 0);
    assert_eq!(text_of(&viewer(&editor), "loading").as_deref(), Some("box"));
    assert!(editor.viewer_row_pixel("saved/later.json").is_some());
    finish_open(&mut editor);
    assert_eq!(editor.viewer_document(), Some("box"));
    assert_ne!(editor.take_prepared_mesh::<std::thread::ThreadId>().expect("prepared"), std::thread::current().id());
    assert_eq!(text_of(&viewer(&editor), "drawer").as_deref(), Some("meshes"));
}

#[test]
fn the_meshes_drawer_lists_open_and_saved_documents_and_opens_a_saved_one() {
    let _turn = turn();
    LATER.store(false, Ordering::SeqCst);
    let mut editor = editor();
    editor.drive(r#"{"do":"open_browser"}"#).expect("browse");
    let state = viewer(&editor);
    assert_eq!(text_of(&state, "drawer").as_deref(), Some("meshes"));
    let rows: Vec<String> = state.get("rows").and_then(genos_json::Value::as_array).expect("rows").iter().filter_map(genos_json::Value::as_str).map(str::to_owned).collect();
    assert!(rows.iter().any(|r| r.trim() == "box") && rows.iter().any(|r| r.contains("saved/later.json")), "{rows:?}");
    let row = editor.viewer_row_pixel("saved/later.json").expect("the saved row");
    click(&mut editor, row, 0);
    finish_open(&mut editor);
    assert_eq!(editor.viewer_document(), Some("later"));
    assert_eq!(text_of(&viewer(&editor), "drawer").as_deref(), Some("meshes"), "the drawer stays open on the next mesh");
}

#[test]
fn the_viewer_call_runs_one_action_and_replies_with_what_the_viewer_shows() {
    let _turn = turn();
    REVISION.store(2, Ordering::SeqCst);
    let mut editor = editor();
    let closed = editor.viewer_call(&genos_json::parse("{}").unwrap_or(genos_json::Value::Null)).unwrap_or(genos_json::Value::Null);
    assert_eq!(closed.get("open").and_then(genos_json::Value::as_bool), Some(false), "{closed:?}");
    let call = |editor: &mut Editor, text: &str| editor.viewer_call(&genos_json::parse(text).unwrap_or(genos_json::Value::Null));
    let opened = call(&mut editor, r#"{"do":"open_viewer","doc":"box"}"#).unwrap_or(genos_json::Value::Null);
    assert_eq!(text_of(&opened, "doc").as_deref(), Some("box"), "{opened:?}");
    let posed = call(&mut editor, r#"{"do":"viewer_view","clip":"rise","time":1}"#).unwrap_or(genos_json::Value::Null);
    assert_eq!(text_of(&posed, "clip").as_deref(), Some("rise"));
    assert_eq!(posed, viewer(&editor), "the reply is what inspect reports");
    assert!(call(&mut editor, r#"{"do":"select"}"#).is_err(), "only viewer actions");
}

#[test]
fn the_versions_drawer_lists_the_open_documents_checkpoints_and_goes_back_to_one() {
    let _turn = turn();
    REVISION.store(2, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    editor.drive(r#"{"do":"viewer_view","drawer":"versions"}"#).expect("drawer");
    let rows: Vec<String> = viewer(&editor).get("rows").and_then(genos_json::Value::as_array).expect("rows").iter().filter_map(genos_json::Value::as_str).map(str::to_owned).collect();
    assert_eq!(rows, ["box: newest last", "( ) old  (pruned)", "( ) one", "(o) two"]);
    let pruned = editor.viewer_row_pixel("old").expect("the pruned row");
    click(&mut editor, pruned, 0);
    assert_eq!(REVISION.load(Ordering::SeqCst), 2, "a pruned checkpoint cannot be chosen");
    let one = editor.viewer_row_pixel("( ) one").expect("the row of one");
    click(&mut editor, one, 100);
    let _ = editor.paint();
    let state = viewer(&editor);
    assert_eq!(number_of(&state, "revision"), Some(1.0), "the picture follows the document back");
    let current: Vec<String> = state.get("checkpoints").and_then(genos_json::Value::as_array).expect("checkpoints").iter().filter(|c| c.get("current").and_then(genos_json::Value::as_bool) == Some(true)).filter_map(|c| text_of(c, "name")).collect();
    assert_eq!(current, ["one"]);
    assert!(editor.drive(r#"{"do":"viewer_view","checkpoint":"three"}"#).is_err(), "a checkpoint the document does not have");
    editor.drive(r#"{"do":"viewer_view","checkpoint":"two"}"#).expect("forward again");
    assert_eq!(REVISION.load(Ordering::SeqCst), 2);
}

#[test]
fn gpu_mode_skips_cpu_fill_and_backdrop_while_keeping_chrome_and_overlays() {
    let _turn = turn();
    REVISION.store(2, Ordering::SeqCst);
    let mut editor = editor();
    editor.open_viewer("box").expect("open");
    assert_eq!(text_of(&viewer(&editor), "renderer").as_deref(), Some("cpu"));
    editor.set_viewer_gpu(true);
    assert_eq!(text_of(&viewer(&editor), "renderer").as_deref(), Some("gpu"));
    editor.drive(r#"{"do":"viewer_view","wire":true,"bones":false}"#).expect("wire");
    let paint = editor.paint();
    let has_full_backdrop = paint
        .rects
        .iter()
        .any(|rect| rect.w >= VIEW[0] - 1.0 && rect.h >= VIEW[1] - 1.0);
    assert!(!has_full_backdrop, "gpu mode leaves the window clear for the GPU render");
    assert_eq!(fill_count(&mut editor), 0, "gpu mode skips the 3x3 CPU fill pass");
    assert!(!paint.strokes.is_empty(), "wireframe strokes still draw over the GPU mesh");
    let state = editor.viewer_state().expect("viewer state");
    assert_eq!(state.doc, "box");
    assert!(state.solid);
    let first = number(&editor, "renders");
    let _ = editor.paint();
    assert_eq!(number(&editor, "renders"), first, "still view does not recount");
    editor.drive(r#"{"do":"viewer_view","yaw":1.5}"#).expect("orbit");
    let _ = editor.paint();
    assert_eq!(number(&editor, "renders"), first + 1, "camera move counts a new draw");
    REVISION.store(1, Ordering::SeqCst);
}

#[test]
fn channel_inspection_modes_switch_via_editor_viewer_and_keep_overlays_intact() {
    let _turn = turn();
    REVISION.store(2, Ordering::SeqCst);
    let mut editor = editor();
    let call = |editor: &mut Editor, text: &str| {
        editor.viewer_call(&genos_json::parse(text).unwrap_or(genos_json::Value::Null))
    };
    let opened = call(&mut editor, r#"{"do":"open_viewer","doc":"box"}"#).expect("open");
    assert_eq!(text_of(&opened, "channel").as_deref(), Some("lit"));
    assert_eq!(opened.get("solid").and_then(genos_json::Value::as_bool), Some(true));
    assert_eq!(opened.get("show_bones").and_then(genos_json::Value::as_bool), Some(true));
    assert_eq!(
        opened.get("maps").and_then(|m| m.get("albedo")).and_then(genos_json::Value::as_bool),
        Some(false)
    );
    editor.drive(r#"{"do":"viewer_view","wire":true}"#).expect("wire");
    let _ = editor.paint();
    let before_renders = number(&editor, "renders");
    for (name, expected) in [
        ("albedo", genos_editor_dock::ViewChannel::Albedo),
        ("normal", genos_editor_dock::ViewChannel::Normal),
        ("ao", genos_editor_dock::ViewChannel::Ao),
        ("roughness", genos_editor_dock::ViewChannel::Roughness),
        ("lit", genos_editor_dock::ViewChannel::Lit),
    ] {
        let reply = call(&mut editor, &format!(r#"{{"channel":"{name}"}}"#)).expect(name);
        assert_eq!(text_of(&reply, "channel").as_deref(), Some(name));
        assert_eq!(reply.get("wire").and_then(genos_json::Value::as_bool), Some(true));
        assert_eq!(reply.get("solid").and_then(genos_json::Value::as_bool), Some(true));
        assert_eq!(reply.get("show_bones").and_then(genos_json::Value::as_bool), Some(true));
        let state = editor.viewer_state().expect("state");
        assert_eq!(state.channel, expected);
    }
    let _ = editor.paint();
    assert_eq!(number(&editor, "renders"), before_renders, "returning to lit matches cached key");
    call(&mut editor, r#"{"do":"viewer_view","channel":"normal"}"#).expect("normal");
    let _ = editor.paint();
    assert_eq!(number(&editor, "renders"), before_renders + 1, "channel switch redraws");
    assert!(call(&mut editor, r#"{"channel":"curvatures"}"#).is_err(), "unknown channel rejected");
    assert_eq!(text_of(&viewer(&editor), "channel").as_deref(), Some("normal"));
    REVISION.store(1, Ordering::SeqCst);
}

fn finish_open(editor: &mut Editor) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while text_of(&viewer(editor), "loading").is_some() {
        assert!(std::time::Instant::now() < deadline, "mesh worker did not finish");
        let _ = editor.paint();
        std::thread::yield_now();
    }
}

#[test]
fn pending_open_paints_the_previous_view_and_takes_only_the_latest_choice() {
    use std::sync::{mpsc, Mutex};
    use std::time::Duration;

    static STORE: Mutex<()> = Mutex::new(());
    static GATE: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>> = Mutex::new(None);

    fn slow_snapshot(doc: &str) -> Result<MeshSnapshot, String> {
        if doc == "later" {
            let _store = STORE.lock().expect("fake document store");
            let (loading, release) = GATE.lock().expect("test control").take().expect("one request");
            loading.send(()).expect("notify");
            release.recv_timeout(Duration::from_secs(5)).expect("frame ran during load");
        }
        snapshot(doc)
    }
    fn cached_names() -> Vec<String> {
        assert!(STORE.try_lock().is_ok(), "the drawer should use its cached names");
        names()
    }
    fn check_revision(doc: &str) -> Option<u64> {
        assert!(STORE.try_lock().is_ok(), "the frame cannot wait for the document store");
        revision(doc)
    }

    let _turn = turn();
    let mut editor = editor();
    editor.set_viewer_gpu(true);
    editor.set_mesh_source(MeshSource { snapshot: slow_snapshot, names: cached_names, revision: check_revision, ..SOURCE });
    editor.open_browser().expect("browse");
    let (loading, started) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    *GATE.lock().expect("test control") = Some((loading, resume));
    let row = editor.viewer_row_pixel("saved/later.json").expect("file");
    click(&mut editor, row, 0);
    started.recv_timeout(Duration::from_secs(5)).expect("loading");
    assert!(!editor.paint().rects.is_empty());
    assert_eq!(text_of(&viewer(&editor), "loading").as_deref(), Some("saved/later.json"));
    assert_eq!(editor.viewer_document(), Some("box"));
    let other = editor.viewer_row_pixel("other").expect("document");
    click(&mut editor, other, 100);
    release.send(()).expect("finish old request");
    finish_open(&mut editor);
    assert_eq!(editor.viewer_document(), Some("other"));
}

#[test]
fn a_failed_open_keeps_the_old_view_and_escape_cancels_the_next_open() {
    let _turn = turn();
    let mut editor = editor();
    editor.set_mesh_source(MeshSource { open_file: |_| Err("bad file".into()), ..SOURCE });
    editor.open_browser().expect("browse");
    let row = editor.viewer_row_pixel("saved/later.json").expect("file");
    click(&mut editor, row, 0);
    finish_open(&mut editor);
    assert_eq!(editor.viewer_document(), Some("box"));
    assert!(text_of(&viewer(&editor), "load_error").is_some_and(|error| error.contains("bad file")));
    let other = editor.viewer_row_pixel("other").expect("document");
    click(&mut editor, other, 100);
    assert!(text_of(&viewer(&editor), "load_error").is_none());
    editor.input(&EditorInput { keys: vec![EditorKey::Clear], ..EditorInput::default() }).expect("cancel");
    assert!(text_of(&viewer(&editor), "loading").is_none());
    let _ = editor.paint();
    assert!(!editor.viewer_open());
}
