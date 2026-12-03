---
name: design-principles
description: Use when changing any feature, editor, MCP, asset, scene, or tooling. These principles help an agent see what is going on, reason about it, and make precise edits.
---

# Design principles

Lighting worked out how an agent debugs a hard system: observe first, measure the real device, compare to a reference, and expose compact numbers that say what is wrong and why. That same reasoning is how agents make games. The MCP catalogue, the debug binaries, and the editor are evidence of the reasoning, not a list of features to recreate. Link the living docs; do not restate them.

Records: [ADR 0019](../../../docs/adr/0019-agent-operable.md), [agent-driven editing](../../../docs/systems/agent-driven-editing.md), [debugging](../../../docs/systems/debugging.md), [the lighting debug standard](../../../docs/systems/lighting/debug-standard.md), [settings principles](../../../docs/engine/settings-principles.md), [the lighting glossary](../../../docs/lighting/GLOSSARY.md), [the editor](../../../docs/systems/editor/README.md), [agent inspection](../../../docs/systems/editor/agent-inspection.md).

## See the state before you change it

Do not edit what you have not described. Every live value an agent might need — a setting, an entity, an asset, a scene, a failure — has a compact structured read: what it is, what it is made of, and a short reason for its present state. A wall of fields or a paragraph of prose is not a read.

Lighting does this with `lighting.get_settings` (the text, plus the pass times that show what the last change did), `timing`, `cone_stats`, and view modes. Gameplay, assets, and scenes need the same kind of describe and query, with stable ids, not a dump of the file.

## Trust a measurement, not a reading of the code

A walk through the source is a hypothesis. Cost, quality, and "is it settled" are known only from a measurement on the device and in the configuration the claim is about. Record those conditions with the number. A leftover debug flag, a different preset, or a software GPU reported as if it were the owner's card makes the number lie. Lavapipe is for correctness; frame time is measured on the real GPU.

If two configurations look interchangeable in the code, measure the picture. A cheaper path that looks wrong while it runs is not cheaper.

## Compare against a reference, not against memory

After a change, ask "compared to what?" A path-traced still, a settled baseline, a previous edit, or a recorded scene is the reference. `compare` and `flicker` exist because a heatmap and a handful of error numbers beat a remembered screenshot. `wait_settled` exists because a comparison before the system has finished is noise.

For a game edit, the reference is the scene or asset before the edit, plus a capture of the picture and the stats. Diff the data; do not reread the whole file by eye.

## Expose numbers that name the failure

A counter earns its place when it tells an agent what went wrong and why, in a few compact figures: milliseconds, VRAM, dropped work, error against the reference, a reason the state is unsettled. If the number can stay green while the thing the user sees is still wrong, it is the wrong number — rewrite the check so it grades the claim.

Lighting's path-traced `compare` replies with mean and regional error, not "it ran." A test that graded a proxy (a flag, a dispatch count, an unpresented buffer) while the picture stayed wrong was later corrected; do not add that kind of check.

## Change one thing, and make the change small

Isolate a system, a view, a toggle, or a single field. A/B toggles and one-system debug binaries exist so a cause can be named. Prefer a typed, validated edit of one addressable field over a rewrite of a file. The edit is reversible and journaled, and a failed validation leaves the previous state untouched. `Scene::set_field` with undo, and a source-asset `apply_edit`, are that shape.

## Agents author; people see and nudge

The primary author of a game is an agent, through MCP and the CLI. The GUI is for looking, checking, and small direct nudges (a gizmo drag). It is not a second editor full of raw fields.

- An inspector shows a bill of materials and links ("this object is this mesh; open the mesh"), plus whatever custom tool an agent built for that object. It does not show a wall of tunables.
- A hierarchy the user must manage does not belong in a game editor. Agents still need parent links in the data and in query replies.
- The user picks which scene to view. Agents can describe, query, and edit any scene at the same time, independent of that view. Edits appear live in the view when that scene is the one on screen.
- Dialed-in engine settings stay on MCP and in data. The debug leaf keeps scene and view, the preset, perf, and a few diagnostic toggles — not the full slider wall used while those settings were being found.

## One text surface, in the system's own words

MCP tools, `POST /cmd`, the CLI, and Rhai are the same commands with the same JSON. Names are sectioned (`lighting.get_settings`, `scene.load`) so a flat list still groups. Replies stay compact and structured. The picture server listens on loopback port 8765 (`GENOS_MCP_PORT` or `--mcp-port` overrides; lighting stays on 8766 so both can run). Settings are public serializable values any system can read and write.

Names match purpose. The glossary is the lighting proof: one term, one meaning, used in code, flags, MCP, and UI. If a name no longer says what the thing does, rename it in the same change and keep a deprecated alias for a release. Delete superseded code; do not leave a second path that an agent can take by mistake.

A menu label is the word itself, never an explanatory sentence. A tab label stays on one line and does not break inside a word. No command is bound only to F1–F12.

## What the editor and MCP must provide

These principles are not satisfied by a pretty dock. They require:

- **Describe, query, and edit handles for every open scene**, not only the one the user is looking at. Stable ids (`index:generation` and asset paths) stay valid across a reload that does not replace the object.
- **A bill-of-materials inspector** for the current selection, with links into the mesh, material, clip, and rig, and a place for an agent-made tool. No raw field wall.
- **Journaled, undoable edits** from both the gizmo and MCP, visible live when that scene is in view.
- **References and diffs**: before/after data, pictures, and compact error or delta numbers. The path-traced `compare` is the lighting form of this.
- **Capture of stats and screenshots** on the same command set, with the debug chrome off by default, so an agent can verify an edit the way `capture` and `timing` already do for lighting.

The host that already binds the live scene and runs the command queue (`crates/mcp`) is the place those handles live. `panel_blocks` is a structured view over the same commands, not a second API.
