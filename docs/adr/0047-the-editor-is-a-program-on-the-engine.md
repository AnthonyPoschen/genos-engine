# 0047: The editor is a program on the engine's crates, and the engine never depends on it

Status: **Proposed** (3 Dec 2026). Anthony Poschen reviews this before any code that depends on it. This file does not accept itself. Parts that wait on his product decisions are marked **Pending** and no code lands on them.

The living note is [`docs/systems/editor/README.md`](../systems/editor/README.md). It holds the audit, the layout, the staged plan and the interface rules. Words are in `CONTEXT.md`.

## Context

Anthony, 3 Dec 2026: the editor is "more like a debug options view where we can just quickly debug some mock scenes". He wants an editor a person makes a game in, and he may separate the editor from the engine.

[ADR 0002](0002-runtime-and-editor-share-one-repository.md) and [ADR 0006](0006-editor-is-linux-first.md) say the editor depends on runtime crates and not the reverse. [ADR 0042](0042-mesh-workbench-is-linked-into-the-editor.md) made `genos-editor` the only binary that links mesh-workbench. The audit found that the line is not held where it matters:

- `genos-editor` is `run_program(Program::EDITOR)`. The editor is the lighting debug frame loop (`genos-scene-program`, about 6,000 lines in one file) with a top bar. The menu is a table of lighting and render knobs (`crates/scene-program/menu.txt`).
- The scene list is the `debug/scenes/*.scene` descriptors (`name`, `kind`, `checkpoint`, `check`). They hold camera checkpoints for gates. They are not entity files. The `.gscene` of [ADR 0032](0032-scene-ecs-and-transform-hierarchy.md) is a different file and is not built.
- Menu layout, scenes and the shipped fallback are found through `genos_scene_lib::repo_root()`. The session is written under `./genos-debug/session/`. The editor assumes it runs inside the engine checkout.
- [PR #335](https://github.com/AnthonyPoschen/genos-engine/pull/335) puts the dock, curve editor, node graph and handles in `genos-ui`. [PR #337](https://github.com/AnthonyPoschen/genos-engine/pull/337) puts the gizmo crate beside the runtime crates. Both are editor-only code in crates a game links.

## Decision

1. **The editor is its own program.** `editor/` (`genos-editor`) is a binary and a library, `genos-editor`, with editor-only crates beside it under `crates/editor-*`. They depend on engine crates. No crate under `crates/` that a game links names an editor crate. A test over `cargo metadata` fails the build when one does, and `deny.toml` carries a `wrappers` entry for each editor crate.
2. **Editor-only code moves to the editor side.** After #335 and #337 land: the dock shell, curve editor, node graph and handles move from `genos-ui` to `genos-editor-kit`, and `genos-gizmo` is renamed `genos-editor-gizmo`. `genos-ui` keeps the widgets a game's own menu uses. The move is its own PR, with no behaviour change, so each side can be reviewed apart. Until it lands, new editor code goes in `genos-editor-*` and uses those types where they stand.
3. **The editor draws one window of docked panels.** Viewport, Hierarchy, Inspector, Assets and Debug are leaves of the #335 dock tree. The lighting debug menu is the Debug panel. It is no longer the app. `genos-lighting` keeps its own program for the lighting gates.
4. **Every editor action is a command.** A menu item, a button, a key and an MCP tool call the same command, so an agent can do what a person does ([ADR 0019](0019-agent-operable.md)). The command list is the only place a key is bound, and the palette lists every command.
5. **The editor edits the live scene and calls the existing paths.** An edit is a scene write through the undo ring (#340). A selection is a list of scene handles. Picking tests the scene's colliders on the CPU. Drawing, lighting and GI are not touched. Play and stop snapshot and restore the scene.
6. **Pending, Anthony's decision (no code lands on these):** the project manifest and how a project is found; the `.gscene` and `.gprefab` formats; the gameplay logic model (script, component or code); shipping and the engine shape (editor plus player, or SDK). The staged plan below has no step that needs one. Stages that do are marked and wait.

## UI rules

These are Anthony's, and a check keeps each.

- A menu has no explanatory text. A tooltip carries what a label cannot, or nothing does.
- A tab label never wraps mid-word. A tab sizes to its label or shows an ellipsis. A test lays out every tab title at the narrowest dock width.
- No action is bound to an F key only. The command list names a letter-and-modifier binding for each action, and a test fails on a command whose only key is F1 to F12. The palette is the way to any command with no key.

## Consequences

- The runtime builds with no editor crate in its tree. A game's build and the server build are smaller.
- Separating the editor into its own repository later is a move of directories, not a refactor. The rule that makes it so is item 1.
- `genos-scene-program` stays shared. The editor uses it as the viewport's frame source and the Debug panel's content until a stage replaces it. That is a dependency in the permitted direction.

## Rejected

- **Grow the debug menu into the editor.** The menu is a table of knobs. A hierarchy, an inspector with undo and a viewport are a different shape, and a debug app that also edits a project makes both worse.
- **Leave the dock and gizmos in the runtime crates.** The game would link and test code only the editor runs, and splitting the editor out later would be a refactor.
- **A new window toolkit.** [ADR 0045](0045-editor-shell-stays-on-genos-ui.md) already decides this.
