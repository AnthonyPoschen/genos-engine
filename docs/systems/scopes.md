# Scopes

The scopes system draws what the eye sees through a weapon optic: a magnified optic (the ACOG 4x), a reflex sight (the red dot, the mini reflex) and a holographic sight. It owns the optic data, the aim-down-sights (ADS) eye, the lens pass and its gates. The code is `crates/render/src/scope.rs` (the render half), `crates/weapons/src/optic.rs` (the data and the optics math), the editor viewer's ADS mode (`editor/src/viewer_ads.rs`) and the debug binary `debug/scopes` (`genos-scopes`). The decision is [ADR 0048](../adr/0048-scopes-zoom-the-one-camera.md).

## Goal

A firer who aims through the ACOG sees the world 4 times larger, sharp, inside the eyepiece, with the illuminated chevron on the target, and a scope shadow when the eye is off the axis or too far. A firer who aims through a reflex sight sees the world at 1x through a lightly tinted window, with a dot that stays on the target when the head moves. There is no second camera and no render target for the lens.

## Intent

- **One camera.** A magnified optic zooms the one camera: the view tangent is the base tangent divided by the magnification (`scope::render_tan`). Each pixel in the eyepiece is a rasterized, lit pixel of the world. The display pass does not upscale it.
- **The weapon keeps its size.** The weapon's pose goes through `scope::viewmodel_pose` while the camera is zoomed: in view space `(x, y, z)` becomes `(x s / M, y s / M, z s)`, so its screen position is the 1x position. `s` (at least 1) keeps the eyepiece past the 5 cm near plane. Normals use the inverse transpose of the model matrix.
- **The lens is a hole in the weapon.** Surfaces with `MAT_VIEWMODEL` past the lens plane and inside the cone from the eye through the lens disc are discarded in the depth prepass and the G-buffer (the scene header's portal). The world shows through. A reflex sight cuts a thin slab round its window: the glass and the painted dot, not the front of the rifle.
- **The lens pass.** `hdr_agx.comp` draws the lens on the scene-referred image before the exposure, from `ScopeView` (push constants): the field stop, the dark eyepiece ring, the exit pupil, the distortion and the colour fringe at the edge, the reticle, the tint, and the dimmed periphery. The pixel's apparent direction `q` (a tangent under the base projection) maps to the world direction `q / M`.
- **Exit pupil (scope shadow).** The ray from the eye at apparent direction `q` crosses the exit-pupil plane at `e + dz q`: `e` is the eye's offset from the axis, `dz` is the eye's distance past the eye relief. Light passes where that point is inside the exit pupil (radius = objective / M), softened by the eye's own pupil (2 mm). With `dz = 0` an offset eye dims the whole image; with `dz != 0` the shadow is a crescent on the side away from the offset; far from the eye relief the image is a tunnel.
- **Reticle.** The reticle is drawn in the image's angles, so the eye's offset does not move it against the target. It aims at the zero point: the bore's point at the optic's `zero_m`. The ACOG's chevron is etched (black) and lit by its illumination (fibre and tritium on the real sight; a setting here). Shapes: `chevron` (with the bullet-drop stem), `dot`, `ring_dot`.
- **Reflex dot at infinity.** A reflex sight has no zoom. Its dot is drawn in the direction from the eye to the optic's parallax-free point (`parallax_free_m` along the zeroed line), not at a point on the glass. At that distance its parallax is 0 for any eye position in the window.
- **Optic data.** Each optic is one entry of the `.weapon` `optics` list. The mesh documents that carry it are listed in `docs`; the worn option's document picks the entry. Fields: `kind` (`magnified`, `reflex`, `holographic`, `iron`), `magnification`, `eye_relief` (m), `exit_pupil_mm`, `field_of_view_deg` (true field), `lens_radius` and `housing_radius` (m, at the `sight_line` socket), `lens_depth` (m, the lens body past the socket that the portal cuts), `reticle` (`shape`, `size_moa`, `color`, `illumination`, `etched`), `zero_m`, `parallax_free_m`, `tint`, `distortion`.

## Research

Sources, read on 11 Dec 2026. CONFIRMED is what a source says. INFERENCE is ours.

**Bodycam (Reissad Studio, Unreal Engine 5).**

- CONFIRMED: v0.8 "Locked & Loaded" (September 2026) "Added Picture-in-Picture magnified optics", a "New glass shader with self-shadowing, colour tinting, edge transmittance, dirt imperfections, and coated lens reflections" and a "New reticle shader with edge distortion, ghost reticle effects, and circular blur"; canted optics have their own reticles. v0.8 #1: "Improved scope capture performance". v0.9 (November 2026): a "magnified scope quality" setting, "Scope image resolution now scales with your screen resolution and with how much of the screen the scope covers", "Less jitter in scope views, and film grain no longer applied inside scopes". Source: Steam news for app 2406770, <https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/?appid=2406770&count=30&maxlength=0&format=json>.
- INFERENCE: Bodycam's magnified optics are a second scene capture into a texture (picture-in-picture), with a resolution that follows the lens's screen size. The user does not want that, so this engine takes the glass and reticle ideas (tint, edge transmittance, edge distortion, the scope shadow) and not the capture.
- A secondary article says the studio "extended Unreal's rendering pipeline with custom shading to imitate that effect at a lower cost" and that the world outside the scope stays at 1x: <https://www.rifleconfigurator.com/articles/bodycam-game-guns>. Not confirmed by the studio.
- Not found: an official word on the exit pupil, the reticle parallax, the red dot, or the blur outside the scope. The studio's scope video is a TikTok, "Picture-in-Picture Scopes in Bodycam Game: New Optic Shader Tech" (<https://www.tiktok.com/@reissad.studio/video/7676423749381442838>); its content could not be read. The YouTube devlogs that could be found cover animation, sound and levels.

**Other techniques.**

- CONFIRMED: Insurgency: Sandstorm has both: "Normal will zoom the whole screen in, while picture-in-picture only zooms inside the scope itself", and PiP "may significantly reduce your framerate": <https://support.saber.games/hc/en/insurgency-sandstorm/articles/understanding-video-settings-11>.
- CONFIRMED: Unreal Engine 5.5 "First Person Rendering" draws the weapon with its own field of view and scale in the same pass as the world, warped before the projection, with no extra pass: <https://dev.epicgames.com/documentation/en-us/unreal-engine/first-person-rendering>. `viewmodel_pose` is the same idea done in the model matrix.
- CONFIRMED (community shader): a reflex reticle placed by the barrel's direction, not by a point on the glass, stays "at infinity": <https://godotshaders.com/shader/holographic-sight-reticle/>.
- CONFIRMED (community shader): an eye-box scope shadow from the eye's distance and the view direction: <https://godotshaders.com/shader/3d-picture-in-picture-scope-with-eyebox-reticle-scope-shadow-and-fake-parallax/>. The exit-pupil model here replaces its two smoothsteps with the pupil geometry.
- Optics: an afocal telescope maps an apparent angle to a true angle divided by the magnification; the exit pupil is the objective diameter divided by the magnification and sits at the eye relief. The Trijicon TA31 (the ACOG on the M4) is 4x32: 7.0 degree true field, 38 mm (1.5 in) eye relief, 8 mm exit pupil, a red chevron lit by fibre optic and tritium (published manufacturer data).
- Temporal history: no primary game source was found for a zoom and TAA. This engine has no TAA. Its light caches are in world space; ReSTIR DI reprojects with the previous frame's camera, tangent included.

**Options compared** (the table is in ADR 0048): picture-in-picture (refused), a screen-space magnification of the presented frame (a 4x upscale: the gate's knockout), and the chosen zoom of the one camera with the lens drawn on that frame.

## Numbers (11 Dec 2026, lavapipe, 640x480)

| Check | Result |
|---|---|
| A 4 m chart at 100 m, naked eye at 60 degrees, against the ACOG | 16.80 px and 67.17 px: 3.999x (gate 4.0 +- 0.1); slanted-edge mean over 10 and 38 rows |
| The chart's edge, 10-90 percent | 0.80 px naked, 0.86 px through the ACOG (gate 1.5); knocked out (`scope_true_zoom`, a screen-space upscale): 2.69 px and 4.197x, FAIL |
| The reflex dot against its target at 50 m, eye 0 to 6 mm off in the window | at most 0.51 MOA, the target's pixel steps (gate 1.0); knocked out (`reticle_at_infinity`, a dot on the glass): 257 MOA, FAIL |
| `genos-scopes --gates` | the reticle within 0.001 MOA of the bore at the zero for all 7 optic options; reflex parallax 0.0000 MOA at 50 m (0.64 to 1.26 MOA at 200 m with the eye at the window's edge); calibrations CAUGHT |
| Entering ADS | the first zoomed frame against the settled one: mean 0.011 codes, worst 2 |
| The lens adds | 0 bytes of device memory, 0 images (86 874 464 bytes with and without) |
| The display pass | 0.76 to 1.02 ms bare, 1.23 to 1.86 ms through the ACOG on lavapipe over two runs (a CPU: not a GPU's time). The pass reads 1 (low) or 3 (high, fringe) bilinear samples a lens pixel and 5 taps for the blurred periphery |

## Game use

```text
let optic = mechanism.optic_for(worn_document)?;          // genos-weapons
let eye = optic::ads_eye(sight_frame, sight, optic, eye_offset);
camera.view_tan = scope::render_tan(base_tan, optic.magnification, settings);
pose = scope::viewmodel_pose(pose, &camera, squeeze);      // each weapon object
renderer.set_scope(Some(ScopeView::build(&lens, &settings)));
```

The editor viewer: `viewer_view {"ads": {"sight": "primary" | "offset", "eye": [x_mm, y_mm, z_mm], "chart": metres}}`; `{"ads": null}` leaves ADS.

## Networking

- Replicated state: the aim state (aiming, and which sight: `primary` or `offset`) and the worn optic option (a slot choice). The optic data is in the `.weapon` every client has.
- Authority: the server, for the aim state and the optic choice (the aim changes the spread and the movement speed in a game).
- Prediction / rollback: the owner predicts its own aim at once; a correction moves the eye back over the animation's blend. The lens has no state to roll back.
- Determinism: the eye, the zero direction and the reticle direction are functions of the weapon's sockets and the optic data (`optic.rs`, f64). The picture is not deterministic across GPUs.
- Headless server: no lens, no camera. A server can compute the zero direction and the sight line from the data alone (`genos-scopes --gates` runs with no GPU).

## Probes (failure modes and tunables)

| Failure mode | Probe |
|---|---|
| The image through the ACOG is not 4x | `scope_picture.rs` `the_acog_magnifies_four_times_and_stays_sharp` (chart at 100 m, width ratio); `genos-scopes --gates` `magnification` (the camera zoom, no residual upscale) |
| The magnified image is an upscale (blurry) | the same test: the 10-90 percent edge width; knockout `scope_true_zoom` |
| The reflex dot moves on the target with the eye | `scope_picture.rs` `the_reflex_dot_stays_on_the_target_when_the_eye_moves` (dot centroid against the target over the window); knockout `reticle_at_infinity`; `genos-scopes --gates` `parallax` |
| A second camera or a render target for the lens | the same tests: the device-local bytes are the same with the scope on and off; `genos-scopes --gates` `no_pip` |
| The reticle is not on the bore's point at the zero | `genos-scopes --gates` `zero` |
| The zoom smears the picture of the last frame | `scope_picture.rs` `entering_ads_leaves_no_trace_of_the_wide_frame` |
| The weapon covers the lens | `scope_picture.rs` (a viewmodel tube over the lens; the chart is seen) |
| The cost of the lens | `scope_picture.rs` `the_lens_pass_time_is_measured`: the display pass's GPU time (`Renderer::hdr_ms`) with and without the ACOG |
| What the renderer draws now | MCP `get_scope_settings` `view` (magnification, tangents, the lens and reticle place); the editor prints one `ads ...` line per aim |

Tunables: `ScopeSettings` on `Scene` (`enabled`, `quality`, `distortion`, `fringe`, `exit_pupil`, `reticle_brightness`, `periphery`): MCP `get_scope_settings` / `set_scope_settings`, the debug menu's Scope fold (`scope_*` knobs: the editor's Features tab, the lighting menu's Output tab), and `genos-editor --scope KEY=VALUE` at launch (no environment mirror). And the optic data in the `.weapon`.

## Limits

- The world outside the eyepiece is zoomed too; it is dimmed and blurred.
- The squeezed weapon lights and shadows as a narrow weapon while the camera is zoomed.
- No lens with `legacy_bytes` (no display pass).
- The reticle is a shape, not a texture.
- The holographic sight's ring is drawn as a reflex reticle (no hologram speckle).
- The optic data is in the `.weapon`, not in the optic's own document; a second weapon with the same optic repeats it.

## Decisions

- [ADR 0048](../adr/0048-scopes-zoom-the-one-camera.md): the one camera zooms; the lens is a pass on that frame; no picture-in-picture.
