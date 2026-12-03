# Editor

The editor is the dock a person edits a scene in. Stage 1 is the window: Hierarchy, Viewport, Inspector, and the Debug leaf. Stage 2 picks in the viewport and edits through the undo ring. Later stages add gizmos and play. The design note is ADR 0047 on the editor-design branch. This record is the part that is built.

## Goal

A person, or an agent, opens a scene in the dock, selects an object in the hierarchy, and sees that same handle in the inspector. The viewport frame is that object's world position. The debug leaf shows the lighting menu's pages.

## Intent

- The engine does not depend on this crate. `genos-editor-dock` depends on `genos-scene` and `genos-ui`. A `cargo metadata` check fails when a crate under `crates/` that is not itself an editor crate names an editor crate. `deny.toml` bans `genos-editor-dock` except as a dependency of `genos-editor-debug` and `genos-editor`.
- The dock tree is `genos_ui::dock::editor_tree`. This crate names the leaves Hierarchy, Viewport, Inspector, and Debug.
- A selection is one scene handle. The hierarchy and the inspector read that handle.
- A viewport pick hits the nearest wall, square solid, circle solid, or light. The inspector writes one field. Undo restores that edit.
- A menu label has no explanatory sentence. A tab label is one line and never breaks inside a word. No command is bound only to F1–F12.
- The debug rows are the settings in `crates/scene-program/menu.txt`. Pages follow the drawer's tabs: first-seen tab order, rows in file order inside a tab, and a later block of the same tab appended to that page.

## The window

`make editor` runs `genos-editor` (`editor/src/main.rs`). It opens the dock over the live picture: Hierarchy on the left, the Viewport, the Inspector on the right, and the Debug pages below. The renderer draws the whole window and the panels are painted over it, so the viewport's picture is the window's picture seen through the Viewport leaf.

- The camera orbits a target: right drag orbits, middle drag pans, the wheel zooms, `F` frames the selection.
- A left click in the viewport picks through the same camera the renderer draws with (`OrbitCamera::picture`, a full-window gizmo `Picture`). Shift adds to the selection.
- The selection gets the pose gizmo. `W`, `E`, `R` and the Move, Rotate and Scale buttons on the viewport bar set the mode. A drag previews on the scene and, on release, writes `x`, `y`, `z`, `rotation` or `scale` through `Scene::set_field` as one editor undo step. Undo and Redo are on the bar and on Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y. Ctrl+D duplicates and Delete deletes.
- A horizontal drag on a number in the Inspector changes it, as one undo step on release.
- MCP serves on 8765 (`--mcp-port`, else `GENOS_MCP_PORT`). The debug tools run each frame, so the scene edit tools and `screenshot` work; an agent's edit is adopted by the dock.
- `--frames N --headless --out DIR` writes `DIR/editor.png` and quits.

The mesh viewer is the package's other binary, `genos-mesh` (`make mesh`).

## Code

The crate is `crates/editor-dock`, package `genos-editor-dock`.

- `Editor::open_demo` builds a floor, a wall, a child solid, and a light.
- `pick_ray` tests a wall as a box, a square solid as a box, a circle solid as a cylinder, and a light as a 0.25 m sphere.
- `Editor::inspect` and `Editor::drive` are the agent API. Both speak JSON. `drive` accepts `set_field`, `rename`, `reparent`, `pick`, and `aim`.
- `Editor::remember` and `Editor::restore` snapshot the selection, the debug page, and the frame.
- `debug/editor` (`genos-editor-debug`) runs the check with no window and writes `./genos-debug/editor/metrics.json`. `--out` overrides that directory. `GENOS_EDITOR_OUT` applies only when `--out` was omitted.

## Game use

A game does not link this crate. The editor calls `Scene::from_lists`, `set_parent`, `set_field`, `world_point`, and `world_matrix`.

## Limits

A viewport pick uses the inverse of the object's world matrix, so a parent's translation, rotation, and scale apply. The floor is not a target. A singular world matrix is not a target. A light's sphere is 0.25 m in local space before that matrix.

Inspector field edits call `Scene::set_field`. The editor step stores the bits and writes them back on undo and redo, including after delete and undo have spawned a new generation. The editor does not call `Scene::undo` for that step. A freed generation leaves its patch on the scene ring, and that patch blocks older scene patches.

Rename, duplicate, delete, and a reparent of an object that already has a parent are one editor step. Duplicate copies that object and leaves its children on the original. A reparent that would cycle is refused and pushes no step. Giving a parent to a root is not an undo step: `set_parent` can add the link, and the scene crate keeps the component store private, so the editor cannot clear the link.

Play and stop, box select, the asset browser, the console, and MCP tools are later stages. The debug binary has no world picture, so it writes metrics and not a screenshot; `genos-editor --frames` writes the picture. Gizmo triangles are not drawn: the strokes are. The project file format is still undecided, so the dock opens an in-memory demo scene.

## Decisions

ADR 0045 keeps the shell on `genos-ui`. ADR 0047 (proposed, on the design branch) puts new editor code in an editor crate. This crate is that place. The dock widgets stay in `genos-ui` until the move PR.

## Networking

- Replicated state: none. The editor edits a scene on its machine.
- Authority: the editor process, for the scene it has open.
- Prediction / rollback: none. Undo is local history of field bits, names, births, deaths, and reparents of an object that already had a parent. A root that gains a parent is not on that history. Remember and restore are a local snapshot.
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
| Pick misses a scaled child | A parent's scale was left out of the ray | `pick_ray` on a child under a parent of scale 2: hit at 0.75 m from the centre, miss at 1.5 m |
| Field undo lost after delete | A new generation left the old bits unrestored | `set_field`, `delete`, `undo`, `undo`; `inspect` field `x_bits` matches the value from before the edit. A live handle undoes through `Scene::undo` |
| Root gained a parent | That link is not on the undo ring | `reparent` of a root; `inspect` field `undo_len` stays 0 and `undo` returns an empty ring |
| Duplicate took the children | The copy became the parent of the live children | `duplicate` on a parent; the original's child stays at depth 1 under the original |
| Boundary | A crate under `crates/` that is not an editor crate names one | `a_runtime_crate_does_not_depend_on_an_editor_crate` reads `cargo metadata` |
