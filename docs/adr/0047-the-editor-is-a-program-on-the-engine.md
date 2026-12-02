# 0047: The editor is a program on the engine's crates, and the engine never depends on it

Status: **Proposed** (3 Dec 2026). Anthony decided items 1 and 2 on 3 Dec 2026 (AEDT). Those two are **Decided**. The rest of this file stays **Pending** and does not accept itself. No code lands on a pending part.

The living note is [`docs/systems/editor/README.md`](../systems/editor/README.md). It holds the audit, the layout, the staged plan and the interface rules. Words are in `CONTEXT.md`.

## Context

Anthony, 3 Dec 2026: the editor is "more like a debug options view where we can just quickly debug some mock scenes". He wants an editor a person makes a game in. The same day (AEDT) he decided the two items below: the editor is a separate binary and never ships inside a final game, and the engine is a Rust SDK whose Build button cooks assets and runs cargo.

[ADR 0002](0002-runtime-and-editor-share-one-repository.md) and [ADR 0006](0006-editor-is-linux-first.md) say the editor depends on runtime crates and the runtime crates do not depend on the editor. ADR 0002 rejects a second repository for the editor. The [editor checklist](../systems/editor-checklist.md) (22 Nov 2026) says the editor is its own binary, for making games and assets, and that the engine keeps the MCP server and the editor adds commands to it. [ADR 0042](0042-mesh-workbench-is-linked-into-the-editor.md) made `genos-editor` the only binary that links mesh-workbench: the binary passes `Program::mesh_session`, so `genos-scene-program` and `genos-lighting` do not link it.

The audit on `master` (`389aca27`) found the line is open where a game would feel it:

- `editor/` (`genos-editor`) is a binary. It has no library target. `main` calls `run_program(Program::EDITOR)`. The frame loop is `crates/scene-program/src/lib.rs` (5,961 lines), shared with `genos-lighting`. The mesh viewer is `mesh_view.rs` (4,735 lines). The editor is that loop with `top_bar` on, opening on the `mesh` scene.
- The menu is `crates/scene-program/menu.txt`. The pages are Scene, Mesh, Pipeline, Cascades, Reflections, Perf, Output, Fog, and Info.
- The scene list is `debug/scenes/*.scene` (`name`, `kind`, `checkpoint`, `check`), loaded from `scenes_dir()`. Those files are camera gates. A `kind rhai` file names a script path joined to the checkout. They do not store scene handles. The `.gscene` named by [ADR 0032](0032-scene-ecs-and-transform-hierarchy.md) is a different file and is not built (stage E6).
- The menu path, and the Rhai, glTF, and mesh paths inside a scene file, are joined to `genos_scene_lib::repo_root()`, the checkout that compiled `debug/scene-lib`. The session file is `<out>/session/<program>.txt`. `<out>` defaults to `./genos-debug`.
- `genos-render` depends on `genos-ui`, and so do `examples/camera` and `examples/stress`. [PR #335](https://github.com/AnthonyPoschen/genos-engine/pull/335) proposes ADR 0045 and puts the dock, the curve editor, the node graph, and the handles in `genos-ui`. [PR #337](https://github.com/AnthonyPoschen/genos-engine/pull/337) proposes ADR 0046 and adds `genos-gizmo` next to the runtime crates. A renderer that already links `genos-ui` would then link the dock.

## Decision

1. **Decided (Anthony, 3 Dec 2026 AEDT). The editor is a separate binary and never ships with a final game.** `editor/` (`genos-editor`) is that binary. Editor-only UI, editor-only tools, and editor-only debug panels live in crates the editor binary links. A shipped game's crate graph does not link them. Today that graph is `genos-render` and `examples/camera`. A test over `cargo metadata` fails the build when one of those depends on an editor crate, including through a crate they already link. `deny.toml` bans each editor crate and names `genos-editor` as its wrapper: the banned name is the editor crate, and the wrapper is the binary allowed to use it, the same shape as the `ash` ban. [ADR 0002](0002-runtime-and-editor-share-one-repository.md) still keeps this binary in this repository. A second repository stays rejected.
2. **Decided (Anthony, 3 Dec 2026 AEDT). The engine is a Rust SDK.** A game is Rust that depends on these crates. The editor's Build command cooks assets and then runs cargo. A script-only project gets a prebuilt player. A project with Rust code compiles a game crate. A plain `cargo build` of the SDK stays valid, with no editor crate on the link line. The on-disk shipping layout stays pending (item 6). Which projects count as script-only waits on the gameplay model, also pending.
3. **The editor draws one window of docked panels.** Viewport, Hierarchy, Inspector, Assets, Debug, and Console are leaves. Build sits with Play and Stop. The prototype tree is #335's `DockShell`. The lighting debug menu is the Debug panel. `genos-lighting` keeps its own program for the lighting gates. Editor-only pages of that menu ship in the editor binary, not in a game.
4. **Every editor action is a command.** A menu item, a button, a key, and an MCP tool call the same command, so an agent can do what a person does ([ADR 0019](0019-agent-operable.md), proposed). The command list is the only place a key is bound, and the palette lists every command. Handlers are registered from the editor binary, as `Program::mesh_session` is (ADR 0042 and checklist decision 2). `genos-debug` does not gain a dependency on an editor crate. Each stage registers the commands it adds. A final parity pass is not the first time a tool exists.
5. **The editor edits the live scene and calls the existing paths.** An edit is a scene write. On master the write is `set_object`. On [#340](https://github.com/AnthonyPoschen/genos-engine/pull/340) the write is `Scene::set_field`, which pushes one patch of the local transform. `set_key` stays the settings text (`EngineSettings`). A selection is a list of scene handles. Picking tests the scene's colliders on the CPU. Drawing, lighting, and GI are not touched. Play and stop snapshot and restore the scene and the camera. The snapshot is a clone taken when play starts.
6. **Pending (no code lands on these):** the project manifest and how a project is found; the `.gscene` and `.gprefab` grammars; the gameplay logic model (script, component, or code; research is under way); and the shipping layout. ADR 0032 already names `.gscene` as the saved room and `.gprefab` as a data file. The line grammar is unbuilt, and [#342](https://github.com/AnthonyPoschen/genos-engine/pull/342) writes a different `genos-scene 1` file under a `.gscene` name. This ADR does not pick a grammar. The staged plan has no step that writes a project file, a scene file, or a prefab.

## UI rules

These are Anthony's, and a check keeps each.

- A menu has no explanatory text. A tooltip carries what a label cannot, or nothing does.
- A tab label never wraps mid-word. A tab sizes to its label or shows an ellipsis. A test lays out every tab title at the narrowest dock width.
- No action is bound to an F key only. The mesh viewer frames on `F` today (`frame_key`). That command gains a letter-and-modifier binding. A test fails on a command whose only key is F1 to F12. The palette is the way to any command with no key.

## Consequences

- A shipped game builds with no editor crate, no editor-only UI, no editor-only tool, and no editor-only debug panel in its crate graph.
- The editor window leaves the shared `genos-scene-program` loop and lives in the `genos-editor` binary. That is the Extract stage in the system record. `genos-lighting` keeps the lighting loop. Until Extract lands, the shared loop is the hole in item 1.
- [PR #335](https://github.com/AnthonyPoschen/genos-engine/pull/335) proposes ADR 0045, and that ADR says the shell stays in `genos-ui`. Item 1 needs an amendment: the dock, the curve editor, the node graph, and the handles move to editor-side crates, and `genos-ui` keeps the widgets a shipped game uses. The amendment is proposed as part of the Extract stage. It is not accepted here. [Architecture](../architecture.md) already allows a later `crates/editor` package. New editor code, until that stage, adds no edge from `genos-render`, `genos-ui`, or `genos-scene` to an editor crate, and it uses the #335 and #337 types where they stand.
- ADR 0002 still rejects a second repository. Item 1 is a binary in this repository.
- Build cooks and then runs cargo, for the three targets in item 2. The shipping layout of that output stays pending.

## Rejected

- **Grow the debug menu into the editor.** The menu is a table of knobs. A hierarchy, an inspector with undo, and a viewport are a different shape.
- **Ship the editor inside the game.** Item 1. The game links the SDK. The editor binary stays on the author's machine.
- **A new window toolkit.** ADR 0045, still proposed, and the UI plan already keep egui, iced, Slint, and Dear ImGui out. The amendment Extract proposes moves the dock. It does not replace `genos-ui`.
- **Treat #340 and #342 as one undo.** #340 is a patch ring of the local transform, stacked on #336 and #330. #342 is a snapshot stack, stacked on #333, and it writes `genos-scene 1` on every edit. The editor follows one of them after Anthony picks the scene grammar. It does not call both.
