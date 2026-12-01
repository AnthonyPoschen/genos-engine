# 0046: Editor gizmos are virtual objects, registered by the component

Status: **Proposed** (1 Dec 2026). Anthony Poschen reviews this before it is accepted. This file does not accept itself.

The living note is [`docs/systems/editor/gizmos.md`](../systems/editor/gizmos.md). Words are in `CONTEXT.md`.

## Context

Selecting a placed object in the editor should show handles the author can drag. Translate, rotate, and scale are three modes of one gizmo. A vision range, a light range, or a trigger volume is a different gizmo on the same object. The editor must not match on the component. The component opts in.

The scene on `master` stores a translation and a yaw about +Y. `move_placed` writes the translation on the published store. `Solid.yaw` is the yaw, the same angle as `Quat::from_axis_angle` about +Y. Scale stays `(1, 1, 1)`. A full TRS component is in flight and is not on `master`. This decision writes the fields that exist today and keeps a scale the scene cannot store yet.

The picture basis is the scene camera: Y up, yaw 0 of the camera looks along -Z, pixel `(0, 0)` is the top left. `ScreenLine` in `genos-render` is the existing overlay line (`a`, `b`, `width`, `color`).

Conner, Snibbe, Herndon, Robbins, Zeleznik, and van Dam, "Three-Dimensional Widgets" (SIGGRAPH 1992, <https://doi.org/10.1145/133994.134036>), treat a widget as an object that is not part of the scene. This slice follows that split.

## Decision

1. A gizmo is a virtual object. It is drawn for the author. It is not a solid, a light, or a collider, and it is not replicated.
2. `GizmoSource` is registered under a component key (`pose`, `vision`). The editor's interaction core sees handles and constraints. It does not name the component.
3. A gizmo declares primitives (line, arc, cone, disc, arrow, box, billboard) and handles. A handle has one constraint: an axis, a plane, a rotation ring, a uniform scale, an axis scale, or a scalar (a distance along a direction, or an angle on a plane).
4. Picking tests screen distance and a ray test. Both must pass. The nearer handle wins. A drag projects onto the constraint that was armed at the press. Snap is a uniform step. Zero means snap is off. Multi-select applies one world delta to every selected subject that has the property.
5. A drag writes through the subject's typed fields. One pointer-up is one undo step. The host copies the pose onto the scene with `move_placed` and `Solid.yaw`. A scale that is not unit stays on the subject and is marked held until a TRS component can store it.
6. Handle length is a constant number of pixels. The world length is that count times metres-per-pixel at the handle's depth.
7. The agent commands are `editor_gizmo_list`, `editor_gizmo_select`, `editor_gizmo_mode`, `editor_gizmo_drive`, `editor_gizmo_undo`, `editor_gizmo_redo`, and `editor_gizmo_settings`. They publish as `editor.gizmo_*`. A `picture` field on the command wins over the live camera.
8. The draw is an overlay of lines and triangles after the frame. Strokes match `ScreenLine` field for field. The pass is depth-tested or x-ray. It is not an input to lighting, GI, or the scene shaders.

## Departures from the paper

- This is not the widget library in the paper. The first gizmos are a transform and one vision cone.
- Rotation is a constrained ring. It is not the arcball in Shoemake, "Arcball: a user interface for specifying three-dimensional orientation using a mouse" (Graphics Interface 1992).
- Picking is a screen-distance test and a ray test together. The paper's widgets pick as objects.
- Snap is a uniform step on the constraint. It is not the gravity of Bier, "Snap-dragging" (SIGGRAPH 1986, <https://doi.org/10.1145/15922.15912>).

## Networking

- Replicated state: none. The stroke list, the hover, and the drag live in the editor. The component write the scene already replicates is the product of the drag, not the gizmo mesh.
- Authority: the editor process.
- Prediction / rollback: none. Undo is the editor's history.
- Determinism: the same picture, the same subjects, and the same pixels pick the same handle and write the same delta.
- Headless server: a gameplay server does not draw gizmos. `debug/gizmos --check` is the headless editor check.

## Consequences

`genos-gizmo` depends on `genos-math` and `genos-json`. The scene crate does not depend on it. A host test in `genos-scene` uses it as a dev-dependency and writes through `move_placed` and `Solid.yaw`. The debug binary is `genos-gizmos`. It has no window. The scene picker is `--scene`.
