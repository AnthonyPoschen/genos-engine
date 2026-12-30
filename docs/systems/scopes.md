# Scopes

The scopes system draws what the eye sees through a weapon optic: a magnified optic (the ACOG 4x), a reflex sight (the red dot, the mini reflex) and a holographic sight. It owns the optic data, the aim-down-sights (ADS) eye, the lens pass and its gates. The code is `crates/render/src/scope.rs` (the render half and the lens history), `crates/render/shaders/scope_lens.glsl` (the lens), `crates/weapons/src/optic.rs` (the data and the optics math), the editor viewer's ADS mode (`editor/src/viewer_ads.rs`) and the debug binary `debug/scopes` (`genos-scopes`). The decision is [ADR 0052](../adr/0052-scopes-are-a-screen-space-lens.md); it supersedes [ADR 0051](../adr/0051-scopes-zoom-the-one-camera.md).

## Goal

A firer who aims through the ACOG sees the world 4 times larger inside the eyepiece, with the illuminated chevron on the target, and the world outside the optic at 1x, as with a real optic. Looking at the optic off its axis or from too far gives the real effects: the scope shadow (a crescent), the tunnel, the reticle's parallax against a target away from its focus distance. A firer who aims through a reflex sight sees the world at 1x through a lightly tinted window, with a dot that stays on the target when the head moves. There is no second camera and no render image for the lens.

## Native detail during aim

`Renderer::set_native_scope(true)` requests native detail through a
magnified optic, including while the rifle trails a turn. The [geometry viewer](geometry.md#mountain-zoom-and-soldier-cover)
and Play use it by default. The editor and standalone game request native
detail while the project supplies an active `Preview::scope`. Menus and custom
preview worlds clear both the lens and the native projection request.

The renderer scales clip X and Y by magnification and projects the optic axis
into the moving eyepiece. A whole-pixel offset keeps the image sharp as the
eye moves. The depth and colour passes share a circular mask with plant
culling. The 1× pass keeps the housing outside the mask. The magnified pass
excludes the viewmodel inside it. This keeps the world from showing through
the rim. Both projections share one G-buffer, depth convention, world
space, instance records and resident geometry. Lighting uses the inverse
magnified projection to locate surfaces inside the mask. Using the 1× ray
there puts light and shadow at a different scale from the geometry.
The display pass applies distortion, tint, fringe and the reticle. Native frames
skip history and temporal jitter. The texture streamer requests finer mips for
bounds inside the magnified frustum. An atlas shared by several parts uses the
finest visible demand.

With [plant culling](geometry.md#plant-visibility), a fully covered plant
can skip the 1× draw. The magnified draw can skip plants wholly outside the
circle. A guard band keeps plants near the rim. The renderer packs lens-only,
shared and main-only placements into two overlapping ranges of the same buffer.
Each branch choice has its own pair of ranges. With [GPU culling](renderer.md#static-plant-batches),
compute writes the two indirect instance counts and offsets. Both projections
use the same full-plant terrain test from the eye.
With [Hi-Z](renderer.md#plant-depth-pyramid) the renderer draws both masked
depth views before reducing the image. A plant crossing the rim can survive
in one projection even if it is hidden in the other.

The screen lens takes over if the camera centre leaves the glass, the mask
extends off screen or the aperture lacks room for refraction and filtering.
Wireframe and orthographic views also use the screen lens. Read `native_scope_active()`
after drawing. Water uses the same mask, magnification and offset as opaque geometry. The
underwater overlay reconstructs each ray once. Mirrors still assume the main
camera. The benchmark uses fixed fallback lighting.
Run `cargo test -p genos-render --test gate_presented native_glass -- --nocapture`
to compare the edge width before and during a turn. The old screen lens
widened the moving edge to 1.99 pixels. The native projection measured
0.82 pixels in both poses at 640×480. The same test checks the position
of a lamp on a wall. With the `scope_lighting` guard disabled, the bright spot
stays at 1× while the wall moves to 4×.

## Displays with a separate camera

For a chart or other flat image, return up to two `AtlasPanel` values from `Preview::atlas_panels`
and the image from `Preview::overlay_atlas`. Supply the display model transform
and the screen center and half axes in model coordinates. The renderer maps
each UV rectangle to its screen with the current scene projection. Hide covered
panels. The overlay pass does not test depth.

Run `cargo test -p genos-render --test scope_picture atlas_stays` to compare
the visible panel with a mesh from several eye angles.

Use `Preview::monitor` or `Renderer::set_monitor` for a live feed on one or
two unobstructed panels. Pass the camera and each panel's world centre,
half-width vector to the right and half-height vector up. Both panels use
the first panel's aspect ratio. Omit folded or covered panels. Facing away
from all panels skips the feed. A weapon optic takes priority.

While a panel is visible, rigid geometry uses the raster path for both views.
The main-view Nanite pass alone leaves the camera panel black.
Check the picture with rigid terrain visible through the sensor.

The native lens path draws the sensor frustum inside each panel's projected
edges. It shares geometry and lighting with the main picture. Plants and
objects behind the viewer can still appear on the panels. The project must
keep the sensor's scenery loaded. Water, reflections and particles still use
the main view. The panels act as openings and need a clear line of sight.

Run `cargo test -p genos-render --test scope_picture two_displays` for a
backwards-facing camera at 1× and 60×. Check `panels.ppm` and `zoom.ppm`
under `target/tmp/scope_picture` for matching images and a clear centre.

## Screen lens intent

- **One 1x frame.** The world is rendered once at the base tangent (`ScopeView::render_tan`). Nothing outside the lens zooms. The weapon goes through `scope::viewmodel_pose` only to keep the eyepiece past the 5 cm near plane (a uniform scale about the eye).
- **A screen-space lens.** The display pass (`hdr_agx.comp`, `scope_lens.glsl`) draws the lens on the scene-referred frame before the exposure. Each lens pixel's apparent direction `q` (a tangent under the base projection, from the optic's axis) goes through the optic's model to a true direction, and the lens reads the 1x frame's colour and eye distance there.
- **The lens is a hole in the weapon.** Surfaces with `MAT_VIEWMODEL` past the lens plane and inside the cone from the eye through the lens disc are discarded in the depth prepass and the G-buffer (the scene header's portal). The 1x frame behind the lens shows the world. A sample that still lands on the weapon (eye distance under 1.5 m) is darkened; one outside the frame fades out over 8 px.
- **Magnification and distortion.** The true direction is `q (1 + k r^2) / M`: `M` the magnification, `k` the optic's edge distortion (times the setting), `r` the radius over the field stop.
- **Exit pupil (scope shadow).** The ray from the eye at `q` crosses the exit-pupil plane at `e + dz q`: `e` is the eye's offset from the axis, `dz` the eye's distance past the eye relief. Light passes where that point is inside the exit pupil (radius = objective / M), softened by the eye's own 2 mm pupil. With `dz = 0` an offset eye dims the whole image; with `dz > 0` the shadow is a crescent on the side of the offset (eye right: dark right); far from the eye relief the image is a tunnel.
- **Reticle parallax.** The eye's offset at the exit pupil is `M e` at the objective. A target at depth `D` moves against the reticle by `M e (1/P - 1/D)` (true angle), `P` the optic's `parallax_free_m` (the ACOG: 100 m). The lens reads the depth from the frame (one more sample) and moves its source direction by `-M e / P + e (M - 1) / D` (the camera already sees from `e`).
- **Reticle.** Drawn in the image's angles; it aims at the zero point (the bore's point at the optic's `zero_m`). The ACOG's chevron is in the first focal plane (`focal_plane`), etched (black) and lit by its illumination (fibre and tritium on the real sight; a setting here). For a fixed-power optic the first and the second focal plane draw the same. Shapes: `chevron` (with the bullet-drop stem), `dot`, `ring_dot`.
- **Reconstruction.** Every quality reads the 1x frame with a clamped Catmull-Rom (bicubic, 16 taps): the clamp to the four nearest pixels stops ringing at a bright edge.
- **Lens history (high quality, `temporal`).** While the eye looks through a magnified optic, the raster is jittered by a sub-pixel Halton step (2, 3; 64 a cycle). Each lens pixel adds the frame's 3 x 3 samples near its source point, weighted by a Gaussian 0.3 lens pixels wide, to the last frame's history (moved by the camera's turn, clamped to the samples' range), and shows it over the bicubic sample as its weight grows. The weight cap is 32 while the view is steady (turn under 0.02 lens px and step under 0.1 mm a frame), 0.3 while it moves; a step over 5 cm or a turn over 48 lens px starts it again. The rest of the frame is drawn back at its place with the bicubic sample, so the jitter does not show there. The history is one storage buffer, 16 bytes a pixel (two RGBA16F halves, one per frame parity), made on first use; it is not an image.
- **Glass.** The coating shifts from teal to violet as the viewing angle changes. At high quality two curved reflections sample the scene at different scales. Scene depth attenuates nearby geometry. Overhead light gives a lower glint with a colour fringe. The coating stays visible over the dark crescent when the exit pupil blocks the target.
- **Marks on the glass.** The etched marks and the target share radial distortion. Off-axis distortion also stretches the image along the eye displacement. The lit marks have a soft halo. High quality adds a dimmer displaced reflection that moves with the eye. Set `coating` to zero to remove the reflections. The eye shadow and illumination remain independent.
- **Reflex dot at infinity.** A reflex sight has no zoom. The window bends the 1x view at its edge (its `distortion`) and tints it. Its dot is drawn in the direction from the eye to the optic's parallax-free point (`parallax_free_m` along the zeroed line), not at a point on the glass. At that distance its parallax is 0 for any eye position in the window.
- **Horseshoe reticle.** The `horseshoe` shape uses `size_moa` for the ring diameter. Its illuminated chevron points at the aim point. With `etched` enabled, the unlit crosshair extends to the field stop and the graduations resolve as magnification increases. The marks stay visible when illumination is off.
- **Optic data.** Each optic is one entry of the `.weapon` `optics` list. The mesh documents that carry it are listed in `docs`; the worn option's document picks the entry. Fields: `kind` (`magnified`, `reflex`, `holographic`, `iron`), `magnification`, `eye_relief` (m), `exit_pupil_mm`, `field_of_view_deg` (true field), `lens_half` (m, at the `sight_line` socket), `cut` (m, the lens body past the socket that the portal cuts), `reticle` (`shape`, `size_moa`, `color`, `illumination`, `etched`), `zero_m`, `parallax_free_m` (default 50), `focal_plane` (`first` or `second`, default `first`), `tint`, `distortion`.

## Research

Sources, read on 11 Dec 2026. CONFIRMED is what a source says. INFERENCE is ours.

**Bodycam (Reissad Studio, Unreal Engine 5).**

- CONFIRMED: v0.8 "Locked & Loaded" (September 2026) "Added Picture-in-Picture magnified optics", a "New glass shader with self-shadowing, colour tinting, edge transmittance, dirt imperfections, and coated lens reflections" and a "New reticle shader with edge distortion, ghost reticle effects, and circular blur"; canted optics have their own reticles. v0.8 #1: "Improved scope capture performance". v0.9 (November 2026): a "magnified scope quality" setting, "Scope image resolution now scales with your screen resolution and with how much of the screen the scope covers", "Less jitter in scope views, and film grain no longer applied inside scopes". Source: Steam news for app 2406770, <https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/?appid=2406770&count=30&maxlength=0&format=json>.
- The [optics demonstration](https://www.youtube.com/shorts/N7QfkLzHPpc) is a visual reference for the moving shadow, coating and reticle reflection. The footage does not establish how the studio renders the scene.
- A secondary article says the studio "extended Unreal's rendering pipeline with custom shading to imitate that effect at a lower cost" and that the world outside the scope stays at 1x: <https://www.rifleconfigurator.com/articles/bodycam-game-guns>. Not confirmed by the studio.
- Not found: an official word on the exit pupil, the reticle parallax, the red dot, or the blur outside the scope. The studio's scope video is a TikTok, "Picture-in-Picture Scopes in Bodycam Game: New Optic Shader Tech" (<https://www.tiktok.com/@reissad.studio/video/7676423749381442838>); its content could not be read. The YouTube devlogs that could be found cover animation, sound and levels.

**Other techniques.**

- CONFIRMED: Insurgency: Sandstorm has both: "Normal will zoom the whole screen in, while picture-in-picture only zooms inside the scope itself", and PiP "may significantly reduce your framerate": <https://support.saber.games/hc/en/insurgency-sandstorm/articles/understanding-video-settings-11>.
- CONFIRMED: Unreal Engine 5.5 "First Person Rendering" draws the weapon with its own field of view and scale in the same pass as the world, warped before the projection, with no extra pass: <https://dev.epicgames.com/documentation/en-us/unreal-engine/first-person-rendering>. `viewmodel_pose` is the same idea done in the model matrix.
- CONFIRMED (community shader): a reflex reticle placed by the barrel's direction, not by a point on the glass, stays "at infinity": <https://godotshaders.com/shader/holographic-sight-reticle/>.
- CONFIRMED (community shader): an eye-box scope shadow from the eye's distance and the view direction: <https://godotshaders.com/shader/3d-picture-in-picture-scope-with-eyebox-reticle-scope-shadow-and-fake-parallax/>. The exit-pupil model here replaces its two smoothsteps with the pupil geometry.
- Optics: an afocal telescope maps an apparent angle to a true angle divided by the magnification; the exit pupil is the objective diameter divided by the magnification and sits at the eye relief. The Trijicon TA31 (the ACOG on the M4) is 4x32: 7.0 degree true field, 38 mm (1.5 in) eye relief, 8 mm exit pupil, a red chevron lit by fibre optic and tritium (published manufacturer data).

**Options compared** (the table is in ADR 0052): picture-in-picture (refused), the zoom of the one camera (ADR 0051; superseded: the world outside the optic was 4x too), the chosen screen-space lens on the 1x frame with an optical model, a bicubic sample and a lens history, and a higher internal resolution for the lens region (not done: a second raster of that region is a second view).

**Temporal accumulation.** No game source was found for a magnified lens that accumulates. The method is the general one of temporal anti-aliasing: a sub-pixel jitter sequence and a reprojected history clamped to the current neighbourhood. This engine has no TAA; the lens jitters the raster only while a magnified optic with the history is in use.

## Numbers (12 Dec 2026, lavapipe, 640x480)

| Check | Result |
|---|---|
| Two bars 3 m apart at 100 m, naked eye at 60 degrees, against the ACOG | 12.63 px and 50.01 px: 3.96x (gate 4.0 +- 0.1); the ACOG's edge distortion is in it |
| Two bars 6 m apart at 100 m outside the lens | 25.19 px and 25.15 px: 1.00x (gate 1.0 +- 0.02); knocked out (`scope_screen_lens`, the whole camera zooms): the bars leave the frame, FAIL |
| A slanted chart edge (10-90 percent) | naked 0.80 px; through the lens: low (bicubic) 2.57 px, high bicubic 2.55 px, high with the history after 64 steady frames 1.33 px = 1.66x naked (gate 2.0x); knocked out (`scope_lens_accumulates`): 2.58 px, FAIL |
| The same while the view turns | 0.7 lens px a frame: 3.43 px; 3.3 lens px a frame: 8.23 px (the edge number is not reliable here: the 1x frame's stair steps show 4x larger). Mean difference to the same view with no history: 2.90 and 2.12 codes |
| The scope shadow, eye 4 mm right and 15 mm past the eye relief | the left of the field 0.99 of the open lens, the right 0.00; the dark edge on three rows at the model's column (0.0 px error, gate 3 px); knocked out (`scope_exit_pupil`): right 0.99, FAIL |
| The reflex dot against its target at 50 m, eye 0 to 6 mm off in the window | at most 0.51 MOA (gate 1.0); knocked out (`reticle_at_infinity`): 257 MOA, FAIL |
| The ACOG reticle's parallax (model, true MOA at 50/100/300 m, sharp at 100 m) | eye 1 mm: 0.14/0.00/0.09; 2 mm: 0.28/0.00/0.18; 4 mm: 0.55/0.00/0.37 |
| `genos-scopes --gates` | the reticle within 0.001 MOA of the bore at the zero for all 7 optic options; the frame at 1x and the lens at 4x; calibrations CAUGHT (the whole camera zooms: CAUGHT) |
| Entering and leaving ADS | the first lens frame against the settled one: mean 0.013 codes; the first naked frame after it: 0.001 codes |
| The lens adds | 0 images, 0 image views (gate; knocked out `scope_one_view`: one image, FAIL); one history buffer of 4 915 200 bytes at 640x480 (16 bytes a pixel) at high quality |
| The display pass | 0.77 to 0.79 ms bare, 0.98 to 1.29 ms low, 1.65 to 1.81 ms high on lavapipe over three runs (a CPU: not a GPU's time). A lens pixel reads 16 taps (bicubic) at low; at high 16 + 9 (history samples) + 4 (history) + 12 (fringe) + 2 (depth) |

## Game use

```text
let optic = mechanism.optic_for(worn_document)?;          // genos-weapons
let eye = optic::ads_eye(sight_frame, sight, optic, eye_offset);
camera.view_tan = view.render_tan();                       // the 1x tangent
pose = scope::viewmodel_pose(pose, &camera, view.squeeze(camera.view_tan)); // near plane
renderer.set_scope(Some(ScopeView::build(&lens, &settings)));
```

For a telescope (`ScopeKind::Magnified`), set `true_field_deg` to zero when
the pupil and both apertures no longer overlap. Keep sending the lens pose.
The renderer then draws only the coated glass. It closes the portal and
disables jitter, the reticle and bloom from the scene behind the glass.
Reflections sample outside the eyepiece so the target cannot reappear
in a dark part of the lens. At steep viewing angles, the telescope blends
the sharp reflection into a curved gradient sampled from four points on
either side of the view. This approximates ambient light on the coating
and reduces visible reflections of the weapon itself. The samples come
from the current frame and cannot show objects behind the camera.

In the [Orcair scope footage](https://www.youtube.com/shorts/h8dtM6AvkIs),
a soft shadow crosses one edge while the centre stays clear. Use this
as a reference for partial alignment only.

The editor viewer: `viewer_view {"ads": {"sight": "primary" | "offset", "eye": [x_mm, y_mm, z_mm], "chart": metres}}`; `{"ads": null}` leaves ADS.

## Networking

- Replicated state: the aim state (aiming, and which sight: `primary` or `offset`) and the worn optic option (a slot choice). The optic data is in the `.weapon` every client has.
- Authority: the server, for the aim state and the optic choice (the aim changes the spread and the movement speed in a game).
- Prediction / rollback: the owner predicts its own aim at once; a correction moves the eye back over the animation's blend. The lens history is a client picture cache; it is not rolled back.
- Determinism: the eye, the zero direction, the reticle direction and the reticle parallax are functions of the weapon's sockets and the optic data (`optic.rs`, f64). The picture is not deterministic across GPUs.
- Headless server: no lens, no camera. A server can compute the zero direction and the sight line from the data alone (`genos-scopes --gates` runs with no GPU).

## Probes (failure modes and tunables)

| Failure mode | Probe |
|---|---|
| The image through the ACOG is not 4x | `scope_picture.rs` `the_acog_magnifies_four_times_and_the_rest_stays_at_1x` (bar centroids); `genos-scopes --picture` `magnification`; `genos-scopes --gates` `magnification` |
| The world outside the lens zooms | the same test, the bars outside the lens; knockout `scope_screen_lens` |
| No scope shadow, or not where the optics put it | `scope_picture.rs` `an_off_axis_eye_sees_the_crescent_where_the_optics_put_it`; knockout `scope_exit_pupil`; `genos-scopes --picture` `scope shadow`; `--gates` `exit_pupil` (the model) |
| The magnified image is blurry when steady | `scope_picture.rs` `a_steady_view_through_the_lens_is_sharp_after_accumulation`; knockout `scope_lens_accumulates`; `genos-scopes --picture` `sharpness` (low, bicubic, steady, turning) |
| A trail or a ghost while the view turns | `genos-scopes --picture` `sharpness`: the turning frames against the same view with no history (codes) |
| The reflex dot moves on the target with the eye | `scope_picture.rs` `the_reflex_dot_stays_on_the_target_when_the_eye_moves`; knockout `reticle_at_infinity`; `genos-scopes --gates` `parallax` |
| The ACOG reticle's parallax | `genos-scopes --gates` `parallax_probe` (the model's table) |
| A second camera or a render image for the lens | `scope_picture.rs` `the_lens_makes_no_render_image` (images and views counted; the device bytes are the history only); knockout `scope_one_view`; `genos-scopes --gates` `no_pip` |
| The reticle is not on the bore's point at the zero | `genos-scopes --gates` `zero` |
| Entering or leaving ADS smears the picture | `scope_picture.rs` `entering_and_leaving_ads_leave_no_trace` |
| Light from the chart leaks through a closed telescope | `scope_picture.rs` compares peak luma under the sight with the field open and closed and writes `closed_glass.ppm`. |
| The coating, reticle halo or internal reflection disappears | `genos-scopes --picture` reports the mean luma change with coating at 4 mm right and 15 mm back and the peak above the chevron. Compare `bare_glass.ppm` with `coated_glass.ppm` and `unlit_marks.ppm` with `lit_marks.ppm`. |
| The Play lens stays blurry or persists after closing | `cargo test -p genos-editor --lib project_scope_follows -- --ignored` checks the active projection after drawing the centred, displaced and hidden scope. |
| The cost of the lens | `scope_picture.rs` `the_lens_pass_time_is_measured`; `genos-scopes --picture` `lens cost` (bare, low, high) |
| What the renderer draws now | MCP `get_scope_settings` `view` (magnification, tangents, the lens and reticle place, `lens_history`); the editor prints one `ads ...` line per aim |

Tunables: `ScopeSettings` on `Scene` (`enabled`, `quality`, `temporal`, `parallax`, `distortion`, `fringe`, `exit_pupil`, `reticle_brightness`, `periphery`, `dirt`, `coating`): MCP `get_scope_settings` / `set_scope_settings`, the debug menu's Scope fold (`scope_*` knobs: the editor's Features tab, the lighting menu's Output tab), and `genos-editor --scope KEY=VALUE` at launch (no environment mirror). And the optic data in the `.weapon`.

## Limits

- Reflections approximate light bouncing between glass elements with samples from the visible frame. Light sources behind the camera cannot appear in these samples.
- With the screen lens, detail finer than one 1x pixel is not in the frame, so it is not in the lens: a target one pixel wide at 1x is four lens pixels, not four times the detail. The history only resolves the sub-pixel place of edges.
- While the view turns, the history is short (cap 0.3): the image is near the bicubic one, and the 1x frame's stair steps show 4x larger.
- The weapon's own surfaces in front of the lens are darkened, not removed: the renderer keeps no frame without the weapon.
- While the history is on, the whole raster is jittered by up to half a pixel; the frame outside the lens is drawn back with a bicubic sample (about 1.5 px edges on half of the frames, against 0.8 px).
- No lens with `legacy_bytes` (no display pass).
- The reticle is a shape, not a texture. The holographic sight's ring is drawn as a reflex reticle (no hologram speckle).
- The optic data is in the `.weapon`, not in the optic's own document; a second weapon with the same optic repeats it.

## Decisions

- [ADR 0052](../adr/0052-scopes-are-a-screen-space-lens.md): a screen-space lens on the one 1x frame, with an optical model, a bicubic sample and a lens history. Supersedes ADR 0051.
- [ADR 0051](../adr/0051-scopes-zoom-the-one-camera.md): the one camera zoomed (superseded; its portal and reflex dot stay).
