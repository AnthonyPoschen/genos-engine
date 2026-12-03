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

Both live in the `editor` section and run in `genos-mesh` (the program with the mesh viewer); `genos-lighting` does not have them.

## Not yet

- The window: a tucked-away page, opened on demand, with the list, the type filter, the used-in-scene switch and the thumbnails. It will be a leaf file of its own, apart from the dock pages and the editor menu.
- Thumbnails for models, meshes and sources (they need a render from the engine's renderer on a GPU), and for `.gtex`.
- The quality badge per asset.
- A scene that loads its content from a script: the script's own references.
