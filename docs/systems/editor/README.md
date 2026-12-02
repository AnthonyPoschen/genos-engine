# The editor

The editor is the program a person makes a game in. It is a separate binary and it does not ship with a final game ([ADR 0047](../../adr/0047-the-editor-is-a-program-on-the-engine.md)). The engine is a Rust SDK. This record holds the audit, the layout, the interface rules and the staged plan. The older pieces are [editor status](../editor-status.md), [editor checklist](../editor-checklist.md), [UI](../ui.md) and [mesh workbench](../mesh-workbench.md). The gizmo note is on [PR #337](https://github.com/AnthonyPoschen/genos-engine/pull/337) (`docs/systems/editor/gizmos.md`, ADR 0046, proposed).

## Goal

A person opens the editor, sees a scene in a viewport and its objects in a tree, clicks one, changes a field or drags a handle, undoes it, presses play to run the scene, and presses stop to get the scene back as it was. An agent does the same through the same commands.

## Intent

- The editor never ships with a final game (ADR 0047 item 1, decided 3 Dec 2026 AEDT). Editor-only UI, tools and debug panels stay out of the crates a shipped game links. A check keeps that.
- The engine is a Rust SDK (ADR 0047 item 2, decided the same day). Build cooks assets and runs cargo: a prebuilt player for a script-only project, a compiled game crate when the project has Rust, and a plain `cargo build` stays valid.
- Every edit is a command, a scene write, and one undo step. A drag is one step.
- A selection is a list of scene handles. A picture, an inspector row and a gizmo read the same list.
- The editor does not change lighting, GI or `gpu.rs`. Picking uses the scene's colliders on the CPU. A pick of a mesh workspace reuses `mesh_pick`.
- The debug pages stay, as one panel (Debug). They are one leaf of the dock.
- Anthony's UI rules hold: no explanatory text in a menu (a tooltip or nothing), a tab label never wraps mid-word, no action bound to an F key only (he uses a Kinesis 360 with none). `F` frames the mesh today and gains a letter binding.

## Code

`editor/` is the `genos-editor` binary. It links `genos-scene-program` and `genos-meshbench` (ADR 0042). The frame loop, the menu and the mesh viewer live in `genos-scene-program`, which `genos-lighting` links as well. `genos-render`, `examples/camera` and `examples/stress` link `genos-ui`. The scene store is `genos-scene` and `genos-ecs`. The command catalogue is `genos-debug`. The loopback tools are `genos-mcp`.

## Game use

A game does not call the editor. The editor calls the scene store, the renderer and the UI. A shipped game links the SDK and no editor crate, and it does not link editor-only UI, tools or debug panels. The five networking lines are below.

## Audit: what is on `master` (389aca27)

| Part | Where | State |
|---|---|---|
| The window and frame loop | `editor/` calls `run_program(Program::EDITOR)`. The loop is `crates/scene-program/src/lib.rs` (5,961 lines), shared with `genos-lighting`. The mesh viewer is `mesh_view.rs` (4,735 lines) | The binary is not a library. `Program::EDITOR` turns `top_bar` on, lists mesh scenes, and opens on `mesh` |
| Menu | `crates/scene-program/menu.txt`, `menu_layout.rs`, `crates/ui` `panel.rs` | Pages: Scene, Mesh, Pipeline, Cascades, Reflections, Perf, Output, Fog, Info. Tabs or a right drawer. Debug knobs, not authoring |
| Scene list | `debug/scenes/*.scene`, `genos_scene_lib::scenes_dir` | Camera checkpoints and gates. `kind rhai` names a script. The files do not store scene handles |
| Scene model | `crates/scene`, `crates/ecs` | Floor, walls, solids, lights. `Parent` is on master (`hierarchy.rs`): yaw about +Y, scale stays `(1, 1, 1)`, `set_parent` rejects a cycle. #330 moves the cycle check into the store and drops the second world. #336 adds a local translation, a quaternion and a scale |
| Picking and selection | `mesh_view.rs`, command `mesh_pick` | Faces, objects and vertices of a mesh workspace. `F` frames that mesh. A scene object has no pick |
| Inspector | none for a scene object | Lighting and the other settings use `set_key`. A scene object is edited over MCP (`set_object`) |
| Hierarchy | mesh Objects panel (`PANEL_OBJECTS` = 200, hide boxes) | A mesh's objects. The scene parent tree is data, and the editor does not draw it |
| Undo | none for a scene on master | #340 pushes a patch from `Scene::set_field` and restores the local transform. It does not undo a delete. #337 has its own gizmo undo. #342 pushes a snapshot per edit. Mesh undo is mesh-workbench's |
| Gizmos | none on master | #337, crate `genos-gizmo`, binary `genos-gizmos`, ADR 0046 proposed: translate, rotate, scale, a vision cone, one undo step on pointer-up, MCP `editor.gizmo_*`. The frame loop does not draw the overlay |
| Dock, curves, node graph | none on master | #335 `DockShell` in `genos-ui`, ADR 0045 proposed. Outliner, a clear-colour viewport, an inspector, and a bottom leaf that is curves or nodes. `inspect` and `drive` are headless. The live editor still uses the drawer |
| Play and stop | no Play or Stop control | `time` and `step` pause and single-step the debug clock (`Tools::scene_dt`). `App::advance` turns still-scene suns and advances a stress stage. `fly` calls `genos_scene::update` with dt 0, which returns before physics and codimation |
| Camera | `fly` for a non-mesh scene, every frame. Mesh scene: orbit, pan, zoom, frame on `F` | The editor's default scene is `mesh`, so the window a person opens is the orbit camera |
| Asset browser | none | The workspace picker lists mesh workspaces on disk |
| MCP | `crates/mcp`, `crates/debug` | 88 catalogue commands in six sections (`scene`, `lighting`, `render`, `capture`, `editor`, `mesh`) plus eight builtins in `rpc.rs` (`read_scene`, `set_object`, and the rest). Editor status counted 90 tools in a Claude session on 23 Nov 2026. #333 adds inspect. #342 adds edit, a snapshot undo, and a `genos-scene 1` file |
| Session | `scene-program/src/session.rs` | Scene name, camera, sun speed and settings sections, at `<out>/session/<program>.txt`. `<out>` defaults to `./genos-debug` |
| Repo assumption | `genos_scene_lib::repo_root()` and `scenes_dir()` | The menu path and the Rhai, glTF and mesh paths join the checkout that compiled `debug/scene-lib`. The scene list is `debug/scenes` beside that crate. `--scenes` adds a directory |

Two stacks are open, and they do not share an undo or a scene file. #330, #336 and #340 are the store: parent edges, the local transform, `set_field` patches, live Rhai `get` / `set` / `parent`, and `JobSettings` on `Scene`. #333 and #342 are the MCP slice: inspect, then `scene.set_transform` / `set_material` / `spawn` / `delete` / `undo`, writing `genos-scene 1` (model lines and solid lines with yaw and size, no parent) to a `.gscene` path. #335 is the shell. #337 is the gizmo session, rebased onto the local-transform API. #334 proposes ADR 0044 (`gsrc`). #338, stacked on #334, cooks that directory. Another worker is landing them. This work does not merge them.

## Layout

One window. The dock tree is #335's `DockShell`. Extract moves that tree to editor-side crates. `genos-ui` keeps the widgets a shipped game uses. The amendment to ADR 0045 is proposed in that stage.

```
+--------------------------------------------------------------+
| Scene   Edit   View   Play   Build  [ Play ][ Stop ]        (command) |
+------------+-------------------------------+-----------------+
| Hierarchy  |        Viewport               | Inspector       |
|            |                               |                 |
+------------+-------------------------------+-----------------+
| Assets   Debug   Console                                      |
+--------------------------------------------------------------+
```

- **Hierarchy** is the parent tree: expand and collapse, click selects, shift and control add, a drag reparents, rename in place, delete and duplicate. On master `set_parent` rejects a cycle. After #330 the store rejects it and writes nothing. Rows are one handle each. A scene with more rows than fit scrolls and builds only what is visible.
- **Inspector** shows the selection. A write is the scene write that the undo ring records: `set_object` on master, `Scene::set_field` on #340. `set_key` stays the settings text. The fields are the ones that write already takes (position, and on #336 rotation and scale). The panel draws a number, a vector, a color, a toggle or a choice for each. With several objects selected, a field that differs shows a mixed mark, and a write sets all. A component field registry (key, type, range, step) is part of the gameplay decision and stays proposed. A component with a gizmo shows its handles in the viewport.
- **Viewport** draws the frame the engine draws. On a mesh scene the pointer already orbits, pans and zooms, and `F` frames. On any other scene `fly` already runs every frame. Frame selection and frame all are commands. Click picks the nearest object by the ray test against walls, solids and lights (a light has a small pick sphere). Shift adds, a box drag selects, an empty click clears.
- **Gizmos** are #337's: translate, rotate and scale in a cycle, a component's own handles (the vision cone is the example), a drag writing the local transform through `move_object`, `set_rotation` and `set_scale`. The mode is a command with a letter binding and a toolbar button. One drag becomes one step on the #340 ring. #337's own undo is the prototype until that join.
- **Assets** lists files under a directory by folder with a filter, and opens or drops one. The directory is a path argument. What a project root is waits on the manifest decision. The panel shows the file name and a thumbnail where one exists.
- **Debug** is the menu pages that exist today (Scene, Mesh, Pipeline, Cascades, Reflections, Perf, Output, Fog, Info), in one panel with tabs, as the menu draws them now. It moves from the drawer to a dock leaf. Its pages are not rewritten.
- **Console** shows the log and takes a command from the same list the palette uses.
- **Command palette** (control and shift and P) lists every command with its key. It is the way to a command with no key.
- **Build** cooks assets and then runs cargo. A script-only project gets the prebuilt player. A project with Rust code compiles a game crate. A plain `cargo build` of the SDK stays valid. Which projects count as script-only waits on the gameplay model. The shipping layout of the output stays proposed.

### Play and stop

Play clones the scene and the camera, then runs the clock. Stop restores that clone and the selection by handle. Edits made while playing are dropped and are marked so. Pause and single step are the `time` and `step` commands that already exist, with the step held. The editor starts paused, so an edit is not also a simulation.

The clone is taken at play. `Host::with_frame` clones the scene to detect an edit, and #340 stops the edit path from doing that. Lighting change records (ADR 0032 stage E5) are not built, on master or on #340. Play calls `genos_scene::update` with the frame dt, which is the physics and codimation step the editor skips today (`fly` passes dt 0). `App::advance` keeps turning still-scene suns and advancing a stress stage. Rhai builds a scene when it loads. It does not run every frame on master. A per-frame script is the gameplay decision. Research on that model is under way, and play does not choose one.

## Interface rules, with their checks

| Rule | Check |
|---|---|
| A menu has no explanatory text | A test walks every menu and command label and fails on a label longer than 24 characters or with a full stop. Help is a tooltip string on the command |
| A tab never wraps mid-word | A layout test measures every tab title at the narrowest leaf width. Each title is one line, or ends in an ellipsis. It never breaks inside a word |
| No F-key-only binding | `F` frames the mesh today. The command gains a letter binding. A test fails on a command whose only key is F1 to F12, or whose only key is `F`. Every command is in the palette |

## Staged plan

Each stage is one or two PRs, separately verifiable. Order is by what a person sees. Each stage registers its commands on the engine catalogue from the editor binary (ADR 0042). Stage 8 checks that the list is complete. It is not the first time a tool exists. No stage writes a project file, a scene file or a prefab.

| Stage | What a person gets | Verified by | Base |
|---|---|---|---|
| 0 | The boundary check. `cargo metadata` fails when a shipped game's graph (`genos-render`, `examples/camera`) depends on an editor crate, an editor-only UI crate, an editor-only tool, or an editor-only debug panel. `deny.toml` gains a ban for each editor crate, with `genos-editor` as the wrapper, when that crate appears | A planted dependency fails the check. No behaviour change | master |
| Extract | The editor window leaves `genos-scene-program` and lives in the `genos-editor` binary. `genos-lighting` keeps the lighting loop. This stage proposes the amendment to ADR 0045: the dock, the curves, the node graph and the handles move to editor-side crates, and `genos-ui` keeps the widgets a shipped game uses | `genos-lighting` still runs its gates. `genos-render` and `examples/camera` link no editor-only UI. The editor still opens a window | master, and #335 for the dock move. The amendment is proposed here. It is not accepted by this record |
| 1 | The editor window is the dock: Viewport, Hierarchy, Inspector, Console, the palette, and the Debug leaf holding the pages listed above. Hierarchy lists `Parent` and selects. The viewport frames the selection. Orbit, pan, zoom and `F` move with the mesh viewport, and `F` is no longer the only binding. The three interface checks | A headless dock drive (`inspect` and `drive`) opens a scene, selects from the tree, and shows the same handle in the Inspector. The tab and menu tests. The Debug pages render the same rows as the drawer | Extract |
| 2 | Click to pick in the viewport. The inspector writes `set_field` with undo and redo. Reparent by drag. Rename, duplicate, delete, each one undo step | Pick tests per shape. A `set_field` through the #340 ring, then undo, restores the bytes. A drag-reparent that would cycle is refused and writes nothing | #340, which brings #336 and #330. #342's snapshot undo is a different stack and is not this ring |
| 3 | Gizmos in the viewport: the translate, rotate and scale cycle, a component's handles, snap. One drag is one step on the #340 ring | #337's check, plus the frame loop drawing the overlay | stage 1, stage 2, and #337. The crate stays `genos-gizmo` while ADR 0046 is proposed |
| 4 | Play, pause, step and stop. Play calls `genos_scene::update` with the frame dt. The editor starts paused. Stop restores the cloned scene, the camera and the selection | A codimated solid moves while the clock runs and is back on stop. `time` and `step` still pause and single-step | stage 1 |
| 5 | Held-button fly on the mesh viewport, frame all, saved views, a second viewport | Camera tests. Two leaves draw two cameras. Free fly on a non-mesh scene is the `fly` that already runs | stage 1 |
| 6 | The assets panel lists a directory given by a path argument. Editing a mesh, a material or a clip, and seeing a PBR edit, waits until ADR 0044 is accepted | The list test needs no manifest. A material edit, once the format is accepted, writes the source text and the #338 cook reads it | the list on stage 1. The editor half is #334 and #338, and it waits |
| 7 | Curve editor and the node graph as panels, from #335, in the editor-side crates Extract names | The #335 proof, driven from the panel | Extract |
| Build | The Build command cooks assets and runs cargo. A script-only project gets the prebuilt player. A project with Rust code compiles a game crate. A plain `cargo build` of the SDK still works. The shipping layout of the output stays proposed | A script-only fixture invokes the player. A fixture with a game crate compiles. `cargo build -p genos-render` links no editor crate | Extract. Which projects are script-only waits on the gameplay model |
| 8 | Parity: every command from the stages above is a tool, and the selection, the open scene and a screenshot are readable. #333's inspect tools are the read side. #342's writer and its snapshot undo stay unused until the scene grammar is accepted | A script does what a person did, over MCP | #333 for inspect. #342 is not the undo and not the file |
| Pending | Open and save a project and a scene. Prefabs. A logic or script inspector. The shipping layout | Waits on the product decisions below | Anthony |

Extract is the first build that moves code. Stage 0 can land beside it. Stages 1 and 2 follow Extract. Stage 3 follows when #337 lands. Stage 6's editor half, stage 7 and Build follow the decisions they name.

## Decided, 3 Dec 2026 (AEDT)

**The editor is a separate binary and never ships with a final game.** Editor-only UI, editor-only tools and editor-only debug panels stay out of the crates a shipped game links. ADR 0002 keeps the binary in this repository. A second repository stays rejected. Extract is the stage that pulls the editor window out of `genos-scene-program`.

**The engine is a Rust SDK.** Build cooks assets and runs cargo. A script-only project gets a prebuilt player. A project with Rust code compiles a game crate. A plain `cargo build` of the SDK stays valid. The shipping layout of that output is still proposed.

**The dock leaves `genos-ui`.** ADR 0045, still proposed, says the shell stays in `genos-ui`. Item 1 needs an amendment: the dock, the curves, the node graph and the handles move to editor-side crates, and `genos-ui` keeps the widgets a shipped game uses. Extract proposes that amendment. This record does not accept it. ADR 0046 still names the gizmo crate `genos-gizmo` and the binary `genos-gizmos`.

## Pending, Anthony's decisions

These stay **proposed**. A recommendation is a way to choose, and no stage builds it.

**The project and its manifest.** Proposed. One shape Anthony has described is a `genos.toml` at the root (name, start scene, settings, asset roots), found by walking up from the current directory, with a path argument when the walk is not how the process was started.

- Today the menu path and the asset paths join the checkout (`repo_root()`). The scene list is `scenes_dir()`. `--scenes` and `--mesh-workspace` are path arguments for those two lists. The session file is `<out>/session/<program>.txt` under `./genos-debug`. There is no root marker and no walk.
- No crate depends on a TOML parser. `deny.toml` bans by name, and ADR 0007 asks for a reason for each dependency. `genos-ui` reads Omarchy `colors.toml` with a pair reader for a handful of colour keys. The engine's own text forms are `key=value` settings lines, the session file, and the `gsrc` line format on #334. A small reader for a strict subset (tables, strings, numbers, booleans, string arrays), keeping the name `genos.toml`, is one recommendation. A line manifest in the settings grammar, with no TOML claim, is the other. Neither is decided.
- How a shipped game finds its data is the shipping decision. ADR 0035 is an opt-in `--cooked DIR`: the runtime reads `package.manifest`, checks hashes, and falls back to source per asset. Settings are not cooked in. A scaffold command that writes a manifest is a possible editor command after the manifest is chosen.

**Scene and prefab files.** Proposed for the editor, even though the names are already taken. ADR 0032 (accepted) says `.gscene` is the saved room and `.gprefab` is a data file: an instance copies components and stores overrides. [`CONTEXT.md`](../../../CONTEXT.md) defines Prefab the same way. The line grammar in [ECS scene §6](../ecs-scene.md) (one object per line: handle, parent handle, components in the `EngineSettings` text form) is stage E6 and is not built. #330 records that gap. #342 writes a different text file, header `genos-scene 1`, under a `.gscene` extension: `model` and `solid` lines, yaw and size, no parent, and a snapshot undo that is not the #340 ring. The `debug/scenes/*.scene` files stay the lighting gates. They share a suffix with nothing in this decision. This record does not choose a grammar, and it does not reject a layout. No stage writes a scene file.

**The gameplay logic model.** Proposed. Research is under way. Rhai builds a scene today ([ADR 0009](../../adr/0009-rhai-is-the-scripting-language.md)). Whether an object's behaviour is a script file, a component whose fields the inspector edits, or Rust in a game crate is open. The inspector edits fields the scene write already accepts. A registration scheme for those fields stays inside this decision. Play and stop run the clock and `genos_scene::update`. They do not pick the model. Which projects count as script-only for Build waits here too.

**Shipping layout.** Proposed. Item 2 decides the three build targets. It does not decide the on-disk layout of a shipped game (where the cooked package, the player and the settings sit). ADR 0035 stays the cooked-load rule it is. It is not a decision that a shipped game reads no manifest.

## Limits

The manifest, the scene grammar, the gameplay model and the shipping layout are proposed. Extract moves the editor window out of `genos-scene-program` and proposes the ADR 0045 amendment. Until that stage lands, the shared loop is the hole in item 1. Undo of a delete is still open on #340. A per-frame Rhai script is not in this plan. The editor does not write `.gscene` or `.gprefab`.

## Decisions

- [ADR 0047](../../adr/0047-the-editor-is-a-program-on-the-engine.md). Items 1 and 2 decided by Anthony on 3 Dec 2026 (AEDT). The rest of that ADR stays proposed. This record.
- [ADR 0002](../../adr/0002-runtime-and-editor-share-one-repository.md) and [ADR 0006](../../adr/0006-editor-is-linux-first.md). The editor depends on runtime crates. A second repository was rejected.
- [ADR 0042](../../adr/0042-mesh-workbench-is-linked-into-the-editor.md). Only the editor binary links mesh-workbench, through `Program::mesh_session`.
- [ADR 0032](../../adr/0032-scene-ecs-and-transform-hierarchy.md) and [ECS scene](../ecs-scene.md). The file names and E6. The editor does not treat the unbuilt grammar as chosen.
- [ADR 0035](../../adr/0035-cooked-package-runtime-load.md). Opt-in cooked load. It reads `package.manifest`.
- [ADR 0019](../../adr/0019-agent-operable.md), proposed. Commands are the drive.
- ADR 0044 ([#334](https://github.com/AnthonyPoschen/genos-engine/pull/334)), ADR 0045 ([#335](https://github.com/AnthonyPoschen/genos-engine/pull/335)) and ADR 0046 ([#337](https://github.com/AnthonyPoschen/genos-engine/pull/337)) are proposed. This plan depends on their prototypes and does not accept them.

## Networking

- Replicated state: none. The editor edits a scene on its machine. A scene a server also holds is replicated by the scene's own snapshot, not by the editor.
- Authority: the editor process, for the scene it has open.
- Prediction and rollback: none. Undo is the editor's history. Play does not roll back. Stop restores a snapshot.
- Determinism: the same commands on the same scene write the same bytes. A pick is a function of the scene and the ray.
- Headless server: a server links no editor crate. The editor's commands run with no window for the checks.

## Agent control and verification

The commands are the drive. The palette, the buttons and MCP call that list. The probes are the readback. `debug/editor` opens the dock with no window, runs a command list from a file, and writes the layout, the selection and the checks under `./genos-debug/editor/`. `--out` overrides that directory.

## Probes

| Failure | What it means | Probe |
|---|---|---|
| Missed pick | The ray hit nothing the person aimed at | `editor_pick` returns the handle, the distance and the candidates it tested |
| Stale selection | The scene changed under a selection | `editor_selection` lists handles and marks a stale one |
| Lost edit | An undo step does not restore the bytes | `editor_undo` returns the bytes before and after. The tests compare |
| Play leak | Stop does not restore the scene | `editor_play_state` holds the snapshot hash. A check compares it to the scene hash after stop |
| Layout overflow | A tab or a menu label wraps or clips | The interface checks above |
| Boundary | A shipped game's graph (`genos-render` or `examples/camera`) names an editor crate, an editor-only UI crate, an editor-only tool, or an editor-only debug panel | The `cargo metadata` check |
