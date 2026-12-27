# Agent inspection

An agent on the editor's MCP port can list the live entities, read each one's meshes, materials, clips and skeleton, ask which of them face the camera, read an asset file's metadata, take the current picture, and edit a transform, a material, a spawn, or a delete. Each edit is one undo step and is written to a scene file.

## Goal

An edit request arrives with the scene in front of the camera: which entities exist, which of them are in view, and for each one the models, animations, textures and materials it uses. The agent can also take a screenshot of that frame.

## Requests

In `genos-editor`, call `editor.context` with `{}` to read the open scene, camera, selection, asset, marked cells, active panel, visible Find results, requests and tools. Text requests save the scene, camera, selection, asset and marked cells at submission. A recording on a subject saves that context when recording starts. A toolbar recording saves the scene and starting camera. Its [walkthrough timeline](ask-audio.md#follow-a-walkthrough) carries the changing selections, views and actions. Resolve spoken references at their time in the recording and check that the scene and handles still exist before editing.

`marked_cells.cell_m` is the world width of one loaded terrain cell, or `null` when the scene has no terrain. `marked_cells.cells` lists the marked `[x, z]` indices. Combine those indices with `detail_cells` at `detail_cell_m` metres. Optional `planning` entries each contain a `cell_m` width and `cells` at that width. All grids start at the world origin. The minimum corner is the index multiplied by its own grid width. Each request snapshots the marks at every size and `matching_groups` when submitted.

Read `marked_cells.view` alongside the selection in live context and Ask snapshots.
The project bridge also exposes the [standalone terrain view](../project-server.md#standalone-terrain-context).

- `group_view` gives the current path, mode, outline color and immediate children. Opening a group keeps its full selection but draws just its perimeter. The focused group is omitted from `view.overlays` to avoid drawing it twice.
- `grid_m` gives the active width. Drive a planning selection with `{"do":"cells","grid":16,"at":[-8,24]}`. Planning widths are 128, 64, 32 or 16 metres. Use [editor.cell_plan](../project-server.md#plan-terrain-subgroups) to add saved context.
- `show_grid`, `visible_groups` and `note_mode` describe enabled overlays.
- `view.in_view` lists the regional, detail and planning cells whose outlines projected into the last terrain frame. This includes shared edges. Floating panels can cover part of an edge. `view.ungrouped` lists regional cells in that set without regional membership.
- `view.overlays` gives each visible group name, RGB color and its projected cells. A group can be enabled and entirely off screen.
- `view.center` estimates the ground under the center of the camera, including regional and detail indices and local context. The source is `terrain` for a sampled crossing or `grid_plane` for a curved sea-level estimate outside resident heights. `view.curvature_radius_m` gives the planet radius. `view.center.drop_m` measures the drop below the camera tangent. `view.center.down_planet_xyz` points inward at the regional cell centre in planet axes. Use the original X/Z indices for planning. The center can be null for sky or out-of-bounds views. A close view can lie entirely inside a cell with no edge on screen.
- `layers` intersects saved groups with the marks, including hidden groups. Read parents before children. Each layer has a `parent`, scoped `marks` and matching `notes` with index `cell`, width `cell_m` (defaults to 256) and `text`. Apply local instructions only to those cells. When nothing is marked, use the center for orientation and check the intended scope before editing.

Live `marked_cells.groups` lists each saved `name`, `marks`, `description` and `elevation_m` for this scene. The range is a pair of whole metres from low to high or `null`. Older files without those fields open with empty descriptions and no range. With a single mark, `cell_groups` lists every saved group covering any part of that cell. `visible_groups` lists the current overlays independently of the marks. Use these coordinates when the author refers to a group by name. `active_group` identifies the group being edited. Live marks can differ from the saved group until the author clicks Update. Check `grid` for the current click mode and `error` for storage failures.

The live `pinned_panels` list identifies the objects the author has kept open. A walkthrough saves its own copy at each event. Use the recorded panel ids together with `target_id` and `selection` to resolve references. A user pin keeps a panel on screen. The agent tool's `pinned` flag controls how long a tool remains registered on its targets.

To take work, [register as a listener](agent-presence.md), poll and claim a request. Read any [voice attachment](ask-audio.md) before acknowledging the request on completion. Acknowledgement removes the request, audio and timeline. Another agent cannot claim a request that someone has already taken. The queue holds 32 requests of up to 500 characters each. Closing the editor clears it.

Use [`editor.ui`](workspace-ui.md) to discover available bindings, create controls in the viewport and save them in the author's system or project configuration. Use `editor.tool` for a temporary preview on specific targets.

## Game object details

Call `editor.context` with `{}` to read the current scene's `objects` array.
The game chooses which objects and fields to expose. The array is empty
when the game exposes none. Each entry has a game-defined `id`, a `kind`
and read-only `details`. Use the scene name and object id together.
The id does not grant a scene handle for edits.

For example, a [terrain vehicle](README.md#preview-a-vehicle-over-terrain)
can include this option in its JSON.

```json
{"expose":{"id":"rover","fields":["suspension","collision"]}}
```

Read the entry with `id` equal to `rover` for `details.suspension` and
`details.collision`. The camera keeps its own fields, including
`camera.suspension` and `camera.collision`.

For another object type, call [`ObjectExposure::parse`](../../../crates/editor-dock/src/exposure.rs)
with the `expose` value and the field names that the type supports.
Omit the object when its configuration has no `expose` option.
On each context request, call `snapshot(kind, read)` on the result.
The callback returns a JSON value for each selected field, including any nested data.
Pass the live snapshots to `Editor::agent_context_with_objects`.
The editor keeps none of them between requests. Audio and event reads return their own pages.

The parser rejects blank ids, empty lists, unsupported or repeated fields and extra keys.
The context call rejects blank kinds and duplicate ids across objects.
Run `cargo test -p genos-editor-dock --test exposure` to check field selection,
changes to the live objects and invalid input.

## Water at a point

Call `scene.water_sample` with `{}` for the camera position, or supply
`x`, `y` and `z` together in world meters. For another open editor scene,
also supply `scene`. The optional `seconds` argument samples a specific
wave phase without moving the clock. The Rhai command is `water_sample`.

For the [example river](../scene.md#water-regions), check the deck with
`{"x":110,"y":18,"z":0}`. The reply gives `surface_y` of 11 and
`immersion` of −7. At the same XZ position, a point at Y = 10 has
1 m of immersion.

The reply includes `point`, `seconds` and `hit`. A hit means that a water
column exists at XZ. It includes the zero-based `region` in file order,
`surface_y`, `depth`, `immersion`, the surface `normal` and the water
`velocity` in meters per second. Positive immersion places the point below
the surface. Immersion greater than depth places it below the bed.

A hit reports `displacement_m` above the mean, local `foam` from 0 to 1,
`river_motion` for this region and `wake_packets` across the scene.
Sampling a different time evaluates the stored waves at that time. It
cannot recover expired waves or predict a boat's next movement.

A hit also includes the region's `color` in linear RGB and its relative
`clarity`. The example river returns `[0.25, 0.35, 0.12]` and `0.5`,
even at deck height. A dry XZ position returns `hit: false` and omits both
fields. The command is read-only. Edit the [appearance row](../scene.md#water-regions)
to change these values. Run `cargo test -p genos-debug --test water_mcp`
to check the camera, a dry point and another open scene.

## Contextual tools

The default [light inspector](workspace-ui.md#customize-inspect-by-object-kind) offers Brightness in both modes, Warmth in White and a Color picker in RGB. Query `editor.ui` for the effective rows before adding controls. In `editor.context`, `light_mode` reports the primary light’s mode. Each light in `pinned_panels` has its own `light_mode`. An open `color_picker` reports the object `id`, display `hex` and `dragging` flag. The scene stores linear RGB.

For an open [submenu](workspace-ui.md#place-a-submenu), `editor.context` returns `submenu.component`, `binding`, `mode`, `side`, `parent_bounds`, `trigger_bounds` and `bounds`. Each rectangle is [x, y, width, height] in window pixels. The resolved side can differ from the requested side near an edge. The light picker uses `mode` set to `page` and reports `inside`. Fixed offsets report `offset` and the compact fallback reports `overlay`. A closed menu reports `null`.

The `Light settings` drive and `editor.light_settings` binding still open the standalone [Brightness and Warmth](../../lighting/GLOSSARY.md#glossary) preview. `editor.context` exposes it in `tools.built_in` and marks an active built-in preview in `tools.preview.built_in`. Only matching agent tools get shortcuts on the selection card.

Call `editor.tool` to offer controls on one or more scene objects. For example, this request gives the author two controls on three lamps in `lighting-stress`.

```json
{
  "name": "Lamp tone",
  "scene": "lighting-stress",
  "targets": [{"name":"Light 4"}, {"name":"Light 3"}, {"name":"Light 1"}],
  "sliders": [
    {"field":"brightness", "label":"Brightness", "min":0, "max":4},
    {"field":"warmth", "label":"Warmth", "min":0, "max":1}
  ]
}
```

Pass the scene name to reject registration after a scene switch. A target accepts a stable `handle`, a unique name or a pair such as `{"kind":"light","id":"91:2"}`. Copy the actual kind and id from the request. A tool accepts 1–64 distinct targets and 1–4 sliders. Tool names and slider labels have a limit of 40 characters. An object can have eight one-time offers. A deleted target invalidates a one-time offer. For [reusable presets](workspace-ui.md#target-and-reuse-controls), specify a scope or replace `targets` with `when`.

Choose a field every target supports. For `x`, `y`, `z`, `height`, `size`, `base`, `half_x`, `half_z` and `absorption`, the bounds must include the current values. Lights also accept [Brightness and Warmth](../../lighting/GLOSSARY.md#glossary). Brightness ranges from 0 to 4 and must include 1. Warmth ranges from 0 to 1 and must include 0.5.

Registration leaves the selection and view alone. The tool appears when its target is the primary selection. Releasing a slider saves the result on that object or all listed targets. Brightness and Warmth save the resulting light color. On reopening the tool, 1× refers to the current color. Pin keeps the tool available for the life of the open document.

Before and After compare results without changing the file. Done, X and Escape keep the adjustments as one local undo step. Only Discard restores the opening values. See [what the editor saves](README.md#what-the-editor-saves) for recovery after a write failure. `editor.context` reports the error in `save_error` until a successful save or document switch.

`editor.context` reports registered tools, matching names and active preview values in `tools`. While a preview is active, the viewed scene rejects MCP entity writes and undo. A concurrent save could otherwise capture uncommitted fields. `cargo test -p genos-mcp --test edit_session` checks the scene file and undo requests before and after the guard. `cargo test -p genos-debug --test editor_mcp` checks that a call arriving between the editor and debug frame handlers reaches the editor once.

## Intent

Entity ids for placed objects are the scene store's handles, written `index:generation`. Generation `0` is never issued. The id stays until that object is removed. A reused slot has a new generation, so a saved id does not name the next object.

A glTF instance and a mesh-workbench object are rows in the scene store. Their ids are the same `index:generation` handles. A reload of the same asset updates those rows in place when the instance count matches, so the handles stay. The rows are not on a draw list, so the picture is unchanged.

The picture's readback is the presented colour. There is no entity-id buffer. `screenshot` says so when `picking` is true. It does not add a shader.

Analytic shapes report the corner counts of the tracer mesh in `crates/render/src/scene_mesh.rs`: a floor is 4 corners and 2 triangles, a box is 8 corners and 12 triangles, a round solid is a 64-sided prism (`CIRCLE_SEGMENTS`). That 64 is copied here. A change to the prism updates both.

## Code

- `crates/mcp/src/inspect.rs` reads the bound host scene and answers `list_entities`, `get_entity`, `entities_in_view`, `get_asset`, `set_transform`, `set_material`, `spawn`, `delete`, and `undo`.
- The frame publishes the live scene from `Tools::before_draw` (`crates/debug/src/tools.rs`) before it runs the queue. The aspect is the picture's width over its height.
- A glTF load (`build_entry` in `crates/scene-program`) publishes that file's instances, materials, clips and skins. `GltfScene::image_uris` keeps an external image URI. A `data:` URI and a buffer image stay `None`.
- A mesh workspace publishes from `mesh_world` and from `MeshView::reload`.
- MCP lists the commands under `scene.*`. `set_material` stays in `scene` even though the name contains `material`. The name without the section still runs and warns once.
- The HTTP editor routes open scenes through `editor/src/documents.rs`. Edits carry the session ID and can supply `expected_revision` from a read. The editor checks the revision and client ownership on undo. The [stdio project server](../project-server.md) requires revisions and an explicit save.
- In other debug hosts, `Tools::before_draw` copies the drawn scene into the MCP host, runs the queue, then copies an edit back onto the drawn scene. The launch snapshot is not kept. The catalogue does not keep a second list of records.
- In the HTTP editor, an edit to the viewed scene writes its saved objects (`model`, `material`, `slot` and `solid` lines) into the open `.scene` file and keeps every other line, or into `./genos-debug/scene/scene.scene` when the scene has no file; that file then holds only those lines. `scene.undo` restores the previous step and writes that text again. Every tool above except `entities_in_view` and `get_asset` takes an optional `scene`, the name of an open scene the editor holds but does not show (`crates/mcp/src/open_scenes.rs`). Such an edit changes the editor's copy, has its own undo steps, and writes no file.
- `screenshot` is a builtin next to `take_screenshot`. Both wait on the same shot slot (`wait_shot`). The editor sets the readback flag from `take_shot_request` and encodes the presented colour with the existing PNG encoder. The reply is an MCP image plus the path, the byte length and the size. `capture` still writes a chosen file through the command queue.

`get_asset` reads a path with the loaders that already exist: glTF, OBJ, the material text, PNG, JPEG, `.gcook` and `.gtex`. Cooked geometry does not carry materials. Those stay on the source file.

## Game use

Call the tools on the editor's MCP port. `list_entities` returns `id`, `name`, `transform` (`translation`, `rotation` as x y z w, `scale`) and `components`. `get_entity` adds `meshes` (`vertices`, `submeshes`, `triangles`, `source`), `materials` (factors and `slots` with `slot`, `path`, `texcoord`, `image`), `clips`, `skeleton` and `parent`. `entities_in_view` takes optional `aspect` and `limit` and sorts by screen coverage, then distance, then id. `get_asset` takes `path`. `screenshot` takes optional `picking` and `timeout_s`.

The handles `floor`, `wall:<n>`, `solid:<n>` and `light:<n>` are still the edit handles of `set_object`. They are not these ids.

## Limits

The `screenshot` image carries the PNG in standard base64. A bad final checksum in the inline image with a valid on-disk PNG can mean the encoder dropped high bits from a partial group. `cargo test -p genos-mcp --test inspect_session` checks both padding lengths and the full screenshot against known encodings. The [clip review tool](../animation.md#record-and-inspect-a-viewer-clip) uses these images.

`scene.set_transform` writes translation, rotation, and scale. A model row stores all three. A solid stores translation as position, yaw from the quaternion about +Y, size from scale X, and height from scale Y. The floor stores translation and scale X/Z as half extents. A light stores translation.

`scene.set_material` writes `path` on a named slot of a model, and `metallic`, `roughness`, and `base_color` on that material. On a solid or the floor, `base_color` writes the paint. A request that names a solid or the floor and does not include `base_color` returns an error that the row stores `base_color` only. A wall or a light returns an error that it stores no material. `scene.spawn` loads a glTF file and returns the first new id. `scene.delete` refuses the floor.

A mesh texture keeps a file path when the project has `path` or `file`, or when that name is a file next to the workspace or under `textures/`. An embedded image with no file stays null.

glTF node parents are not separate ids. The instance transform is the world matrix. `GltfSurface`, the CPU tracer copy, still drops names, URIs, skins and clips. The model row is the copy the tools read.

`GltfSurface`, the CPU tracer copy, still drops names, URIs, skins and clips. The inspection copy is the one `publish_gltf` keeps.

`set_object` still edits the host. The next frame replaces that host from the drawn scene unless an edit tool has marked the host dirty. Two allocations remain: the frame's scene and the host. They match after each edit is copied back.

Screen coverage is the viewport box of the corners that land in front of the camera. A box that contains the camera and still meets the frustum reports coverage 1. Lights are a small box at their position, so their coverage is near zero and distance orders them.

No entity-id picking buffer is read back. Object-id shades in the mesh viewer are colours in the picture, not a buffer of ids.

`.mtl`, FBX, and a cooked material that is not on the glTF source are not described.

## Decisions

No new ADR. The loopback MCP session and the scene handles stay as [Scene](../scene.md) describes them. The command queue stays as [Debugging](../debugging.md) describes it.

## Networking

- Replicated state: none. The catalogue is a copy in the process that draws. Entity ids name that process's scene store.
- Authority: the process that draws. The MCP listener is loopback. An edit is local to that process and is written to the scene file.
- Prediction / rollback: none.
- Determinism: the same scene, the same open model and the same camera pose produce the same ids, the same order and the same counts.
- Headless server: the tools answer from the published catalogue with no window. `screenshot` waits until a frame stores a PNG. A gameplay server does not bind this port.

## Failure modes

| Failure | Probe |
|---|---|
| The id was removed or never issued | `get_entity` returns an error naming the id |
| The asset path is missing or not a known kind | `get_asset` returns an error naming the path |
| The frame has not published a camera | `entities_in_view` returns an error |
| The picture did not arrive before `timeout_s` | `screenshot` returns an error |
| `picking` is requested and no id buffer exists | `screenshot` returns `picking: null` and `picking_reason` |
| The id is not a live row | `set_transform`, `set_material`, and `delete` return an error naming the id |
| `set_material` names a solid or the floor and sends no `base_color` | the error says the row stores `base_color` only |
| `set_material` names a wall or a light | the error says that row stores no material |
| `delete` names the floor | `delete` returns an error |
| `spawn` is not a glTF file, or the file has no instances | `spawn` returns an error |
| The scene file cannot be created | the edit returns the write error |
| `undo` with an empty stack | `undo` returns an error |

There is no tunable in this slice. `aspect`, `limit`, `picking` and `timeout_s` are arguments.
