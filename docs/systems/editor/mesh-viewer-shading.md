# Mesh viewer: full-screen, filled and shaded

Status: built locally (not yet pushed). The first viewer was a floating panel of strokes. This stage fills the faces and opens as a full-screen mode over the whole editor window.

## Goal

`Open mesh` and the `open_viewer` drive action switch the editor into a full-screen mesh view. The document uses the whole window: a lit solid, the wire, bone, weight and seam overlays, a check list, and room for later tools. A close button or Escape returns to the main editor with the scene camera and the selection restored. The view stays read only and follows the document revision as it does now.

## Feel, learned from atk-mesh

[atk-mesh](https://github.com/NathanChambers/atk-mesh) is the reference for how this mode should feel, not a source of code. What this view takes from it:

- The picture is the window. Chrome floats over it; it does not steal a dock.
- Few controls stay visible: the document and revision, a short set of view switches, and close.
- Extra overlays and the check list live behind toggles and stay hidden until they are used.
- No help text in the picture. A control may show a short tooltip, or nothing.
- Orbit, pan and zoom take the rest of the pointer, the way a mesh viewer does.

## What the real renderer would need

The engine's `Renderer` draws one world into one swapchain picture, and its overlay is coloured rectangles and lines. To show the document through it, the panel needs a picture of a second view. That takes two things in `crates/render`, both in the lighting core's neighbourhood:

1. A render-to-image entry: `Renderer::draw_image(world, camera, width, height) -> Vec<u8>`, an offscreen target of its own that does not reset the lighting cache or the texture streamer of the main picture.
2. A textured overlay quad: `ScreenImage { rect, rgba }` beside `ScreenRect`, drawn by the overlay pipeline.

Neither exists, and `gpu.rs` and `aa_gpu.rs` are not edited for this work. That is the minimal hook for the GPU version, recorded here so the work can be done on the render track, after Anthony approves a core change.

## GPU path (when a hardware GPU is present)

When `genos-editor` runs on a hardware Vulkan device (`Renderer::gpu_kind() == GpuKind::Hardware`), the full-screen mesh viewer renders directly through `genos_render::Renderer` instead of the CPU pass:

- **No double rendering.** While the full-screen mesh viewer is open, `genos-editor` does not render the main scene (`rig.live.world()`), on either the GPU path or the software fallback.
- **High-quality GPU pass (`editor/src/viewer_world.rs`).** The document is triangulated without a triangle cap, given angle-weighted smooth corner normals across edges under 55 degrees (preserving sharp creases on hard edges), and drawn at full native window resolution with FXAA (`Antialias::Fxaa`), AgX HDR tone mapping at fixed exposure (EV100 0, bloom off), and glTF 2.0 metallic-roughness PBR (`direct.enabled = true`, `direct.specular = true`, `MAT_BASE | MAT_PBR`) under a four-light camera-relative studio rig and hemisphere ambient. The rig turns on `ambient_specular`, so a metal also takes the hemisphere's sky colour above the horizon and its ground colour below along its mirror direction (see the lighting glossary). Without it a black anodised part read as glossy black plastic.
- **Textures and materials.** The roughness and metallic of a mesh build come from `<stem>_orm.png`; the viewer reads that file again at full size, so they line up with the full-size colour and normal maps (the snapshot keeps a halved copy). Full-resolution textures are read from the document's texture path (cached by path and modification time) and uploaded to `World::color_atlas` with non-negative shifted UVs; untextured documents draw per-face part colours or the preview material's `base_color`, `metallic`, and `roughness`. Back faces stay one-sided (`two_sided: false`) so inverted winding shows dark.
- **Held meshes.** A slot option that shows another mesh document (an attachment on a weapon, a weapon in a character's hand) is drawn with that document's own maps. The snapshot keeps one map set per held document in `held_maps` (read beside it, at most 512 pixels on a side), and `face_maps` gives each face its set (0 is the document's own). The CPU pass samples each face's own set. The GPU pass draws one mesh object, with its own surface, per map set the shown faces read.
- **Zero-cost orbiting.** Geometry and textures rebuild only when the document, pose, visible slots, `Solid` toggle, or preview material change; orbiting updates only the camera and studio light directions in place.
- **Fallback and observability.** On software Vulkan (`GpuKind::Software`, e.g., lavapipe) or headless unit tests with no renderer, the CPU pass below runs as fallback, and `genos-editor` skips rendering the main scene behind it using an empty backdrop world. `inspect` / `editor_viewer` reports `"renderer": "gpu"` or `"renderer": "cpu"`.

## CPU fallback (software Vulkan and windowless tests)

A forward pass in the editor layer, on the CPU, into an image the view shows:

- **Pass.** Each face is triangulated as a fan, projected through the viewer's own `OrbitCamera`, and filled with a depth buffer. Faces get a flat normal. A face turned away from the eye is drawn dim, so a hole is visible and a flipped face reads as wrong.
- **Light.** A fixed studio rig that turns with the camera: a key, a fill and a rim light, plus a sky and ground ambient, and a sky and ground gradient with a soft box overhead so metal has something to reflect, blurred by roughness. No shadows and no bounce. It is not the game's lighting and it does not claim to be.
- **Material.** The glTF metallic-roughness model: base colour, metallic, roughness. Diffuse is `base × (1 − metallic) / π`. Specular is GGX with Smith visibility and Schlick Fresnel, `F0 = mix(0.04, base, metallic)` (the same Appendix B form as [ADR 0025](../../adr/0025-pbr-brdf-cpu-reference.md)). Output goes through a soft shoulder and the sRGB curve.
- **Materials from the document.** A face's base colour is, in order: the document's texture (`set_texture`) sampled through the face's UVs at the exact point the pixel's ray hits (bilinear, the image halved to at most 1024 texels a side when the program reads it), when the document has a texture and every corner of every face has a UV; else the colour of its part (`set_part_color`, the deepest coloured part holding all its corners); else a neutral grey (0.72, 0.74, 0.78, metallic 0, roughness 0.6). `viewer_view {metallic, roughness, base_color}` sets a preview material so an agent can check how a shape reads in metal or in rough plastic. A mesh asset names materials by library path; resolving those to factors is the next step and is not done here.
- **Bones.** Octahedral bones in the Blender style: the waist sits about 10% of the way along from the head, the width is about 10–15% of the bone length, and a minimum on-screen width keeps a short bone readable as a diamond rather than a line. The fill is light grey with a darker outline and smooth shading. A small sphere sits at each joint, sized from the bone. Bones are drawn on top of the mesh (x-ray) with depth fade. A selected bone is teal. Names are off by default; a hovered or selected bone shows its name, and when the Names toggle is on the labels are offset or skipped so they do not overlap. A dashed line runs from a bone to its parent when the two are disconnected. With Solid off the picture shows only the bones, plus Wire if Wire is on — no leftover face-edge strokes. The bone fill is rasterised at one picture pixel per cell, up to 1600 cells on the longer side. A larger viewer gets larger cells, with the same camera, axes and lens as the outline and the mesh, so the fill always lies on its outline (`the_solid_bone_lies_on_its_outline_in_a_wide_and_a_tall_viewer_from_two_angles`).
- **Picture.** The image is rendered at a third of the window's pixel size and shown as one rectangle per run of equal colour, per row, the way the asset window shows a texture thumbnail. It renders again only when the revision, the camera, the preview material or the size changes, so a still view costs nothing. The overlays are strokes and bone fills drawn over it.
- **Switch.** Solid, Wire and Bones stay at the top. Weights, Seams, Names, Fit and the check list stay in a View or Checks toggle until they are used.
- **Drawers.** Meshes, Slots and Clips each open a list on the left (one at a time; the wheel scrolls it). Meshes lists the open documents and the saved ones (`.json` files that start as a genos mesh document under `assets/` and `genos-debug/`, four folders deep); a press opens one as a native document named after its file and shows it. The editor's viewport toolbar has a Meshes button that opens the viewer on this list, empty until a mesh is picked. Slots lists each clothing slot: a press on `[x] slot: part` hides or shows it, and a slot with more than one alternative lists them, so a press shows that one instead. A slot whose options show other mesh documents (a weapon's optic, muzzle, magazine) draws each option at the document's socket of the slot's name by the rule in `crates/scene-program/src/held.rs` (the option's `grip_r` socket, else its origin, on that socket), with the active options of the option's own slots, down 4 levels; the drawer switches them as it switches parts. An option that cannot be drawn (its file does not load, no socket of the slot's name) shows the reason on a `!` row under it. Clips lists the rest pose and each clip: a press plays it looping, a second press holds it. Slots and clips change only the picture: the document keeps its active parts and its rest pose. A posed picture also poses the bones.
- **Versions.** The Versions drawer lists the open document's checkpoints, oldest first, and marks the current one. A press runs `checkpoint_revert` on the document (one undoable step); a pruned checkpoint is listed but cannot be chosen. One asset is one saved file: the Meshes drawer lists files, never checkpoints. `inspect` reports `checkpoints` (`name`, `note`, `current`, `kept`).
- **Drive.** `open_browser`, `open_file {path}`, and `viewer_view` with `drawer` (meshes, slots, clips, versions, or "" to close), `checkpoint` (a name: take the document back to it, one undoable step), `hide_slots` and `show_slots` (names), `wear` ({slot: part}), `clip` (a name, or null for rest), `time` (seconds) and `play`. `inspect` reports `textured`, `held_maps` (map sets of held mesh documents), `shown_map_sets` and `shown_textured_sets` (map sets the shown faces read, and how many of them have an albedo), `coloured_faces`, `shown_faces`, `shown_centre`, `slots` (with `wearing`, `shown` and `notes`: why an option is not drawn), `clips`, `clip`, `time`, `playing`, `drawer` and the drawer's `rows`; `Editor::viewer_row_pixel(label)` gives a row's pixel for a scripted press. Over MCP, `editor_viewer` (`editor.viewer`) runs one of these actions given as `do` and replies with the same `viewer` state `inspect` reports; another program answers that the command is unknown.

## Limits

- The image is coarse by design (a third of the window's pixels). A textured face breaks into more runs than a flat one, so a textured character is tens of thousands of rectangles.
- A posed frame shades again on the CPU every frame a clip plays.
- Held mesh documents are read from the engine repository root (`genos_scene_lib::repo_root`), not from the project of the open file. The snapshot holds every option of a slot, so a switch needs no read; the M4 holds 12 attachment documents and their maps at 512 pixels. Nested held meshes show only their active options, and stop 4 levels down.
- No normal maps, no shadows, no reflections of the scene or of the mesh itself. Roughness shows as the size of the highlights and how sharp the studio gradient reflects.
- It is a preview of the shape and the factors, not a check of the game's picture. The game's picture is what the viewport draws when the mesh is placed.

## Tests

- A lit sphere is brighter on the key side than the far side; a metal sphere has a darker diffuse and a brighter highlight than a rough dielectric.
- The depth buffer keeps the near face where two overlap; a back face is dim.
- The image is the same for the same revision, camera and size, and a revision change renders it again (a count in `inspect`).
- Opening the view hides the dock; closing or Escape restores the scene camera and the selection.
- A hovered bone reports its name; a selected bone is marked in `inspect`.
- A coloured face draws its part's colour, and a textured face draws the image's left half on its left and its right half on its right (`viewer_shade` tests).
- The Slots drawer hides a slot and shows another alternative without changing the document's active part; the Clips drawer plays a clip, and a clip held at a time moves the picture and the bones by that pose; the Meshes drawer lists open and saved documents and opens a saved one (`tests/viewer.rs`, each by a pointer press on the row). An option that cannot be drawn shows its reason as a drawer row and in `slots[].notes` (same file).
- Opening the test rifle draws each default attachment with its origin on the socket of its slot's name, each with its own map set; a missing attachment file is a note and a failed `held` check; an attachment's own mesh slot is held at its socket and a loop of documents stops at 4 levels (`crates/scene-program/src/held.rs` tests). Through the real mesh source, the viewer shows six map sets (the rifle and five attachments), the GPU world has one object and surface per set, and `wear` on the muzzle changes the shown set and faces on both paths (`editor/src/viewer_world.rs`). A face that reads a held map set samples that set's albedo, not the document's (`viewer_shade.rs`).
- Headless screenshots of the full-screen mode open and closed, and of the bone style against the reference.
