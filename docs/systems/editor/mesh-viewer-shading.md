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

## What this stage does instead

A forward pass in the editor layer, on the CPU, into an image the view shows:

- **Pass.** Each face is triangulated as a fan, projected through the viewer's own `OrbitCamera`, and filled with a depth buffer. Faces get a flat normal. A face turned away from the eye is drawn dim, so a hole is visible and a flipped face reads as wrong.
- **Light.** A fixed studio rig that turns with the camera: a key, a fill and a rim light, plus a sky and ground ambient, and a sky and ground gradient with a soft box overhead so metal has something to reflect, blurred by roughness. No shadows and no bounce. It is not the game's lighting and it does not claim to be.
- **Material.** The glTF metallic-roughness model: base colour, metallic, roughness. Diffuse is `base × (1 − metallic) / π`. Specular is GGX with Smith visibility and Schlick Fresnel, `F0 = mix(0.04, base, metallic)` (the same Appendix B form as [ADR 0025](../../adr/0025-pbr-brdf-cpu-reference.md)). Output goes through a soft shoulder and the sRGB curve.
- **Materials from the document.** A native mesh carries no material, so it draws with a neutral grey (0.72, 0.74, 0.78, metallic 0, roughness 0.6). `viewer_view {metallic, roughness, base_color}` sets a preview material so an agent can check how a shape reads in metal or in rough plastic. A mesh asset names materials by library path; resolving those to factors is the next step and is not done here.
- **Bones.** Octahedral bones in the Blender style: the waist sits about 10% of the way along from the head, the width is about 10–15% of the bone length, and a minimum on-screen width keeps a short bone readable as a diamond rather than a line. The fill is light grey with a darker outline and smooth shading. A small sphere sits at each joint, sized from the bone. Bones are drawn on top of the mesh (x-ray) with depth fade. A selected bone is teal. Names are off by default; a hovered or selected bone shows its name, and when the Names toggle is on the labels are offset or skipped so they do not overlap. A dashed line runs from a bone to its parent when the two are disconnected. With Solid off the picture shows only the bones, plus Wire if Wire is on — no leftover face-edge strokes.
- **Picture.** The image is rendered at a third of the window's pixel size and shown as one rectangle per run of equal colour, per row, the way the asset window shows a texture thumbnail. It renders again only when the revision, the camera, the preview material or the size changes, so a still view costs nothing. The overlays are strokes and bone fills drawn over it.
- **Switch.** Solid, Wire and Bones stay at the top. Weights, Seams, Names, Fit and the check list stay in a View or Checks toggle until they are used.

## Limits

- The image is coarse by design (a third of the window's pixels), a few thousand rectangles at most.
- No textures, no normal maps, no shadows, no reflections of the scene or of the mesh itself. Roughness shows as the size of the highlights and how sharp the studio gradient reflects.
- It is a preview of the shape and the factors, not a check of the game's picture. The game's picture is what the viewport draws when the mesh is placed.

## Tests

- A lit sphere is brighter on the key side than the far side; a metal sphere has a darker diffuse and a brighter highlight than a rough dielectric.
- The depth buffer keeps the near face where two overlap; a back face is dim.
- The image is the same for the same revision, camera and size, and a revision change renders it again (a count in `inspect`).
- Opening the view hides the dock; closing or Escape restores the scene camera and the selection.
- A hovered bone reports its name; a selected bone is marked in `inspect`.
- Headless screenshots of the full-screen mode open and closed, and of the bone style against the reference.
