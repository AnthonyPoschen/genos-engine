# Asset browser

The editor searches the project library in Find and shows a folder tree in Docks. The standalone `genos-mesh` program uses the list in `crates/assets` and the tools `editor_asset_list`, `editor_asset_thumbnail` and `editor_asset_panel`.

An agent or a person needs to see what the project holds without opening folders. The list is read from disk on each call, so an asset an agent has just written is in it.

## What is listed

| Kind | What it is | Found by |
| --- | --- | --- |
| `model` | A mesh to place | `.gltf`, `.glb`, `.obj`, `.gcook`, `.gskin` |
| `mesh` | A mesh-workbench workspace or saved native mesh document | A folder with `project.json` (its files are not listed) or a `genos-mesh-document` `.json` file (not `.history.json`) |
| `source` | An agent-editable source asset (ADR 0044) | A folder with `asset.gsrc`; its files are not listed |
| `skeleton` | A skeleton meshes share (ADR 0047) | `.skeleton` |
| `clip_set` | Skin clips for one skeleton, with optional actions | `.clips` |
| `texture` | An image | `.png`, `.jpg`, `.jpeg`, `.gtex` |
| `material` | A material text file | `.material` |
| `sound` | A sound | `.wav`, `.ogg` |
| `scene` | A scene file | `.scene` |
| `script` | A Rhai script | `.rhai` |
| `weapon` | A weapon's mechanism data | `.weapon` |
| `manifest` | What a family or library item is for, its files and its mounts ([asset organization](asset-organization.md)) | `.manifest` |

The walk covers `assets/` and `debug/scenes/`, plus saved `genos-mesh-document` `.json` files under `genos-debug/` (without adding scratch render PNGs). Hidden folders, `target`, `node_modules` and `sessions` are skipped. A path is from the project root, with `/` between parts.

## Used in this scene

`scene` (a name, or `current`) keeps only what that scene uses: every listed asset it reaches through the [reference graph](asset-references.md), at any depth. The scene file names a path outside a `#` comment line; a `.gltf` names its images and buffers; a mesh document names its texture, skeleton, clip sets and slot options. A path in a script's string is a weak reference and does not count here. `editor_asset_refs` walks the same graph either way, and the Inspector shows **Uses** and **Used by** for the picked asset.

## MCP

- `editor_asset_list`: `kind`, `query` (text in the path), `scene`, `offset`, `limit` (default 100, at most 1000). The reply has `total` before paging, `counts` per kind, and each asset's `path`, `kind` and `bytes`. A misspelt field, an unknown kind and an unknown scene are refused by name.
- `editor_asset_thumbnail`: `path`, `edge` (longer side, default 64, at most 256). Writes a PNG under the discovery folder's `asset-thumbs` and replies with its file, width and height. Only `.png` and `.jpg` textures; anything else is refused with what it is.

- `editor_asset_panel`: sets the window below and replies with its state. `open`, `kind` (`all` or one kind), `search` (empty clears), `used_in_scene`, `choose` (a path to select and preview; empty clears). An agent drives the window the way a person clicks it.

All three live in the `editor` section and run in `genos-mesh` (the program with the mesh viewer); `genos-lighting` does not have them.

## The window

A panel in `crates/scene-program/src/asset_panel.rs`, hidden until asked for: Control, Shift and A opens and closes it, or `editor_asset_panel` does. It is a leaf file with its own state; the frame loop holds two calls (the keys, and the draw after the Objects panel) and the dock pages, the record and the editor menu are not touched.

- Filter: a Kind dropdown (`all` or one kind), a Search button (click, type, Enter ends, Escape clears), and a Used in scene switch that reads the open scene.
- Assets: 8 rows a page with Prev and Next and the count found, from the same `Library` as `editor_asset_list`. A row shows the path, or the end of it after `..`. Pressing a row selects it.
- Selected: shows the chosen asset's kind, size, and path. A `.png` or `.jpg` shows a 32 texel preview at the bottom left of the view. A `mesh` asset shows an `Open in viewer` button (or click its row a second time) that opens it in `genos-editor`'s mesh viewer.

While the search is being typed the letters are the search's and not the mesh viewer's note.

## Find in genos-editor

Press Ctrl+K and choose Assets to search logical assets by path or catalogue metadata. The list includes unused files. Companion files stay with their owner. Refresh rescans the project. Select a result to inspect the file without moving the camera. Open a linked mesh in the viewer or follow a reference to another file. Switch to Scene to find placed objects by [camera distance](editor/README.md#the-window).

## The docked Assets panel in genos-editor

Open Settings → Docks for the folder tree, role and kind filters, and companion files.

The inspector uses the reference index built during the last panel scan. Use Ref to see changes made on disk. Double-click, Enter and Open in viewer start a [background mesh open](mesh-workbench.md#the-editors-mesh-viewer). The viewport shows the requested path or any error.

The Assets leaf of `genos-editor` (`crates/editor-dock/src/window/assets_pane.rs`, the tree in `assets_tree.rs`) shows the same `Library` as a folder tree.

- Filter bar: All, Mesh, Tex, Scn, Role (steps through the roles), +F (show companion files) and Ref (scan again). Rows are logical assets: a companion file (a map, a material legend, a `.weapon` rig, a manifest) folds under its main file until +F shows it ([asset organization](asset-organization.md)). The search also takes the catalogue's hits (description, tags, synonyms), and the foot shows the row's role and description. The kind filter and the search work together.
- Search box: click it and type. The match is fuzzy: the letters of the search in order in the path (spaces are ignored). A word start, a run of letters, and a hit in the file name score more; a gap and a long path score less. Every folder with a hit opens, and siblings are ranked by score. Backspace removes a letter. Escape clears the search, and a second Escape gives the keys back to the editor. The box shows the matches and the total.
- Tree: a folder row has an arrow, its name and the count of its assets that pass the filter and the search. A folder that holds only one folder shows as one row (`assets/textures`). A click opens or closes a folder. The open folders stay for the session; the top folders start open. During a search, a folder closed by hand stays closed until the search changes.
- Keys while the panel has focus (a click in it): Up and Down walk the rows and select an asset; Right opens a folder, then steps into it; Left closes it, then steps out; Enter opens or closes a folder and opens an asset as a double click does. Letters type into the search. The editor's letter keys (F, P, W, E, R, Delete) and the arrow walk do not act until a click outside the panel. Undo, Redo and Duplicate still act.
- A long name is cut in the middle with `..` and keeps its extension. The two lines at the bottom show the full path of the row under the pointer, or else of the selection.
- The leaf is at least 384 pixels wide while the window has room (never more than half the top band).
- `editor_asset_tree` (MCP, and `drive` with `do: asset_tree`): `kind` (`all` or one kind), `search`, `expand` and `collapse` (folder keys), `select` (an asset path; its folders open), `offset`, `limit` (default 200). The reply has `kind`, `search`, `focus`, `total`, `matches`, `rows_total`, `open`, `selected`, `cursor`, `min_width`, and the rows (`depth`, `key`, `label`, `kind` or `folder`, `count`, `open`, `score`) that the panel paints. `inspect` has the same state in short as `assets`.

## Not yet

- Thumbnails for models, meshes and sources (they need a render from the engine's renderer on a GPU), and for `.gtex`.
- The quality badge per asset.
- A scene that loads its content from a script: the script's references are weak (`editor_asset_refs` with `weak: true`) and do not count as used in the scene.
