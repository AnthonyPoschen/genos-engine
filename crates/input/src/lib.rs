#![cfg_attr(
    test,
    expect(
        clippy::as_conversions,
        reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md"
    )
)]
#![cfg_attr(
    test,
    expect(
        clippy::bool_comparison,
        reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
    )
)]
#![cfg_attr(
    test,
    expect(
        clippy::manual_assert_eq,
        reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
    )
)]
#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

//! Pull-based input component.
//!
//! Platform code writes one keyboard, one mouse, and the gamepad slots.
//! Callers read those devices or an [`ActionMap`]. The camera is not part of this crate.

mod action;
mod bindings;
mod code;
mod device;
mod gamecontroller;
mod settings;
#[cfg_attr(
    all(any(target_os = "windows", target_os = "macos"), not(test)),
    allow(
        dead_code,
        reason = "the Linux joystick decoder still runs in the Windows and macOS tests"
    )
)]
#[cfg_attr(
    any(target_os = "windows", target_os = "macos"),
    allow(
        unfulfilled_lint_expectations,
        reason = "the Linux joystick code those expects cover is not compiled on Windows or macOS"
    )
)]
mod system;
mod touch;
mod xinput;

pub use action::{character_controller, Action2dBinding, ActionMap, BoundInput};
pub use bindings::{debug_keys, Chord, KeyBindings};
pub use code::{name, parse, InputCode};
pub use device::{
    glyph_set_from_name, Axis2d, DeviceKind, DeviceView, GlyphSet, DEFAULT_STICK_DEADZONE,
    FIRST_GAMEPAD_ID,
};
pub use settings::InputSettings;
pub use system::{DeviceChange, InputSystem};
pub use touch::{Gesture, GestureKind, TouchPhase, TouchPoint, TouchSurface, SWIPE_MIN, TAP_SLOP};

#[cfg(test)]
mod alloc_count {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static ARMED: Cell<bool> = const { Cell::new(false) };
        static BYTES: Cell<usize> = const { Cell::new(0) };
        static BUSY: Cell<bool> = const { Cell::new(false) };
    }

    struct Guard;

    // SAFETY: every request is forwarded to the system allocator. The counter
    // only touches const thread-local cells, and `BUSY` stops re-entry.
    unsafe impl GlobalAlloc for Guard {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            note(layout.size());
            // SAFETY: `layout` is valid. The system allocator owns the block.
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: `ptr` came from this allocator's `alloc`.
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    fn note(size: usize) {
        let busy = BUSY.with(|flag| flag.replace(true));
        if busy {
            return;
        }
        if ARMED.with(Cell::get) {
            BYTES.with(|bytes| bytes.set(bytes.get() + size));
        }
        BUSY.with(|flag| flag.set(false));
    }

    #[global_allocator]
    static GUARD: Guard = Guard;

    pub(crate) fn alloc_guard<T>(body: impl FnOnce() -> T) -> (T, usize) {
        let _ = ARMED.with(Cell::get);
        BYTES.with(|bytes| bytes.set(0));
        ARMED.with(|flag| flag.set(true));
        let value = body();
        let bytes = BYTES.with(Cell::get);
        ARMED.with(|flag| flag.set(false));
        (value, bytes)
    }
}

#[cfg(test)]
pub(crate) use alloc_count::alloc_guard;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_page_keys_have_independent_press_and_release_edges() {
        let mut input = InputSystem::new();
        for (code, key) in [(104, InputCode::key_page_up), (109, InputCode::key_page_down)] {
            let mut keys = [0; 256];
            keys[code] = 1;
            input.begin_frame();
            input.apply_evdev_keys(&keys);
            assert!(input.keyboard.pressed(key));
            input.begin_frame();
            input.apply_evdev_keys(&keys);
            assert!(!input.keyboard.pressed(key));
            input.begin_frame();
            input.apply_evdev_keys(&[0; 256]);
            assert!(input.keyboard.released(key));
        }
    }

    #[test]
    fn codes_match_input_zig_names_and_values() {
        assert_eq!(InputCode::key_w as u16, 87);
        assert_eq!(InputCode::key_escape as u16, 27);
        assert_eq!(InputCode::mouse_left as u16, 1000);
        assert_eq!(InputCode::gamepad_left_stick as u16, 2018);
        assert_eq!(parse("key_a"), Some(InputCode::key_a));
        assert_eq!(name(InputCode::key_d), "key_d");
        assert_eq!(from_letter_evdev(), InputCode::key_w);
        assert_eq!(InputCode::key_grave as u16, 192);
        assert_eq!(parse("key_grave"), Some(InputCode::key_grave));
        assert_eq!(name(InputCode::key_grave), "key_grave");
        assert_eq!(device::from_evdev(111), Some(InputCode::key_delete));
        assert_eq!(device::from_evdev(41), Some(InputCode::key_grave));
        assert_eq!(InputCode::key_left_bracket as u16, 219);
        assert_eq!(InputCode::key_right_bracket as u16, 221);
        assert_eq!(parse("key_left_bracket"), Some(InputCode::key_left_bracket));
        assert_eq!(name(InputCode::key_right_bracket), "key_right_bracket");
        assert_eq!(device::from_evdev(26), Some(InputCode::key_left_bracket));
        assert_eq!(device::from_evdev(27), Some(InputCode::key_right_bracket));
        // The rest of the punctuation row: the Windows OEM virtual keys, and
        // their evdev codes.
        for (code, value, evdev, text) in [
            (InputCode::key_semicolon, 186, 39, "key_semicolon"),
            (InputCode::key_equal, 187, 13, "key_equal"),
            (InputCode::key_comma, 188, 51, "key_comma"),
            (InputCode::key_minus, 189, 12, "key_minus"),
            (InputCode::key_period, 190, 52, "key_period"),
            (InputCode::key_slash, 191, 53, "key_slash"),
            (InputCode::key_backslash, 220, 43, "key_backslash"),
            (InputCode::key_quote, 222, 40, "key_quote"),
        ] {
            assert_eq!(code as u16, value);
            assert_eq!((parse(text), name(code)), (Some(code), text));
            assert_eq!(device::from_evdev(evdev), Some(code));
        }
    }

    #[test]
    fn a_stick_up_edge_fires_once() {
        let mut input = InputSystem::new();
        {
            let pad = input.gamepad_mut(0).unwrap();
            pad.view.connected = true;
            pad.left_stick.y = 1.0;
            assert!(pad.pressed(InputCode::gamepad_left_stick_up));
        }
        input.begin_frame();
        let pad = input.gamepad(0).unwrap();
        assert!(!pad.pressed(InputCode::gamepad_left_stick_up));
        assert!(pad.down(InputCode::gamepad_left_stick_up));
    }

    fn from_letter_evdev() -> InputCode {
        device::from_evdev(17).unwrap()
    }

    #[test]
    fn slots_stay_stable_while_disconnected() {
        let input = InputSystem::new();
        assert_eq!(input.list_devices(DeviceKind::Keyboard).len(), 1);
        assert_eq!(input.list_devices(DeviceKind::Mouse).len(), 1);
        assert_eq!(input.gamepad_count(), 0);
        let first = input.gamepad(0).unwrap();
        let second = input.gamepad(1).unwrap();
        assert_eq!(first.view.id, FIRST_GAMEPAD_ID);
        assert_eq!(second.view.id, FIRST_GAMEPAD_ID + 1);
        assert!(!first.view.connected);
        assert!(input.list_devices(DeviceKind::Gamepad).is_empty());
    }

    #[test]
    fn a_tiny_stick_rest_is_zero_until_the_deadzone_is_raised() {
        let mut input = InputSystem::new();
        let pad = input.gamepad_mut(0).unwrap();
        assert_eq!(pad.left_stick_deadzone, DEFAULT_STICK_DEADZONE);
        pad.left_stick.x = 0.07;
        pad.left_stick.y = 0.07;
        let resting = pad.axis2d(InputCode::gamepad_left_stick).unwrap();
        assert_eq!(resting.x, 0.0);
        assert_eq!(resting.y, 0.0);
        pad.left_stick.y = 0.04;
        pad.left_stick.x = 0.2;
        let mixed = pad.axis2d(InputCode::gamepad_left_stick).unwrap();
        assert!(
            (mixed.x - 0.2).abs() < 1.0e-5,
            "a real tilt was dropped: {mixed:?}"
        );
        assert_eq!(mixed.y, 0.0);
        pad.left_stick.x = 1.0;
        let full = pad.axis2d(InputCode::gamepad_left_stick).unwrap();
        assert!(
            (full.x - 1.0).abs() < 1.0e-5,
            "full tilt was reduced: {full:?}"
        );
        pad.left_stick.x = 0.2;
        let partial = pad.axis2d(InputCode::gamepad_left_stick).unwrap();
        assert!(
            (partial.x - 0.2).abs() < 1.0e-5,
            "a tilt past the rest was scaled: {partial:?}"
        );
        pad.set_stick_deadzone(InputCode::gamepad_left_stick, 0.0);
        pad.left_stick.x = 0.04;
        let open = pad.axis2d(InputCode::gamepad_left_stick).unwrap();
        assert!(
            open.x > 0.03,
            "clearing the deadzone should keep the drift, got {open:?}"
        );
        input.set_stick_deadzone(0.2);
        let pad = input.gamepad(0).unwrap();
        assert_eq!(pad.left_stick_deadzone, 0.2);
        assert_eq!(pad.right_stick_deadzone, 0.2);
    }

    #[test]
    fn move_action_reads_wasd_ijkl_and_the_left_stick() {
        let mut input = InputSystem::new();
        let map = character_controller();
        input.set_key(InputCode::key_w, true);
        let forward = map.axis_2d(&input, "move");
        assert!(forward.y > 0.0);
        assert_eq!(forward.x, 0.0);

        input.set_key(InputCode::key_w, false);
        input.set_key(InputCode::key_s, true);
        assert!(map.axis_2d(&input, "move").y < 0.0);

        input.set_key(InputCode::key_s, false);
        input.set_key(InputCode::key_a, true);
        assert!(map.axis_2d(&input, "move").x < 0.0);
        input.set_key(InputCode::key_a, false);
        input.set_key(InputCode::key_d, true);
        assert!(map.axis_2d(&input, "move").x > 0.0);

        input.set_key(InputCode::key_d, false);
        input.set_key(InputCode::key_i, true);
        assert!(map.axis_2d(&input, "move").y > 0.0);
        input.set_key(InputCode::key_i, false);
        input.set_key(InputCode::key_k, true);
        assert!(map.axis_2d(&input, "move").y < 0.0);
        input.set_key(InputCode::key_k, false);
        input.set_key(InputCode::key_j, true);
        assert!(map.axis_2d(&input, "move").x < 0.0);
        input.set_key(InputCode::key_j, false);
        input.set_key(InputCode::key_l, true);
        assert!(map.axis_2d(&input, "move").x > 0.0);

        input.set_key(InputCode::key_l, false);
        let pad = input.gamepad_mut(0).unwrap();
        pad.view.connected = true;
        pad.left_stick.y = 1.0;
        pad.right_stick.x = 0.5;
        assert!(map.axis_2d(&input, "move").y > 0.5);
        assert!(map.axis_2d(&input, "look").x > 0.4);

        let other = input.gamepad_mut(1).unwrap();
        other.view.connected = true;
        other.left_stick.x = 1.0;
        let both = map.axis_2d(&input, "move");
        assert!(
            both.x > 0.5,
            "a second stick still contributes, got {both:?}"
        );
        assert!(both.y > 0.5);
    }

    #[test]
    fn character_map_round_trips_json() {
        let map = character_controller();
        let text = map.to_json();
        let loaded = ActionMap::from_json(&text).unwrap();
        let mut input = InputSystem::new();
        input.set_key(InputCode::key_w, true);
        let original = map.axis_2d(&input, "move");
        let restored = loaded.axis_2d(&input, "move");
        assert!((original.y - restored.y).abs() < 1.0e-4);
        input.set_key(InputCode::key_w, false);
        input.set_key(InputCode::key_i, true);
        let original_i = map.axis_2d(&input, "move");
        let restored_i = loaded.axis_2d(&input, "move");
        assert!((original_i.y - restored_i.y).abs() < 1.0e-4);
        assert!(restored_i.y > 0.0);
        assert!(loaded.down(&input, "release") == false);
        input.set_key(InputCode::key_escape, true);
        assert!(loaded.down(&input, "release"));
    }

    #[test]
    fn legacy_json_accepts_field_order_and_spaces() {
        let text = concat!(
            "{\"actions\":[{\"name\":\"look\",\"enabled\": true,\"kind\":\"axis_2d\",",
            "\"vectors\":[{\"sensitivity\": 2.5,\"code\":\"gamepad_right_stick\"}]},",
            "{\"name\":\"release\",\"enabled\": false,\"kind\":\"codes\",",
            "\"codes\":[{\"code\":\"key_escape\"}]}]}"
        );
        let map = ActionMap::from_json(text).unwrap();
        let mut input = InputSystem::new();
        let pad = input.gamepad_mut(0).unwrap();
        pad.view.connected = true;
        pad.right_stick.y = 0.2;
        let look = map.axis_2d(&input, "look");
        assert!(
            (look.y - 0.5).abs() < 1.0e-3,
            "sensitivity before code, with a space, got {look:?}"
        );
        input.set_key(InputCode::key_escape, true);
        assert!(!map.down(&input, "release"));
    }
}
