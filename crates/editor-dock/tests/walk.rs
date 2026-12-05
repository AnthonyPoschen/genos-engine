//! The arrow keys walk the orbit camera over the ground, and Shift with Up or
//! Down lifts it: a trackpad has no middle button to pan with.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{Editor, EditorInput, OrbitCamera};
use genos_scene::{look_direction, Vec3};

fn walk(editor: &mut Editor, walk: [f32; 3], frames: &[u64]) {
    for &now_ms in frames {
        editor
            .input(&EditorInput { x: -1.0, y: -1.0, walk, now_ms, ..EditorInput::default() })
            .expect("input");
    }
}

fn start() -> (Editor, OrbitCamera) {
    let mut editor = Editor::new();
    editor.open_demo();
    editor.set_viewport([1280.0, 720.0]);
    walk(&mut editor, [0.0, 0.0, 0.0], &[1000]);
    let before = editor.camera();
    (editor, before)
}

fn assert_only_target_moved(before: OrbitCamera, after: OrbitCamera) {
    assert_eq!((after.yaw, after.pitch, after.distance), (before.yaw, before.pitch, before.distance));
    assert!((after.target.y - before.target.y).abs() < 1e-6, "the walk stays on the ground plane");
}

#[test]
fn up_walks_toward_where_the_camera_looks_on_the_ground() {
    let (mut editor, before) = start();
    walk(&mut editor, [0.0, 1.0, 0.0], &[1050, 1100]);
    let after = editor.camera();
    assert_only_target_moved(before, after);
    let moved = after.target - before.target;
    let ahead = look_direction(before.yaw, 0.0);
    assert!(moved.length() > 0.1, "moved {moved:?}");
    assert!(moved.normalize().dot(ahead) > 0.999, "moved {moved:?} ahead {ahead:?}");
}

#[test]
fn right_walks_square_to_the_view_and_down_walks_back() {
    let (mut editor, before) = start();
    walk(&mut editor, [1.0, 0.0, 0.0], &[1050]);
    let right = editor.camera().target - before.target;
    let ahead = look_direction(before.yaw, 0.0);
    assert!(right.length() > 0.0);
    assert!(right.dot(ahead).abs() < 1e-4, "right {right:?} is square to ahead {ahead:?}");
    // Screen right: ahead x up (a camera looking along -Z walks toward +X).
    let screen_right = ahead.cross(Vec3::new(0.0, 1.0, 0.0)).normalize();
    assert!(right.normalize().dot(screen_right) > 0.999, "right {right:?} screen right {screen_right:?}");
    let mid = editor.camera().target;
    walk(&mut editor, [0.0, -1.0, 0.0], &[1100]);
    let back = editor.camera().target - mid;
    assert!(back.normalize().dot(ahead) < -0.999, "back {back:?}");
}

#[test]
fn a_stalled_frame_does_not_jump_the_camera() {
    let (mut editor, before) = start();
    walk(&mut editor, [0.0, 1.0, 0.0], &[1100]);
    let step = (editor.camera().target - before.target).length();
    let (mut stalled, before) = start();
    walk(&mut stalled, [0.0, 1.0, 0.0], &[61_000]);
    let jump = (stalled.camera().target - before.target).length();
    assert!((jump - step).abs() < 1e-4, "a minute's stall moved {jump}, a 100 ms frame {step}");
}

#[test]
fn up_with_shift_lifts_the_view_straight_up_and_down_lowers_it() {
    let (mut editor, before) = start();
    walk(&mut editor, [0.0, 0.0, 1.0], &[1050]);
    let after = editor.camera();
    assert_eq!((after.yaw, after.pitch, after.distance), (before.yaw, before.pitch, before.distance));
    let lift = after.target - before.target;
    assert!(lift.y > 0.0 && lift.x.abs() < 1e-6 && lift.z.abs() < 1e-6, "lift {lift:?}");
    walk(&mut editor, [0.0, 0.0, -1.0], &[1100]);
    let back = editor.camera().target - after.target;
    assert!(back.y < 0.0 && back.x.abs() < 1e-6 && back.z.abs() < 1e-6, "back {back:?}");
}
