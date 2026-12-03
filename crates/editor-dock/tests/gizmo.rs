//! The gizmos on a box the renderer draws: the rings stand at the middle of
//! the box, a turn spins it where it stands, and a scale writes only
//! `LocalTransform.scale` on the axis dragged. Geometry sizes stay the
//! authored base. Each runs on a root object and on a child.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{Editor, EditorInput};
use genos_scene::{set_parent, Floor, Light, Scene, Shape, Solid, Vec3, Wall};

const VIEW: [f32; 2] = [1280.0, 720.0];
/// A pixel in the viewport that shows no object.
const SKY: [f32; 2] = [700.0, 120.0];

fn solid(x: f32, z: f32, size: f32, height: f32) -> Solid {
    Solid {
        shape: Shape::Square,
        position: Vec3::new(x, 0.0, z),
        size,
        height,
        color: [0.2, 0.6, 0.3],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    }
}

/// Solid 0 and 1 stand on the floor. Solid 2 is a child of the wall.
fn editor() -> Editor {
    let wall = Wall {
        position: Vec3::new(2.0, 0.0, 0.0),
        half_x: 0.2,
        half_z: 2.0,
        height: 3.0,
        base: 0.0,
        color: [0.8, 0.8, 0.8],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    };
    let light = Light {
        position: Vec3::new(0.0, 2.0, 0.0),
        color: [1.0; 3],
        direction: Vec3::ZERO,
    };
    let floor = Floor {
        position: Vec3::ZERO,
        half_x: 4.0,
        half_z: 4.0,
        color: [0.6; 3],
    };
    let mut scene = Scene::from_lists(
        floor,
        vec![wall],
        vec![
            solid(-1.0, 1.0, 1.0, 2.0),
            solid(-1.5, -1.5, 1.0, 1.0),
            solid(0.0, 1.0, 1.0, 1.0),
        ],
        vec![light],
    );
    let parent = scene.wall_handle(0).expect("wall");
    let child = scene.solid_handle(2).expect("child");
    set_parent(&mut scene, child, parent).expect("parent");
    let mut editor = Editor::new();
    editor.open_scene(scene);
    editor.set_viewport(VIEW);
    editor
}

fn pick_solid(editor: &mut Editor, index: usize, mode: &str) {
    let handle = editor.scene().solid_handle(index).expect("solid");
    editor.select(handle).expect("select");
    editor.set_gizmo_mode(mode).expect("mode");
}

fn close(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1.0e-4
}

fn size_height(editor: &Editor, index: usize) -> (f32, f32) {
    let solid = editor.scene().solid_at(index).expect("solid");
    (solid.size, solid.height)
}

#[test]
fn the_rings_stand_at_the_middle_of_the_box_for_a_root_and_a_child() {
    let mut editor = editor();
    for (index, middle) in [
        (0, Vec3::new(-1.0, 1.0, 1.0)),
        (2, Vec3::new(2.0, 0.5, 1.0)),
    ] {
        pick_solid(&mut editor, index, "rotate");
        let origin = editor.gizmo_origin().expect("origin");
        assert!(
            close(origin, middle),
            "solid {index}: ring at {origin:?}, box middle {middle:?}"
        );
    }
}

#[test]
fn all_three_rotate_rings_are_offered() {
    let mut editor = editor();
    pick_solid(&mut editor, 0, "rotate");
    assert!(editor.gizmo_handle_pixel("rotate.x").is_some());
    assert!(editor.gizmo_handle_pixel("rotate.y").is_some());
    assert!(editor.gizmo_handle_pixel("rotate.z").is_some());
}

#[test]
fn a_turn_spins_the_box_where_it_stands() {
    for index in [0, 2] {
        let mut editor = editor();
        pick_solid(&mut editor, index, "rotate");
        let place = editor.scene().solid_translation(index);
        let yaw = editor.scene().solid_yaw(index);
        let origin = editor.gizmo_origin().expect("origin");
        let before = size_height(&editor, index);
        let at = editor.gizmo_handle_pixel("rotate.y").expect("ring");
        editor
            .drag_gizmo(at, [at[0] + 50.0, at[1] - 20.0])
            .expect("drag");
        let turned = editor.scene().solid_yaw(index);
        assert!(
            (turned - yaw).abs() > 0.05,
            "solid {index} did not turn: {yaw} then {turned}"
        );
        assert!(
            close(editor.scene().solid_translation(index), place),
            "solid {index} moved"
        );
        assert!(
            close(editor.gizmo_origin().expect("origin"), origin),
            "the ring left the box"
        );
        assert_eq!(
            size_height(&editor, index),
            before,
            "a turn must not change size"
        );
    }
}

fn local_scale(editor: &Editor, handle: genos_scene::SceneHandle) -> Vec3 {
    editor.scene().local_transform(handle).scale
}

#[test]
fn a_pitch_ring_spins_the_box_where_it_stands() {
    let mut editor = editor();
    // The default debug split puts the pitch grab just below the viewport.
    editor
        .drive(r#"{"do":"ratio","id":1,"ratio":0.92}"#)
        .expect("ratio");
    pick_solid(&mut editor, 0, "rotate");
    let origin = editor.gizmo_origin().expect("origin");
    let before = editor
        .scene()
        .local_transform(editor.scene().solid_handle(0).expect("solid"))
        .rotation;
    let size = size_height(&editor, 0);
    let at = editor.gizmo_handle_pixel("rotate.x").expect("pitch ring");
    editor
        .drag_gizmo(at, [at[0] + 70.0, at[1] - 55.0])
        .expect("drag");
    let after = editor
        .scene()
        .local_transform(editor.scene().solid_handle(0).expect("solid"))
        .rotation;
    assert!(
        (after.x - before.x).abs() > 0.05,
        "pitch did not change: {before:?} {after:?}"
    );
    assert!(
        close(editor.gizmo_origin().expect("origin"), origin),
        "the ring left the box"
    );
    assert_eq!(
        size_height(&editor, 0),
        size,
        "a pitch must not change authored size"
    );
}

#[test]
fn a_scale_drag_writes_local_transform_scale_and_keeps_authored_size() {
    // The handle and which scale axis should grow.
    let cases = [("scale.x", 0), ("scale.y", 1), ("scale.z", 2)];
    for index in [0, 2] {
        for (handle, axis) in cases {
            let mut editor = editor();
            pick_solid(&mut editor, index, "scale");
            let id = editor.scene().solid_handle(index).expect("solid");
            let place = editor.scene().solid_translation(index);
            let (size, height) = size_height(&editor, index);
            let before = local_scale(&editor, id);
            let at = editor.gizmo_handle_pixel(handle).expect("handle");
            editor
                .drag_gizmo(at, [at[0] + 40.0, at[1] - 30.0])
                .expect("drag");
            assert_eq!(
                size_height(&editor, index),
                (size, height),
                "{handle}: authored size changed"
            );
            let after = local_scale(&editor, id);
            let grew = [after.x - before.x, after.y - before.y, after.z - before.z];
            assert!(
                grew[axis] > 0.01,
                "{handle} on solid {index}: scale stayed {before:?} -> {after:?}"
            );
            for (i, delta) in grew.iter().enumerate() {
                if i != axis {
                    assert!(
                        delta.abs() < 0.01,
                        "{handle} on solid {index}: other axis moved {after:?}"
                    );
                }
            }
            assert!(
                close(editor.scene().solid_translation(index), place),
                "{handle}: solid {index} moved"
            );
            editor.run("undo").expect("undo");
            assert!(
                close(local_scale(&editor, id), before),
                "undo puts the scale back"
            );
            assert_eq!(
                size_height(&editor, index),
                (size, height),
                "undo left authored size"
            );
        }
    }
}

#[test]
fn a_wall_scales_each_local_axis_and_keeps_authored_extents() {
    let cases = [("scale.x", 0), ("scale.y", 1), ("scale.z", 2)];
    for (handle, axis) in cases {
        let mut editor = editor();
        let wall = editor.scene().wall_handle(0).expect("wall");
        editor.select(wall).expect("select");
        editor.set_gizmo_mode("scale").expect("mode");
        let read = |editor: &Editor| {
            let wall = editor.scene().wall_at(0).expect("wall");
            (wall.half_x, wall.height, wall.half_z, wall.position)
        };
        let before = read(&editor);
        let start = local_scale(&editor, wall);
        let at = editor.gizmo_handle_pixel(handle).expect("handle");
        editor
            .drag_gizmo(at, [at[0] + 40.0, at[1] - 30.0])
            .expect("drag");
        let after = read(&editor);
        assert_eq!(
            after, before,
            "{handle}: authored extents or position changed"
        );
        let now = local_scale(&editor, wall);
        let grew = [now.x - start.x, now.y - start.y, now.z - start.z];
        assert!(
            grew[axis] > 0.01,
            "{handle}: scale stayed {start:?} -> {now:?}"
        );
        for (i, delta) in grew.iter().enumerate() {
            if i != axis {
                assert!(delta.abs() < 0.01, "{handle}: other axis moved {now:?}");
            }
        }
    }
}

fn click_at(editor: &mut Editor, at: [f32; 2], shift: bool, ctrl: bool) {
    for left in [false, true, false] {
        editor
            .input(&EditorInput {
                x: at[0],
                y: at[1],
                buttons: [left, false, false],
                shift,
                ctrl,
                ..EditorInput::default()
            })
            .expect("input");
    }
}

fn middle_of(editor: &Editor, index: usize) -> [f32; 2] {
    let place = editor.scene().solid_translation(index);
    let height = editor.scene().solid_at(index).expect("solid").height;
    editor
        .project(place + Vec3::new(0.0, height * 0.5, 0.0))
        .expect("in view")
}

#[test]
fn a_shift_or_control_click_toggles_an_object_out_of_the_group() {
    for (shift, ctrl) in [(true, false), (false, true)] {
        let mut editor = editor();
        let (a, b) = (middle_of(&editor, 0), middle_of(&editor, 1));
        click_at(&mut editor, a, false, false);
        click_at(&mut editor, b, shift, ctrl);
        assert_eq!(
            editor.selection().len(),
            2,
            "the second click joins the group"
        );
        click_at(&mut editor, b, shift, ctrl);
        assert_eq!(
            editor.selection().len(),
            1,
            "a second click on a member takes it out"
        );
        click_at(&mut editor, a, shift, ctrl);
        assert_eq!(editor.selection(), Vec::new(), "the last member leaves too");
    }
}

#[test]
fn the_first_of_the_group_can_leave_and_the_next_takes_over() {
    let mut editor = editor();
    let (a, b) = (middle_of(&editor, 0), middle_of(&editor, 1));
    click_at(&mut editor, a, false, false);
    click_at(&mut editor, b, true, false);
    click_at(&mut editor, a, true, false);
    let second = editor.scene().solid_handle(1).expect("solid");
    assert_eq!(editor.selection(), vec![second]);
}

#[test]
fn the_hierarchy_toggles_the_same_way() {
    let mut editor = editor();
    let rows: Vec<[f32; 2]> = ["Solid 1", "Solid 2"]
        .into_iter()
        .map(|name| editor.row_pixel(name).expect("row"))
        .collect();
    click_at(&mut editor, rows[0], false, false);
    click_at(&mut editor, rows[1], false, true);
    assert_eq!(editor.selection().len(), 2);
    click_at(&mut editor, rows[1], false, true);
    assert_eq!(editor.selection().len(), 1);
    click_at(&mut editor, rows[0], true, false);
    assert_eq!(editor.selection(), Vec::new());
}

#[test]
fn a_click_on_empty_space_clears_the_selection_and_escape_does_too() {
    let mut editor = editor();
    let (a, b) = (middle_of(&editor, 0), middle_of(&editor, 1));
    click_at(&mut editor, a, false, false);
    click_at(&mut editor, b, true, false);
    click_at(&mut editor, SKY, false, false);
    assert_eq!(editor.selection(), Vec::new(), "empty space clears");
    click_at(&mut editor, a, false, false);
    click_at(&mut editor, b, true, false);
    editor
        .input(&EditorInput {
            keys: vec![genos_editor_dock::EditorKey::Clear],
            ..EditorInput::default()
        })
        .expect("escape");
    assert_eq!(editor.selection(), Vec::new(), "escape clears");
}

#[test]
fn dragging_a_row_onto_another_still_parents_it() {
    let mut editor = editor();
    let from = editor.row_pixel("Solid 2").expect("row");
    let onto = editor.row_pixel("Solid 1").expect("row");
    for (at, left) in [(from, false), (from, true), (onto, true), (onto, false)] {
        editor
            .input(&EditorInput {
                x: at[0],
                y: at[1],
                buttons: [left, false, false],
                ..EditorInput::default()
            })
            .expect("input");
    }
    let json = genos_json::parse(&editor.inspect()).expect("json");
    let text = genos_json::encode(&json);
    assert!(text.contains("Solid 2"), "{text}");
    let child = editor.scene().solid_handle(1).expect("solid");
    let parent = editor.scene().solid_handle(0).expect("solid");
    let link = editor
        .scene()
        .object_world()
        .get::<genos_scene::Parent>(child)
        .map(|link| link.of);
    assert_eq!(link, Some(parent));
}
