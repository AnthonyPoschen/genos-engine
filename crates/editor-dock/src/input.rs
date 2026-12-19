//! The same keyboard shortcuts and held camera axes for both native hosts.
use crate::EditorKey;
use genos_input::{InputCode, InputSystem};

#[must_use]
pub fn keys(input: &InputSystem) -> Vec<EditorKey> {
    let key = |code| input.keyboard.pressed(code);
    let control = held(
        input,
        InputCode::key_control_left,
        InputCode::key_control_right,
    );
    let shift = held(input, InputCode::key_shift_left, InputCode::key_shift_right);
    let mut out = Vec::new();
    let alt = held(input, InputCode::key_alt_left, InputCode::key_alt_right);
    if control && key(InputCode::key_f) {
        out.push(EditorKey::Find);
    }
    if control && key(InputCode::key_z) {
        out.push(match (shift, alt) {
            (true, _) => EditorKey::Redo,
            (false, true) => EditorKey::UndoAgent,
            (false, false) => EditorKey::Undo,
        });
    }
    if control && key(InputCode::key_y) {
        out.push(EditorKey::Redo);
    }
    if control && shift && key(InputCode::key_d) {
        out.push(EditorKey::Duplicate);
    }
    if key(InputCode::key_delete) {
        out.push(EditorKey::Delete);
    }
    if key(InputCode::key_escape) {
        out.push(EditorKey::Clear);
    }
    if !control {
        for (code, action) in [
            (InputCode::key_f, EditorKey::Frame),
            (InputCode::key_p, EditorKey::SelectParent),
            (InputCode::key_1, EditorKey::Move),
            (InputCode::key_2, EditorKey::Rotate),
            (InputCode::key_3, EditorKey::Scale),
            (InputCode::key_r, EditorKey::Scale),
            (
                InputCode::key_equal,
                EditorKey::Char(if shift { '+' } else { '=' }),
            ),
            (
                InputCode::key_minus,
                EditorKey::Char(if shift { '_' } else { '-' }),
            ),
        ] {
            if key(code) {
                out.push(action);
            }
        }
    }
    out.extend(genos_ui::typed_char(input).map(EditorKey::Char));
    for (code, action) in [
        (InputCode::key_backspace, EditorKey::Backspace),
        (InputCode::key_enter, EditorKey::Enter),
        (InputCode::key_up, EditorKey::Up),
        (InputCode::key_down, EditorKey::Down),
        (InputCode::key_left, EditorKey::Left),
        (InputCode::key_right, EditorKey::Right),
    ] {
        if key(code) {
            out.push(action);
        }
    }
    out
}

#[must_use]
pub fn lateral_keys(input: &InputSystem, key: impl Fn(InputCode) -> bool) -> (bool, bool) {
    use InputCode as K;
    let duplicate = held(input, K::key_control_left, K::key_control_right)
        && held(input, K::key_shift_left, K::key_shift_right);
    (
        (key(K::key_d) && !duplicate) || key(K::key_l) || key(K::key_right),
        key(K::key_a) || key(K::key_j) || key(K::key_left),
    )
}

#[must_use]
pub fn walk(input: &InputSystem) -> [f32; 3] {
    use InputCode as K;
    let down = |code| input.keyboard.down(code);
    let (right, left) = lateral_keys(input, down);
    let axis = |positive, negative| f32::from(i8::from(positive) - i8::from(negative));
    [
        axis(right, left),
        axis(
            down(K::key_w) || down(K::key_i) || down(K::key_up),
            down(K::key_s) || down(K::key_k) || down(K::key_down),
        ),
        axis(
            down(K::key_q) || down(K::key_u),
            down(K::key_e) || down(K::key_o),
        ),
    ]
}

#[must_use]
pub fn held(input: &InputSystem, left: InputCode, right: InputCode) -> bool {
    input.keyboard.down(left) || input.keyboard.down(right)
}
