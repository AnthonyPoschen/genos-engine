---
name: genos-engine
description: Load first for any work with the Genos Engine, in a game project or in the engine repository - building or editing terrain, ground textures, meshes, characters, weapons, materials, rigs, animations, scenes or assets through the Genos editor's MCP tools or its command-line tools. It says how to connect, how a project's assets are laid out, which Genos skill to load for each task, and the checks every piece of work ends with.
---

# Genos Engine

Genos Engine is a game engine and a Linux editor. An agent works through the editor's MCP tools and a few command-line tools. This skill is the entry point: read it first, then load the skill for your task from the table below.

## Connect

For mesh work, prefer [project MCP mesh tools](../../docs/systems/project-server.md#edit-a-mesh)
on the current connection. Load [mesh-editing](../mesh-editing/SKILL.md).
Use `mesh.native_help` to find operations before writing a script.

If `worktree.current` is available, use the [project server](../../docs/systems/project-server.md).
Check `worktree.list` against the assigned checkout and call `worktree.select`
with its absolute project path before editing. A resumed chat can still point
at the main checkout. Verify `editor.context` and pass the new `selection_id`
on writes. Read the target with `read_scene`. Pass its `revision` as
`expected_revision` on each edit, undo and save. If the revision is stale,
read the changed targets before retrying. Call `scene.save` after `set_object` or `spawn_object` to update the
source file. After a lost edit reply, check `scene.request_status` with
the original `request_id` in the same document before retrying. After a
worker upgrade, check `worktree.current` for `reload_required` and
`reload_reason`. Use `screenshot` for your private view of saved solids.
Check the returned path, camera and revision. The native author's drag
saves the whole shared scene on release. Use a private preview for
speculative changes. Follow the [Ask protocol](../../docs/systems/project-server.md#ask-an-agent)
to claim a request on the selected worktree.

Use [`project.history`](../../docs/systems/project-server.md#retain-recent-edits-and-activity)
with `{"limit":0}` to check retention and per-scene usage. Omit the limit
to review the newest 20 edits. If a receipt is `unknown`, inspect the
current objects before retrying. An old receipt may have expired even if
the edit committed. A partial settings patch requires `selection_id` and
can shorten history for all clients.

For [native controls](../../docs/systems/project-server.md#inspect-and-customize-a-solid),
check `editor.context` → `author`. Selecting a solid in your private view
leaves the author's selection alone. Read `editor.ui` → `effective.tools` before adding a tool.
If a [preset](../../docs/systems/editor/workspace-ui.md#target-and-reuse-controls)
already exists, apply a session patch to its `enabled` field and clear that
override with `null` when finished. For new controls use `editor.tool` with
explicit targets or a `when` selector. Use `scope: project` only for saved
controls. Set `enabled: false` to store one for later. Pass `selection_id` on changes.
A direct `editor.ui` write also requires `expected_revision` and saves scene
changes immediately. Use `set_object` for a specific handle if the author
might select a different object.

For a direct HTTP client, send JSON-RPC `initialize` first and reuse the returned `Mcp-Session-Id` header on later calls, including `tools/list`. An HTTP 400 without this header can mean a live server with no session. Read `editor.viewer` without arguments to see the current document, slots, overlays and clip before changing a view. In the engine repository, [record clips in a private editor](../../docs/systems/animation.md#record-and-inspect-a-viewer-clip) to leave a person's view intact.

For [terrain foliage](../../docs/systems/terrain.md#paint-grass-and-place-trees), call `scene.foliage_snapshot` before editing. Read `scene.foliage_stats` with `{"tree":0,"dump":true}` to locate a joint or recover the paint. Capture the same view before and after a hit or wind change. Guide offsets alone cannot show that the tips moved and roots stayed planted.

For a stuck object, capture `editor.context` with `{}` before moving or resetting it. Inspect [game-selected objects](../../docs/systems/editor/agent-inspection.md) for current contacts and the last impact. A vehicle can show zero speed both when a corner catches a wall and when all wheels hang clear of a slope. Compare per-wheel loads and gaps with the collision normal.

Read Ask with `editor.context` and `{}`. When listening for work, [register a distinct display name](../../docs/systems/editor/agent-presence.md) with `{"register":"Ada"}`. Poll with `{"agent":"ID"}` every 10 seconds, including during work. Use the returned ID. Claim a request with `{"agent":"ID","claim":1}` before starting.

Use the request's saved scene, camera, selection, asset and `marked_cells`. For standalone terrain read `editor.context` → `terrain_view.marked_cells` on the project bridge. Check `group_view.path`, `view.overlays` and `layers`. Combine `cells`, `detail_cells` and `planning` using each grid's own width. A 16 m tower note applies only inside that footprint. For authorized planning use [editor.cell_plan](../../docs/systems/project-server.md#plan-terrain-subgroups) to read saved groups, preview a parent-first batch and apply it with its preview token. For [audio](../../docs/systems/editor/ask-audio.md), fetch `{"audio":1}` using the request id. The request's `pinned_panels` show which objects were open at the start of recording. If the request has a `timeline`, also pass `timeline.read` to `editor.context`. Follow each stream's own `next_offset` until null. Match “this light” or “that tree” to the selection at the spoken time using `at_ms` from the start of the WAV. A walkthrough can cross several objects and assets. Each event's `pinned_panels` lists the comparison group at that time. Check `target_id` and `selection` to tell which object the author clicked or tuned. Only apply a change to the whole group when the author requests it. Check for omitted events and verify handles before editing.

For a gizmo drag, follow `drag` from `start` through the 1-second `held` samples to `end`. Match `target_id`, `action` (for example `translate.z`) and world `position` to the audio. A preview does not commit an edit. Check `changes` on release. Older recordings can contain only the click and release. Even with `omitted: 0`, a gap does not prove the object stood still.

Acknowledge with `{"agent":"ID","ack":1}` on completion. This deletes the clip and timeline. Disconnect when done. A 30-second lapse releases claims. Recheck ownership after reconnecting.

For [reusable controls](../../docs/systems/editor/workspace-ui.md), call `editor.ui` with `{}` for active files, field origins and an example. Query `{"action":"bindings"}` or add `"binding":"selection.y"` to probe a single target. Check availability, supported widgets, bounds and write access. For a [Settings row](../../docs/systems/editor/workspace-ui.md#add-a-settings-row), set `"surface":"settings"` on the component. The default `viewport` shows a floating control. Use `when` to limit either surface to a scene or a selection kind. Use `validate` then `apply` with the same `patch` to try it live. Save session changes with `{"action":"save","scope":"project"}` for one project or `"system"` for the author's other projects too. Check the effective values after saving. Leave one-off experiments in the session.

Check `editor.ui` → `effective.inspectors` before adding controls. The default lamp and sun inspector shows Brightness plus Warmth in White or Color in RGB. Check `editor.context` for `light_mode`, `color_picker` and each pin's mode. Use [per-kind Inspect rows](../../docs/systems/editor/workspace-ui.md#customize-inspect-by-object-kind) to customize these controls. For a [child menu](../../docs/systems/editor/workspace-ui.md#place-a-submenu), check `submenu_widget` in the binding catalog. Set `submenu` on the color or choice widget and verify the resolved placement with `editor.context` → `submenu`. Use `{"mode":"page"}` to keep the built-in light picker inside Inspect. Other options are `attached`, `floating` and `fixed`. Side placement defaults to the right. Use [`editor.tool`](../../docs/systems/editor/agent-inspection.md#contextual-tools) for a bounded preview. Supply the scene, a name, targets by kind and id, and one to four labelled sliders. Pin lasts only for the open document. The scene saves the author's slider adjustments on release.

- Start the editor: `genos-editor` (MCP on `http://127.0.0.1:8765/mcp`, `--mcp-port` changes it). In the engine repository, `make editor` does the same.
- Add the server to your agent's MCP config as `genos-editor` (HTTP). If the tools do not answer, the editor is not running; ask the user to start it. Do not open windows or move the pointer on the user's desktop yourself.
- Command-line tools work with no editor running:
  - `genos-assets` - the asset index: `catalogue`, `search`, `related`, `fits`, `layout`, `new`, `refs`, `check`, `actions`, `key`, `sync`, `forget`.
  - `genos-mesh-build` - builds a game mesh and PBR maps from a high-poly master. Defaults to `--mode virtual` (preserves high-poly source geometry with decoupled simple collision and a coarse GI proxy); pass `--mode cage` for legacy or skinned cage builds.
  - `genos-meshcheck` - validates topology, UVs, rigs, and Nanite readiness (`genos-meshcheck --nanite --asset-role <hero|prop|architecture|foliage>`).
- Give a trial bake an explicit `--out`. In this repository the positional `genos-mesh-build NAME` form targets `assets/built/NAME`. The `--source` form defaults to the debug directory.

## A project's assets

Assets are organised by thing, not by file type. A **family** folder holds what is unique to one thing (`assets/weapons/<name>/`, `assets/characters/<name>/`). A **library** holds what things share (`assets/attachments/<category>/<name>/`, `assets/magazines/`, `assets/clothing/`, `assets/materials/`). Each item has a **manifest** that gives its role, one-line description, files and mounts. Companion files (maps, material legend, rig) fold under their main file.

- Call `genos-assets catalogue` (MCP `editor.assets_catalogue`) before you create anything, then `search` for it. Reuse instead of duplicating.
- Before you make, place or move an asset, read `LAYOUT.md` in this folder: where each kind goes, `genos-assets new`, the manifest, mount standards and `fits`, and how to make something shared.
- An asset reference is a path with a key fallback. After you add, move or rename an asset, run `genos-assets sync`, then `genos-assets check`. It must report 0 findings.
- `genos-assets related <name>` (MCP `editor.assets_related`) lists an asset's files, what it uses, what uses it, and what it fits. Read it before you change or delete a shared asset (a skeleton, a clip set, a recipe, an attachment).
- After `sync`, check both the manifest and its main file. Binary mesh and map keys come from the registry. A mesh-only check can miss a stale key in the manifest. If the project check lists scratch copies under `genos-debug/`, compare against the baseline before changing any keys.
- Use only licence-safe references and sources, and record each in the asset's `CREDITS.md`.

For [Flora layers](../../docs/systems/foliage.md#edit-surveyed-plant-layers),
check each distinct mesh with `genos_scene_program::brush_mesh` before a
scene capture. A palm can load as scenery while its embedded bark texture
fails in the Studio brush path. Compare the same camera with one plant
group at zero and full density in a private preview.

## Load the skill for the task

| Task | Skill |
|---|---|
| Any mesh edit through the editor's `mesh.doc_*` tools | `mesh-editing` (load before the first edit) |
| A humanoid: body, rig, weights, clips, animator | `humanoid` (with `mesh-editing`) |
| A firearm, weapon attachment or other machined prop | `hard-surface-weapons` (with `mesh-editing`) |
| Terrain textures, ground detail, blurry or repeating roads and yards | `pbr-materials` → [ground workflow](../pbr-materials/TERRAIN.md) |
| AI textures, material creation, scans, wear, tint, baking and troubleshooting PBR maps | [pbr-materials](../pbr-materials/SKILL.md) |
| Reference images: find, license, align | `mesh-references` |
| Improving a mesh in scored rounds against references | `mesh-hill-climb` |
| Judging your own renders, and the end of every art stage | `mesh-critique` and its `GATES.md` |
| The end of every session | `session-retro` |

## Every piece of work ends the same way

1. Run the stage gates in `mesh-critique/GATES.md` (including `genos-meshcheck --nanite` for virtualized assets): a check must fail on a fault you can see before you trust it, and you look at the renders yourself at grazing angles.
2. Run `genos-assets check` (0 findings).
3. Run `session-retro`.

## Reproduce a viewer stall

For a slow launch, time the first visible panels and the first rendered scene separately. Capture the initial surface from the compositor. A final screenshot can hide a blank startup. Use the [editor startup probes](../../docs/systems/editor/README.md#startup) on the same GPU with a fresh working directory and a second launch there. Preserve the user's existing cache.

Test the same click that caused the stall. In the engine repository use the [interactive browser probe](../../docs/systems/editor/README.md#probes) in a private editor. Record the largest gap between frames from the click through the first visible mesh, separately from total load time. A scripted file open or a dock test alone can miss a host panel waiting on the document store.

For a native mesh, measure first open, repeat open and resident game spawn separately. Start each first-load probe in a new process so a warm texture cache cannot hide work. Use the [release probes](../../docs/systems/asset-loading.md#native-mesh-loading-in-the-scene-runner) in the engine repository. Report CPU preparation separately from presentation. In a scene runner capture verify that the scene finished loading before the shot. A fixed frame count includes the loading screen.

For a quality review in the GPU viewer, request `editor.viewer` with `{"do":"viewer_view","checks":true}`. Poll until `checks_status` is `ready` and inspect each row. An empty list during `deferred` or `pending` gives no verdict. On `error`, read `checks_error`.

## Work efficiently

A long art session costs about (model requests) x (context size). One soldier stage took 2,214 requests at a median context of 490k tokens. Cut both:

- Put a step's commands in one command list or script, and print a short summary: numbers, PASS or FAIL, file paths. Do not make one tool call per mesh command or per probe.
- Render at 768 px wide or less. Put the views for one decision in one labelled contact sheet. Do not read an image twice: give each round a new file name. Iterate on the numeric checks, and look at images at decision points.
- Read a skill once, by section. Do not print whole skill files again.
- Build command-line tools once and reuse them. Run the slow checks before you hand work over, not after every edit.
- Do not poll a long job. Start it in the background and wait for it to finish.
- Share the machine. Run one heavy process (a full character gate, a bake, a sculpt at millions of faces) at a time, with a memory cap, at low priority: `nice -n 19 ionice -c 3`, or `systemd-run --user -p MemoryMax=8G -p Nice=19 -p IOSchedulingClass=idle`. Never fan a heavy check out as one process per variant: four parallel gate processes of 3 GB each ran a 30 GB machine out of memory.
- Give each stage its own session. At the end of a stage, write a short handoff file (state, decisions, paths, next steps), so the next session starts small.

## Two kinds of session

- **Game project.** You build the project's own assets with the engine's tools. Paths in these skills that start with `docs/`, `crates/` or `assets/test/`, and `cargo run` commands, belong to the engine repository. In a project, use the installed tools (`genos-editor`, `genos-assets`, `genos-mesh-build`, `genos-meshcheck`) and the project's own `assets/` folders. The engine's test fixtures (`test_*` files) show each file format; do not ship them as game art.
- **Engine repository.** You also change the engine. Follow the repository's `AGENTS.md` for its rules (rubric, tests, lint, pull requests). When a session finds a missing tool, add it there with a test, and fix the skill in the same pull request.

When a skill is wrong or missing something, say so in the session retro. In the engine repository, fix the skill in the same pull request as the tool change.
