# The editor

The editor is the program a person makes a game in. It is a separate program on the engine's crates ([ADR 0047](../../adr/0047-the-editor-is-a-program-on-the-engine.md), proposed). This record holds the audit, the layout, the interface rules and the staged plan. The older pieces are [editor status](../editor-status.md), [editor checklist](../editor-checklist.md), [gizmos](gizmos.md), [UI](../ui.md) and [mesh workbench](../mesh-workbench.md).

## Goal

A person opens the editor, sees a scene in a viewport and its objects in a tree, clicks one, changes a field or drags a handle, undoes it, presses play to run the scene, and presses stop to get the scene back as it was. An agent does the same through MCP, with the same commands.

## Intent

- The engine never depends on the editor (ADR 0047 item 1). A check keeps it.
- Every edit is a command, a scene write, and one undo step. A drag is one step.
- A selection is a list of scene handles. A picture, an inspector row and a gizmo read the same list.
- The editor does not change lighting, GI or `gpu.rs`. Picking uses the scene's colliders on the CPU. A pick that needs the picture reuses `mesh_pick`.
- The debug panels stay, as one panel (Debug). They are not deleted, and they are not the app.
- Anthony's UI rules hold: no explanatory text in a menu (a tooltip or nothing), a tab label never wraps mid-word, no action bound to an F key only (he uses a Kinesis 360 with none).

## Audit: what is on `master` (389aca27)

| Part | Where | State |
|---|---|---|
| The window and frame loop | `crates/scene-program` (`run_program`, `Program::EDITOR`) | One 6,000-line file shared with `genos-lighting`. The editor is this loop with `top_bar` on |
| Menu | `crates/scene-program/menu.txt`, `menu_layout.rs`, `crates/ui` `panel.rs` | A table of lighting, render and mesh knobs, in tabs or a right drawer. Debug, not authoring |
| Scene list | `debug/scenes/*.scene`, `genos-scene-lib` | Camera checkpoints and gates. `kind rhai` builds from a script. Not entity files |
| Scene model | `crates/scene`, `crates/ecs` | Floor, walls, solids, lights. Parent link and local transform are on #330 and #336 |
| Picking and selection | `mesh_view.rs` | Faces, objects and vertices of a mesh workspace only. No pick of a scene object |
| Inspector | none | Lighting settings by `set_key`. A scene object is edited only over MCP (`set_object`) |
| Hierarchy | mesh Objects panel (200 rows, hide boxes) | A mesh's objects only |
| Undo | none in the editor | A scene undo ring is on #340. Mesh undo is mesh-workbench's |
| Gizmos | none on `master` | `genos-gizmo` on #337: modes, handles, picking, one undo step per drag. Not drawn by the frame loop yet |
| Dock, curves, node graph | none on `master` | `DockShell` on #335. A headless prototype beside the drawer |
| Play and stop | none | The scene steps its own physics and codimations when the program runs |
| Asset browser | none | The Workspace picker lists mesh workspaces found on disk |
| MCP | `crates/mcp`, `crates/debug` | 90 tools in six sections. #333 and #342 add inspect and edit |
| Session | `scene-program/src/session.rs` | Scene name, camera and settings, in `./genos-debug/session/` |
| Repo assumption | `genos_scene_lib::repo_root()` | Menu, scenes and shipped fallback are found from the engine checkout |

The open PRs this rests on: #330 and #336 (parent forest, local transform), #340 (undo ring, live Rhai, job settings), #335 (shell), #337 (gizmo session), #333 and #342 (MCP inspect and edit), #334 and #338 (source asset and cook). Another worker is rebasing and landing them. This work does not merge them.

## Layout

One window. The dock tree is #335's `DockShell`:

```
+--------------------------------------------------------------+
| Scene   Edit   View   Play  [ Play ][ Stop ]        (command) |
+------------+-------------------------------+-----------------+
| Hierarchy  |        Viewport               | Inspector       |
|            |                               |                 |
+------------+-------------------------------+-----------------+
| Assets   Debug   Console                                      |
+--------------------------------------------------------------+
```

- **Hierarchy** is the parent forest as a tree: expand and collapse, click selects, shift and control add, a drag reparents (a cycle is refused by the store), rename in place, delete and duplicate. Rows are one handle each. A scene with more rows than fit scrolls and builds only what is visible.
- **Inspector** shows the selection's components. A component registers its fields: key, type, range, step. The inspector draws a number, a vector, a colour, a toggle or a choice for each, from that registration. A write is `set_key` on the component's text form, through the undo ring. With several objects selected, a field that differs shows a mixed mark, and a write sets all. A component with a gizmo shows its handles in the viewport.
- **Viewport** draws the frame the engine draws. Navigation: orbit, pan and zoom as in the mesh viewer, and a fly mode with the move keys while a button is held. Frame selection and frame all. Click picks the nearest object by the ray test against walls, solids and lights (a light has a small pick sphere). Shift adds, a box drag selects, an empty click clears.
- **Gizmos** are #337's: translate, rotate and scale in a cycle, a component's own handles (the vision cone is the example), a drag writing back to the component. The mode is a command with a key (not an F key) and a toolbar button.
- **Assets** lists files under a root by folder with a filter, and opens or drops one. What the root is waits on the project decision, so the first version takes a path argument. It shows the file name and a thumbnail where one exists.
- **Debug** is the existing menu pages (Scene, Pipeline, Lamps, GI, Denoise, Shadows, Perf, Output, Info, Mesh) in one panel with tabs, as the menu draws them now. It moves from the drawer to a dock leaf. Its pages are not rewritten.
- **Console** shows the log and takes a command (the same list the palette uses).
- **Command palette** (control and shift and P) lists every command with its key. It is the way to a command with no key.

### Play and stop

Play takes a snapshot of the scene (the store's published world and the camera) and runs it as the game would: physics, codimations, the Rhai script, particles. Stop restores the snapshot and the selection by handle. Edits made while playing are not kept and are marked so. Pause and single step are the same loop with the step held. The snapshot is the clone the host already makes for an edit (`Host::with_frame`) until the tick path lands, then it is the change-record log reversed. The play button does not choose a gameplay model: it runs what the scene runs today.

## Interface rules, with their checks

| Rule | Check |
|---|---|
| A menu has no explanatory text | A test walks every menu and command label and fails on a label longer than 24 characters or with a full stop. Help is a tooltip string on the command |
| A tab never wraps mid-word | A layout test measures every tab title at the narrowest leaf width. Each title is one line, or ends in an ellipsis. It never breaks inside a word |
| No F-key-only binding | A test fails on a command whose only key is F1 to F12. Every command is in the palette |

## Staged plan

Each stage is one or two PRs, separately verifiable, and none needs a decision that is still Pending. Order is by what a person sees. Editor code goes in `genos-editor-*` crates ([ADR 0047](../../adr/0047-the-editor-is-a-program-on-the-engine.md)).

| Stage | What a person gets | Verified by | Base |
|---|---|---|---|
| 0 | The boundary: the `cargo metadata` check and the `deny.toml` wrappers. After #335 and #337: the move of the dock, curves, nodes, handles and gizmo to editor crates | The check fails when a runtime crate names an editor crate. No behaviour change | master, then after #335 and #337 |
| 1 | The editor window is the dock: Viewport, Hierarchy, Inspector, and the Debug leaf holding the existing pages. Hierarchy lists the scene and selects. The viewport frames the selection. Palette and the three interface checks | A headless dock drive (`inspect` and `drive`) opens a scene, selects from the tree, and shows the same handle in the Inspector. The tab and menu tests. The Debug pages render the same rows as the drawer | #335 and #330 |
| 2 | Click to pick in the viewport. The inspector edits fields with undo and redo. Reparent by drag. Rename, duplicate, delete, each one undo step | Pick tests per shape. `set_key` through the ring, then undo restores the bytes. A drag-reparent that would make a cycle is refused and writes nothing | #340 and #336 |
| 3 | Gizmos in the viewport: the translate, rotate and scale cycle, a component's handles, snap | #337's check, plus the frame loop drawing the overlay. One drag is one step | #337 |
| 4 | Play, pause, step and stop | Stop restores every field and handle. A script-driven scene moves while playing and returns on stop | master |
| 5 | Camera nav polish: fly mode, frame all, saved views. The viewport layout presets, and a second viewport | Camera tests. Two leaves draw two cameras | #335 |
| 6 | The assets panel and the source asset editor: a mesh, a material, a clip shown through #334 and #338. Edit a PBR material and see it | A material edit writes the source text and the cook reads it | #334 and #338 |
| 7 | Curve editor for easing and the node graph as panels, from #335 | The #335 proof, driven from the panel | #335 |
| 8 | MCP parity: each command above is a tool, and the editor's selection, the open scene and a screenshot are readable | A script does what a person did, over MCP | #333 and #342 |
| Pending | Open and save a project and a scene. Prefabs. A logic or script inspector | Waits on the product decisions below | Anthony |

Stages 1 and 2 are the first builds. Stage 3 follows when #337 lands.

## Pending, Anthony's decisions

The audit found these, and none is decided here. Each has a recommendation so he can choose fast.

**Engine shape: editor plus player, or an SDK.** The editor-as-a-program rule holds both ways: the player and the SDK are built from the same crates. It is the one choice that changes how shipping works.

**The project and its manifest.** Anthony's proposal is a `genos.toml` that marks the root (name, start scene, settings, asset roots), found by walking up from the current directory, and the editor and the game both open the project from the directory or a path argument.

- The codebase supports the root-marker idea and the path argument. It is not supported by today's code: menu, scenes and the fallback are found from the engine checkout (`repo_root()`), and the session goes to the current directory. Moving those onto a project root is the real work.
- TOML has no parser in the tree. `deny.toml` bans by name and ADR 0007 asks for a reason for each dependency. The engine's own text forms are `key=value` settings lines and the `gsrc` line format. Recommendation: keep the name `genos.toml` and read a strict subset (tables, strings, numbers, booleans, string arrays) with a small reader in one crate. It refuses anything else with the line number. Alternative: a line manifest in the settings grammar, with no TOML claim.
- Editor mode opens the project to edit its assets and scenes. A shipped game runs a cooked package ([ADR 0035](../../adr/0035-cooked-package-runtime-load.md)) and reads no manifest, its settings are cooked in. A new project is a scaffold command that writes the manifest, a start scene and the folders.

**Scene and prefab files.** `.gscene` and `.gprefab` are already specified: [ADR 0032](../../adr/0032-scene-ecs-and-transform-hierarchy.md) and [ECS scene §6](../ecs-scene.md). A scene file is one object per line: handle, parent handle, components in the `EngineSettings` text form. A prefab is the same grammar without world settings, and an instance stores overrides, not a copy. This matches Anthony's proposal, and the open question is that the format is still unbuilt (stage E6), so the first build should follow that ADR and not invent a second. The existing `debug/scenes/*.scene` files stay as the lighting gates. They share a name stem and not a format, so the scene list shows them as Debug scenes. One folder per entity is rejected: a reviewer wants one file diff for a scene, and a prefab is the unit of reuse.

**The gameplay logic model.** Rhai builds a scene today ([ADR 0009](../../adr/0009-rhai-is-the-scripting-language.md)). Whether an entity's behaviour is a script file, a component with fields the inspector edits, or Rust in a game crate is open. The editor needs one thing from it: a component that registers its fields (key, type, range) can be edited, undone and drawn with a gizmo. Play and stop work with any of the three.

**Shipping.** What a build contains: the cooked package, the player binary and the settings. This follows the engine-shape choice.

## Networking

- Replicated state: none. The editor edits a scene on its machine. A scene a server also holds is replicated by the scene's own snapshot, not by the editor.
- Authority: the editor process, for the scene it has open.
- Prediction and rollback: none. Undo is the editor's history. Play does not roll back. Stop restores a snapshot.
- Determinism: the same commands on the same scene write the same bytes. A pick is a function of the scene and the ray.
- Headless server: a server links no editor crate. The editor's commands run with no window for the checks.

## Probes

| Failure | What it means | Probe |
|---|---|---|
| Missed pick | The ray hit nothing the person aimed at | `editor_pick` returns the handle, the distance and the candidates it tested |
| Stale selection | The scene changed under a selection | `editor_selection` lists handles and marks a stale one |
| Lost edit | An undo step does not restore the bytes | `editor_undo` returns the bytes before and after. The tests compare |
| Play leak | Stop does not restore the scene | `editor_play_state` holds the snapshot hash. A check compares it to the scene hash after stop |
| Layout overflow | A tab or a menu label wraps or clips | The interface checks above |
| Boundary | A runtime crate names an editor crate | The `cargo metadata` check |

The debug binary for this system is `debug/editor`: it opens the dock with no window, runs a command list from a file, and writes the layout, the selection and the checks under `./genos-debug/editor/`. `--out` overrides that directory.
