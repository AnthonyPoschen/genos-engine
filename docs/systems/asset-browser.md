# Asset browser

Status: the list and its MCP tools are built (`crates/assets`, `editor_asset_list`, `editor_asset_thumbnail` in `genos-mesh`). The window that shows it is not built. The quality badge waits for the per-asset quality summary ([Mesh checks](mesh-checks.md) is where its numbers come from).

An agent or a person needs to see what the project holds without opening folders. The list is read from disk on each call, so an asset an agent has just written is in it.

## What is listed

| Kind | What it is | Found by |
| --- | --- | --- |
| `model` | A mesh to place | `.gltf`, `.glb`, `.obj`, `.gcook`, `.gskin` |
| `mesh` | A mesh-workbench workspace | A folder with `project.json`; its files are not listed |
| `source` | An agent-editable source asset (ADR 0044) | A folder with `asset.gsrc`; its files are not listed |
| `texture` | An image | `.png`, `.jpg`, `.jpeg`, `.gtex` |
| `material` | A material text file | `.material` |
| `sound` | A sound | `.wav`, `.ogg` |
| `scene` | A scene file | `.scene` |
| `script` | A Rhai script | `.rhai` |

The walk covers `assets/` and `debug/scenes/`. Hidden folders, `target`, `node_modules` and `sessions` are skipped. A path is from the project root, with `/` between parts.

## Used in this scene

`scene` (a name, or `current`) keeps only what that scene uses. An asset is used when the scene file names its path, outside a `#` comment line, or when a used `.gltf` names it as an image or a buffer. The reach is one level of model and no deeper. A scene that builds its content in a script reaches the script and not what the script loads. Those are listed under what the scene names, and a later change can follow the script.

## MCP

- `editor_asset_list`: `kind`, `query` (text in the path), `scene`, `offset`, `limit` (default 100, at most 1000). The reply has `total` before paging, `counts` per kind, and each asset's `path`, `kind` and `bytes`. A misspelt field, an unknown kind and an unknown scene are refused by name.
- `editor_asset_thumbnail`: `path`, `edge` (longer side, default 64, at most 256). Writes a PNG under the discovery folder's `asset-thumbs` and replies with its file, width and height. Only `.png` and `.jpg` textures; anything else is refused with what it is.

- `editor_asset_panel`: sets the window below and replies with its state. `open`, `kind` (`all` or one kind), `search` (empty clears), `used_in_scene`, `choose` (a path to select and preview; empty clears). An agent drives the window the way a person clicks it.

All three live in the `editor` section and run in `genos-mesh` (the program with the mesh viewer); `genos-lighting` does not have them.

## The window

A panel in `crates/scene-program/src/asset_panel.rs`, hidden until asked for: Control, Shift and A opens and closes it, or `editor_asset_panel` does. It is a leaf file with its own state; the frame loop holds two calls (the keys, and the draw after the Objects panel) and the dock pages, the record and the editor menu are not touched.

- Filter: a Kind dropdown (`all` or one kind), a Search button (click, type, Enter ends, Escape clears), and a Used in scene switch that reads the open scene.
- Assets: 12 rows a page with Prev and Next and the count found, from the same `Library` as `editor_asset_list`. A row shows the path, or the end of it after `..`. Pressing a row selects it.
- A selected `.png` or `.jpg` shows a 32 texel preview at the bottom left of the view. Other kinds have no preview yet.

While the search is being typed the letters are the search's and not the mesh viewer's note.

## Not yet

- Thumbnails for models, meshes and sources (they need a render from the engine's renderer on a GPU), and for `.gtex`.
- The quality badge per asset.
- A scene that loads its content from a script: the script's own references.
