# Editor

The editor is the dock a person edits a scene in. Stage 1 is the window: Hierarchy, Viewport, Inspector, and the Debug leaf. Later stages add picking, undo, gizmos, and play. The design note is ADR 0047 on the editor-design branch. This record is the part that is built.

## Goal

A person, or an agent, opens a scene in the dock, selects an object in the hierarchy, and sees that same handle in the inspector. The viewport frame is that object's world position. The debug leaf shows the lighting menu's pages.

## Intent

- The engine does not depend on this crate. `genos-editor-dock` depends on `genos-scene` and `genos-ui`. A `cargo metadata` check fails when a crate under `crates/` that is not itself an editor crate names an editor crate. `deny.toml` bans `genos-editor-dock` except as a dependency of `genos-editor-debug`.
- The dock tree is `genos_ui::dock::editor_tree`. This crate names the leaves Hierarchy, Viewport, Inspector, and Debug.
- A selection is one scene handle. The hierarchy and the inspector read that handle.
- A menu label has no explanatory sentence. A tab label is one line and never breaks inside a word. No command is bound only to F1–F12.
- The debug rows are the settings in `crates/scene-program/menu.txt`. Pages follow the drawer's tabs: first-seen tab order, rows in file order inside a tab, and a later block of the same tab appended to that page.

## Code

The crate is `crates/editor-dock`, package `genos-editor-dock`.

- `Editor::open_demo` builds a floor, a wall, a child solid, and a light.
- `Editor::inspect` and `Editor::drive` are the agent API. Both speak JSON.
- `Editor::remember` and `Editor::restore` snapshot the selection, the debug page, and the frame.
- `debug/editor` (`genos-editor-debug`) runs the check with no window and writes `./genos-debug/editor/metrics.json`. `--out` overrides that directory. `GENOS_EDITOR_OUT` applies only when `--out` was omitted.

## Game use

A game does not link this crate. The editor calls `Scene::from_lists`, `set_parent`, and `world_point`.

## Limits

Picking in the viewport, field edits, undo of scene writes, gizmos, play and stop, the asset browser, and MCP tools are later stages. The debug binary has no world picture, so it writes metrics and not a screenshot. The project file format is still undecided, so stage 1 opens an in-memory demo scene.

## Decisions

ADR 0045 keeps the shell on `genos-ui`. ADR 0047 (proposed, on the design branch) puts new editor code in an editor crate. This crate is that place. The dock widgets stay in `genos-ui` until the move PR.

## Networking

- Replicated state: none. The editor edits a scene on its machine.
- Authority: the editor process, for the scene it has open.
- Prediction / rollback: none. Undo is not this stage. Remember and restore are a local snapshot.
- Determinism: the same `drive` text on the same scene writes the same `inspect` text.
- Headless server: a server links no editor crate. `genos-editor-debug --check` draws no window.

## Probes

| Failure | What it means | Probe |
|---|---|---|
| Stale selection | A handle is not in the open scene | `drive` `select` returns an error and `inspect` field `stale_rejects` increments |
| Split selection | The inspector handle is not the tree handle | `prove` compares `selection` and `inspector` |
| Lost frame | Frame selection did not take the world position | `inspect` field `frame` after `frame_selection` |
| Ratio closed a panel | A split was dragged to nothing | `drive` `ratio` and `inspect` field `ratios`; 0.01 clamps to 0.15 |
| Layout overflow | A tab or a menu label wraps or becomes a sentence | `check_tabs` and `check_commands` |
| Lost snapshot | Restore did not put the selection back | `remember`, then `restore`; `inspect` matches |
| Boundary | A crate under `crates/` that is not an editor crate names one | `a_runtime_crate_does_not_depend_on_an_editor_crate` reads `cargo metadata` |
