# 0052: A magnified optic is a screen-space lens on the one 1x frame

Status: **Proposed** (12 Dec 2026). It supersedes [ADR 0051](0051-scopes-zoom-the-one-camera.md). Anthony Poschen reviews this before it is accepted. This file does not accept itself.

The living note is [`docs/systems/scopes.md`](../systems/scopes.md). It has the research, the numbers and the probes.

## Context

ADR 0051 zoomed the one camera for a magnified optic: the whole frame was rendered at the base tangent over the magnification, and the weapon was squeezed so that it kept its size. The user saw it and decided (11 Dec 2026): "the look-through scopes need a special shader to apply the zoom and the effects of looking at it at an off angle like real life". With the camera zoom, the world outside the eyepiece was 4x too, and the off-axis effects were drawn over a zoomed frame, not traced through the optic.

The renderer is one Vulkan raster into a G-buffer, traced lighting in compute, and one compose into a scene-referred image (colour and the eye distance). The display pass (`hdr_agx.comp`) reads that image. There is no TAA and no jitter. The light caches are in world space. ReSTIR DI reprojects with the last frame's camera.

## Options

| Option | The world outside the lens | Picture at 4x | Cost | GI and history | Verdict |
|---|---|---|---|---|---|
| A. Picture-in-picture: a second camera into a lens texture | 1x | sharp when the texture is large | a second G-buffer, lighting and compose | a second history | refused by the user (ADR 0051) |
| B. Zoom the one camera (ADR 0051) | 4x (dimmed) | sharp: each lens pixel is rasterized | none | a zoom changes the projection on ADS entry | superseded; kept as the `scope_screen_lens` knockout |
| C. A screen-space lens on the 1x frame, with an optical model, a bicubic sample and a lens history | 1x | bicubic: an edge about 4 px wide; with the history, steady: 1.33 px (naked 0.80) | one pass; one history buffer at high quality | the camera does not change on ADS entry | **chosen** |
| D. C plus a higher internal resolution for the lens region | 1x | sharper | a second raster of the lens region: a second view | as A for that region | not done: it is a second camera in all but name |

## Decision

1. The world is rendered once at 1x. Nothing else zooms. `ScopeView::render_tan` is the base tangent.
2. The display pass (`scope_lens.glsl`) is the lens. For each lens pixel it takes the apparent direction `q`, puts it through the optic's model, and reads the 1x frame in that direction:
   - Magnification: the true direction is `q (1 + k r^2) / M` (`k` the edge distortion, `r` the radius over the field stop).
   - Field stop: a circle of `M tan(field / 2)` in apparent angle, on the axis.
   - Exit pupil (the scope shadow, the crescent, the tunnel): the ray at `q` crosses the exit-pupil plane at `e + dz q` (`e` the eye's offset, `dz` its distance past the eye relief); the light is the overlap of the eye's 2 mm pupil with the exit pupil (radius objective / M).
   - Reticle parallax: the eye's offset is `M e` at the objective. A target at depth `D` (from the frame's eye distance) moves against the reticle by `M e (1/P - 1/D)`, with `P` the optic's `parallax_free_m`. The frame direction takes `-M e / P + e (M - 1) / D`.
   - The reticle is drawn in apparent angles. The ACOG's reticle is in the first focal plane (`focal_plane` in the optic data); for a fixed-power optic the first and second focal plane draw the same.
   - The glass: the tint, the edge darkening, a colour fringe, dirt (a haze in patches) and the coating's coloured reflection at the rim.
   - A sample outside the frame fades to black over 8 px. A sample on the weapon (eye distance under 1.5 m) is darkened: the renderer keeps no frame without the weapon. The portal (ADR 0051 decision 3) cuts the weapon inside the lens cone, so the frame behind the lens shows the world.
3. Reconstruction: a clamped Catmull-Rom (bicubic) sample of the 1x frame, at every quality.
4. At high quality with `temporal` on, a lens history: the frame is jittered by a sub-pixel Halton step (64 a cycle) while the eye looks through a magnified optic. Each lens pixel adds the frame's samples near its source point, weighted by a Gaussian 0.3 lens pixels wide, to the last frame's history (moved by the camera's turn, clamped to the samples' range). The history's weight cap is 32 while the view is steady and 0.3 while it moves; a step over 5 cm or a turn over 48 lens pixels starts it again. The rest of the frame is drawn back at its place with the same bicubic sample, so the jitter does not show outside the lens.
5. The history is one storage buffer (16 bytes a pixel: two halves of RGBA16F), made on first use, freed on a resize. There is no render image and no second camera.
6. A reflex sight bends the 1x view at its window's edge (its `distortion`) and tints it; its dot stays at its parallax-free point.
7. `ScopeSettings` gains `temporal`, `parallax`, `dirt` and `coating`; `periphery` defaults to 0 (the world outside is 1x). Quality `low` is the bicubic lens; `high` adds the fringe and the history.
8. Rendering is client-only. The aim state and the optic choice are replicated game state (unchanged).

## Consequences

- The world outside the eyepiece is 1x and sharp. Entering or leaving ADS does not change the projection, so the light's screen history (ReSTIR) sees no zoom.
- The image in the lens is a magnified 1x frame. Steady, after 64 frames, the history makes the ACOG's edge 1.33 px (naked eye 0.80 px, bicubic alone 2.6 px). While the view turns, the history is short: the edge is near the bicubic one, and the 1x frame's stair steps show 4x larger.
- While the history is on, the raster is jittered by up to half a pixel. The world-space caches do not see it; ReSTIR's reprojection rejects by depth and normal as before.
- Detail finer than one 1x pixel is not in the frame and cannot be in the lens. A target that is one pixel at 1x is four lens pixels, not four times the detail.
- The weapon's own surfaces in front of the lens are darkened, not removed: there is no frame without the weapon.
- The squeeze of the weapon (ADR 0051) stays only as the near-plane keep (`viewmodel_pose` with a uniform scale about the eye).
- The display pass costs more at high quality: on lavapipe at 640x480, 0.79 ms bare, 1.04 ms low, 1.65 to 1.81 ms high (a CPU; not a GPU's time).

## Sources

The research is in [`docs/systems/scopes.md`](../systems/scopes.md#research). The jitter and history follow the general temporal-accumulation method (a sub-pixel jitter sequence, a reprojected history clamped to the current neighbourhood); no game source was found for a magnified lens that accumulates.

## Amendment: Nanite virtualized geometry scopes (2026-12-24)

Anthony Poschen amended ADR 0052 for the Nanite virtualized geometry renderer:

1. **Scope pixels-per-degree drives DAG traversal and streaming:** When looking through a magnified optic, the renderer feeds local scope pixels-per-degree (`scope_ppd`) into Nanite cluster DAG traversal and streaming page priority (`projected_error_px`). Distant targets inside the scope cone therefore traverse to finer geometry clusters and prioritize their resident pages ahead of peripheral 1x geometry.
2. **Dedicated narrow-frustum Visibility Buffer pass permitted:** When a dedicated narrow-frustum Visibility Buffer pass (or non-uniform projection) for the lens region is measured faster or cleaner than uniform 1x sampling with temporal reconstruction, the Nanite pipeline may execute that narrow-frustum Visibility Buffer pass while shading through the shared material pipeline.
3. **Tier 0 fallback unchanged:** The single-camera, no-picture-in-picture contract in Decisions 1–8 remains mandatory for the Tier 0 fallback renderer and for any hardware tier where Nanite virtualized geometry is inactive.
