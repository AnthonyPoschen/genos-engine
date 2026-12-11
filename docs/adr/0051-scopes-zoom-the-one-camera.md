# 0051: A magnified optic zooms the one camera; the lens is a pass on that frame

Status: **Superseded** by [ADR 0052](0052-scopes-are-a-screen-space-lens.md) (12 Dec 2026, the user's decision: a screen-space lens on the one 1x frame, with the off-axis effects traced through the optic). Decisions 3 (the portal), 5 (the optic data), 6 and 7 stay; decisions 1, 2 and 4 are replaced. The camera zoom stays only as the `scope_screen_lens` knockout.

The living note is [`docs/systems/scopes.md`](../systems/scopes.md). It has the research, the sources and the numbers.

## Context

The optics on the M4 (ACOG 4x, red dot, mini reflex, holographic) were solid-colour meshes. The user wants to look through a magnified optic and see the world magnified, and to see a reflex dot on the target. The user does not want picture-in-picture (a second camera that renders into a texture on the lens).

The renderer is one Vulkan raster into a G-buffer, traced lighting in compute, and one compose into a scene-referred image. The display pass (`hdr_agx.comp`) reads that image and writes the picture. The low tier is a GTX 1060. The light caches are in world space. The only screen-space history (ReSTIR DI reservoirs) reprojects with the camera of the last frame, its view tangent included.

Bodycam (Reissad Studio) is the reference the user named. Its patch notes say that its magnified optics are picture-in-picture (v0.8, September 2026), with a glass shader and a reticle shader. That is the approach this decision does not take.

## Options

| Option | Picture at 4x | Cost per frame | GI and history | Verdict |
|---|---|---|---|---|
| A. Picture-in-picture: a second camera renders into a texture on the lens | sharp only when the texture is large | a second G-buffer, lighting and compose for the lens pixels | a second history and a second set of caches for the second view | refused by the user |
| B. Magnify the presented frame on the lens in screen space | a 4x upscale: an edge four pixels wide | one pass | none | blurry; kept only as the knockout of the gate |
| C. Zoom the one camera (view tangent / M), keep the weapon at its own size, and draw the lens as a pass on that frame | full resolution: each lens pixel is a rasterized pixel | the display pass reads a few more words; no extra target | the zoom is a camera change; the reprojection already uses the last frame's tangent | **chosen** |
| D. Render the lens as a portal that re-projects the main view | the same as B | one pass | none | the same as B |

## Decision

1. While the eye looks through a magnified optic, the game sets the camera's view tangent to the base tangent divided by the magnification (`genos_render::scope::render_tan`). The whole frame is rasterized and lit at that tangent. No second camera, no second render target.
2. The weapon and its attachments stay at their own size on screen. The game sends their pose through `scope::viewmodel_pose`: in view space, a point `(x, y, z)` goes to `(x * s / M, y * s / M, z * s)`. Its screen position does not change. `s` keeps the eyepiece past the near plane. The vertex shaders use the inverse transpose of the model matrix for normals, so the squeezed weapon is lit with its true normals.
3. The magnified optic is a hole in the weapon. A surface with `MAT_VIEWMODEL` that lies past the lens plane and inside the cone from the eye through the lens disc is discarded in the depth prepass and in the G-buffer (`scope_portal` in the scene header). The world behind the optic is rasterized there.
4. The display pass draws the lens from the optic's data, before the exposure: the field stop, the exit pupil (the scope shadow from the eye's offset and its distance), a slight barrel distortion and colour fringe at the edge, the etched reticle (black, or lit by its illumination setting), and the coating tint. A reflex sight has no zoom: its dot is drawn in the direction of its parallax-free point, so it stays on the target when the eye moves in the window.
5. The optic data (magnification, eye relief, exit pupil, field of view, lens and housing radius, reticle shape and size, illumination, tint, zero) is in the `.weapon` `optics` list, one entry per optic, with the mesh documents that carry it.
6. Settings are `ScopeSettings` on `Scene` (`EngineSettings`), on MCP (`get_scope_settings`, `set_scope_settings`) and in the debug menu.
7. Rendering is client-only. The aim state and the optic choice are replicated game state.

## Consequences

- The world outside the eyepiece is also zoomed. At the ACOG's eye relief the eyepiece housing covers most of the screen; the rest of the world outside the housing is dimmed and blurred by a setting. A game that wants the world outside the scope at 1x needs a second view, which this decision refuses.
- The squeezed weapon is not where the real weapon is for the light: its shadow and bounce are those of a narrow weapon. In the ADS pose most of it is out of the picture.
- The legacy display path (`legacy_bytes`) has no display pass and draws no lens.
- A level that changes the camera's tangent every frame (a zoom-in over 0.2 s) gets a new projection each frame. The world-space caches do not change; ReSTIR rejects history where the depth or the normal moves (`lamp_pick_reproject`).

## Sources

The research and every link are in [`docs/systems/scopes.md`](../systems/scopes.md#research).
