# Scene

The scene owns the camera and the scripted layout. The ground is a plane. The view rides one capsule on that plane.

The native project window and the editor dock share
[`pick::pick_ray`](../../crates/scene/src/pick.rs). The nearest live hit
identifies the scene handle. The project worker maps that handle to a
stable saved solid before it starts a drag.

## Goal

A player can walk through a scripted room and look around. The picture matches the coordinate rules. The script places the floor, the walls, the solids, and the lights. The view stops on those colliders. A solid can also move through fixed positions on a loop. A wall or another solid can stop that move.

## Intent

The ground is the XZ plane. Y is up. Yaw `0` looks along -Z. Positive yaw turns toward +X. Positive strafe is +X.

The eye rests near `CAMERA_HEIGHT` (`1.7`). The capsule stands on the floor. Its top is the eye. With no move input, the eye stays within `0.05` m of `1.7` m.

Move input writes a desired horizontal velocity on that capsule. The velocity is relative to yaw and ignores pitch. [Physics](physics.md) integrates the wish. A wall or a solid removes the part of the wish that points into it. The eye position comes from the capsule after the step.

Look still changes yaw and pitch on the camera. The room keeps one capsule for the view.

A codimation binds one solid to two or more fixed positions and one easing. The frame step moves that solid from one position to the next. The physics step resolves the move. Contact still runs. A clear segment ends within `0.05` m of that segment's end position. After the last position, the next segment returns to the first position.

A later time is still on the path. A wall or another solid keeps the moving solid on the near side. The scene position and the collider stay on the same volume. A solid with no codimation does not move because of this system. The camera wish is unchanged.

The viewport origin is the top-left `(0, 0)`. The bottom-right is `(1, 1)`. Vulkan NDC +Y is the lower half. A floor point in front of the camera and below the eye has NDC y greater than `0`. A point to the camera's right has NDC x greater than `0`.

`view_proj` uses `CAMERA_NEAR`. The [terrain renderer](renderer.md#terrain-depth) can pass a larger near distance to `view_proj_with_near` for a perspective view. The projection preserves the camera's far distance and screen coordinates.

`Camera::opening` is the first pose: `x = -6`, `z = 6`, yaw = π/4. `attach_scene` builds the room colliders and places the capsule under the eye.

The running camera serves that scene on a loopback MCP endpoint. An agent can read the floor, the walls, the solids, the lights, and the camera. An agent can change a stored field, add an object, or remove an object. The picture and the colliders use that same scene. The script file stays unchanged.

Snapshots share the object store until either snapshot takes mutable access.
The first write copies the store when another snapshot still uses it.
Light direction changes preserve the editor hierarchy. A moved light or a
removed row appears in the changed snapshot immediately. Run
`cargo test -p genos-scene --test object_store` to check independent edits.

The [project server](project-server.md) offers a separate stdio MCP connection.
It shares saved solids between agents in one checkout and writes them on
`scene.save`. It does not run the script or update the camera process.

The first script is `examples/camera/scene.rhai`. `floor` and `wall` take ground X and depth Z. `light` takes X, height Y, and depth Z. `solid` takes a shape name, ground X, depth Z, size, and a color.

The floor, each wall, and each square solid are boxes. The circle solid is a cylinder mesh reduced to a convex hull. Lights have no collider.

The scene crate does not call Vulkan. It keeps the lights and the objects. The renderer lighting engine decides which light reaches which surface. See [Lighting](lighting/README.md).

### Water regions

Place one region per `.scene` line. The catalogue loads the rows into
`Scene.water` for both terrain and scripted scenes. Use world coordinates in
meters, with Y up. Speed is in meters per second.

| Row | Geometry |
|---|---|
| `water ocean LEVEL DEPTH [DX DZ AMPLITUDE WAVELENGTH SPEED STEEPNESS]...` | One sea at its mean level. Omit all waves for a flat surface. Each group adds a Gerstner wave along the given XZ direction. |
| `water tide AMPLITUDE PERIOD ELAPSED` | After the ocean, set the rise above mean level in meters, the full cycle in seconds and the initial time in seconds. See [Tides and surf](water.md#tides-and-surf). |
| `water ocean LEVEL DEPTH wind MPS DEG FETCH` | Generate [wind waves](water.md#wind-at-sea) instead of listing components. For example, `water ocean 3 3 wind 19 90 6500` blows toward +Z at 19 m/s over 6,500 m of open water. |
| `water lake LEVEL DEPTH X Z X Z X Z ...` | At least three vertices outline a polygon at a constant level. The last vertex connects to the first. |
| `water river X Y Z WIDTH DEPTH SPEED X Y Z WIDTH DEPTH SPEED ...` | At least two surface points in downstream order. Each segment interpolates the level, full width, depth and speed. Ends are round. |

For example, this river flows east. Its surface drops 2 m in 20 m.
At X = 110 and Z = 0, the surface lies 7 m below a deck at Y = 18.

```text
water river 100 12 0 10 2 1   120 10 0 14 4 3
water appearance 0 0.25 0.35 0.12 0.5
water lake 8 3   50 10   60 10   60 20   50 20
water ocean 2 80   1 0 0.5 8 2 0
```

Use `water motion REGION [X Z RADIUS]...` after a river to enable
[ripples and physical wakes](water.md#river-motion). For example,
`water motion 0 110 3 0.8` places a disturbance beside a pier in the
example river. Each of up to 64 pier centres must be inside that river.
Radii range from 0.1 to 10 m. Place the collision shapes separately.

Use an optional `water appearance REGION R G B CLARITY` row after the region.
Count only ocean, lake and river rows from zero in file order.
In this example the river is region 0, the lake is 1 and the ocean is 2.
If you repeat an appearance row for a region, the last row sets both values.

| Field | Range and default |
|---|---|
| `R G B` | Scattering color in linear RGB. Each channel accepts 0 to 1. The default is `0.046 0.39 0.49`. |
| `CLARITY` | Visibility relative to the default. Values range from 0.05 to 20. The default is 1. Larger values let you see farther through water. |

At each XZ position, the last matching lake or river wins. The ocean covers
the rest of the world. Depth measures the distance to an authored bed.
Neither a terrain triangle nor a road deck changes that bed.
The loader reports the file and line for a malformed region, an unknown
index or an invalid appearance. Run `cargo test -p genos-scene-lib --lib water`
to check overlaps and load errors.

Open the scene with `genos-editor --scene NAME`. Restart after changing the
rows on disk. The editor preserves the rows when it saves object edits.
Water regions have no drag handles. Use
[`scene.water_sample`](editor/agent-inspection.md#water-at-a-point) to check
the result. The Water switch controls the picture only.

For a game, call `scene.water.sample(point, scene.water_seconds)` with a
`genos_scene::water::WidePos`. The scene program advances that clock.
The clock starts at zero on load and survives editor adjustments.

`Camera::attach_scene` shares the regions and copies the clock to `camera.physics`.
Ordinary renderer draws start the [water worker](water.md#live-simulation-thread)
automatically. The physics step can use its samples even when water drawing is off.
`update` copies the solver time back after fixed steps while the geometry,
flow and waves match. Changing only the appearance preserves this link.
Replacing a region on only one side can break the link. Attach the
new scene before adding game bodies. A game with its own loop supplies
the same time to the draw and the physics step.

Run `cargo test -p genos-scene --test physics_step attaching_a_scene` to
check that the current moves a floating box after attachment. The test
also catches a stale physics clock that overwrites a different scene.

### Editor overrides

The catalogue builds a scene from its source and then applies `override KIND ORDINAL FIELD VALUE...` rows from its `.scene` file. Each row replaces one property. For example, the following lines tune the first lamp's color and the second solid's local X position.

```text
override light 0 color 1.5 1.2 0.9
override solid 1 x 3.25
override model 1 name Crate by the stairs
```

Ordinals start at zero within the wall, solid, light or model list. Suns share the light list and use the kind `sun`. The floor is `floor 0`. A reused slot adds `:GENERATION` to the ordinal. The loader skips missing or mismatched targets. If a source script reorders objects of the same kind, review its overrides because a given ordinal can now refer to a different object.

The `name` field labels one placed object in the editor. In this example, the second model appears as **Crate by the stairs**. The model keeps its source name and asset path. Other instances keep their own names. A label accepts 1 to 128 printable characters. The editor collapses runs of whitespace to one space. Restoring the original name removes the override. Ordinary models accept only `name` through this path. Temporary mesh documents have no saved target.

[Terrain props](terrain.md#editable-placements) use `override terrain-child KEY FIELD VALUE`.
The key is the first 16 hexadecimal digits of a digest of the scene-relative
model path, node name and original world matrix. Each changed axis, rotation,
scale component or label has its own row. Reordering the file or editing mesh
geometry keeps a placement key. Changing the original transform, node name
or asset path changes the key. An unmatched override stays dormant.
Run `cargo test -p genos-scene --test saved_models a_terrain_child` to check
that an absent or reordered sibling cannot inherit a move.

The editor loads labels through `Overrides::instance_names`. Use `editor.context` to check the selected object's name, stable id and any `save_error`. The runtime applies the other fields through `Overrides::apply`.

The [editor](editor/README.md#what-the-editor-saves) matches live handles to the original list before saving. It rereads the file, merges the edited properties, validates the result and replaces the file in one rename. The Rhai script stays unchanged. To return to the source for a property across boots, remove its override line with the document closed.

`cargo test -p genos-scene --test overrides --test saved_models` checks inheritance, pose and light values, shared assets, target identity after a deletion and invalid inputs. `cargo test -p genos-scene-program --lib scene_edits_survive_switch_and_restart` checks the saved light name after a catalogue restart. These are local authoring values. A running simulation can still move a dynamic object after loading it.

## Code

The crate is `crates/scene`, package `genos-scene`.

- `Camera`, `attach_scene`, `codimate`, `update`, `look_direction`, `listener_state`, and `view_proj` are in `src/camera.rs`.
- `Codimation` and `Easing` are in `src/codimation.rs`. `Easing` is `Linear`, `EaseIn`, `EaseOut`, or `EaseInOut`.
- `Camera.position` is the eye. `Camera.physics` is the world. `Camera.view` is the capsule index.
- `look_direction` returns the view direction.
- `Scene`, `Floor`, `Wall`, `Solid`, and `Light` are in `src/types.rs`.
- Floor, wall, solid, and light positions are `Vec3` values. Colors stay raw floats.
- `load_path` and `load_str` are in `src/script.rs`.
- The agent endpoint is `crates/mcp`, package `genos-mcp`.
- `Host` keeps the scene and the camera that the frame draws.
- `Server` binds `127.0.0.1` port 8765 and writes one discovery record. `genos-stress` and `genos-camera` use that port. `genos-lighting` uses 8766 so the two can run together. `--mcp-port` overrides the lighting port. `GENOS_MCP_PORT` overrides a binary's port when that binary did not get `--mcp-port`.
- `GET /lighting` and the tool `lighting_status` return the live probe report.
- `stable` is true when no brick is still updating.
- `GET /shot.png` and the tool `take_screenshot` return the live picture. The light is not settled first.
- `POST /settings` and the tool `set_lighting` change the sun, the sky, the boxes, the moving-lamp share, and the time of day.
- `Scene.lighting` is the lighting settings (`crates/scene/src/lighting.rs`), the reference [engine feature setting](../engine/settings-principles.md). A scene file sets them with `lighting_preset("fallback")`, `lighting("bounces=1; ambient=curve; time_of_day=18")`, and `time_of_day(18)`. `get_lighting_settings`, `set_lighting_settings`, `list_presets`, and `apply_preset` read and edit that struct over MCP and return the last GPU pass times. The stress knobs write the same struct. The panel tool `set_lighting` is a different patch. The record is [lighting/toggles.md](lighting/toggles.md).
- `Scene.menu` is the debug menu (`crates/scene/src/menu.rs`): `visible`, `tab`, `collapsed`, `wheel`, `keys`, and `place`. A scene file sets it with `menu("visible=hidden; tab=GI; collapsed=world; wheel=hover; keys=click")`. `wheel` and `keys` are `hover`, `modal`, `click`, or `passive`. `place` is `docked` or `floating`: where the editor's top bar opens a page; the tabbed menu does not read it. `--menu shown|hidden` wins over `GENOS_MENU` for `visible`. `get_menu_settings` and `set_menu_settings` read and edit that struct. `fold` and `open` add or remove one section key.
- `Scene.event_loop` is the longest event-loop stall (`crates/scene/src/event_loop.rs`): `longest_stall_ms`. The frame writes it. The Perf page shows it. `get_event_loop` and `set_event_loop` read and edit it. Writing `0` clears the mark. The budget is 100 ms. See [window](window.md).
- `sun` is `freeze` or `run`. `sky` is `on` or `off`. `boxes` is `still` or `move`. `dynamic` is 0 to 100. `day` is 0 to 1.
- The record path is `$XDG_RUNTIME_DIR/genos/mcp/<pid>.json`.
- When `XDG_RUNTIME_DIR` is empty, the path is `/tmp/genos-mcp-<uid>/<pid>.json`.
- The resource URI is `genos://scene`.
- Handles are `floor`, `wall:<id>`, `solid:<id>`, and `light:<id>`.
- Inspection ids are the store handles, `index:generation`. `list_entities`, `get_entity`, `entities_in_view` and `get_asset` read them. The record is [agent inspection](editor/agent-inspection.md).

- `Wall.base` is the height of the underside. 0 stands on the floor. The script call `raised_wall(x, z, width, depth, height, base)` places a lintel, a sill, a beam or a roof slab.
- A placed object's local pose is a translation, a quaternion, and a scale (`LocalTransform`, component `transform`). The geometry `position` is that translation. The analytic picture, the collider, and the light still turn by a yaw about +Y taken from the world matrix (`Quat::from_axis_angle` about +Y). A circle uses that same extracted yaw. Non-uniform scale and a turn that is not about +Y stay in the world matrix; the analytic boxes and the collider do not apply them.

## Game use

Load a script with `load_path` once, before the loop. Call `Camera::attach_scene` with that scene. Build a render `World` from the same `Scene`.

Each frame, read `move` and `look` from the input system. Measure the seconds since the previous frame. The first frame has no previous frame. Pass a finite positive fallback for that frame.

Call `update` with the scene, those actions, and that interval. Call the particle advance with the same interval. Do not pass a fixed `1/60` s step as the frame interval.

After `update`, copy `listener_state` into the audio listener: eye position, `look_direction`, and the view capsule's velocity. This crate does not depend on `genos-audio`.

`update` writes the wish in units per second. The interval scales that wish. The physics solver runs at 1/60 s. It runs when the saved time reaches that step. A shorter remainder waits for the next frame. The camera loop caps one frame at 0.25 s.

A non-positive or non-finite interval does not move the camera. It does not change stick look. It does not step physics. It does not advance a codimation. Mouse look stays a pointer delta. Pass the camera to `Renderer::draw`.

Call `Camera::codimate` after `attach_scene`. Pass the solid index and a `Codimation`. The solid starts on the first position. Each slice submits that path's displacement to the physics step. The resolved position is written back onto the solid. `set_codimation_running(solid, false)` holds the solid at its current point. The path time stays. `true` resumes from that point.

The camera starts the endpoint after it loads the script. An agent discovers the URL from the record for that process. A record for a dead process is not a live endpoint.

Read `genos://scene` for the live document. Call `read_scene` for that same document. Call `set_object`, `spawn_object`, `remove_object`, or `set_camera` to edit it.

A geometry edit rebuilds the room colliders. A color change, an absorption change, or a light edit does not rebuild those colliders.

Subscribe to `genos://scene`.

One frame publishes one update when the scene or the camera pose changes. The endpoint sends `notifications/resources/updated`.

A new room is a new script. Register a new function on the Rhai host before a script can call it. See [Scripting](scripting.md).

`Scene::sky` is `None` or `Some(Sky { color })`: the radiance a ray that leaves the scene brings, and the picture's background. See [Lighting](lighting/README.md). Scripts do not set it yet.

## Limits

The capsule does not jump or crouch. The step does not turn it. There is one room script. A placed object may name a parent handle. The store rejects a link that would cycle, including a direct insert, and a mutable borrow cannot retarget it. `Scene::move_object` writes one live position and the same translation on the transform component; an equal value emits no change. `Scene::set_field` writes one field and pushes one undo patch. Position, rotation, and scale go through `move_object`, `set_rotation`, and `set_scale`. Undo restores that local transform's bits when the generation is still live. `eval` runs `get`, `set`, and `parent` on those handles. A stale generation is a script error. The physics step does not call Rhai. The child's world matrix is the parent's world matrix times the child's local matrix (`translation * rotation * scale`). Removing an object writes each direct child's world matrix back into that child's local translation, rotation, and scale (shear does not survive that split), then drops parent links that named the removed object. World matrices are one scratch in list order, read by index, and rebuilt when the store clock or the floor position changes. The rebuild is one job stage per depth. The scene types have no entity id. The agent endpoint assigns a handle, and that handle stays until removal.

Replicated state: local translation, rotation quaternion, and scale on the transform component. World matrices are derived.

Authority: the session that owns the scene writes the local transform. A replica applies transform deltas.

Prediction / rollback: the local transform is the predicted pose. Rollback restores the component bytes. Rhai does not run inside a replay.

Determinism: one job stage per depth, each node writes its own world matrix, so parallel matches serial. The parent link is an edge the store refuses to cycle.

Headless server: the hierarchy runs in serial order. It does not draw.

The endpoint listens on `127.0.0.1` only. The endpoint stops when that camera process exits. An edit is not written to the script.

A codimation translates one solid. It does not rotate or scale that solid. The script cannot author a path. A slice longer than the collider can still pass through it. The picture places a wall or a square solid from its world translation, including Y, plus `height` (and a wall's `base`). A root with no parent and a zero Y keeps the previous picture.

This crate does not march light. The ground-plane march is in the renderer.

`attach_scene` inserts the floor, every wall, every solid, and the view capsule. The physics crate stores bodies in a `Vec` and does not drop them past a fixed cap. The stress example still flies: `fly` calls `update` with a zero interval, so the step does not run and a bench pose can sit inside the building.

## Decisions

- [ADR 0010](../adr/0010-first-proof-is-the-lit-scripted-scene.md) replaces the unlit camera proof. The view now uses a physics capsule. That ADR rejected a physics body for the first proof.
- [ADR 0009](../adr/0009-rhai-is-the-scripting-language.md) selects Rhai for the layout script.
- [ADR 0005](../adr/0005-first-proof-is-a-camera-over-shapes.md) is the earlier unlit proof. Do not restore it as the goal.
- [ADR 0032](../adr/0032-scene-ecs-and-transform-hierarchy.md) is the local transform: translation, quaternion, and scale, and the depth-by-depth world matrix.
