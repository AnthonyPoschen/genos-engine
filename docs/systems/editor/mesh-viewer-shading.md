# Mesh viewer: filled, shaded drawing

Status: built (local, not yet pushed). The first viewer ([mesh-workbench.md](../mesh-workbench.md), "The editor's mesh viewer") draws strokes only. This note is how it gets filled surfaces with PBR-style shading.

## Goal

The viewer panel shows the open mesh document as a lit solid, so a person can judge the shape and the material the way it will read in game, with the wire, bone, weight and seam overlays on top. It stays read only and it follows the document revision as it does now.

## What the real renderer would need

The engine's `Renderer` draws one world into one swapchain picture, and its overlay is coloured rectangles and lines. To show the document through it, the panel needs a picture of a second view. That takes two things in `crates/render`, both in the lighting core's neighbourhood:

1. A render-to-image entry: `Renderer::draw_image(world, camera, width, height) -> Vec<u8>`, an offscreen target of its own that does not reset the lighting cache or the texture streamer of the main picture.
2. A textured overlay quad: `ScreenImage { rect, rgba }` beside `ScreenRect`, drawn by the overlay pipeline.

Neither exists, and `gpu.rs` and `aa_gpu.rs` are not edited for this work. That is the minimal hook for the GPU version, recorded here so the work can be done on the render track.

## What this stage does instead

A forward pass in the editor layer, on the CPU, into an image the panel shows:

- **Pass.** Each face is triangulated as a fan, projected through the viewer's own `OrbitCamera` (same lens as the viewport), and filled with a depth buffer. Faces get a flat normal. A face turned away from the eye is drawn dim, so a hole is visible and a flipped face reads as wrong.
- **Light.** A fixed studio rig that turns with the camera: a key, a fill and a rim light, plus a sky and ground ambient. No shadows and no bounce. It is not the game's lighting and it does not claim to be.
- **Material.** The glTF metallic-roughness model: base colour, metallic, roughness. Diffuse is `base × (1 − metallic) / π`. Specular is GGX with Smith visibility and Schlick Fresnel, `F0 = mix(0.04, base, metallic)` (the same Appendix B form as [ADR 0025](../../adr/0025-pbr-brdf-cpu-reference.md)). A sky and ground gradient with a soft box overhead gives the metal something to reflect, blurred by roughness. Output goes through a soft shoulder and the sRGB curve.
- **Materials from the document.** A native mesh carries no material, so it draws with a neutral grey (0.72, 0.74, 0.78, metallic 0, roughness 0.6). `viewer_view {metallic, roughness, base_color}` sets a preview material so an agent can check how a shape reads in metal or in rough plastic. A mesh asset names materials by library path; resolving those to factors is the next step and is not done here.
- **Panel.** The image is rendered at a third of the panel's pixel size and shown as one rectangle per run of equal colour, per row, the way the asset window shows a texture thumbnail. It renders again only when the revision, the camera, the preview material or the panel size changes, so a still view costs nothing. The overlays are strokes drawn over it, as now.
- **Switch.** A Solid button turns the fill on and off. With it off the viewer is the stroke picture it was.

## Limits

- The image is coarse by design (a third of the panel's pixels), a few thousand rectangles at most.
- No textures, no normal maps, no shadows, no reflections of the scene or of the mesh itself. Roughness shows as the size of the highlights and how sharp the studio gradient reflects.
- It is a preview of the shape and the factors, not a check of the game's picture. The game's picture is what the viewport draws when the mesh is placed.

## Tests

- A lit sphere is brighter on the key side than the far side; a metal sphere has a darker diffuse and a brighter highlight than a rough dielectric.
- The depth buffer keeps the near face where two overlap; a back face is dim.
- The image is the same for the same revision, camera and size, and a revision change renders it again (a count in `inspect`).
- A headless screenshot of a placed document with the fill on.
