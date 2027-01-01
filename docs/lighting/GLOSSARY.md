# Lighting glossary (genos-engine)

Status: authoritative (see AGENTS.md, Lighting terminology). Audited 2026-10-14.
Purpose: high-level communication and quick comparison of external techniques. One term, one meaning.
Entry format: plain definition (one or two lines), **Role**, **Literature** (equivalents), **More detail**.
Links are relative to this file. GIBS.md is [research/GIBS.md](research/GIBS.md).
Names in *italics* are current names with a proposed rename in [RENAMES.md](RENAMES.md).

**Roles (fixed set):** STORE storage/representation · SCHED update/scheduling · SAMPLE sampling · TEMPORAL temporal blend · DENOISE spatial filter/denoise · VIS visibility/leak · LIGHTS light selection · OUT output/compose · TOOL settings/tooling.
Literature columns: GIBS (EA SEED 2021 surfels), DDGI (Majercik 2019 probes), Lumen (UE5 surface cache + screen probes + WRC), ReSTIR (Bitterli 2020), MSME (Barré-Brisebois, RTG ch. 25). "—" means there is no equivalent.

---
## Glossary

### Frame and output
**Direct light**: light that reaches a pixel straight from a lamp or the sun. An exact shadow ray aims at one point on the lamp disc or the sun disc. The running mean of those samples is the penumbra.
Role: OUT · Literature: GIBS direct + shadow rays; Lumen direct lighting; DDGI —
More detail: [`crates/render/shaders/lighting_direct.comp`](../../crates/render/shaders/lighting_direct.comp), `DirectSettings` in [`crates/scene/src/lighting.rs`](../../crates/scene/src/lighting.rs)

**Spotlight** limits a point lamp to a cone with a world-space axis and a finite range.
Role: LIGHTS · Literature: spot light
More detail: [Moving spotlights](../systems/lighting/README.md#moving-spotlights)

**Projector** casts a soft cone onto visible opaque surfaces. Its origin and direction can change each frame.
Role: LIGHTS · Literature: spotlight, projected light
More detail: [Moving projectors](../systems/lighting/README.md#moving-projectors)

**Direct light at startup** (`startup_direct`) uses scene shadow rays while the first cone field builds and uploads. It ends on the frame the field becomes available.
Role: OUT · Literature: direct illumination with shadow rays and systematic sampling by contribution
More detail: [First presented frame](../systems/lighting/experiments/START-first-frame.md)

**Direct specular**: pixel direct light shaded with Appendix B `fresnel_mix` (diffuse `base × (1 − metallic) / π` scaled by `1 − F`, plus GGX `D · V · F`). `direct_specular` defaults off (Lambert on irradiance) until the 4070 cost check. Indirect light stays Lambert. The old path's key: cone mode has no direct pass, and draws a metal's lobe with the specular cone.
Role: OUT · Literature: glTF 2.0 Appendix B; Filament `V_SmithGGXCorrelated` · More detail: [ADR 0025](../adr/0025-pbr-brdf-cpu-reference.md), [`pbr_brdf.glsl`](../../crates/render/shaders/pbr_brdf.glsl)

**Sun clock**: the scene-layer model that places the sun from the time of day, a latitude (degrees north) and a day of the year. It sets the sun light's azimuth and elevation in the editor and never touches the lighting passes. Ambient and sky read `lighting.time_of_day` only. A hand-set azimuth or elevation detaches the sun until the time is set again.
Role: TOOL · Literature: — · More detail: [`crates/scene/src/sun.rs`](../../crates/scene/src/sun.rs), [../systems/editor/README.md](../systems/editor/README.md)

**Brightness** (`brightness`) multiplies each light’s opening linear RGB by a gain from 0 to 4 during an editor preview. Inspect and the standalone preview open a black light at gain 0 with a neutral white reference.
Role: TOOL · Literature: linear intensity gain · More detail: [Contextual tools](../systems/editor/agent-inspection.md#contextual-tools)

**Warmth** (`warmth`) multiplies red by `0.5 + warmth` and blue by `1.5 − warmth` during an editor preview. Green stays constant. The neutral value is 0.5. In Inspect, White mode applies this balance to a neutral reference. RGB mode offers the color picker.
Role: TOOL · Literature: RGB channel balance · More detail: [Contextual tools](../systems/editor/agent-inspection.md#contextual-tools)

**GI (indirect light)**: light that arrives after one or more bounces. `gi.enabled=false` skips every GI pass.
Role: OUT · Literature: all of them · More detail: [../systems/gi-design.md](../systems/gi-design.md)

**Bounce count**: how many bounces GI carries: 0, 1, 2 or unlimited (the cache feeds itself).
Role: TOOL · Literature: GIBS "infinite bounce via cache"; DDGI recursive probes; Lumen multi-bounce via surface cache · More detail: `BounceSettings`; [GIBS.md §1.11](research/GIBS.md)

**Compose**: the pass that adds direct, indirect, sky and emissive into the final pixel. With *compose reuse* on, it skips pixels whose inputs did not change.
Role: OUT · Literature: GIBS "apply surfels to pixels"; Lumen composite; compose reuse —
More detail: [`lighting_compose.comp`](../../crates/render/shaders/lighting_compose.comp), [`lighting_sun_compose.comp`](../../crates/render/shaders/lighting_sun_compose.comp); [GIBS.md §1.9](research/GIBS.md)

**Sky light**: what a GI ray reads when it misses all geometry.
Role: SAMPLE · Literature: GIBS sky on miss (§1.11); DDGI/Lumen same · More detail: `--no-sky`

**Sun**: the one directional light. It is always traced, never lamp-picked. Its exact shadow is the sun disc.
Role: LIGHTS · Literature: GIBS treats it as a shadow-ray light · More detail: `--lighting-sun`

**Ambient fill**: a flat light used only when GI is off (constant/hemisphere/day/curve). It is not GI.
Role: OUT · Literature: — (classic ambient term) · More detail: `AmbientMode`

**Ambient specular** (`ambient_specular`, off in every preset; needs `direct_specular`): the metal share of a pixel's light from the ambient fill, read along its mirror direction (the hemisphere's sky colour above the horizon, its ground colour below, the blend wider as roughness grows) and weighted by the split-sum environment term. A dielectric keeps its Lambert fill. The mesh viewer turns it on so a metal shows its surroundings.
Role: OUT · Literature: the split-sum environment term (Karis, SIGGRAPH 2013) in its analytic fit (Karis 2014); a two-colour hemisphere stands in for a prefiltered environment map · More detail: [toggles](../systems/lighting/toggles.md); `lighting_direct.comp` `ambient_specular`

**Emissive**: a surface that gives off light. GI rays see it like any other lit surface.
Role: OUT · Literature: Lumen emissive via surface cache · More detail: [../systems/gi-design.md#emissive-surfaces](../systems/gi-design.md#emissive-surfaces); [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md)

### Display (accepted, ADR 0015)

**Scene-referred image**: Rec.709 linear radiance compose writes, before exposure, bloom, and the display transform. A value above 1 is in range.
Role: OUT · Literature: scene-referred colour (ACES, Frostbite) · More detail: [../systems/hdr-output-design.md](../systems/hdr-output-design.md)

**Exposure**: the scale from scene-referred radiance to the sensor, `1 / (1.2 × 2^EV100)`.
Role: OUT · Literature: Frostbite / Filament saturation exposure · More detail: [hdr-output design](../systems/hdr-output-design.md)

**EV100**: exposure value at ISO 100. A meter uses `log2(L × 100 / 12.5)`. A camera uses `log2(N² / t × 100 / S)`.
Role: TOOL · Literature: ISO 2720 reflected-light meter, K = 12.5 · More detail: [hdr-output design](../systems/hdr-output-design.md)

**Auto-exposure**: the EV100 taken from a log-luminance histogram after the tails are clipped.
Role: OUT · Literature: Reinhard log-average, with a histogram instead of one mean · More detail: [hdr-output design](../systems/hdr-output-design.md)

**Compensation**: stops added to exposure. Positive one stop multiplies exposure by two.
Role: TOOL · Literature: camera EV compensation · More detail: `HdrSettings.compensation`

**Look**: the HDR settings a scene file stores: exposure mode, EV100, compensation, the camera triple, the two adaptation times, the display transform, bloom, and the look transition. The swapchain output is the machine's and is not part of it.
Role: TOOL · Literature: a grade or post-process profile · More detail: [hdr-output design](../systems/hdr-output-design.md)

**Look transition**: the seconds a change of EV100, compensation, or bloom intensity takes to reach the picture. `0` applies the change on the next frame. Not the adaptation time, which follows the meter.
Role: TOOL · Literature: post-process volume blend time · More detail: `HdrSettings.transition`; `step_look` in [`hdr_output.rs`](../../crates/render/src/hdr_output.rs)

**Display transform**: the map from exposed linear colour to the code the swapchain stores. AgX is the default.
Role: OUT · Literature: AgX; ACES output transform · More detail: [hdr-output design](../systems/hdr-output-design.md)

**AgX**: Sobotka's image formation, the Eary Chow generator. Inset, a log sigmoid from −10 to +6.5, a 40% hue mix, then outset. The default display transform.
Role: OUT · Literature: Sobotka; Blender AgX (Eary Chow) · More detail: [hdr-output design](../systems/hdr-output-design.md)

**ACES**: the Academy output transform, kept as an alternate display transform.
Role: OUT · Literature: Academy ACES 2.0 · More detail: [hdr-output design](../systems/hdr-output-design.md)

**Legacy shoulder**: the display curve in the tree today. At or below 0.64 it is the identity. Above that it is a shoulder. The `legacy` display mode.
Role: OUT · Literature: — · More detail: `tone_channel` in [`lighting_compose.comp`](../../crates/render/shaders/lighting_compose.comp); `linear_from_display` in [`trace.rs`](../../crates/render/src/trace.rs)

**Bloom**: scene-referred scatter added before exposure. The kernel is the dual-filter pyramid. The shipped pass adds `bloom_intensity` times that pyramid.
Role: OUT · Literature: Jimenez, SIGGRAPH 2014 · More detail: [hdr-output design](../systems/hdr-output-design.md). [ADR 0028](../adr/0028-bloom.md) proposes an energy-conserving mix and is not the shipped pass.

**Bloom scatter**: the fraction of a pixel the proposed blur replaces. `0` leaves the scene image. `1` replaces it with the blur. The sum of the image stays the sum of the scene when the blur preserves that sum. Not `bloom_intensity`.
Role: TOOL · Literature: a normalization of Jimenez's additive intensity · More detail: [ADR 0028](../adr/0028-bloom.md)

**HDR10**: a 10-bit BT.2100 swapchain image encoded with the PQ curve. Graphics white is 203 nits. The sigmoid top maps to 1000 nits when the surface reports no peak. The Linux/Wayland preference.
Role: OUT · Literature: SMPTE ST 2084; `VK_COLOR_SPACE_HDR10_ST2084_EXT` · More detail: [hdr-output design](../systems/hdr-output-design.md)

**scRGB**: a linear extended-sRGB swapchain image. Code 1.0 is 80 nits. Graphics white is 203 nits, code 2.54. The Windows preference.
Role: OUT · Literature: IEC 61966-2-2; `VK_COLOR_SPACE_EXTENDED_SRGB_LINEAR_EXT` · More detail: [hdr-output design](../systems/hdr-output-design.md)

**SDR output**: an 8-bit UNORM swapchain image in the sRGB nonlinear color space. Used when HDR is not selected.
Role: OUT · Literature: `VK_COLOR_SPACE_SRGB_NONLINEAR_KHR` · More detail: `create_targets` in [`gpu.rs`](../../crates/render/src/gpu.rs)

### Surface light cache
**Surface light cache** (*world cache*, *SC*): a hash table of small world-space surface patches that store the light arriving there. Every bounce after the first reads it. It stands in for Lumen's card cache, which is not built yet.
Role: STORE · Literature: **GIBS surfel cache (closest)**; Lumen surface cache (cards, not built); DDGI probe volume (different representation) · More detail: header of [`crates/render/shaders/lighting_cache.glsl`](../../crates/render/shaders/lighting_cache.glsl); [GIBS.md §1.1–1.4](research/GIBS.md)

**Cache entry** (today also called patch, slot, texel or cell): one patch of the cache. It is a world-grid cell on one of six axes, and it holds a position, a normal, irradiance and a relight count.
Role: STORE · Literature: GIBS surfel; Lumen card texel; DDGI probe (loosely) · More detail: [`lighting_cache.glsl`](../../crates/render/shaders/lighting_cache.glsl) bindings 9–10

**Slot**: the storage index of an entry. Do not use it for the entry itself.
Role: STORE · Literature: GIBS free-stack index (§1.4)

**Cache cell size**: the world size of an entry: 25 cm near the eye, doubling with distance.
Role: STORE · Literature: GIBS screen-relative surfel size (§1.6); Lumen card resolution · More detail: `world_cell`

**Stale frames**: once a cache entry has gone this many frames without an update, it is treated as stale.
Role: SCHED · Literature: — · More detail: `world_stale`

**Page**: an 8×8 block of entries scheduled and denoised together.
Role: STORE · Literature: Lumen atlas page · More detail: experiments S72J, S72K

**Young / mature entry**: a young entry has been relit fewer than `LIGHTING_CACHE_MATURE` times and goes first. Mature entries are relit in turn.
Role: SCHED · Literature: GIBS newly spawned vs converged surfels

**Dormant entry**: a converged entry whose new samples agree with its mean. It is relit only rarely.
Role: SCHED · Literature: GIBS dormant surfels (§1.12) · More detail: [`lighting_cache.glsl`](../../crates/render/shaders/lighting_cache.glsl) ~L933

**Cache round**: one scheduling step that relights a batch of entries.
Role: SCHED · Literature: GIBS per-frame ray budget (§1.12); Lumen card update budget

**Cache ray**: a ray traced from an entry to relight it. It is not a screen-probe ray.
Role: SAMPLE · Literature: GIBS surfel rays; DDGI probe rays

**Compact**: rebuilds the live-entry list each round and frees entries nobody has read.
Role: SCHED · Literature: GIBS recycling heuristic (§1.4) · More detail: [`lighting_compact.comp`](../../crates/render/shaders/lighting_compact.comp)

**Trickle**: an occasional relight of a matched cell whose change is under the trickle threshold. It is one 16-ray entry on the main list when that cell is due. A cell that has not matched is not on this tier.
Role: SCHED · Literature: GIBS variance-driven ray count (§1.12, partial) · More detail: S65A in [`lighting_compact.comp`](../../crates/render/shaders/lighting_compact.comp); S78H

**Pre-fill**: gives a newly seen entry a usable value on the frame it appears (coarse-to-fine), so the picture never shows missing light. Required by rule.
Role: SCHED · Literature: — (GIBS shows holes and fills them by spawning; Lumen falls back to WRC) · More detail: experiments S72D, S73A

**Unfilled**: a pixel or entry with no light value yet. These are logged to `./genos-debug/unfilled/`.
Role: TOOL · Literature: —

**Object-local entry**: an entry stored in a moving object's local space, so its light moves with the object.
Role: STORE · Literature: GIBS transform/bone-attached surfel (§1.5); Lumen moving cards · More detail: `GENOS_LIGHTING_SC_LOCAL`; branch gibs-mover-attach-msme

**Mover table** (removed): was an open-address table mapping object id to a mover record in the abandoned fixed-size surface-cache mover pool.

**World radiance cache (WRC)**: a coarse world-space cache of incoming light, used for far rays and as a fallback.
Role: STORE · Literature: Lumen WRC; DDGI volume; GIBS — (GIBS uses its grid for lookup only) · More detail: [../systems/gi-design.md#world-probes-radiance-cache](../systems/gi-design.md#world-probes-radiance-cache)

**Sparse cascade**: the bounce field. Level 0 is a set of world-grid voxels rebuilt each frame from the G-buffer; every voxel traces its own short rays `[ε, 8s]` each frame and keeps a four-slot ring of fixed directions. Upper levels are world cells around the camera: each doubles the spacing, traces `[4S, 8S]`, and stores 16 direction bins that already include its own parent beyond. A miss reads the parent's bins, so the levels merge every frame. GI v1's radiance cascades stay removed.
Role: STORE · Literature: Freeman, Sannikov and Pitt-Francis, arXiv 2607.20384; Osborne and Sannikov, arXiv 2408.14425 · More detail: [per-frame-cascades.md](../systems/lighting/per-frame-cascades.md)

**Footprint level** (`lighting_cascade_lod`): a pixel's continuous level-0 grid level, `log2(want / (1/8 m))`, where `want` grows with distance and grazing angle. Insert claims the two levels around it and the picture blends them by its fraction.
Role: STORE · Literature: texture mip level with trilinear filtering; Lumen screen-probe placement by footprint · More detail: [per-frame-cascades.md](../systems/lighting/per-frame-cascades.md) Sizes

**Voxel seat** (`lighting_cascade_seat`): the point a level-0 voxel's rays start from, and its normal. Every pixel of the cell offers itself, and the pixel nearest the cell centre owns the voxel, so a still view seats it the same way every frame. The seat is the cell centre moved along the axis onto the owner's surface when the picture shows that surface there. Otherwise it is the owner pixel's own point.
Role: STORE · Literature: surfel placement on the visible surface (GIBS); DDGI probe relocation out of geometry · More detail: [sparse cascade](../systems/lighting/sparse-radiance-cascades.md) Voxel seat

**Lamp cone** (`lighting_cascade_cone`): extra rays a level-0 voxel (4) and an upper cell (8) aim at a cone around the strongest point lamp within 16 m, wide enough to hold 1.5 m around it. Uniform rays inside the cone carry no weight, and each ray is weighted by the solid angle it stands for, so the sum is the same integral.
Role: RAYS · Literature: stratified sampling with a guided stratum; next-event estimation of a known bright region · More detail: [sparse cascade](../systems/lighting/sparse-radiance-cascades.md) Lamp cone

**Lamp share** (`lighting_cascade_lamp_share`): the share of an upper cell's irradiance that is lamp light leaving the surfaces its rays hit, a running mean over refreshes. A cell the scene changed under takes the fast rate by this share and the **drift rate** (`CASCADE_UPPER_DRIFT_RATE`, one eighth of a refresh) otherwise.
Role: STORE · Literature: change-adaptive temporal hysteresis (DDGI's per-probe hysteresis; Lumen's lighting-update speed), split by first-bounce share · More detail: [sparse cascade](../systems/lighting/sparse-radiance-cascades.md) lamp share

**Cone-traced cascades** (`cone_cascades`): the lighting path on High, Medium and Low. Probes merge radiance from successive distance intervals. In the shipping path, point lamps supply direct light through **lamp steering** and **lamp maps**. The resulting light feeds the voxel field for bounce.
Role: OUT · Literature: radiance cascades (Sannikov) traced with voxel cone tracing (Crassin et al. 2011) · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 17

**Voxel layer** (cone-traced cascades, cascade 0): a probe on each field voxel that a visible pixel's surface is filed in, at the level whose voxel is about `cone_cascades.probe_px` pixels wide at the pixel's distance from the eye, and on each voxel with a field surface among the eight a pixel's shade reads. Each cascade above holds its children's parents and, at cascade 1, the eight its merge reads. So a pixel's and a probe's reads are there whatever else is on screen. A probe the field has no seat for (a pixel on something the field does not hold) is read only by its own pixels. A voxel whose surfaces face several ways (both sides of a curtain) has a probe for each side the pixels see, seated on that side's own surface. The pixels choose which voxels have probes; they never place them. The tables are sized from the layer's cap (`cone_gpu.rs`, `cone_layout`).
Role: STORE · Literature: the probes traced as geometry in Sannikov's ExileCon 2026 talk; a clipmap's snapped levels · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 18

**Field seat** (cone-traced cascades): where a voxel-layer probe sits. Each side (axis way) of a voxel's surface has its own: along the way's axis, the front of that way's surface in the voxel (the surface point furthest the way it faces), lifted 4.7 cm further; across it, the middle of that way's points at a fine level and the voxel's mean surface point at a coarse one. At the front, none of that surface is before the probe: on the mean plane of a pleated curtain it sat inside the pleats. Stored per voxel when the field is built, so it is the same in every view. Not the old path's **Voxel seat**, which follows the pixels.
Role: STORE · Literature: surfel placement from the scene, not the screen (GIBS); DDGI probe relocation · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 18

**Lamp hash** (earlier cone-traced cascades experiment): a table keyed by field level and voxel for the area, light and indices of point lamps in that voxel. **Lamp presence** marks neighbouring entries used for trilinear reads. The shipping renderer allocates space for this hash but skips its population pass.
Role: STORE · Literature: a per-frame light grid (clustered lighting's light lists), here per voxel and summed · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 18

**Voxel field** (prototype, `debug/single-frame-cascade`): a sparse hierarchy of world voxels, 6.25 cm to 8 m. A voxel holds, for each of the six axis directions, the surface area that faces that way and the light that area sends out, and a lamp's disc area and light. It is what a cone march reads in place of the scene. In the renderer (`crates/render/src/cone_field.rs`), built off the frame thread when cone-traced cascades are on, as sparse 8x8x8 bricks, its fine levels in **Field clip volumes** about the eye; the renderer finds point lamps through **lamp steering**.
Role: STORE · Literature: voxel cone tracing's anisotropic voxels (Crassin et al. 2011); the probes traced as geometry in Sannikov's ExileCon 2026 talk · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md)

**Brick table** (cone-traced cascades) maps a voxel field level and brick coordinates to a fine brick index or coarse atlas slot. A paged level groups 8 × 8 × 8 bricks and stores detailed entries only for occupied groups.
Role: STORE · Literature: two-level page table for a sparse voxel grid · More detail: [16 km lookup experiment](../systems/lighting/experiments/BRICK-lookup.md)

**Field clip volume** (cone-traced cascades): the box about the eye in which the voxel field keeps a fine level: 128 of its voxels across (8 m at 6.25 cm, 16 m at 12.5 cm, 32 m at 25 cm); the levels from 50 cm up hold the whole scene. Past a level's volume the next coarser level stands in, for the march, the visibility test and the probe level. The volumes are built again about the eye on a thread when it moves 2 m, and the new field fills beside the one in use before it takes its place. A world's first field holds the whole levels alone, so cone mode lights in a quarter of a second. Not the world cache's **Clipmap**. A new field's volumes are centred where the eye will be while it is in use (its velocity over one and a half builds), not where it was when the build began.
Role: STORE · Literature: a clipmap (Tanner et al. 1998), as voxel cone tracing's clip volumes (Crassin et al. 2011; McLaren's cascaded voxel cone tracing, 2015) · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 18

**World layer** (cone-traced cascades) supplies indirect light from faces where visible pixels place no probe, including faces outside the view. It traces two cascades with 1, 2, 4 and 8 m cells. The [outer contribution](../systems/lighting/experiments/RANGE-renderer.md) fades between 88 and 120 m along the most distant axis. Normally one eighth of the blocks update per frame. A light or sky edit requests four full updates. Pixels still read their screen probes.
Role: GATHER · Literature: world-space radiance probes (DDGI's grid, Lumen's world probes), here only where the screen has none · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 18

**Terrain bounce** (cone-traced cascades) is diffuse light that nearby terrain reflects into the voxel field. Its colour follows the sampled ground material and the light that reaches it.
Role: GATHER · Literature: diffuse interreflection, voxel cone tracing · More detail: [terrain bounce](../systems/lighting/README.md#terrain-bounce)

**Landscape cache** (cone-traced cascades) stores distant surface samples and paths for terrain bounce. The budget in MiB excludes the local field.
Role: STORE · Literature: world-space surface caching, light transport paths · More detail: [terrain bounce](../systems/lighting/README.md#terrain-bounce)

**Sun share** (cone-traced cascades): the share of the sun a field voxel face sees, marched toward the sun through the field as a thin ray (fine planes inside the clip volumes, each coarse face's plane crossed inside its cell past them) and kept per face. It depends on the field and the sun's direction alone: every face is marched when a field becomes resident, and an eighth of the faces a frame for eight frames after a sun turns. A face sends its albedo times the sun times its share as bounce; a pixel reads the share of the faces around it, and a pixel whose faces see part of the sun marches its own ray through the field for a crisp edge, in the **sun pass**.
Role: SHADOW · Literature: voxel sun visibility (option B of the plan), a shadow volume in a voxel field · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 18

**Landscape ray query** tests the current sun or lamp ray against shared triangle meshes and their instances on capable Vulkan devices. It stores geometry only.
Role: SHADOW · Literature: Lumen hardware ray tracing for visibility · More detail: [Landscape ray queries](../systems/lighting/experiments/landscape-ray-queries.md)

**Cone horizon** (cone-traced cascades): the plane of the surface a cone, a sun ray or a visibility test starts from (its start point and its way). A coarse voxel whose mean surface point is not in front of that plane, and is within two voxels of the start, gives the cone no cover: a coarse voxel is read by the area that faces the cone wherever in the voxel that area is, so without the horizon a probe on a pleated or two-sided surface was covered by the cloth it stood on. The fine levels need none: their crossing test tells in front from behind.
Role: VIS · Literature: horizon clamping of cone and ray starts (the self-occlusion bias of voxel cone tracing, Crassin et al. 2011; normal-offset shadow bias) · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 19

**Gather grid** (cone-traced cascades, `cone_cascades.shade_scale`) samples the probe light once per square of 1, 2 or 4 pixels. High uses 4 on large landscape views and normally uses 2 elsewhere. Resolve combines samples on the same surface. Fill gathers again at unmatched pixels. Albedo, the sun and direct beam lighting stay at native resolution.
Role: OUT · Literature: joint bilateral upsampling · More detail: [Gather and fill](../systems/lighting/experiments/native-shading.md)

**Irradiance gradient** measures how the luminance of the gathered light changes as the shading normal turns. The renderer uses that slope to light fine normal-map details between grid samples.
Role: GATHER · Literature: directional irradiance gradients · More detail: [Normal response](../systems/lighting/experiments/native-shading.md#normal-response)

**Lamp steering** (cone-traced cascades): cascade-0 probes build their **lamp targets** from point lamps in reach each frame. A mapped lamp supplies visibility from its lamp map. For an unmapped lamp the probe traces one ray and pixels blend the resulting shares. A pixel applies its own normal and distance to the lamp.
Role: LIGHTS · Literature: next-event estimation at probes (DDGI's direct light into probes); lightcuts' clustering of far lights by direction · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) sections 20–21

**Point emitter** (distant lamp experiment): a point lamp whose energy enters the angular bin and distance interval containing its centre during the cone march. The direct term retains the complementary share during the transition.
Role: LIGHTS · Literature: point light source, angular discretisation of incident radiance · More detail: [distant lamp experiment](../systems/lighting/experiments/HYBRID-distant-lamps.md)

**Lamp map** (cone-traced cascades, `cone_cascades.lamp_map_tiles`): for each point lamp, how far its light goes in each direction before it meets the scene (the old path's GPU tracer: the analytic shapes and the mesh distance fields), kept as an octahedral square at five sizes (32 to 512 cells a side) in tiles of 8 by 8 cells. A cell looking at one surface holds its plane or depth range. A cell looking at two holds the near surface's furthest distance and the far surface's nearest and furthest distances. Where one box or cylinder accounts for all the near hits at an edge, the pixel filters its projected outline. This keeps [box corners](../systems/lighting/experiments/ROOM-shadow-corners.md) smooth and cylinder ends round. At [floor contacts and crossings](../systems/lighting/experiments/ROOM-shadow-contacts.md) the cell can keep up to two shape indices so either shadow can block the lamp. Other silhouettes use a fitted **edge line** or the share of rays the near surface stopped. The lamp's penumbra grows with distance past the blocker up to half a cell. A pixel reads the map at the level whose cell is a pixel wide there and no finer than 6.25 cm. It can borrow an edge from a neighbour without borrowing its [far depth](../systems/lighting/experiments/ROOM-shadow-lines.md). A cascade-0 probe **asks** for the tiles about its place in each lamp's map; a tile asked for and not current is traced (64 cells of 21 samples sharing 81 corner rays per tile, plus a 40-ray border for analytic shapes and extra rays in a cell that holds an edge; `cone_cascades.moving_rays` while its lamp is on the move, 21 on High and 13 on Medium and 5 on Low, then again in full when it is fewer than 21). During a drag the new edge is usable immediately. Newly requested edges of a stationary lamp fade in over 150 ms. A still lamp's tiles are traced once; a change of colour or strength traces nothing. `cone_stats` reports `map_tiles_asked` and `map_tiles_traced`, a level.
Role: LIGHTS · Literature: cached shadow maps; virtual shadow maps (tiles traced on the screen's demand); octahedral shadow maps · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 21

**Moving occluder** (cone-traced cascades) is a rigid box or cylinder that casts a filtered sun shadow and attenuates nearby diffuse light using its current pose.
Role: VIS · Literature: analytic soft shadows and ambient occlusion proxies · More detail: [moving occluders](../systems/lighting/README.md#moving-occluders)

**Contact shadow** (cone-traced cascades) uses the mesh distance field along a short segment from a front face toward a mapped lamp. It resolves nearby folds and catches narrow ledges the lamp map misses.
Role: LIGHTS · Literature: distance field shadows, contact shadows · More detail: [Sponza ledge](../systems/lighting/experiments/STEADY-lighting.md#a-small-shadow-changed-sides-each-frame), [curtain folds](../systems/lighting/experiments/FOLDS-shadows.md) and [arch and ceiling](../systems/lighting/experiments/CONTACT-shadows.md)

**Lamp-map budget** (cone-traced cascades): the most tiles a frame traces past each lamp's coarsest level (`cone_cascades.lamp_map_tiles`). The coarsest level of every tile asked for is always traced, so a moving lamp's shadow is in place that frame. Of lamps on the move, a finer level is traced whole when the tiles asked for through that level fit the budget, and not at all when they do not, so all moving shadows soften together. A lamp that gives a small share of the light at a place asks for a coarser level there. A finer tile is blended in over 0.15 s once it is kept current. A tile whose centre is within `cone_cascades.moving_near` metres of the eye (8 by default, 0 for none) is traced whatever the budget says, so the shadow near the camera stays sharp while the far ones soften.
Role: SCHEDULE · Literature: virtual shadow map page budgets; dynamic resolution · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 21

**Kept cones** (cone-traced cascades): a probe that stands where it stood last frame traces its cones one frame in a period of two to four (by the frame's time against the bounce's history) and keeps its own records the others; the merge is done again for every cone every frame. `cone_stats` reports `cones_kept`.
Role: TEMPORAL · Literature: amortised probe updates (DDGI's round-robin probe scheduling) · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 20

**Voxel cap** (cone-traced cascades, `CONE_MOST_OVER`): the coarsest field level a cone reads: one level over its cascade's probe spacing. A cone's level otherwise follows its width, and a wide cone of a coarse probe read voxels several probe spacings across, each holding lit and unlit surface as one light, so the same wall was brighter the coarser its probe. A cone wider than the voxels it reads samples its middle.
Role: RAYS · Literature: the maximum mip level of a voxel cone trace · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 19

**Specular cone** (cone-traced cascades, `cone_cascades.specular`) follows the mirror direction of metal and wet pixels. A narrow cone first checks the current screen for finished diffuse light. On a miss it reads lit voxel faces and takes sky light past them. Nearby glass shares these lookups. Roughness at or above 0.6 uses gathered light on opaque surfaces. The specular-only view shows the field path.
Role: OUT · Literature: the specular cone of voxel cone tracing (Crassin et al. 2011); the split-sum environment term (Karis, SIGGRAPH 2013) in its analytic fit (Karis 2014); ADR 0019's cone read of finished stored light · More detail: [local reflections](../systems/reflections-design.md#local-reflections-in-cone-mode)

**Sun pass** (cone-traced cascades, `cone_sun.comp`): the pass after the shade that marches the sun ray of each pixel on a shadow edge. The shade lists those pixels (the sun list) and leaves their sun out; the sun pass adds it. The marching pixels are a few in a hundred, so they run side by side in their own pass.
Role: SHADOW · Literature: deferred shadow rays; wavefront ray tracing's compacted ray lists (Laine, Karras and Aila 2013) · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 19

**Clear run** (cone-traced cascades): the stretch a thin ray crosses in one stride because the voxel it is in, and the 26 beside it, hold no surface at the coarsest level for which that is so (the coarse levels' occupancy). No plane is there to cross, so the ray's cover is unchanged.
Role: RAYS · Literature: empty-space skipping; hierarchical DDA through an occupancy pyramid · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 19

**Block mask** (cone-traced cascades): for each fine brick of the voxel field, a bit a voxel that is set when any of the eight voxels from that one to the next on each axis holds a record. The crossing test reads such a block about each end of a step; one bit says a block is empty.
Role: STORE · Literature: a dilated occupancy bitmask · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 19

**Cone visibility** (cone-traced cascades) records which coarse voxel faces an analytic solid hides from a cone. A matching cone can reuse those decisions when the lamp moves. It reads the current light from the field.
Role: VIS · Literature: visibility caching, segment occlusion · More detail: [Wall visibility in the renderer](../systems/lighting/experiments/WALL-renderer.md)

**Pass floor** (cone-traced cascades) sets a minimum visibility weight of one thousandth. This keeps a fold of cloth lit when the mesh distance field blocks every path. Each probe hidden by an analytic solid still supplies direct lamp candidates. It contributes no bounce during the cascade merge or pixel gather. See the [closed wall test](../systems/lighting/experiments/MOTION-lighting.md).
Role: VIS · Literature: the minimum probe weight of DDGI's visibility-weighted interpolation (Majercik et al. 2019) · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 19

**Cone march** (prototype, `shaders/cone.comp`): one cone from a visible point through the voxel field in place of a ray against the scene. Its width in each cascade's interval is that cascade's direction spacing, it steps one voxel at a time at the level as wide as the cone, and each interval deposits its light and the share that passes through into its cascade. An area counts only when the cone starts on the side it faces (the front rule). A coarse step that meets cover is walked again at 12.5 cm (refine on contact), and every fine step counts each plane once where the axis crosses it, inside the box of that plane's points (plane crossing). In the renderer as `shaders/cone_trace.comp` when cone-traced cascades are on.
Role: RAYS · Literature: voxel cone tracing (Crassin et al. 2011); ray splitting in Freeman, Sannikov and Pitt-Francis, arXiv 2607.20384 · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md)

**Direction moment** (prototype, `--bin-cosine mean`): for each cascade direction, the sum of each deposit's luma times its direction, merged as the cone is. The shade weighs the direction's light by the cosine of that mean direction, blended toward the direction centre's cosine as the light spreads out, so a bright patch in a small part of a direction lands where it is. Not in the renderer.
Role: STORE · Literature: a first moment per bin, as in the dominant-direction terms of directional lightmaps and SG/SH-L1 irradiance; a departure from Freeman, Sannikov and Pitt-Francis, arXiv 2607.20384, section 4 · More detail: [prototype README](../../debug/single-frame-cascade/README.md) Phase 0

**Gather patch** (prototype, `--mode full`): a 25 cm group of surface points that face one way. It gathers its light through the voxel field with cones, and its points send out their albedo times that light over pi. A floor or ceiling point inside a solid belongs to its patch but does not place the gather point. Not in the renderer.
Role: STORE · Literature: radiosity patches (Cohen and Wallace); the surfel or surface-cache cell of a world-space GI cache · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 12

**Light transfer** (prototype, `--mode full`): for each gather patch, the share of its view each other patch fills, times that patch's albedo over pi, from 128 cones baked once while nothing moves. Each frame the patches' light is `E = D + T E`, iterated, with D the lamps' and sky's light from a few cones. Not in the renderer.
Role: STORE · Literature: the radiosity form-factor matrix, solved by Jacobi iteration; precomputed radiance transfer between surfaces · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) section 12

**Screen-space first interval** (proposal): the cascade-0 interval, the short one next to the surface, marched against the depth buffer in place of the voxel field, along the cascade's own directions. It gives contact shadows and thin casters pixel detail with no per-lamp cost, for casters on the screen only. Not in the renderer.
Role: RAYS · Literature: screen-space radiance cascades (Sannikov, Path of Exile 2); screen-space contact shadows · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) step 6

**Sun visibility** (proposal): a per-voxel value, whether the voxel sees the sun, written by a march through the voxel field toward the sun when the sun or a mover moves. Voxel light and pixels read it in place of a sun shadow ray. Not in the renderer.
Role: STORE · Literature: direct-light injection into voxels (voxel cone tracing, VXGI); a shadow volume sampled per voxel · More detail: [cone-traced cascades plan](../systems/lighting/cone-traced-cascades-plan.md) step 5

**Parent re-seat**: a level-0 voxel that finds its parent cell stored behind its own surface (claimed while a mover stood elsewhere) moves the cell onto its surface and clears it, so the next refresh shades it from the right place.
Role: STORE · Literature: GIBS surfel repositioning on moving geometry (loosely) · More detail: [per-frame-cascades.md](../systems/lighting/per-frame-cascades.md) Merge

**SH cells**: (ADR 0039 stage 2, `surface_cache.sh_cells`, on for High and Medium, off for Low) a 25 cm WRC cell also keeps colour SH-L1 (four RGB coefficients, fp16, 24 B) built from the relight rays it already traces. Cells stay keyed by the dominant axis. The screen and seed read is the eight-corner blend of those cells, evaluated at the true normal. The picture weights that cell twice and each face neighbour out to six cells once. A cell with no surviving corner shows the nearest face ring that still has a sample, and the next ring out when that one fails the leak gates. The child's share is its sets over 64, so an empty child leaves the parent in full. The pixel is black only when no ring has data. The corner weight is the trilinear weight times the facing dot. A corner with fewer than 64 sets leans on the settled corners of that blend: those count as 64 sets, and that weight fades as the corner's own sets catch up. With no settled corner, the parent is the sets-weighted stencil. The texel handover stays at four sets. Equal stored normals cancel that dot. At the cell's axis the tilt is that cell's mean. A corner is left out when it is missing, empty, stale, faces away, or sits more than half a cell off the query plane, and a left-out corner does not darken the blend. An axis-aligned ray hit still tilts the one owning cell. The read does not allocate. An empty slant keeps the probes. The six axis copies, the seam between those keys, and the same-facing leak inside half a cell are designed in [adr-0039-cell-gaps.md](../systems/lighting/adr-0039-cell-gaps.md) and are not built.
Role: STORE · Literature: Lumen WRC (SH per probe); DDGI irradiance (octahedral, not SH) · More detail: ADR 0039 (PR #165), `crates/render/src/lighting_sh.rs`

**Mover texel** (removed): was a small (~64 B) lighting record in the abandoned fixed-size surface-cache mover side pool. See Historical.

**SH texel detail** (removed): was an ADR 0039 stage 3 surface-cache texel seeding pass. Deleted with the cutover to cone-traced cascades. See Historical.

**SH texel ray cut** (removed): was an ADR 0039 stage 4 surface-cache texel skip pass. Deleted with the cutover to cone-traced cascades. See Historical.

**Fine band**: removed. The 12.5 cm bounce texel is not created. The finest bounce cell is 25 cm. The settings (`surface_cache.fine_lod_create`, `surface_cache.fine_lod_drop`, `surface_cache.fine_lod_lookahead`) no longer spawn that texel. It used to create 12.5 cm texels for surfaces the cache already hit, by distance from the player, in every direction. The create distance claims them. The drop distance is farther, and an off-screen fine texel past it is freed. Lookahead stretches that band along motion and a turn, not along a still view. The size stays 12.5 cm. A spawned child the frustum cannot see is a candidate in the tile-fill histogram, under `surface_cache.fill_budget`, without the cold-start rank, and only in one off-screen bin in eight. Its rank inside a screen quarter is closeness times remaining error and measured change. The on-screen burst is split equally across the four quarters, so the near floor cannot spend the back wall's rays. Off-screen cells take `fill_offscreen_floor` of the burst, and inside that share an off-screen cell ranks at a quarter of an on-screen cell at the same distance and value. The 1-in-10 floor still reaches every live cell. At spawn, a child with no samples yet stores the on-plane 25 cm cells' irradiance, unscaled, as its own mean at one set, and its allocator value starts at 1. After that, a texel refreshes the value with the same agreement test as a world cell, so a texel that still disagrees stays in the burst. A child that already has its own samples keeps them. Agreeing corners are bilinear. Corners that disagree by the sparse luminance ratio contribute the nearest cell only, and off-plane corners are left out. The radiance is not clamped. Compose trusts that prior, so the picture shows the blend from the first visible frame. The prior counts as at most four sets, and that weight fades as the child gains sets. At four own sets that pass stores the child's own field and clears the prior mark, on screen or off. Later off-screen samples keep that store on the current own mean until a pixel shows the child. Once a pixel shows the child, the screen filter is the fine wavelet. A retired child does not fill missing weight from the 25 cm cells. A neighbor that still holds the prior is not a tap, and the tap radius is the child's own luminance fraction. The parent's set count stays out of the child. The child starts at one set. The snapshot stops tracking the parent once the frustum can see the child. A texel takes its own floor ray and does not create the 25 cm parent: that claim recreated cells the leash had just dropped. Compose reads the 12.5 cm texel. An off-screen claim past the level-0 leash is refused, so a dropped cell is not born again the same frame. Role: SCHED · Literature: Lumen card residency around the camera, with a farther drop distance · More detail: [../systems/lighting/v3-direct-cost.md](../systems/lighting/v3-direct-cost.md)

**SH probe retire**: (`surface_cache.sh_probe_retire`) a deprecated alias. Screen-probe passes are removed, so the key parses, warns once, and does not schedule a pass. Indirect light is the SH-L1 world cache, with texel detail as a one-way seed.
Role: SCHED · Literature: Lumen screen probes (Wright et al., SIGGRAPH 2022) are the departure: the passes are removed · More detail: ADR 0039, `docs/systems/lighting/adr-0039-remaining.md`

**Face pack** (proposed, not built): the live faces of one world cell, stored as pool records on one hash header. The key keeps the half-cell inset and does not hash the axis id. Each face keeps that hemisphere's cosine mean and colour SH-L1. The read weights every face with a positive dot by that dot and tilts from that face's axis.
Role: STORE · Literature: Lumen WRC (one probe, many directions); the six axis copies are the current store · More detail: [adr-0039-cell-gaps.md](../systems/lighting/adr-0039-cell-gaps.md)

**Cell resident** (proposed, not built): one surface inside a face of a face pack, split from the next surface by its plane offset along the face axis. The read picks the closest resident inside half a sheet. It does not blend two residents. `surface_cache.residents` is the cap (High 2 in the design).
Role: STORE · Literature: — · More detail: [adr-0039-cell-gaps.md](../systems/lighting/adr-0039-cell-gaps.md)

**Resident sheet** (proposed, not built): the plane-offset quantum that decides whether two hits on one face share a cell resident. `surface_cache.sheet_metres`, High 0.05 m in the design. It is not a hash salt.
Role: VIS · Literature: — · More detail: [adr-0039-cell-gaps.md](../systems/lighting/adr-0039-cell-gaps.md)

**Body-centred lattice** (proposed, not the default): a body-centred cubic layout of world cells whose nearest neighbour is the cell size, read with four tetrahedral weights. An A/B against the cubic face-pack gather. `surface_cache.sh_bcc`, default off.
Role: STORE · Literature: body-centred cubic probe lattice, tetrahedral interpolation · More detail: [adr-0039-cell-gaps.md](../systems/lighting/adr-0039-cell-gaps.md)

**Acceleration grid** (proposed, not built): a spatial lookup that finds entries near a point in a big world.
Role: STORE · Literature: GIBS trapezoid grid (§1.7) · More detail: [GIBS.md §1.7](research/GIBS.md)

### Estimators, change detection, denoise
**MSME**: the running mean/variance accumulator per entry. It speeds up its blend when the light changes.
Role: TEMPORAL · Literature: MSME (RTG ch. 25), used by GIBS (§1.8); DDGI hysteresis blend; Lumen temporal accumulation · More detail: experiment S72R; [`lighting_cache.comp`](../../crates/render/shaders/lighting_cache.comp) ~L277

**Inconsistency**: how far an entry's new samples disagree with its mean, in standard deviations. It drives trickle, dormancy and wakes.
Role: TEMPORAL · Literature: GIBS variance signal (§1.12)

**Wake**: forces a relight of entries near a change (a lamp or object moved). A **smart wake** is limited to the *wake ring*, the entries the change can actually affect, with duplicates removed and a per-frame cap.
Role: SCHED · Literature: — (GIBS relies on its variance signal; DDGI/Lumen on budgets) · More detail: `CHG_W_*` in [`lighting_cache.glsl`](../../crates/render/shaders/lighting_cache.glsl); S76B-D

**Verification**: a rotating set of kept hits re-traced each frame to catch changes the wakes missed. The verification budget is the number per frame.
Role: SCHED · Literature: — (closest: ReSTIR visibility reuse validation) · More detail: `CHG_V_*`; S78T2, S78L

**Hold** (*hysteresis*): keeps the stored value when the new one differs by less than its noise.
Role: TEMPORAL · Literature: different from DDGI "hysteresis", which means a blend weight (naming collision) · More detail: [`lighting_direct.comp`](../../crates/render/shaders/lighting_direct.comp) ~L30; S78T

**Denoiser**: removed. It was the SVGF à-trous wavelet over the surface cache and, on high, over the picture. Bounce is the 25 cm SH lattice, so the picture does not filter it.
Role: DENOISE · Literature: SVGF (Schied 2017); the removed screen wavelet · More detail: [`cell-only-bounce.md`](../systems/lighting/cell-only-bounce.md)

**Dirty list**: the pages that changed this round. The denoiser runs only on them until they pass `dirty_fraction`.
Role: SCHED · Literature: —

**Adaptive denoise**: skips later à-trous iterations where variance is already low.
Role: DENOISE · Literature: variance-guided SVGF · More detail: `denoise_variance`; S79

**Screen denoise**: removed. It was the picture-sized launch of the denoiser. The picture reads the 25 cm SH lattice and does not hold a filtered field.
Role: DENOISE · Literature: the removed screen wavelet · More detail: [`cell-only-bounce.md`](../systems/lighting/cell-only-bounce.md)

**Still refresh**: on a camera that has not moved, a texel with 16 sets keeps its wavelet and its pushed field. The first 8 frames do not take that hold. Walking longer than that moved the still-hall pair that `screen_hall` scores (flicker 3.39 against a 1.5 bar). A host hash change that is not only occluder motion, after frame 32 (`still` is 0), drops the hold for the whole picture for 16 frames. A lamp is that kind of change: bounce from a lamp reaches cells outside the lamp, and the catch stays the whole picture with no frame of lag. Occluder motion does not set that mark. It marks the 32 px tiles the mover's before and after bounds cover. A tile outside that disc joins when at least 128 of its pixels change direct shade by a quarter or more, or when a world cell's projected square covers the tile and the cell's new sample is that far from its mean. A running estimator also has to clear the cell's own noise. A fill cell stores the squared residual of the raw sample against the stored mean. Outside the mover that sample has to clear thirty-two standard errors of the residual: two standard errors, the texel rule, marks thousands of settled cells and the picture unholds. A cell with no residual yet stays quiet; that sample is the seed. A cell the mover reaches joins while the mover is listed. A cell on or behind the camera covers nothing. A square of half the picture unholds the picture. A tile already marked stays while that sample is still outside the band, including after the mover stops, and drops on the next frame once it is not. The compare is unpacked luminance, not an rgb9e5 pack. The join bar is a quarter of the stored value (`REACH_SHADOW`, 0.25) and 128 pixels of a 32 px tile (`REACH_DIRECT_PIXELS`). The quarter is a shadow-sized step. 128 is about an eighth of the tile, so a real edge joins and a few noisy pixels do not. The one-percent dirty test is not that bar: it fires on the stochastic relight in nearly every tile, so one pixel does not join. A young cell is not that test: the first sample seeds the residual and does not join. The reach pass runs after direct and the cache in the same frame, so those notes are in the mask the wavelet reads. Compose does not read the bitset. The pass sets the field bit on the tile's blocks, which is the test compose already uses. `reach_hot` counts the tiles that joined from a shade step or a cell sample. `reach_hold` compares every tile outside the mask with a picture-wide unhold; a large diff there, or `reach_hot` covering the picture while the mover is a small disc, is the probe that the quarter or the 128 is wrong. A sphere behind the camera, on the camera, or entirely off-screen, a disc union of half the picture, or a change that is not only occluders, unholds the whole picture. The mask is one pass. The hash wavelet loads one bit or projects one world point; it does not walk the change list. A screen texel in object space is stamped from the pixel that listed it, because the stored point is not world space. The 240-frame keep list is still only the attach list. Per-texel walks of the lamp ring, the change list, and the mover spheres overflowed lavapipe's shader stack inside the hash wavelet. A direct sample is compared with the last marked value, per channel, so a ramp under one percent still marks and a dim channel cannot drop out. An unresolved miss is not stored (`lighting_pack_rgb9e5` of black is 0, and adding one used to look like a colour). A miss does not replace a colour already stored. A block that still has no colour stays on a short retry list, because the dirty list would otherwise stop visiting it. Until the first drift pass a changed field is walked through frame 8 and then every third frame. That phase leaves frames 9 and 10 on the stored bounce, which is the pair `screen_hall` scores; walking every frame moved that pair by 3.3 codes. A shadow texel is still under 16 sets while its field fills, so holding the first bounce stepped the median from 0.08 to 0.35 at frame 32. Every fourth frame a held texel that already has 16 sets, and whose field has split from its raw mean by the sparse ratio, steps a quarter of the way toward that mean. A full-trust read that is black is stored, so a sun band can skip it. Frame 32 applies the mean the hold skipped and stores a zero that never resolved. A cache clear zeros that store and composes the whole picture for three frames: the clear frame's walk is empty, and holding it leaves the previous picture on screen. A camera move does not take the hold.
Role: DENOISE · Literature: SVGF re-filters every pixel every frame; this is the departure · More detail: [`lighting_cache.glsl`](../../crates/render/shaders/lighting_cache.glsl) `lighting_still_refresh`

**Visibility / leak test**: stops light passing through thin walls. The neighbour read rejects a cell whose stored normal faces the other way and a cell more than half a cell off the query plane. A same-facing surface closer than half a cell is not rejected. Depth moments are not used.
Role: VIS · Literature: GIBS depth moments + Chebyshev (§1.10); DDGI Chebyshev visibility · More detail: [GIBS.md §1.10](research/GIBS.md)

**Change record** (proposed, ADR 0013): one frame's description of what moved: a mover's old and new bounds, a lamp's old and new position and reach, or the sun. It raises the priority of what it can affect.
Role: SCHED · Literature: UE5 VSM caster-bounds invalidation · More detail: [localized-invalidation-design.md](../systems/lighting/localized-invalidation-design.md)

**Schedule mode** (proposed): `budget` (work caps + priority) or `global` (today's single stillness hash). `--lighting-schedule`.
Role: TOOL · More detail: [ADR 0013](../adr/0013-lighting-invalidation-is-local.md)

**Work cap** (proposed, ADR 0013): the static per-preset limit on one expensive pass per frame (rays, relights, spawns, coarsen ops, fresh shadow rays, denoise items). Work beyond it is deferred by priority.
Role: SCHED · Literature: GIBS global ray budget (§1.12); Lumen update budget · More detail: [design §3](../systems/lighting/localized-invalidation-design.md)

**Priority** (proposed): the per-item score that picks which entries, probes and pixel groups get fresh work within the caps. It replaces the global stillness hash.
Role: SCHED · Literature: Lumen surface-cache update priority · More detail: [design §5](../systems/lighting/localized-invalidation-design.md)

**Cache level / coarsening** (proposed): the cache key carries a level (L0 25 cm … L4 4 m). Coarsening merges a fine entry's MSME state into its parent before retiring it; the parent seeds fine entries on return.
Role: STORE · Literature: GIBS screen-relative size (§1.6, deviates: discrete levels) · More detail: [design §6](../systems/lighting/localized-invalidation-design.md)

### Lamps and shadows
**Lamp**: a point light. The sun is not a lamp. Its exact shadow is the lamp disc.
Role: LIGHTS

**Lamp disc**: the 0.1 m disc (`LAMP_RADIUS`) a pixel's shadow ray samples for a point lamp: the exact sum, the weighted sample, and the tail. The irradiance stays the centre point formula times the visible fraction.
Role: VIS · Literature: PBRT uniform disc (pdf 1/(π R²)) · More detail: [`lighting_direct.comp`](../../crates/render/shaders/lighting_direct.comp)

**Sun disc**: the sun's exact shadow, the mean solar semi-diameter 0.00465047 rad (`SUN_DISC`) at the 80 m target. One sample per frame, folded into the same mean as the lamp disc.
Role: VIS · Literature: IAU solar semi-diameter; PBRT uniform disc · More detail: [`lighting_direct.comp`](../../crates/render/shaders/lighting_direct.comp)

**Lamp pick**: chooses a few lamps per shaded hit, weighted by their expected contribution. Modes: `off`, `hits` (`gi-1bounce`), `pixels`, `both`, `reuse`. Production screen pixels do not use this pick. They use ReSTIR DI. `reuse (experimental)` is a deprecated value and logs a warning.
Role: LIGHTS · Literature: RIS (Talbot 2005) · More detail: [`lighting_lamp_pick.glsl`](../../crates/render/shaders/lighting_lamp_pick.glsl)

**Lamp reuse**: the hit picker and the noise-gate sample (`lamp_pick_reuse`). Production pixels are ReSTIR DI, not this merge. The menu switch is this key.
Role: TEMPORAL · Literature: the noise gate's fresh candidates · More detail: `lamp_pick_reuse`; [toggles.md](../systems/lighting/toggles.md)

**Lamp unbiased**: the noise-gate sample weight (`lamp_pick_unbiased`). On shades with `W`. The product pixel does not read it. The menu switch is this key.
Role: LIGHTS · Literature: the noise-gate sample · More detail: `lamp_pick_unbiased`

**ReSTIR DI**: `restir_di`. On by default. Screen pixels shade the sun and the four brightest near lamps (`RESTIR_EXACT_NEAR`) with one disc shadow ray each. Every other near lamp is a cascade visibility sample at the shell that contains it. Off is the labelled exact sum. The samples live in the cascade visibility table: 262144 open-addressed slots a frame, one claiming pixel per cell, shell and lamp. The initial, temporal, and spatial passes are deleted. The sun and the four brightest near lamps each keep one disc sample and the area mean. Every other near lamp multiplies this pixel's unshadowed `lamp_light` by a cascade visibility mean: one disc ray per cell per frame, at the shell that contains the lamp. The brightest lamp is not added from the cascade. With `GENOS_LIGHTING_LAMP_PICK_DIAG=1`, `lighting_lamp_pick_counts` reads `restir_point_adds` (header word 45) for the four brightest near lamps the direct loop added. `history_accepts` and `history_rejects` (words 43 and 44) stay in the header and are no longer incremented by a live pass. A lamp change is a bit in the header word 38 bitset. Header word 39 is set when any of those bits is set. `LampShadeGate::Exact` stays the labelled sum. The sun, the flame, and hit shades stay.
Role: LIGHTS · Literature: ReSTIR DI (Bitterli et al. 2020); the cascade shell is Freeman, Sannikov and Pitt-Francis, arXiv 2607.20384 · More detail: [`lighting_direct.comp`](../../crates/render/shaders/lighting_direct.comp)

**Area clamp**: before a pixel's area mean (the sun and brightest-lamp disc shadow) folds in this frame's sample, its visibility is clamped to the range of the previous frame's short means in the 3×3 around the reprojected pixel, widened by 0.05. A still penumbra is not moved. Behind a moving shadow edge the old light goes in a few frames.
Role: TEMPORAL · Literature: TAA neighbourhood clamp (Karis, "High Quality Temporal Supersampling", SIGGRAPH 2014); here on short means, not raw samples · More detail: [`lighting_direct.comp`](../../crates/render/shaders/lighting_direct.comp) `area_clamp`

**ReSTIR spatial neighbours**: `restir_spatial_neighbors`. Deprecated. The spatial pass is deleted. The key still parses and logs once that it no longer dispatches. Default 4.
Role: LIGHTS · Literature: ReSTIR spatial reuse (Bitterli et al. 2020) · More detail: [sparse cascade](../systems/lighting/sparse-radiance-cascades.md)

**ReSTIR resolution scale**: `restir_resolution_scale`. Deprecated. The reservoir grid is deleted. The key still parses and logs once that it no longer dispatches. Default 1.
Role: LIGHTS · Literature: ReSTIR at a coarser grid · More detail: [sparse cascade](../systems/lighting/sparse-radiance-cascades.md)

**ReSTIR candidates**: `restir_candidates`. Deprecated. The initial pass is deleted. The key still parses and logs once that it no longer dispatches. Default 4.
Role: SAMPLE · Literature: ReSTIR M · More detail: [sparse cascade](../systems/lighting/sparse-radiance-cascades.md)

**ReSTIR checkerboard**: `restir_spatial_checkerboard`. Deprecated. The spatial pass is deleted. The key still parses and logs once that it no longer dispatches. Default 0.
Role: LIGHTS · Literature: checkerboard ReSTIR reuse · More detail: [sparse cascade](../systems/lighting/sparse-radiance-cascades.md)

**ReSTIR pass split**: `restir_split_passes`. Deprecated. The initial and temporal dispatches are deleted. The key still parses and logs once that it no longer dispatches. Default 0.
Role: SCHED · Literature: — · More detail: [sparse cascade](../systems/lighting/sparse-radiance-cascades.md)

**ReSTIR reference**: the CPU checker for ReSTIR direct (`restir-ref`). It resamples point lamps with RIS, reuses a reservoir in time and across a receiver grid, and shades with the balance-heuristic weight. The dump is what a later GPU stage is diffed against. It is not the live lamp-pick shader.
Role: TOOL · Literature: RIS (Talbot, Cline, and Egbert, EGSR 2005); ReSTIR DI (Bitterli et al., TOG 2020); GRIS balance heuristic (Bitterli et al., SIGGRAPH 2022) · More detail: [ReSTIR DI plan](../systems/lighting/restir-di-plan.md)

**ReSTIR spatial**: one GPU spatial pass (`restir-gpu --spatial`). It merges the post-temporal reservoir with neighbours from a Chebyshev disk, in the CPU neighbour order, with the balance-heuristic weight. Off unless the flag or `GENOS_RESTIR_SPATIAL` is set. The live direct pass does not run it.
Role: TOOL · Literature: ReSTIR DI spatial reuse (Bitterli et al., TOG 2020); GRIS balance heuristic (Bitterli et al., SIGGRAPH 2022) · More detail: `GENOS_RESTIR_SPATIAL`; [ReSTIR DI plan](../systems/lighting/restir-di-plan.md)

**ReSTIR M clamp**: the cap on temporal history `M`, `m_clamp` times this frame's candidate count, applied before the temporal merge. The default multiple is 20. `0` leaves `M` unclamped. `--m-cap` on the GPU is a separate absolute-count fault, not this multiple.
Role: TEMPORAL · Literature: ReSTIR DI temporal reuse (Bitterli et al., TOG 2020) · More detail: `--m-clamp`; [ReSTIR DI plan](../systems/lighting/restir-di-plan.md)

**ReSTIR initial**: the GPU initial-candidate pass (`restir-gpu --initial`). One lavapipe dispatch builds frame-1 reservoirs with the reference PCG stream. Temporal and spatial reuse are off. The live direct pass does not run it.
Role: TOOL · Literature: RIS (Talbot, Cline, and Egbert, EGSR 2005) · More detail: `GENOS_RESTIR_INITIAL`; [ReSTIR DI plan](../systems/lighting/restir-di-plan.md)

**Lamp layer** (proposed, ADR 0017): the finished indirect irradiance of one static point lamp, stored on the cache entries that lamp reaches, at unit white weight. A moving lamp does not get one. This is not the coarse layer, and it is not the traced field or the shown field.
Role: STORE · Literature: Enlighten per-light transport (Martin and Einarsson, SIGGRAPH 2010); Lumen has none · More detail: [lamp-layering design](../systems/lamp-layering-design.md)

**Layer weight** (proposed): the RGB intensity multiplied onto a lamp layer. Off, on, a dim, and a glow change the weight. They do not rebake the layer.
Role: LIGHTS · Literature: Enlighten runtime light scale · More detail: [lamp-layering design](../systems/lamp-layering-design.md)

**Live layer** (proposed): the one indirect cache written by every light that has no lamp layer. That is moving lamps, unflagged static lamps, the sun's indirect, and emissive.
Role: STORE · Literature: Lumen's single surface cache · More detail: [lamp-layering design](../systems/lamp-layering-design.md)

**Fast-blend** (proposed): the live layer's published irradiance closing on a confirmed new mean with a fixed time constant, after the multi-scale mean estimator says the short mean has moved. It is not a display fade.
Role: TEMPORAL · Literature: MSME catch-up (Barré-Brisebois, Ray Tracing Gems ch. 25); the time floor is not in that listing · More detail: [lamp-layering design](../systems/lamp-layering-design.md)

**Layer combine** (proposed): the pass that writes published irradiance as the live layer plus each published lamp layer times its layer weight. Readers see that sum only.
Role: OUT · Literature: — · More detail: [lamp-layering design](../systems/lamp-layering-design.md)

**Candidates / samples**: candidates are lamps considered without shadows. Samples are the shadow rays actually traced.
Role: SAMPLE · Literature: ReSTIR M candidates / visible samples

**Light tree** (in the pipeline): lamps grouped in a tree and walked randomly. The ReSTIR DI checker walks one (`--proposal tree`, off by default) with a conservative cluster bound. The live `--lamp-pick tree` cut is not built.
Role: LIGHTS · Literature: Conty Estevez and Kulla, HPG 2018; Stochastic Lightcuts (Yuksel 2019) · More detail: [ReSTIR DI plan](../systems/lighting/restir-di-plan.md)

**Shadow cell cache** (*shadow filter = cell*): reuses a shadow result across a 12.5 cm world cell for N frames.
Role: VIS · Literature: — (similar to Lumen cached shadow masks)

**Ray guiding** (proposed, parked): steers rays toward where light comes from using a per-entry 6×6 map.
Role: SAMPLE · Literature: GIBS 6×6 guiding (§1.13); Müller path guiding · More detail: [GIBS.md §1.13](research/GIBS.md)

### Sun scheduling
**Sun band**: the slice of the cache relit for the sun each frame while the sun moves. **Catch-up**: extra relight rounds when lamps stop, so corners converge.
Role: SCHED · Literature: — · More detail: S63–S65, SUN-small-sun-step; [`lighting_gpu.rs`](../../crates/render/src/lighting_gpu.rs) ~L3025

### Participating media
**Particle lighting quality** controls the grade of volumetric light transport for world-space effects.
Role: TOOL · Literature: volumetric lighting · More detail: [particle lighting](../systems/particles.md#particle-lighting-quality)

**Self-shadowing** occurs when a cloud blocks sunlight that would otherwise reach particles inside it.
Role: VIS · Literature: volumetric self-shadowing · More detail: [particle lighting](../systems/particles.md#particle-lighting-quality)

**Multiple scattering** occurs when light scatters more than once in the medium. Ultra approximates it with an extra radiance gather.
Role: SAMPLE · Literature: second-order scattering · More detail: [particle lighting](../systems/particles.md#particle-lighting-quality)

**Participating medium**: a volume that absorbs and scatters light along a ray.
Role: OUT · Literature: Hillaire, Frostbite, SIGGRAPH 2015; Novák et al., SIGGRAPH 2018 course · More detail: [fog design](../systems/fog-and-volumetric-lighting-design.md)

**Extinction**: how much light a ray loses per metre (`σ_t`).
Role: STORE · Literature: Hillaire 2015 · More detail: [fog design](../systems/fog-and-volumetric-lighting-design.md)

**Optical depth**: extinction integrated along a path. Transmittance is `exp` of its negation.
Role: STORE · Literature: Beer-Lambert, as used by Hillaire 2015 · More detail: `fog_along` in [`particles.rs`](../../crates/render/src/particles.rs)

**Transmittance**: the fraction of light that survives a path.
Role: OUT · Literature: Beer-Lambert · More detail: `FogHit::transmittance`

**In-scattering**: light the medium adds to a ray.
Role: OUT · Literature: Hillaire 2015 · More detail: `FogHit::inscatter`; [fog design](../systems/fog-and-volumetric-lighting-design.md)

**Phase function**: the directional pattern of one scatter. Ours is Henyey-Greenstein.
Role: SAMPLE · Literature: Henyey and Greenstein 1941; Hillaire 2015 · More detail: [fog design](../systems/fog-and-volumetric-lighting-design.md)

**Froxel**: one cell of the frustum-aligned volume grid.
Role: STORE · Literature: Hillaire 2015 (frustum voxel); Wronski, SIGGRAPH 2014 · More detail: [ADR 0018](../adr/0018-fog-and-volumetric-lighting.md)

**Froxel grid**: the 3D grid of froxels. Zero width, height, or slices keeps that axis of the lighting preset (Low 64×36×24, Medium 96×54×32, High 160×90×48). A set axis replaces it. The size is not the picture size.
Role: STORE · Literature: Hillaire 2015; Wronski 2014 · More detail: [fog design §6](../systems/fog-and-volumetric-lighting-design.md)

**Froxel sample count**: the cell budget for that grid. Zero dispatches every cell. A positive count drops slices, then rows, then columns until the grid fits, so a later auto-tune can write it.
Role: TOOL · Literature: Hillaire 2015 (froxel resolution) · More detail: [fog design §13](../systems/fog-and-volumetric-lighting-design.md)

**Height fog**: extinction that depends only on world height.
Role: STORE · Literature: Hillaire 2015; Wronski 2014 · More detail: `density * exp(-(y - height) / thickness)`

**Local fog volume**: a box or a sphere of analytic density added into the froxel grid.
Role: STORE · Literature: Hillaire 2015 local media; Epic local fog volumes · More detail: [fog design §6](../systems/fog-and-volumetric-lighting-design.md)

**View-aligned volume sample**: a local-volume in-scatter tap moved onto the line parallel to the view through that volume's screen position. Extinction stays on the view ray.
Role: SAMPLE · Literature: departure from Hillaire 2015, who samples the view ray · More detail: `froxel_align` in [`froxel_common.glsl`](../../crates/render/shaders/froxel_common.glsl)

**Light shaft**: a beam made visible by shadowed direct light in the medium.
Role: LIGHTS · Literature: Hillaire 2015; Engelhardt and Dachsbacher, I3D 2010 (not the method we use) · More detail: [ADR 0018](../adr/0018-fog-and-volumetric-lighting.md)

**Fog history**: a reserved slot for the previous froxel's in-scattering. The setting is off on every preset. Whether to enable it is open.
Role: TEMPORAL · Literature: Hillaire 2015 temporal integration; [ADR 0012](../adr/0012-gi.md) stores no radiance history · More detail: [fog design §7](../systems/fog-and-volumetric-lighting-design.md)

### Quality and tooling
**Preset**: a named full set of settings: fallback, day-cycle, gi-1bounce, low, medium, high. **Fallback** is direct light plus flat ambient, with no GI. Role: TOOL
**Full effort**: one-shot action that pushes every effort knob to max for comparison. Role: TOOL
**Ray budget / budget shift**: the per-round ray budget divided by 2^shift. Role: SCHED · Literature: GIBS global ray budget (§1.12)
**Refresh frames**: "do this every Nth frame". Role: SCHED
**Reference tester**: [`crates/lighting-ref`](../../crates/lighting-ref): CPU references and picture verdicts. Role: TOOL
**Level field**: one merged distance field for a whole static glTF level, in the level's space, at a fixed 6 cm voxel (`LEVEL_VOXEL`). Each brick carries the mean albedo of the surface inside it, so a hit is coloured by where it lands. It replaces one field per mesh for a level: a level's meshes each span the building, so the per-mesh voxel rule gave Sponza 22 to 25 cm voxels, and a ray marched all 26. Role: STORE · Literature: Lumen's global distance field (Wright et al., SIGGRAPH 2022), without the camera clipmap · More detail: [Bake](../systems/bake.md)
**glTF surface**: a glTF model's triangles in world space for the CPU path trace, with textured albedo, textured emission and alpha holes. The `reference` and `compare` commands trace it together with the analytic shapes. Role: TOOL · Literature: a path tracer's triangle scene with any-hit alpha test · More detail: [`gltf_surface.rs`](../../crates/render/src/gltf_surface.rs), [Debugging](../systems/debugging.md)
**Screen resolve**: gather, filter, and compose added together. The à-trous pass stays outside that sum. Role: TOOL
**GI pass time**: GPU milliseconds of one lighting pass (`direct`, `atrous`, `compose`, `trace`, `filter`, `gather`, `resolve`) or of the lighting total. `resolve` is the screen resolve and is not added again into the lighting total. `trace` is the screen-probe trace plus cache rays. `direct` is the direct dispatch plus hit light. Role: TOOL
**Work counter**: rays traced, cache entries refreshed, or lamps shaded (fresh shadow rays) in one recorded frame. Role: TOOL
**App lifecycle**: the window-crate owner of shutdown. The event loop stops producers, polls GPU fences, destroys the device, unmaps, then exits. A quit that blocks the seat misses `xdg_wm_base.ping`.
Role: TOOL · Literature: — (the seat ping is `xdg_wm_base.ping`) · More detail: [window.md](../systems/window.md)

### Specular, mirrors, portals, water
Accepted in [ADR 0019](../adr/0019-reflections.md) (Engine bot, 2026-10-26; Anthony Poschen delegated design approval). The CPU picture grades planar mirrors, portals, and flat water. Glossy screen marches, the world cache, ray queries, and the reflection denoiser are not built. In cone mode the cone read of stored light is built for metals (the specular cone). One term, one meaning.

**Specular lobe**: the view-dependent glossy term, kept separate from diffuse GI.
Role: OUT · Literature: Cook and Torrance, TOG 1982; Lumen reflections · More detail: [../systems/reflections-design.md](../systems/reflections-design.md)

**Fresnel weight**: the fraction of light reflected at a boundary. Dielectrics use the exact equations. From under water the index ratio is inverted, and total internal reflection returns 1. Metals use Schlick with F0 equal to the base colour.
Role: SAMPLE · Literature: Fresnel equations; Schlick, CGF 1994 (metals) · More detail: [reflections design, optics](../systems/reflections-design.md#optics)

**Screen-space reflection**: a ray marched through the depth buffer along one specular direction.
Role: SAMPLE · Literature: McGuire and Mara, JCGT 2014; Stachowiak, SIGGRAPH 2015 · More detail: [reflections design, passes](../systems/reflections-design.md#passes)

**Reflection hit**: the first surface a specular ray accepts, stored as geometry, not as radiance.
Role: VIS · Literature: Lumen screen-trace hit; our kept hit · More detail: [reflections design, data](../systems/reflections-design.md#data)

**World-cache reflection**: specular colour read from a finished surface-cache entry when the screen trace misses.
Role: STORE · Literature: Lumen surface cache at a reflection hit · More detail: [reflections design](../systems/reflections-design.md#fit)

**Reflection ray**: an optional trace through the shared tracer, software SDF or `VK_KHR_ray_query`. The Low preset schedules none.
Role: SAMPLE · Literature: Lumen hardware or software reflection trace · More detail: [ADR 0019](../adr/0019-reflections.md)

**Glossy denoise**: one spatial filter on specular hits. It does not keep a radiance history.
Role: DENOISE · Literature: SVGF spatial kernel (Schied, HPG 2017). The temporal accumulation is not used · More detail: [reflections design, denoise](../systems/reflections-design.md#denoise)

**Planar mirror**: a flat reflector drawn by one extra camera reflected through its plane.
Role: OUT · Literature: Diefenbach, PhD 1996 · More detail: [reflections design, mirrors](../systems/reflections-design.md#mirrors)

**Mirror recursion**: extra mirror and portal views in one frame. A further view is drawn when the running Fresnel product stays at least 0.02 and the shared cap still has room. Portals share the cap.
Role: SCHED · Literature: shipped recursive mirrors and portals (a depth budget) · More detail: [reflections design, budgets](../systems/reflections-design.md#budgets)

**Oblique clip**: the near plane moved onto the mirror or portal so the draw rejects geometry behind that plane.
Role: VIS · Literature: Lengyel, Journal of Game Development 1(2), 2005 · More detail: [reflections design, mirrors](../systems/reflections-design.md#mirrors)

**Portal**: an opening that draws the linked view inside its frame.
Role: OUT · Literature: Luebke and Georges, I3D 1995 · More detail: [reflections design, mirrors](../systems/reflections-design.md#mirrors)

**Portal transform**: the rigid map from a point on the source side of a portal to the linked side.
Role: VIS · Literature: Luebke and Georges, I3D 1995 (the opening); the rigid map is ours · More detail: [reflections design, mirrors](../systems/reflections-design.md#mirrors)

The **Water surface** mesh shades reflection, refraction, absorption and in-scattering. The ocean uses Gerstner displacement.
Role: OUT · Literature: Finch, GPU Gems ch. 1, 2004 · More detail: [reflections design, water](../systems/reflections-design.md#water)

**Refraction**: the bent transmitted direction through a surface, from Snell's law.
Role: SAMPLE · Literature: Snell's law; Walter et al., EGSR 2007 (the BTDF we do not stochastic-sample) · More detail: [reflections design, optics](../systems/reflections-design.md#optics)

**Caustic**: light focused onto a receiver by refraction. The water pass estimates the focus of sunlight at visible submerged points.
Role: LIGHTS · Literature: Shah, Konttinen, and Pattanaik, IEEE TVCG 13(2), 2007 · More detail: [reflections design, water](../systems/reflections-design.md#water)

**Shoreline**: the shallow band where wave height is clamped by depth and foam coverage comes from that clamp and the displacement Jacobian.
Role: OUT · Literature: McCowan, Philosophical Magazine 32, 1891 (H/d = 0.78; our cap is 0.75); Tessendorf, SIGGRAPH 2001 (Jacobian foam) · More detail: [reflections design, water](../systems/reflections-design.md#water)

**Crest foam** appears in patches where horizontal wave displacement compresses the surface.
Role: OUT · Literature: Tessendorf, SIGGRAPH 2001 (Jacobian foam) · More detail: [water in a perspective view](../systems/renderer.md#water-in-a-perspective-view)

**Water clarity** scales the distance for the same loss of light along both the incoming and viewing paths.
Role: OUT · Literature: attenuation length · More detail: [water colour](../systems/renderer.md#water-colour)

**Downwelling attenuation** describes how quickly the light arriving from above fades with depth. Genos approximates it with three RGB coefficients per metre.
Role: LIGHTS · Literature: [Real-Time Underwater Spectral Rendering](https://zaguan.unizar.es/record/135350/files/texto_completo.pdf) · More detail: [water colour](../systems/renderer.md#water-colour)

**Reflection budget**: the per-preset ceiling on reflection milliseconds, VRAM, rays, and mirror views.
Role: SCHED · Literature: ADR 0013 work cap; Lumen reflection scalability · More detail: [reflections design, budgets](../systems/reflections-design.md#budgets)

### Materials
**Material record**: one glTF material's factors, texture slots, and alpha mode, before any texel is read. The code type is `PbrMaterial`.
Role: STORE · Literature: glTF 2.0 material; Filament `Material` parameters · More detail: [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md)

**Shade sample**: the linear values of one material record at one UV. Base colour, metallic, roughness, tangent-space normal, occlusion, emissive, and alpha.
Role: SAMPLE · Literature: glTF 2.0 Appendix B inputs; Filament `PixelParams` · More detail: [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md)

**Diffuse albedo**: base colour times (1 − metallic). It is the weight on irradiance. The base colour is a different value.
Role: OUT · Literature: glTF 2.0 Appendix B diffuse term; Filament diffuse albedo · More detail: `BakeMesh::surface`; [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md)

**Ambient occlusion**: the glTF occlusion texture. It scales indirect irradiance and does not scale direct light.
Role: VIS · Literature: glTF 2.0 occlusion texture · More detail: [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md)

**Promoted emitter**: an emissive region extracted at import and placed in the light tree.
Role: LIGHTS · Literature: Lumen emissive cards promoted to lights · More detail: [../systems/gi-design.md#emissive-surfaces](../systems/gi-design.md#emissive-surfaces); [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md)

**Texture page**: one fixed block of one mip of a texture. The word page alone remains the 8×8 surface-cache block.
Role: STORE · Literature: Mittring virtual-texture page (SIGGRAPH 2008) · More detail: [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md); [assets/plan.md](../systems/assets/plan.md)

**Material residency**: which texture pages are on the GPU.
Role: SCHED · Literature: Mittring physical page pool · More detail: [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md)

**Texture quality**: the sharpest mip the player allows. Ultra is mip 0. High, Medium, and Low are one, two, and three levels coarser. It does not follow free VRAM.
Role: SCHED · Literature: a sampler LOD clamp · More detail: [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md)

**Mip demand**: the finest mip a texture needs this frame. λ = log₂(ρ) from the screen-space UV derivatives of its draws, plus `mip_bias`, then clamped by texture quality. A texture that was not drawn keeps its last demand.
Role: SCHED · Literature: Vulkan image level of detail · More detail: [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md)

**VRAM budget**: `heapBudget` of the device-local heaps, minus the other engine allocations and the headroom. Texture streaming and later GPU users read one helper.
Role: SCHED · Literature: `VK_EXT_memory_budget` · More detail: [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md)

**Headroom**: bytes kept free under `heapBudget`. Default `max(5% of heapBudget, 256 MB)`.
Role: SCHED · Literature: `VK_EXT_memory_budget` heapBudget · More detail: [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md)

**Dwell**: frames a mip that just became resident cannot be evicted, unless usage is over `heapBudget`.
Role: SCHED · Literature: streaming hysteresis · More detail: [../systems/pbr-materials-design.md](../systems/pbr-materials-design.md)

### Tile fill

**Tile fill**: the scheduler that spends `fill_budget` rays every world-cache round. About one need-weighted pick per screen tile, and the rest on a clipmap around the player. The world cache is the only store. Texels are its 12.5 cm detail.
Role: SCHED · Literature: Lumen World Cache fill; SHaRC update pass · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md)

**Pick**: one ray from one world-cache entry, chosen by need, or one clipmap ray.
Role: SAMPLE · Literature: ReSTIR candidate; Lumen's per-tile pixel · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md) §5.2

**Fill budget**: `fill_budget`. `0` traces no cache rays. A positive value turns the world-cache pass on. The device does not spend this number: the traced count is the floor rate plus `fill_burst`. High still stores 100,000 so older readers see the same key. `surface_cache.ray_budget` stays the ceiling for the other modes.
Role: SCHED · Literature: Lumen's fixed update budget · More detail: [../systems/lighting/one-ray-allocator.md](../systems/lighting/one-ray-allocator.md)

**Clipmap**: player-centred cells. 25 cm inside `fill_lod_near` (8 m), then double until `fill_cell_max` (4 m), then that size out to `fill_far`. Screen texels stay 12.5 cm.
Role: STORE · Literature: clipmap LOD · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md)

**Fill leash**: a stored cell stays until the player is `fill_leash` times its create radius past it. New cells use the create radius, shifted ahead by `fill_look_ahead`. The two radii stop a boundary from creating and dropping the same cell.
Role: SCHED · Literature: hysteresis band · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md)

**Off-screen floor**: `fill_offscreen_floor` (0.25) is the share of `fill_budget` the screen cannot take. That share ranks resident clipmap cells by closeness times remaining error. `fill_far_share` of the budget is reserved for cells at `fill_cell_max`. Rays the resident set does not take discover surfaces.
Role: SCHED · Literature: Lumen off-screen update · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md)

**Trickle floor**: a reserved share of `fill_budget` drawn one ray at a time by every cell in range, including a cell whose value has reached 0. Proposed in the one-ray note. The device does not do this. On the device, `fill_offscreen_floor` is the off-screen floor.
Role: SCHED · Literature: a residual sample inside a fixed budget · More detail: [../systems/lighting/one-ray-allocator.md](../systems/lighting/one-ray-allocator.md)

**History confidence**: one minus the cell's value. The stored mean is kept by that fraction when a new sample arrives. A value of 1 replaces the mean. One agreement step moves the value: a sample inside the stored noise lowers it by a third, and a sample outside the noise raises it by the relative step.

**Floor rays**: `fill_floor_rays`. `0` turns coverage off. Any other value turns it on. The device gives one ray to each live cell every two frames, including a cell a mover is changing. It does not spend this as a ray count. A mover does not take rays out of the ranked burst. The ranked burst stays the preset count. A world cell uses one history rule. A junk mean adopts a usable ray with a short count. A non-finite ray leaves a good mean alone. When both are usable, the ray's share is one over the count plus the ray, and a ray outside the stored spread shortens that count by the fraction of the gap past the band. The allocator value ranks the burst and does not cap the blend. Nothing replaces the mean outright. The cell's sun share uses the same 1/16 floor on a mover and on a still cell. The lattice multiplies the stored mean by that share. Compose reads the lattice every frame.
Role: SCHED · Literature: a per-cell sample floor · More detail: [../systems/lighting/one-ray-allocator.md](../systems/lighting/one-ray-allocator.md)

**Neighbour light**: removed. An empty cell keeps the ray it just traced, on a mover and on a still cell. Copying a neighbour was the mover path. A cell that already has a mean is not overwritten.
Role: STORE · Literature: a one-hop gather from a neighbour's own sample · More detail: [../systems/lighting/one-ray-allocator.md](../systems/lighting/one-ray-allocator.md)

**Floor period**: every live cell is due when its slot index mod 10 equals the frame mod 10, whether or not a mover is changing it. The old `fill_floor_rate` values 1, 2, and 4 are removed; a saved key warns and is ignored.
Role: SCHED · Literature: a round-robin sample · More detail: [../systems/lighting/one-ray-allocator.md](../systems/lighting/one-ray-allocator.md)

**Burst budget**: `fill_burst`. Extra rays spent highest-value first after the coverage ray (value times closeness). `0` spends none of the ranked pool. High stores 400000, Medium 12500, Low 6250. High's larger pool is the ray spend the screen filter used to take, and a cell may take 64 of those rays, so the far wall is sampled as well as the floor. The count stays the preset value. It does not grow with the live-cell count. A mover does not take rays out of the burst. One cell takes at most `fill_max_picks` of the burst (High default 64, range 1 to 64).
Role: SCHED · Literature: a priority budget on top of a floor · More detail: [../systems/lighting/one-ray-allocator.md](../systems/lighting/one-ray-allocator.md)

**Deposit**: the fixed-point sum of a frame's samples for one cache entry. One resolve writes the entry.
Role: STORE · Literature: SHaRC accumulation · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md) §8

**Shared sample**: a hit reconnected to another cell in the same screen tile with the Jacobian weight, then stored with `lighting_sc_set_seed`. The colour is the clamped reconnection. The confidence is `fill_share_conf` times `max(0, 1 - own_count / fill_share_cap)`, so a cell that already has samples fades the prior instead of storing a darker one. It never increments the cell's own ray count. There is no `shared_count` field. `fill_share` 0 writes none. Ring sharing is not this sample. Its display weight is 0 once the cell's own rays reach `fill_share_handover`.
Role: SAMPLE · Literature: ReSTIR GI reconnection shift (Ouyang et al., HPG 2021) · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md) §7.1

**Share handover**: own rays after which a fill seed's display weight is exactly 0. `fill_share_handover` defaults to `fill_warmup`. The 16-set handover stays for seeds this pass did not write. The ray cap is not this count.
Role: TEMPORAL · Literature: — · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md) §7.1

**Share gate**: a named reason a neighbour gets nothing: plane, normal, axis, near hit, own count, stamp, or the weight clamp.
Role: VIS · Literature: ReSTIR spatial depth and normal test · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md) §7.2

**Virtual tile**: an off-screen direction. The clipmap holds the cell. Water-filling ranks it with the same priority as a screen cell.
Role: SCHED · Literature: Lumen off-screen page update · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md) §5.5

**Need**: closeness times (remaining error + `fill_change_weight` × the change lambda). Closeness is `1 / max(distance, fill_prox_min)`. Remaining error is the standard error over the mean, past `fill_error_target`. A cell with no rays has remaining error 1.
Role: SCHED · Literature: Lumen update priority · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md) §5.2

**Change lambda**: a cell's 0–1 measured change. One same-seed check ray writes it. A skipped frame multiplies it by `fill_lambda_decay`. It is not a lamp hint and it does not reset the cell.
Role: TEMPORAL · Literature: A-SVGF eq. 6 (Schied, Peters and Dachsbacher, HPG 2018) · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md)

**Water-filling**: spending the burst from the highest priority bucket down. A cell takes at most `fill_max_picks` burst rays (High default 64, range 1 to 64). The old fill pour is gone. The total does not pass the burst. A converged screen does not stop the round.
Role: SCHED · Literature: Lumen tile budget · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md) §5.3

**Cold-start rank**: while a cell's shown count is under 48, a lower shown count outranks a higher one, so one slot id cannot pin the tile. At 48 and after, the rank is the priority bucket from the stored variance. It is not a second budget. The rank reads the shown count.
Role: SCHED · Literature: — · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md) §5.2

**Fill pour**: leftover `fill_budget` after the fair pass, added to the cells already chosen. A screen bucket takes up to 64 rays. An off-screen bucket takes up to 16 rays. A set is 64 rays, so the off-screen cap is not one set. A cell takes one grant that round: the on-screen pour or the off-screen grant, not both.
Role: SCHED · Literature: — · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md) §5.3

**Fill check rate**: `fill_check_rate`, one same-seed ray per this many cells. 9 is one ray in each 3×3 block. The seed does not include the frame.
Role: SCHED · Literature: A-SVGF gradient check · More detail: [../systems/lighting/screen-tile-fill-design.md](../systems/lighting/screen-tile-fill-design.md)

### Large world (proposed, world plan W6)

These terms are proposed by the [world plan](../systems/world/plan.md). Nothing here is built.

**World cell (streaming)** vs **world cell (lighting cache)**: two systems share the word, by decision (Anthony, 11 Dec 2026). A world cell (streaming) is a 256 m square of the world grid that loads and unloads as a unit ([ADR 0049](../adr/0049-world-cells-and-shared-ref-counted-residency.md), `CONTEXT.md`). A world cell (lighting cache) is the cache cell defined above (25 cm and up). In lighting text, always write the qualifier when the streaming cell is meant.
Role: TOOL · Literature: Unreal World Partition grid cell (streaming) · More detail: [world-streaming.md](../systems/world-streaming.md)

**Lighting reach** (proposed): the distance from the eye to which the near tier (level-0 voxels, the finest world cells, ReSTIR direct, the mesh SDF tracer) serves a pixel. About 64 m today.
Role: SCHED · Literature: Lumen max trace distance; DDGI volume extent · More detail: [world plan W6](../systems/world/plan.md#w6-large-scale-lighting)

**Distance band** (proposed): one range of eye distance (B0 near to B3 horizon) with its own cache level, refresh rate, ray budget, ms ceiling and memory ceiling. The values are a tuned curve on `LightingSettings.bands`.
Role: SCHED · Literature: GIBS screen-relative size (§1.6, deviates: discrete measured bands); Lumen near and far field · More detail: [world plan W6](../systems/world/plan.md#w6-large-scale-lighting)

**Band blend** (proposed): the distance over which two neighbouring distance bands are mixed by a weight that depends only on the pixel's distance, so a band edge shows no seam.
Role: OUT · Literature: — (same rule as the footprint-level blend of the per-frame cascades) · More detail: [per-frame-cascades.md](../systems/lighting/per-frame-cascades.md)

**Far field** (proposed): the light a pixel past the lighting reach gets: coarse cache levels per world cell (streaming) (B1, B2), the far sky fill (B3), sun visibility through the far shadow field and the terrain horizon map.
Role: OUT · Literature: Lumen far field; DDGI coarse cascades (camera-centred, rejected here) · More detail: [large-world-lighting.md](research/large-world-lighting.md)

**Far shadow field** (proposed): a coarse signed distance field per world cell (streaming), cooked from the cell's static meshes and world-anchored. A sun ray that leaves the near mesh SDFs continues in it.
Role: VIS · Literature: UE distance field shadows on the global SDF (deviates: per-cell bricks, not a camera clipmap); Lumen far field · More detail: [large-world-lighting.md](research/large-world-lighting.md)

**Terrain horizon map** (proposed): for each terrain sample, the horizon elevation in a fixed set of directions. It gives sun visibility and sky visibility against the terrain without rays.
Role: VIS · Literature: Max 1988 horizon mapping; Timonen and Westerholm 2010 · More detail: [large-world-lighting.md](research/large-world-lighting.md)

**Far sky fill** (proposed): the indirect light of the farthest band: a cooked basis per world cell (streaming) of terrain irradiance over a set of sun directions, plus sky visibility and one ground bounce, interpolated for the current sun every frame. The sun always moves, so no time of day is baked. It costs no rays.
Role: STORE · Literature: baked irradiance / PRT for static far terrain; no Lumen equivalent · More detail: [large-world-lighting.md](research/large-world-lighting.md)

**Transmittance LUT** (proposed): a 2D table of atmosphere transmittance by height and view zenith, rebuilt when the atmosphere changes.
Role: STORE · Literature: Hillaire 2020 §4; Bruneton and Neyret 2008 · More detail: [large-world-lighting.md](research/large-world-lighting.md)

**Multi-scattering LUT** (proposed): a 2D table of the higher-order scattering term by height and sun zenith.
Role: STORE · Literature: Hillaire 2020 §5 · More detail: [large-world-lighting.md](research/large-world-lighting.md)

**Sky-view LUT** (proposed): the sky radiance around the eye for the current sun, the value that fills `Scene::sky` and that a GI miss reads. It is rebuilt every frame, because the sun always moves.
Role: SAMPLE · Literature: Hillaire 2020 §5; GIBS/DDGI/Lumen sky on miss · More detail: [large-world-lighting.md](research/large-world-lighting.md)

**Sun staleness** (proposed): how many degrees the sun has moved since a cache entry's sun visibility was last traced. Each distance band has a tolerance θ_b from the tuning loop. The relight count per frame is `entries × ω × dt / θ_b`, so a moving sun costs a steady trickle bounded by its angular speed ω.
Role: SCHED · Literature: — (extends the sun band) · More detail: [world plan W6](../systems/world/plan.md#w6-large-scale-lighting)

**Aerial perspective volume** (proposed): a coarse camera froxel volume of atmosphere in-scatter and transmittance to about 32 km, applied by compose. It is separate from the fog froxel grid and does not count the same medium twice.
Role: OUT · Literature: Hillaire 2020 §5 · More detail: [large-world-lighting.md](research/large-world-lighting.md)

### Historical (do not reuse)

**residency_mb**: a fixed High cap of 256 MB, dropped by file order. The runtime budget is the VRAM budget. The key remains a deprecated alias.

**Screen probe**: removed. It was a point on the visible surface placed every probe tile, tracing rays for nearby pixels. Indirect light is the 25 cm SH-L1 lattice. The 12.5 cm bounce texel is removed.
Role: SAMPLE · Literature: Lumen screen probe (Wright et al., SIGGRAPH 2022). The departure is deletion of that gather.

**Probe tile**: removed. It was the pixel spacing of screen probes (16 from 720p up). The key `probe_tile` is a deprecated alias.
Role: STORE · Literature: Lumen probe downsample factor

**Gather**: removed with screen probes. It turned a probe's ray results into its light estimate.
Role: OUT · Literature: Lumen final gather

**Probe filter**: removed with screen probes. It was a spatial blur across neighbouring probes, then a projection to SH. It is not the denoiser.
Role: DENOISE · Literature: Lumen screen-probe spatial filter

**Kept hit**: removed with screen probes. It was a stored probe-ray hit whose light was re-read. Cache rays still store a hit for the light pass.
Role: TEMPORAL · Literature: Lumen reuses radiance; this stored visibility

Radiance cascade, radiance field, v1 world probe, tier, notice band, prominence spacing: GI v1, removed on 2026-10-12. The radiance-cascades ADR (0008) was deleted; [ADR 0012](../adr/0012-gi.md) is the live decision.

### Retired terms

`scripts/rust-tools/src/bin/check-terms.rs` fails a diff that adds one of these outside the glossary, RENAMES.md, an alias shim (a line saying deprecated or alias), or a history note (retired, removed, gone). When a RENAMES.md entry lands, add its old name here.

- `residency_mb`
- `material-residency-mb`
- `GENOS_MATERIAL_RESIDENCY_MB`
- `radiance cascade`
- `radiance cascades`
- `radiance field`
- `v1 world probe`
- `notice band`
- `prominence spacing`
- `screen probe`
- `probe tile`
- `probe filter`
- `kept hit`
- `mover_texels`
- `sh_texel_detail`
- `sh_texel_ray_cut`
- `coarse texel`
- `fine texel`
- `screen texel`
- `bounce texel`

---
## How to compare a new technique
1. Split the technique into parts and give each part one Role.
2. For each part, find our glossary entry with that Role and the same job.
3. Mark it **replace** (does our job better), **extend** (adds to ours), **new** (we have that Role but not this job) or **no-equivalent** (we lack the Role here or don't want it).
4. Check rules: pre-fill, no whole-frame reuse, repeatable references, and the 200+ fps target.
5. Record the result in a research note with timestamps or paper sections.

**Worked example: GIBS**
| GIBS part | Role | Our term | Verdict |
|---|---|---|---|
| Surfel | STORE | cache entry | extend (same idea, hashed grid vs spawned discs) |
| Screen-relative size | STORE | cache cell size | equivalent (distance doubling) |
| Spawn from G-buffer, 16×16 gap fill | SCHED | pre-fill + young entries | extend: we fill on first sight (rule) |
| Recycling heuristic | SCHED | compact | equivalent |
| Transform/bone attach | STORE | object-local entry | new → in flight (gibs-mover-attach-msme) |
| Trapezoid grid | STORE | acceleration grid | new, later (big world) |
| MSME blend | TEMPORAL | MSME | equivalent (verbatim, S72R) |
| Variance-driven rays, dormant | SCHED | trickle, dormant, inconsistency | extend |
| 6×6 ray guiding | SAMPLE | cache ray (cosine) | new, parked for Anthony |
| Irradiance sharing | DENOISE | probe filter / denoiser | extend |
| Ray binning | SAMPLE | — | no-equivalent (perf only) |
| Depth moments | VIS | visibility / leak test | new (we have no moment test) |
| Lightcuts / ReSTIR | LIGHTS | lamp pick, light tree | extend (`hits` today, tree queued) |
| Transparent SH clipmap | STORE | — | no-equivalent |
| Kept hits | — | kept hit | ours only (GIBS has none) |
| Wakes, verification | — | smart wake, verification | ours only |

MSME reference code: [Ray Tracing Gems ch. 25](https://link.springer.com/chapter/10.1007/978-1-4842-4427-2_25). Papers: DDGI (Majercik et al. 2019, JCGT), ReSTIR (Bitterli et al. 2020), Stochastic Lightcuts (Yuksel 2019), SVGF (Schied et al. 2017). The full GIBS reference list is in [research/GIBS.md §6](research/GIBS.md).

**Background extinction** measures the loss of visible light per kilometer at sea level. The setting is `atmosphere_per_km`.
Role: INPUT · Literature: extinction coefficient · More detail: [Outdoor lighting](../systems/atmosphere.md).

**Cloud cover** controls the density threshold in the common field for clouds and sunlight.
Role: INPUT · Literature: fractional cloud cover · More detail: [Outdoor lighting](../systems/atmosphere.md).
