# Agent inspection

An agent on the editor's MCP port can list the live entities, read each one's meshes, materials, clips and skeleton, ask which of them face the camera, read an asset file's metadata, and take the current picture.

## Goal

An edit request arrives with the scene in front of the camera: which entities exist, which of them are in view, and for each one the models, animations, textures and materials it uses. The agent can also take a screenshot of that frame.

## Intent

Entity ids for placed objects are the scene store's handles, written `index:generation`. Generation `0` is never issued. The id stays until that object is removed. A reused slot has a new generation, so a saved id does not name the next object.

A glTF instance of the open model is `gltf:<index>` in file order. A mesh-workbench object is `mesh:<object id>`. Those ids last while that model stays open. One open model is published at a time.

The picture's readback is the presented colour. There is no entity-id buffer. `screenshot` says so when `picking` is true. It does not add a shader.

Analytic shapes report the corner counts of the tracer mesh in `crates/render/src/scene_mesh.rs`: a floor is 4 corners and 2 triangles, a box is 8 corners and 12 triangles, a round solid is a 64-sided prism (`CIRCLE_SEGMENTS`). That 64 is copied here. A change to the prism updates both.

## Code

- `crates/mcp/src/inspect.rs` builds the catalogue and answers `list_entities`, `get_entity`, `entities_in_view` and `get_asset`.
- The frame publishes the live scene from `Tools::before_draw` (`crates/debug/src/tools.rs`) before it runs the queue. The aspect is the picture's width over its height.
- A glTF load (`build_entry` in `crates/scene-program`) publishes that file's instances, materials, clips and skins. `GltfScene::image_uris` keeps an external image URI. A `data:` URI and a buffer image stay `None`.
- A mesh workspace publishes from `mesh_world` and from `MeshView::reload`.
- MCP lists the four commands under `scene.*` (`scene.list_entities`, and the same for the others). The name without the section still runs and warns once.
- `screenshot` is a builtin next to `take_screenshot`. Both wait on the same shot slot (`wait_shot`). The editor sets the readback flag from `take_shot_request` and encodes the presented colour with the existing PNG encoder. The reply is an MCP image plus the path, the byte length and the size. `capture` still writes a chosen file through the command queue.

`get_asset` reads a path with the loaders that already exist: glTF, OBJ, the material text, PNG, JPEG, `.gcook` and `.gtex`. Cooked geometry does not carry materials. Those stay on the source file.

## Game use

Call the tools on the editor's MCP port. `list_entities` returns `id`, `name`, `transform` (`translation`, `rotation` as x y z w, `scale`) and `components`. `get_entity` adds `meshes` (`vertices`, `submeshes`, `triangles`, `source`), `materials` (factors and `slots` with `slot`, `path`, `texcoord`, `image`), `clips`, `skeleton` and `parent`. `entities_in_view` takes optional `aspect` and `limit` and sorts by screen coverage, then distance, then id. `get_asset` takes `path`. `screenshot` takes optional `picking` and `timeout_s`.

The handles `floor`, `wall:<n>`, `solid:<n>` and `light:<n>` are still the edit handles of `set_object`. They are not these ids.

## Limits

These tools do not edit. There is no move, no material swap, no spawn by entity id, and no write-back to the scene file.

glTF instances and mesh-workbench objects are not rows in the scene store. They are not replicated, and they disappear when another model is published. A scene entity's parent is reported. A glTF node's parent is not a separate id. The instance transform is the world matrix.

The mesh viewer's textures have a name and a size. They have no file path. Analytic paints have factors and no texture slots.

`GltfSurface`, the CPU tracer copy, still drops names, URIs, skins and clips. The inspection copy is the one `publish_gltf` keeps.

The editor's `Host` scene is the scene at launch. `set_object` edits that copy. The inspection catalogue follows the scene the frame draws. Those two copies are not the same store.

Screen coverage is the viewport box of the corners that land in front of the camera. A box that contains the camera and still meets the frustum reports coverage 1. Lights are a small box at their position, so their coverage is near zero and distance orders them.

No entity-id picking buffer is read back. Object-id shades in the mesh viewer are colours in the picture, not a buffer of ids.

`.mtl`, FBX, and a cooked material that is not on the glTF source are not described.

## Decisions

No new ADR. The loopback MCP session and the scene handles stay as [Scene](../scene.md) describes them. The command queue stays as [Debugging](../debugging.md) describes it.

## Networking

- Replicated state: none. The catalogue is a copy in the process that draws. Entity ids name that process's scene store.
- Authority: the process that owns the scene. The MCP listener is loopback. This slice does not write the store.
- Prediction / rollback: none.
- Determinism: the same scene, the same open model and the same camera pose produce the same ids, the same order and the same counts.
- Headless server: the tools answer from the published catalogue with no window. `screenshot` waits until a frame stores a PNG. A gameplay server does not bind this port.

## Failure modes

| Failure | Probe |
|---|---|
| The id was removed or never issued | `get_entity` returns an error naming the id |
| The asset path is missing or not a known kind | `get_asset` returns an error naming the path |
| The frame has not published a camera | `entities_in_view` returns an error |
| The picture did not arrive before `timeout_s` | `screenshot` returns an error |
| `picking` is requested and no id buffer exists | `screenshot` returns `picking: null` and `picking_reason` |

There is no tunable in this slice. `aspect`, `limit`, `picking` and `timeout_s` are arguments.
