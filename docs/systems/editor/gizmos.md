# Editor gizmos

The editor saves a completed drag as [scene overrides](../scene.md#editor-overrides). Intermediate poses stay in memory. Undo and redo update the file. `cargo test -p genos-editor-dock --test live` replays a drag and both history commands on a fresh copy of the scene.

## Goal

Select an object and choose Move to show its handles. Drag a handle, then choose Done. In Docks the handles appear on selection. Translate, rotate, and scale are three modes. A component can add its own handles, such as a vision range and a half-angle. The drag writes the component. The handles are not in the game world.

## Intent

- A component opts in by registering a `GizmoSource` under its key. The editor does not match on that key.
- A gizmo declares primitives and handles. Each handle has one constraint: an axis, a plane, a ring, a uniform scale, an axis scale, or a scalar.
- Picking requires both a screen distance inside `pick_px` and a ray test inside the same slack in world space. The nearer handle wins.
- A drag projects onto the constraint armed at the press. An axis drag changes only that axis. A ring drag returns the signed angle about the ring axis.
- One pointer-up is one undo step. Undo restores the subjects. A stale generation is refused and counted.
- Multi-select applies the same world translation, the same delta rotation, the same scale factor, or the same scalar delta to every selected subject that has the property.
- Handle length is `handle_px` pixels at the handle's depth. `handle_px` defaults to 80. `pick_px` defaults to 10.
- Snap is a uniform step. Zero turns that snap off.
- The overlay is lines and triangles after the frame. Strokes match `ScreenLine` (`a`, `b`, `width`, `color`). The default draw is x-ray (`depth_test` false). It does not change lighting, GI, or the scene shaders.
- No mode is bound to a key. `editor_gizmo_mode` cycles or sets the mode.
- The pose written today is the scene's local transform. `move_object` takes the translation. `set_rotation` takes the quaternion. `set_scale` takes the scale, and a scale that is not `(1, 1, 1)` is stored. `set_local` takes all three. `local_yaw` and `world_yaw` read the yaw about +Y. That yaw is `Quat::from_axis_angle` about +Y. Positive yaw turns local +X toward -Z, so local -Z turns toward -X. The camera's `look_direction` uses the other sign: its positive yaw aims toward +X. The gizmo writes the solid's rotation, not the camera yaw.

## Code

- `crates/gizmo` (`genos-gizmo`): the registry, primitives, handles, picking, drag, undo, the pose gizmo, the vision gizmo, and the overlay lists.
- `debug/gizmos` (`genos-gizmos`): `--check` writes `./genos-debug/gizmos/metrics.json`, `overlay.svg`, and `review.txt`. `--out` overrides that directory. `GENOS_GIZMOS_OUT` applies only when `--out` was omitted. Scenes are `debug/scenes/gizmos/*.gizmo`. `--scene` picks one. `--loop N` runs it from the start, N times. `--mutate axis_free` is the planted fault.
- `crates/debug`: `editor_gizmo_list`, `editor_gizmo_select`, `editor_gizmo_mode`, `editor_gizmo_drive`, `editor_gizmo_undo`, `editor_gizmo_redo`, `editor_gizmo_settings`. They publish as `editor.gizmo_*`. A `picture` field wins over the live camera.
- `crates/scene/tests/gizmo_pose.rs`: the host writes a drag with `move_object`, `set_rotation`, and `set_scale`, then reads `local_yaw`, `world_yaw`, and the stored scale.

The interaction core does not link the renderer. A host copies strokes into `ScreenLine` after the frame. This slice does not add that copy to the frame loop, so the running picture is unchanged.

## Game use

A game does not draw gizmos and does not call this crate. The editor does.

## Limits

- There is no window and no hotkey. The scene picker is `--scene`. Presets are `front`, `above`, and `corner` in the scene file. Reset is loading the file again. Replay is `--loop` or a second `--scene` of the same file. The guided review is `review.txt` next to the SVG.
- The frame loop does not consume the overlay yet. The SVG is the picture this slice produces.
- The vision gizmo is the custom example. It is not an NPC component on the scene. Its scalars are `range` (metres) and `angle_deg` (half-angle, degrees).
- A selection is a list of scene-handle indices. Picking tests only that list. The handle cap is 64.

## Decisions

[ADR 0046](../../adr/0046-editor-gizmos.md) is proposed. It does not accept itself.

## Networking

- Replicated state: none. The stroke list, the hover, and the drag live in the editor. The component write the scene already replicates is the product of the drag, not the gizmo mesh.
- Authority: the editor process.
- Prediction / rollback: none. Undo is the editor's history.
- Determinism: the same picture, the same subjects, and the same pixels pick the same handle and write the same delta.
- Headless server: a gameplay server does not draw gizmos. `debug/gizmos --check` is the headless editor check.

## Failure modes and probes

| Failure | What it means | Probe |
|---|---|---|
| Missed pick | The pointer is farther than `pick_px` from every handle. | `stats.misses`. A corner pixel hovers nothing. |
| Axis leak | An axis drag changes another axis. | The translation's other components. `--mutate axis_free` makes `--check` fail. |
| Ring sign | The yaw came out the wrong way. | `ring_degrees` in `metrics.json`. A quarter turn about +Y is +90 degrees of `local_yaw`. |
| Stale generation | The subject was replaced during the drag. | `stats.stale_rejects`. `end` refuses and the preview is restored. |
| Scale dropped | A non-unit scale drag does not stay on the local transform. | `scale_x` in `metrics.json`, and `set_scale` read back by `--check`. |
| Behind the camera | The grab does not project. | `stats.behind`. The drive returns an error. |
| Snap off | A step of 0 does not quantise. | `editor_gizmo_settings`. `snap_translation` 0 leaves a 1.4 m drag at 1.4 m. |
| Empty selection | Nothing is selected, so nothing is drawn. | The overlay stroke list is empty. |

Tunables, all on `editor_gizmo_settings` and in the debug menu's settings text: `handle_px`, `pick_px`, `snap_translation`, `snap_rotation_deg`, `snap_scale`, `snap_scalar`, `xray`.
