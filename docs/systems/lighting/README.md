# Lighting

See [Nanite and lighting work](nanite-work.md) for the ordered experiments, measurements and visual checks.

Main lighting document. Architecture and component notes are below; every experiment (tried, pushed, reverted, rejected, shelved or planned) has its own file in [experiments/](experiments/), indexed in the table. Before trying an idea, check the index: if it was tried, read how and what we found, and whether it is marked for a retest.

Sources for the experiment files: the bisect log `~/.cache/gi2diag/steps.md` and patches in `~/.cache/gi2diag/g78/` (zanven-pc), git history of `gi-v2`, `gi-v2-prefill` (22bcd47f) and tag `gi-v2-checkpoint-2026-10-12` (6b4fe308), the postmortem log, and the GI conversation with Anthony. Figures not in a source are written "not recorded".

## Magnified optics

For a [native scope](../scopes.md#native-detail-during-aim), `lighting_eye_dir`
undoes the clip offset and magnification inside the eyepiece. The rest of the
frame uses the main projection. The scope chart checks the lamp position.

## Landscape lighting during Play

The cone renderer keeps two sets of cascades and lamp data for temporal
reuse. Both use the same screen buffers for the sun, gather, fill and
specular passes. Each frame rebuilds those lists after the previous reads
complete. Run `cargo test -p genos-render --test cone_stability` to check
probe coverage and the image after returning to an earlier view.

During fast travel, a distant visibility solve can outlast the nearby
voxel field. The [field scheduler](../../../crates/render/src/cone_gpu/travel.rs)
allows one local rebuild alongside one distant rebuild. A terrain clip
can reuse the resident surface lighting while the distant solve waits.
Uploads run one at a time. A late region directory replaces only the
directory if a newer clip has arrived. Empty clips and surfaces that
need fresh visibility stay on the full build path. Only identical
surface addresses can continue a sunlight sweep. Moving lights and
blockers still update in the frame that changed them.

For terrain clips with 64,000 to 2,000,000 coarse cells, the CPU
packs occupied cells directly into sparse brick records. It still
samples the current geometry and rebuilds the occupancy and index
tables. An exclusive build can copy a resident brick on the GPU when
the origin, every cell record and the overlapping border cells match.
Concurrent builds can outlive those addresses and upload fresh records.
The GPU reconstructs all 26 words per cell and relights the field
before use. Other sizes keep the dense path. Check the round trip and
the order of publication with
`cargo test -p genos-render --lib -- upload_tests travel_tests`.

The occupancy word keeps neighbourhood occupancy in bit zero. Bits 1–6
mark the faces with nonzero area after half-precision packing. A back
face still blocks light. The GI, metal and glass traces can reject an
empty crossing with one word before reading the individual face records.

With a four-pixel gather, probe insertion classifies each shifted 8 × 8
tile once using the finished G-buffer. Gather and resolve share that word.
An empty tile has no receivers. A single sliver of one-sided geometry
keeps the full diffuse filter. On the hardware ray path four tiles share
one 7 × 7 sample cache, including the overlapping filter borders. The
other grid sizes still classify receivers during resolve. Moving beams
always use the current pixel.

Within each 8 × 8 tile, adjacent pixels share a probe request when
both the surface cell and all eight interpolation neighbours match.
The key includes the level and the side of the surface. Thin leaves,
depth changes and level transitions can still request their own probes.
This saves duplicate insertions and preserves the original sample density.
The outermost cascade already holds its final result, so the next
cascade reads it directly.

Dense foliage can exhaust the probe table even when a frame finishes
on time. At a four-pixel gather with ranked lamps and probe spacing of
at least 16 pixels, reserve twice the usual screen capacity. The hot
hash entry uses four words. Diagnostic position and normal sums live
outside it. Probe keys use five bits for level so terrain beyond 64 km
can use a coarser level. Check `lighting.cone_stats` at a fixed camera
and in motion. Watch both drop counters and compare `seat_fallbacks`
with the number of retained probes in the nearest cascade. A nonzero
trace count alone cannot show whether nearby surfaces contributed.

Compaction bounds the union of the current voxel directories. The
bounds include the final march step and the neighbouring voxel. When
every direction from a probe falls short of the field, the interval
passes all light through. The last interval still evaluates the sky
and needs no parent weights. Screen visibility alone cannot rule out
shadow casters, reflections or surfaces contributing to the next bounce.

At night in a crowded landscape a lamp could stay powered while the
player beneath it went dark. Probes ran out of target slots and a gather
sample could spend all four slots on lamps behind a wall. Which lamps
reached the pixel changed when the probe field moved.

When a landscape has more than 16 scene lights, the finest cascade ranks
point lamps for bounced light at each probe. Direct light uses the same
ranking independently at each visible surface sample. Both read the
existing spatial grid and keep four candidates by luminance, incidence
angle and inverse squared distance. The direct sample checks the paths
against landscape meshes, analytic blockers and moving objects each frame.
The direct sample keeps the next strongest candidate in reserve. If all
four paths are blocked, it tests that fifth path on this frame. More than
four blockers can still hide a weaker lamp. A clear path in the first
four ends the search for replacements. The renderer tests headlights
and flashlights separately at each receiver. No visibility decision
uses a faded light value.

The packed light count and landscape root select the probe list layout.
A ranked landscape stores four targets per finest probe and rewrites
them on each update. Other scenes retain 16 entries per probe in every
cascade. Changing layouts discards both probe histories. Run
`cargo test -p genos-render --lib both_cascade_histories` to check the
list boundaries and the final partial tile.

The resolve classifies a patch as uniform when all four corners contain
the same packed indirect light, no direct lamps and no filtered shadow
edges. An opaque diffuse receiver can use one corner if its normal and
plane agree closely enough that the nearest sample alone would pass the
weight threshold. The other samples could only contribute the same
colour. Varying illumination, two-sided foliage, metals and failed surface
matches keep the full reconstruction and per-pixel fill. The sun and
vehicle beams still use the actual receiver.

On supported Vulkan devices [landscape ray queries](experiments/landscape-ray-queries.md)
test the current sun and lamp rays against the same instanced meshes.
After a geometry edit, the software path takes over until the new
acceleration structures are ready. Both paths keep the same cone probes,
light ranking and moving blockers. Read [the combined GPU timing](../renderer.md#measure-total-lighting-cost)
to include [glass](../weather.md), sky, sun transmission and reflections.

A hardware point-lamp ray tests walls and decorative trim together in
the trim fade band. Only a trim hit needs a second, walls-only ray.
The low 16 bits of the instance index still identify the surface for
reflections. Bit 16 distinguishes trim. The presented landscape test
places a wall behind partly transparent trim and checks that the wall
still blocks the lamp when it reappears.

For direct shadows in software, each indexed lamp suggests a nearby opaque triangle
for the ray direction. The renderer rebuilds these suggestions from current
geometry every frame. A [finite ray test](experiments/nearby-lamp-blockers.md)
must confirm the hit. On a miss the original tree walk still tests distant
walls, trim and moving geometry.

For sunlight in software, resolve and the shadow edge pass share a cache of the last
blocking instance and triangle per pixel. Each ray tests that triangle
again with the current camera and sun direction. A miss walks the full
landscape and updates the entry. Mesh field uploads and screen buffer
changes clear the addresses. The cache costs eight bytes per pixel.
Check `CONE_MS resolve` and `sun` together while moving. Run
`cargo test -p genos-render --test gate_presented landscape_props_block_the_sun_until_hidden`
to turn the sun, move the panel and hide it with the cache warm.

For diffuse surfaces the resolve pass shares incoming light across a
gather cell. It sums the incoming direction weighted by visible intensity
in each colour channel. Each pixel projects those three vectors onto its
own normal. Distance and the lit side of each lamp are approximated at
the sample. Metals, two-sided materials, mapped lamps and lamps within
one metre keep individual evaluations. No light history is added.

For a landscape with more than 16 lights and a reduced gather grid,
[shade](../../../crates/render/shaders/cone_shade.comp) stores each
sample's position and geometric normal in six full-precision planes.
At 2420 × 1376 with a four-pixel grid these use another 4.76 MiB.
Overlapping [resolve tiles](../../../crates/render/shaders/cone_resolve.comp)
read those planes instead of decoding the same G-buffer samples again.
The exact fill path keeps the unrounded light and lamp shares.
One additional word per grid cell stores the irradiance gradient
(0.79 MiB at this size). Resolve uses it to restore diffuse relief on
normal-mapped surfaces. The gradient comes from the current gather.

On High, large landscapes on the four-pixel grid with more than 16 lights
fit their probe density inside 1920 × 1080 while retaining native camera
rays. The [measurement notes](experiments/native-shading.md) explain
how to count native edge repairs separately from the shared samples.

Every valid gather sample writes its first lamp slot each frame.
An empty first slot ends the list. On a patch without lamps or shadow
edges, resolve skips lamp merging but still weights the four samples by
distance and surface orientation. When all four normals match exactly,
the receiver computes the facing weight once. It shares a plane weight
only if the corner positions also agree on each axis where the normal
is nonzero. Each corner retains its own light and interpolation weight.
An unlit neighbour still contributes to the ground filter denominator.
Moving beams and blockers
still use the current receiver. Compare `CONE_MS shade`, `resolve` and
`fill` together.
Run `cargo test -p genos-render --test gate_presented landscape_sun`
to check the first frame after moving a beam or removing a lamp.

A point lamp just beyond a ribbed wall can catch a sliver of each rib.
As the camera moves, individual samples turn those slivers into flashes.
On steep faces lit from the front, the shadow ray can sample up to half
a pixel inside the visible edge at close range, capped at 15 mm.
Genos skips the sideways offset if it would move the sample away
from the lamp. At a rib joint that move can put the sample inside
the wall or rib. The adjoining face then blocks the lamp for part of
a column as the camera turns. The offset can narrow
a highlight smaller than a pixel. The lamp still uses the original
surface position for falloff and moving shadows.

Thin ribs can also cast shadows narrower than the space between lamp
samples. A single shadowed sample then darkens a column that moves as
the camera crosses the grid. On those same front-lit faces, the landscape visibility
ray starts 2 cm out from the wall. With a coarse grid this rises smoothly
to 6 cm as the estimated sample spacing grows from 2 to 8 cm. At a
frontal view the inset along the face grows toward half the sample
spacing, capped at 45 mm. At an oblique view it grows toward the full
spacing, capped at 65 mm.
This can omit contact shadows from shallow trim at distance. Full-resolution
gathers retain the 2 cm offset.

When the landscape ranks lamps, the coarse grid compares steep faces
using the geometric plane and limits the depth tolerance to 10 cm.
Otherwise the tolerance grows with distance until a post can share
shadows with the wall behind it. Samples with the same four ranked lamp
IDs in the same order can accumulate their visibility together. Where
the lists differ the resolve still matches lamps individually.

To check this in ae-world Play, strafe past the workshop with the lamps
on. Track a horizontal strip directly below the bay signs and a second
strip across the right exterior wall. Align each strip to the wall as it
moves. Look for alternating dark and light columns on individual ribs.
Track the red posts between the windows separately. A narrow flashing
band beside a post can disappear in the average for the whole wall.
Check the vent at arm’s length for retained shadows.

For a close daylight check, keep the point lamps on in ae-world. Set
the sun direction to [0, -1, -0.57735] for noon light. Use
a 1659 × 1149 view with the camera at [-12235.29, 208.85, -16444.88].
Turn from yaw 0.25 to 0.30 radians at pitch 0.07. Inspect the joins
on both sides of the downpipe by the LAND sign. Before the fix, dark
vertical dashes moved along the joins. Removing the point lamps cleared
the dashes at the same sun angle. With the lamps on, check that the
joins stay clear and the pipe bracket still casts a shadow.

On upward-facing diffuse surfaces the resolve pass filters incoming light
over a 3 × 3 neighbourhood of the gather grid before interpolation.
It rejects incompatible normals, offsets over 3 cm from the plane and
samples that require individual lamp evaluation. Each workgroup reads an
extra cell around its tile so adjacent groups compute the same result.
The grid matches the mesh normals. The normal map still controls how
each pixel responds to light. This keeps bumps in a gravel texture from
splitting a flat patch into separate surfaces at shallow viewing angles.

Within 12 m of the eye, a change in the strongest visible lamp between
matching ground samples sends the affected pixels to the fill pass.
It traces lamp visibility at each pixel. Beyond that distance the grid
softens narrow shadows. A change in a weaker lamp alone keeps the grid
result. A thin caster missed by every sample cannot trigger refinement.

To check the shadow of the AIR shelter post at Long Rise, use the night
lamps and a four-pixel gather grid. Place the camera at
`[-12221.0127, 209.26532, -16395.24414]` with yaw 2.55 radians. Tilt
from pitch -0.322 to -0.33 and then -0.55. Follow the shadow from the
concrete foot across the gravel. The edges should stay straight and the
stones should remain visible inside the shadow. Before refinement, the
shadow broke into darker patches as the camera tilted.

When the landscape supplies all the bounce and the surface ranks its
own lamps, the gather skips the probe calculation. Partial coverage still
uses probes for the remaining share. Probe views and picks keep the full
calculation.

To check for flashes in ae-world, use the night sky and moonlight from
Play with the workshop lamps on. Move the camera from
`[-12276,211,-16468.49]` to `[-12274.15,211,-16470.29]` at yaw 1.36 and
pitch -0.135. Compare the dark ribs above the lower pools of light and
the pole shadow on the gravel. Exclude editor light icons from the
comparison. In nighttime Play, face the wall at yaw 1.495 and pitch
-0.257 from near `[-12280,209,-16473]`. Check the upper cladding for
broad vertical bands and isolated bright spots as the player sidesteps.
The ribs should remain visible across a continuous change in brightness.
Repeat the movement without captures for frame timing.
Turning off the nearest pole lamp isolates its contribution.

A 96-second nighttime Play route through the AIR shelter, workshop apron
and back in ae-world averaged 60 FPS on an RTX 4070 at 2494 × 1376 on
High. The workshop segment averaged 50.3 FPS. Across the route 20 of
96 one-second intervals fell below 50 FPS. Measure without image readback
and compare the lamp rays, shade, resolve and fill timings in
`lighting.cone_stats`. Check the presented player and ground on a separate
lap since powered lamp counts alone did not reveal the dropout.

Run `cargo test -p genos-render --test gate_presented a_near_lamp`.
The presented image must stay lit across a panel after 70 weaker lamps,
darken behind a blocker and stay smooth after the camera moves. The
`landscape_sun` knockout removes the landscape shadow trees.

For an unmapped point lamp, the renderer can reuse the previous frame’s
voxel visibility when the light list, voxel field, probe cell, sample
position and surface normal still match. A change in point light position
or colour invalidates that reuse. Mesh shadows and moving occluders still
use the current frame. Test with
`cargo test -p genos-render --test cone_stability an_unmapped_lamp`.

Ground snapshots cover the local clip and selected distant regions.
Animation outside all those bounds leaves the ground snapshot valid.
Moving meshes retain their [current shadow trees](../renderer.md#project-view-limits).
Their motion alone does not invalidate cones traced through the voxel field.

In Play, a short step near a region boundary could remove the workshop's
bounce for the entire background build. Replacing the directory used to
evict every region that needed a refresh, even before the first upload.
The allocator now reserves the nearest resident region covering the
predicted camera position while it places the new data. The active
directory keeps regions whose bytes remain intact until the swap.
A budget change or a cache too small to hold both copies of the leading
region can still require immediate eviction.

Run `cargo test -p genos-render --lib nearby_light_stays_readable`.
In ae-world Play, step backwards about 2.5 m from the workshop and stop
for six seconds. Repeat in the other direction. Compare the same patch
of the wall while stationary, including the interval between
`next_buffers=4` in the session log and the next field swap. A count of
bright speckles alone misses the change in brightness across the wall.

A light change runs all landscape bounce stages in the first frame.
The next three frames refresh probe history. A new field that arrives
during those frames still gets current lighting. To check a hard change,
run `cargo test -p genos-render --test gate_presented hard_day_night`.

On High, landscape views with more than 524,288 two-by-two gather cells
use four-by-four cells and at least 16 pixels between probes. This limits
lighting samples as resolution grows. Fine shadow detail and output
resolution stay unchanged. Unmatched surfaces get a separate gather.
Custom settings keep the specified sampling grid.

When a terrain horizon is active, indirect probes gradually spread from
100 to 200 metres away. On High with four-by-four gathers and ranked
lamps, they can spread earlier across any surface. The spacing increases
as the nominal probe footprint grows from 25 to 75 cm. The wider of
these two rules wins, so they never exceed twice the nominal spacing
together. A narrower field of view pulls samples closer together.
A scope or independent sensor keeps the original horizon rule.

This leaves more probes available near the camera without changing the
gather grid, shadow rays, lamp updates or output resolution. Compare
`lighting.cone_stats` at a fixed camera with a moving run. Fewer probes
can save tracing time while leaving reconstruction time unchanged.
Check gaps in the canopy and the light on the ground in the same frame.
Moving leaves can change those shadows between captures.

To check for black patches that follow the camera, compare Bounce with
Coverage and inspect each cascade in `lighting.cone_stats`. Red holes
that coincide with nonzero `dropped_compact` indicate probe overflow.
The Assault Element regression `terrain_light_coverage_in_flight` looks
across the packed regional terrain at 1024 × 600 from about 103 metres
above the pad. The first cascade used to drop 23,568 of 65,554 requested
probes there. Check that no cascade drops probes.

## Moving spotlights

Use `Scene::aim_spotlight(index, direction, half_angle_degrees, range_m)`
on a point lamp. Set its position with `Scene::light_mut`. The axis uses
world coordinates. The half angle can be 0.1 to 90 degrees. The light
fades near the edge and over the last fifth of its range in metres.
An invalid aim returns `false` and leaves the previous cone intact.
Read the current cone with `Scene::spotlight`. Call `Scene::clear_spotlight`
to restore the point lamp.

For a vehicle lamp, use `Scene::aim_headlight` with the same arguments.
The half angle sets the main beam width. Its intensity falls gradually
into the foreground and to either side, reaching zero at 90 degrees.
One source casts one shadow. A separate dim cone can leave a dark gap
where its pool ends before the bright beam reaches the ground.
Run `cargo test -p genos-render --lib foreground_rises` to check that
the road brightens continuously from the bumper into the beam.

The game supplies the aim at runtime. The scene file stores the original
point lamp. The cone renderer evaluates the direct beam at each visible
receiver. With three or more beams, a 16 × 16 horizontal grid selects
possible sources. Each cell has as many 32-bit masks as needed. If the
scene buffer has too little room, the shader checks the full list.

With bounce enabled, five rays sample the centre and main lobe of each
beam every frame. The first surfaces return diffuse light to receivers
within 8 m, with a smooth cutoff over the last 2 m. A visible mesh hit
uses the current surface colour when depth and normal agree. Other mesh
hits use the diffuse colour stored with the landscape instance. This
adds one RGB9E5 word per software instance. Flat surfaces use their
assigned colour. Meshes with vertex colours use the mean weighted by
triangle area. [Distant plants](../foliage.md#leaf-surfaces-and-lighting)
share this calculation. Analytic hits supply their own colour.

The landscape importer averages each RGBA tile once, in linear light.
It removes the metallic share before averaging. The beam uses the
tinted average for off-screen hits. The distant GI grid can use it on
fixed, uniformly tinted meshes where a complete texture repeat fits
one sample. A narrow strip still reads its texture. The visible material
keeps its mip chain, normal map and roughness. For compressed blocks
without CPU texels, beam colour uses 0.35 times the tint and diffuse
share. A mean can miss local variations such as a stripe.

The software tree checks live tint, surface and atlas changes along with
poses. A change refreshes the beam colour independently of the hardware
mesh. The distant grid checks the source before reusing the imported
average. Check with `checkerboard_reflects_linear_light_without_neighbor_bleed`
and `cached_landscape_keys_follow_live_edits_and_visibility`.

Small reflectors can fall between rays. The broad headlight spill
contributes to direct lighting. Fog and particles still use point lamps.

Beam samples never enter the retained multi-bounce field. The first
rendered picture after a change uses current direct and bounced light.
TAA rejects mismatched history within both the old and the new reach.
A point lamp edit can affect the whole field, so TAA checks the whole
view. Moving shadow maps update immediately. Refinement of a stationary
shadow edge can blend for at most 33 ms. A frame longer than 33 ms can
still delay presentation.

The old beam test could pass while the wall beside a red floor received
no reflected light. Run `cargo test -p genos-render --test gate_presented
landscape_sun -- --test-threads=1 --nocapture` to check the direct target
and reflected wall. The wall test puts 34 other beams ahead of the one
being switched, redirected, blocked and removed.

## Moving projectors

A game supplies up to two `genos_render::Projector` values in
`World::projectors`. Update the list with the source pose before each draw.
Clear it to switch off both lights. `origin` and `direction` use world axes.
`color` is linear RGB. `range` limits distance along the axis in metres.
The footprint radius in metres is `radius + distance * spread`.
A spread up to 0.004 gives a bright mark even on dark paint.
At 0.04 and above, the surface colour and angle determine the response.

The renderer appends 48 bytes per projector to the scene buffer.
`gbuffer.frag` checks the light cone at each visible opaque surface.
Inside the footprint a shadow ray checks the analytic scene and its proxy
shapes. Mesh detail absent from those shapes can leak light. Thin glass
and first-person surfaces marked `MAT_VIEWMODEL` receive no mark.
The contribution enters the emission channel before lens sampling.
It adds no indirect bounce and needs no cache update or separate render.

In `genos-lighting`, `lighting.projectors` reads the active list.
Submit the same list as `items` to restore it. Use `items: []` to clear.
Compare `capture` and `luminance` with the source on and off. For a missing
spot check range, axis and shadow geometry. Replay the room check with

```sh
target/debug/genos-lighting --headless --menu hidden --scene room --size 640x360 \
  --out genos-debug/projectors --script debug/lighting/scripts/gates/projectors.rhai \
  --report genos-debug/projectors/proof
```

The four pictures in `shots/` show the wall, both lights, the narrow mark
alone and the original wall. The presented-frame test
`projectors_follow_the_light_and_clear_when_removed` measures each change.

- Replicated state is empty. The game can replicate the source action.
- The game owns the pose and activation of each light.
- Prediction and rollback use the list from the current draw.
- The same source list and scene determine the projected footprints.
- A headless server needs no projector state.

## Missing history (as of 2026-10-12)

- Engine chat read from an export covering positions 33-3359 (Sat 10 Oct 11:53 to Mon 12 Oct 22:52). Not read: positions 0-32 and the gaps 80-94, 160-162, 240-248, 320-349, 480-488, 720-728, 800-804, 960-961, 1040-1052, 1200-1208, 1280-1281, 1360-1365, 1440-1447. Tool results were skipped; user messages, messages to Anthony and subagent reports were used. Long reports were read in part, so some figures inside them may be missing.
- Before 10 Oct and Chief-side decisions: from Chief's notes (git, Chief's brief and memory; Chief's executor had no memory search, items marked [uncertain] are kept as such).
- Chat from about 05:40 to 10:35 on 12 Oct (S63-S68 work) is mostly absent from the export; those entries rest on git and the doc.
- S75, S76, S77 detail now comes from the chat reports; S70A-C and S71 have git only.
- Scene, GPU and resolution are recorded only where an experiment file says so.
- Screenshots and videos are referenced by name only, not copied.

## From Chief's notes: decisions and rules

- GI design and ADR 0012 (7d35edd, 10 Oct 03:12; Anthony's answers b7b8ea7 03:27): Lumen-informed but aim to beat Lumen; stop when complete so Anthony can judge; lighting ~200 MB VRAM soft budget (Ultra may exceed); hardware floor newest 80% of the Steam survey, Low tuned for GTX 1060 / RX 580, Vulkan 1.3, 4 GB VRAM minimum; Steam Deck a target but untested; test machines zanven-pc (4070) and his MacBook; mesh SDFs and cards prebuilt at build time (configurable); emissive surfaces required, including texture-driven partial-mesh emission (639ab44).
- v2 design rules: only finished values are published; fixed ray patterns; each ray answered by exactly one system; screen probes plus surface cache; software SDF plus hardware ray queries; world probes for the far field only.
- GI is on `master` (merged from the former `gi-v2` branch in PR #54). Phase-1 commits (13e02fe glTF, a22b1c8 BVH, 977ea71, e5cb9ba SDFs/cards, 84c303d) were already on master before that merge. Precomputed transport for the old master path was dropped.
- v2 became a separate frame path (1a2229f, ec658c5, ~05:30 10 Oct) because the NVIDIA compiler hung with the tracer inside the existing shaders.
- Proposed, not answered [uncertain status]: rewrites on their own branch with master fixes-only (P7); design doc before a new subsystem (P6). Approved (P9): visual results come with screenshots someone looked at; numbers help bots judge faster. Postmortems go to the shared file (P10).
- zanven-pc etiquette: bench lock ~/genos-bench.lock and split/lock_run.sh, one time-limited window; low GPU priority, short submissions; must not freeze the desktop; exclusive fps windows Fri-Mon 05-10 and Tue-Thu 05-15 AEDT; never touch his input or processes.
- Open (P3, unanswered): per-light layers, a 3-6 bounce slider, three proposed lighting locks [which three uncertain], neural radiance caching as an optional RTX 20+ tier (ruled out as v2's core on 1060-class cards, 9 Oct), weekly paper reading. Also open: Anthony's tail estimate for remaining bounces, last x r/(1-r), kept only if it lowers reference error; what the first-principles research track covers [uncertain].
- Backlog (ge-* todo items) [dates uncertain]: fast settling (100-200 ms, all lights in one trace, GPU timing breakdown, bright corners and box feet); stress scene controls; settings struct and presets; 16-bit float pipeline, HDR10, bloom and glare; per-mesh PBR metal/rough (glTF-compatible) with saving loaders; probe specular and rough reflections; froxel fog, volumetrics and god rays; planar mirrors, portals, water with SSR plus probe fallback; 500+ fps from 4070 timings; smart layering for static lights; box-foot contact strip. The accepted design for specular reflections, planar mirrors, portals, and water is [reflections-design.md](../reflections-design.md) ([ADR 0019](../../adr/0019-reflections.md), accepted 2026-10-26).

## Current state (2026-10-12)

Master (former `gi-v2` tip lineage) at 8c763bb2 (S78P era): still 8.21 ms / 105 fps, moving 18.7 ms / 51 fps (RTX 4070, stress scene). Pipeline: two-layer surface cache (layer 1 traced texels with MSME accumulator; layer 2 SVGF a-trous + pull-push, never fed back), world radiance cache (25 cm cells) for ray hits, sparse screen probes with held strata and check rays, Lumen-style texel direct-light cache for GI hits, per-pixel traced direct light reused in quiet frames, A-SVGF same-seed checks gating rays.

Plan for moving lamps and moving assets (not yet built; measurement first): [dynamic-perf-plan.md](dynamic-perf-plan.md).

## Principles and rules (Anthony)

- Quality first; a change that saves no measurable time is not pushed, and no change may add visible noise or tearing.
- Every step: benchmark still and moving, pop, brightness, VRAM, and a moving-shadow smoke test with screenshots actually looked at (postmortem after S77B).
- Pop-in is fine if the screen fills near-immediately; no display smoothing (S71E/F). Lighter smoothing is dropped for now.
- Camera decides residency and update order only, never texel size (S57).
- Uniform low or uniform high beats a patchwork (S72J); layer 2 never feeds layer 1 (S72P).
- Must scale down to a GTX 1060-class GPU: nothing depends on a minimum ray count (S72S).
- Follow the papers; any departure is flagged as a deviation and listed below.
- Checks run every frame; no "nothing changed" skip without a check (Anthony 16:11, S74A).
- Always spend some budget on spread-out checks so quiet areas that should not be quiet are found.
- Probes must not be woken by the shared averaged field; only by real neighbour change, spread by ring tests with group-test splitting ([WAKE](experiments/WAKE-neighbour-wake-design.md)).
- Off-screen pre-fill and its S-curve lag bound wait until there is spare performance.
- Test rules (10 Oct): every moving test soaks and records a settled frame first, ends soaked, and returns movers to the start; short tests for one situation; a test must fail on the build that shows the problem before it is trusted; hand-validate new checks, then spot-check ~1%.
- GI v1 is the stability floor, not the goal; the target is the path-traced reference (11 Oct).
- GPU-resident design: frequently used data stays on the GPU at fixed locations; the CPU sends only small changes (12 Oct).
- Whole-image consistency beats local sharpness; quality changes only at logical boundaries (12 Oct).
- Lighting VRAM may grow if it cuts per-frame compute; total should stay fixed rather than scale with the scene (12 Oct).
- Never skip lighting on an assumption; verify with an extraordinarily cheap check every frame (12 Oct).

## Names

The sparse cascade (19 Nov 2026) is the intent in [sparse-radiance-cascades.md](sparse-radiance-cascades.md). Level 0 is the picture. Coarse world cells are the upper levels. GI v1's radiance cascades stay removed.

Cell-only bounce (19 Nov 2026) is the intent in [cell-only-bounce.md](cell-only-bounce.md). Bounce is the 25 cm SH cells, read at the true normal. The 12.5 cm texel pool, the fine band, the screen denoiser, and the separate mover texel pool are removed by the commits that follow that note. This list of deviations stays until those commits land.

The surface light cache and the world cache are one cache ([glossary](../../lighting/GLOSSARY.md)). A cache entry is one hashed surface patch. A slot is only its storage index. `world_cache`, `world_cell`, `world_refresh`, and `world_stale` are the current keys. Moving them under `surface_cache.*`, and keeping the old keys as deprecated aliases, is step 1 of [RENAMES.md](../../lighting/RENAMES.md).

The device sizes that table from the launch preset before a scene exists. `--preset` wins, and `GENOS_LIGHTING_PRESET` applies only when that argument was omitted. A fallback launch does not allocate the million-slot table. lavapipe keeps a freed High table until `vkDestroyDevice`, and that release misses the 100 ms quit budget.

## Deviations from the papers (summary)

- High, Medium and Low use [cone-traced cascades](cone-traced-cascades-plan.md) in the renderer. The [renderer visibility checks](experiments/WALL-renderer.md) keep indirect light from crossing solid walls. The [world layer](experiments/RANGE-renderer.md) supplies bounce out to 120 m. The [Room replay](experiments/ROOM-lamp-drag.md) covers lamp-map refinement during a drag, the world layer’s outer edge and the original wall glow. [Motion and wall tests](experiments/MOTION-lighting.md) revisit that corner and isolate leakage through a closed wall. [Lamp map timing](experiments/RAYS-lamp-work.md) covers shared silhouette rays and the exterior floor leak. [Lamp shadows and wall visibility](experiments/STEADY-lighting.md) measures the local fixes and their GPU cost. The CPU prototype is in `debug/single-frame-cascade/`.
- Sparse cascade (Freeman, Sannikov, and Pitt-Francis, arXiv 2607.20384; Osborne and Sannikov, arXiv 2408.14425), in [sparse-radiance-cascades.md](sparse-radiance-cascades.md). The papers trace a cascade volume. This reuses the world-cell hash and the software tracer. There is no hardware ray query. Level 0 is a screen-density hash rebuilt from the G-buffer, not a probe brick kept across frames. The directional store is SH-L1. The 25 cm cell the merge reads keeps the trace from the ray epsilon out to 200 m. The papers start level 0 near 1 m. A cell at least twice 25 cm has a shell from `2^level` to `2^(level+1)`, and the last shell runs out to 200 m. Applying that shell before the merge sums it raised wall splotch from 0.049 to 0.084, so the trace stays the full range. The merge's nearer term is that full integral. Beta is 0 while it exists, and the parent shows only when the nearer sample is missing. A cache ray is not a product pixel, so distant lamps stay in the cell shade. Screen pixels keep the sun and the four brightest near lamps (`RESTIR_EXACT_NEAR`) exact, and take every other near lamp from the cascade visibility table. A pixel's exact shadow samples the lamp disc; that sample is not this conversion. Picture compose loads the per-pixel level-0 word written after the lattice fill. It claims a 25 cm cell only when that word is empty. It does not walk the hash. That walk faults lavapipe. The publish pass does. The lattice holds 16384 records, so a room evicts the farther surfaces and the lattice read is empty while the world cell still has samples. The nearer sample is the confidence-weighted lattice sample. The centre counts twice, each face neighbour out to 6 cells counts once, and a parent ring mixes in by the centre's trust (its sets over a full cell). A young centre keeps the parent. A full centre keeps the weighted sample. Showing the centre at full weight measured wall splotch 0.056 to 0.059 against the 0.053 gate. Compose does not walk. A camera move does not rebuild the lattice. The opening, the 32-frame refresh, and a mover's reach still request it. A miss reads that cell, then each coarser size until one passes the plane, facing, stale, and empty gates. A camera move inserts voxels that have no ray and no stored coarser cell yet. Those read the fine cells already traced on that surface, then one neighbour cell toward the image centre, one hash of that surface, in the same frame. Beta is 0 while the nearer sample exists. Black only when none of those has data. A 4070 shot of the room behind the lit room shows thin lit slivers at the wall-ceiling and wall-floor junctions and a lit floor patch by that wall. The rest of that room stays black. That leak is known and is not this read. The 1-in-10 wait is gone: every resident cell is due every two frames. The burst is the preset count, not a live-cell scale. The mover texel pool is deleted. The reach pass does not walk the change-list disc. The picture does not swap in a coarse cell. A bounce ray that hits an empty texel still reads the world cell. GI v1's radiance cascades stay removed. Replicated state: none. Authority: the machine that shades. Prediction / rollback: none. Determinism: the same pose, the same G-buffer, the same lamps, and the same cell keys produce the same level-0 insert and the same merged colour. Headless server: a server that does not shade leaves the cascade uncomputed.
- Pixel exact shadows sample a disc (Pharr, Jakob, and Humphreys, Physically Based Rendering, uniform disc sampling, pdf 1/(π R²)). A point lamp's radius is `LAMP_RADIUS` (0.1 m). The sun's is the mean solar semi-diameter `SUN_DISC` (0.00465047 rad) at the 80 m target. One sample per exact light per frame. The stored mean is that sample's visibility times the centre irradiance, so a fully lit pixel keeps the point-lamp energy. Departure: the irradiance stays the centre point formula. A spherical emitter would change the unoccluded falloff and the hall luma. Hits, cache rays, and the flame stay on the centre. The weighted sample and the tail are one sample of that same disc integral, so their ray is the disc too. The exact-lamp mean does not absorb them: the lamp changes every frame. A single sample's visibility flip does not reset the mean. The mean drops when the surface fails the depth test (relative 0.02 and 0.05 m) or the normal test (dot 0.9), when the unshadowed sum appears or vanishes, or when the stored mean is non-finite. A usable pair is reweighted by the unshadowed sum now over then, and the count shrinks by one minus the min/max confidence. Near a mover the count is at most `LIGHTING_SC_MOVING` (2). The count stops growing at `RESTIR_MEAN_CAP` (4096) and one sample still folds in. A short relative disagreement past 0.75 shortens the count by that fraction, so a shadow that arrives after the cap is not frozen. A frame with no exact light still records a vanished sum, so the same sum coming back does not reuse the old penumbra. The radii are the physical constants, not a slider. Failure modes: a penumbra wider or narrower than the disc, and a frame step in that band. Probe: `cargo test -p genos-render --test penumbra`, the presented-frame gate `the_penumbra_is_in_the_presented_frame` (knockout `lamp_disc`), direct view (`ViewMode::Direct`), and `LIGHTING_MS` `light`. Replicated state: none (the mean stays in the shading machine's buffer). Authority: the machine that shades. Prediction / rollback: none. Determinism: the same pose, the same lamps, and the same frame index draw the same disc point; the mean is that sample folded into the stored count. Headless server: a server that does not shade leaves the mean uncomputed.
- The MSME step follows Barré-Brisebois et al., Ray Tracing Gems ch. 25, `MultiscaleMeanEstimator.hlsl`. The firefly clamp (`0.1 + short mean + sigma * deviation`) is biased. `surface_cache.firefly_sigma` defaults to the listing's 8. Zero keeps the `0.1` floor. Variance is one scalar, not `float3`, weighted with the listing's Rec. 601 `(0.299, 0.587, 0.114)`. The hold path uses Rec. 709 `(0.2126, 0.7152, 0.0722)`, keeps its own clamp of 8, and does not read `surface_cache.firefly_sigma`. A newborn starts at short mean = long mean, inconsistency 1, vbbr 1, and variance `(0.15 * luma)^2`. The first 16 sets blend at most `1 / (n + 1)`. After that the listing's catch-up keeps integrating; a still texel does not freeze. The short mean and the long mean integrate the unclamped set. The listing's clamp drops a small emitter's rare hits from the short mean, and catch-up then replaces the long mean with one later set. The clamp still limits the stored variance. Catch-up divides by the wider of that moment and the set's own, so the gap is not a change. A mover raises the blend to at least 0.5, including after the A-SVGF lambda mix, and a lamp delta is capped at 0.9. A noted lamp (moved, recoloured, or out) takes the new set whole, so lambda cannot hold old bounce light at about 2.5% a round. The drain flag does not. It also arms when a still cache's sample and held sums disagree. Once a texel has 16 sets and has been filtered, a held camera keeps that wavelet and that pushed field. The first 8 frames do not take the hold. A new sample can still move the mean by more than one percent; rerunning the 5×5 on those quiet texels was the steady filter. A host hash change after frame 32 that is not only occluder motion drops the hold for the whole picture for 16 frames. A lamp is that change: the catch stays the whole picture, with no frame of lag, because bounce from a lamp reaches cells outside the lamp. Occluder motion marks the 32 px tiles its before and after bounds cover. A tile outside that disc joins when at least 128 of its pixels change direct shade by a quarter or more, or when a world cell's projected square covers the tile and the cell's new sample is that far from its mean. A running estimator also has to clear the cell's own noise. A fill cell stores the squared residual of the raw sample against the stored mean. Outside the mover that sample has to clear thirty-two standard errors of the residual. A cell with no residual yet stays quiet; that sample is the seed. A cell the mover reaches joins while the mover is listed. A cell on or behind the camera covers nothing. A square of half the picture unholds the picture. The one-percent hold fires on the stochastic relight in nearly every tile, so one pixel does not join, and an exact packed compare is not the test. A sphere behind the camera, on the camera, or entirely off-screen, a disc union of half the picture, or a change that is not only occluders, unholds the whole picture. The mask is one pass. The wavelet loads one bit or projects one world point. The 240-frame keep list stays the attach list. Replicated state: none (the mask stays in the shading machine's key buffer). Authority: the machine that shades. Prediction / rollback: none. Determinism: the same spheres, camera, shade step, and cell footprint mark the same tiles. Headless server: a server that does not shade leaves the mask uncomputed. Per-texel walks of the lamp ring, the change list, and the mover spheres overflowed lavapipe's shader stack inside the hash wavelet. A direct sample is compared with the last marked value, per channel, so a ramp under one percent still marks and a dim channel cannot drop out. Maintenance, the lattice walk whose colour is thrown away, waits with the hold. Compose keeps the bounce it stored on the last full walk and adds the new direct, so a marked block that the change does not reach does not walk the cache again. A cache clear zeros that store and the next three frames compose the whole picture, because the clear frame's walk is empty and holding it leaves the previous picture on screen. A texel that has never been filtered still runs. The 32-frame pass is the drift under that epsilon: it applies the mean the hold skipped, redraws the cells, and stores a new bounce. A camera move does not take the hold. Relight phases and the push idle phase hash the cell key, not the storage slot. Two cells that probe the same window take slots in workgroup order, and a hash of the slot relit the same cell on different frames from run to run. `surface_cache.blend` forces estimator bit 20 and the hold bit (bit 30).
- The mover texel pool, its table, and its buffers are removed. A mover is a G-buffer sample and a world cell. `surface_cache.attach_movers` and `surface_cache.mover_texels` still parse and are not read by the device. The reach pass does not walk the change-list disc. [mover-attached-cache.md](mover-attached-cache.md) is the removed design.
- Every resident cell is due one coverage ray every two frames. `surface_cache.fill_floor_rate` is ignored and logs a warning. The ranked burst stays the preset count. The ranked burst is split equally across the four screen quarters. Off-screen cells take `fill_offscreen_floor` of that burst. Inside a quarter, rank is closeness times remaining error and measured change, and an off-screen cell ranks at a quarter of an on-screen cell at the same distance and value. A world cell uses one history rule. A junk mean adopts a usable ray with a short count. A non-finite ray leaves a good mean alone. When both are usable, the ray's share is one over the count plus the ray, and a ray outside the stored spread shortens that count by the fraction of the gap past the band. The allocator value ranks the burst and does not cap the blend. Nothing replaces the mean outright. The sun share uses the same 1/16 floor on a mover and on a still cell. The lattice multiplies the stored mean by that share. An empty cell keeps the ray it just traced. Compose reads the lattice every frame. A 12.5 cm texel refreshes its allocator value with the same agreement test as a world cell. Leaving that value to decay sent the burst to the 25 cm parent, which compose does not read. Cell size is distance from the camera. A cell a mover is changing takes one floor ray every frame; fill header word 6 counts those rays, and the part of that count past the 1-in-10 share comes out of the burst. A mode-3 texel on screen is claimed at any distance, because compose reads that texel there. An off-screen claim past the level-0 leash is refused. An on-screen cell past its leash stays; coarsen and evict run on the off-screen copy and merge it into its parent. Refine stores the parent's radiance, unscaled, as the child's mean at one set and sets the child's value to 1. A world cell under a mover keeps its mean. Replicated state: none. Authority: the machine that shades. Prediction / rollback: none. Determinism: the slot index and the frame pick the floor ray. Headless server: stores the settings and runs no picks.
- `surface_cache.ray_budget` 0 keeps the fixed ray lists for modes other than the world cache. A total already under the budget is unchanged. Over the budget, the dispatch lists are scaled down and the floor's leftover entries are given back. A list that had work stays non-empty when the ceiling can hold one 16-ray entry per non-empty list. `surface_cache.dormant_rays` is a whole number of fresh rays per frame, 0 through 16. 0 keeps one sweep in eight. 1 through 16 trace one new 16-ray entry every `ceil(16 / rays)` frames.
- Stage F2 (Anthony 11 Nov): world mode 3 spends `surface_cache.fill_budget` every cache round (High 100,000, Medium 50,000, Low 25,000). It is a target, not a ceiling. `0` traces no cache rays. The screen takes about one need-weighted pick per `fill_tile` (8 on High). `fill_offscreen_floor` (0.25) stays on a 360-degree clipmap: 25 cm within `fill_lod_near` (8 m), doubling to `fill_cell_max` (4 m), then that size out to `fill_far`. Cells are created `fill_look_ahead` (0.5 s) ahead of the player. The keep radius is `fill_leash` (1.5) times the create radius at every level, including `fill_far`, plus the look-ahead distance. A cell past its level's leash coarsens before it is dropped. This brings a player-centred cell size back after S57. S57 still holds for screen texels, which stay 12.5 cm. The leash is the hysteresis S57's rings did not have. The off-screen share ranks resident cells by closeness times remaining error, and `fill_far_share` of the budget is reserved for cells at `fill_cell_max`. Rays left over discover a surface with one primary from the player; the hit claims the clipmap cell and the primary is not folded. The sample is a cosine-weighted hemisphere ray from that cell on a later round. The one scheduler thread reads three 64-bin histograms. Tiles and the 16384-bin off-screen table are parallel dispatches. `gstats.pad2` is the serial iteration count and `gstats.pad3` is the histogram group count. The frame's rays into one cell are summed, then folded once, as one cache sample (the due-list's 16-ray entry) with that pass's dark-fill weight. A second stratum from the hit is not in F2. The resolve folds the frame's rays into MSME with weight `n / (rays + n)` while `rays < fill_warmup` (16). After that the listing's catch-up stays, and the weight does not go to zero. The 64-ray quarter commit is gone on this path. The shown weight still counts in sets (`rays / 64`, at least 1 once a ray has landed) so trust stays on the set scale. Cells use the same n-ray mean and update SH-L1 with it. The dark-fill cubic weight was per set; a single ray does not use it. One writer per slot per frame lands; extra rays that hit the same slot wait. `fill_change_weight` scales the measured-change term. `fill_check_rate` is the check block (stage F3). The host still skips the cache round once a still scene's change has been under the settle threshold for `LIGHTING_SETTLE_FRAMES`. The scheduler itself has no settle mode. On-screen cells still warming hold that change open. Off-screen deposits do not. Replicated state: none (picks and deposits are the client's frame). Authority: the machine that shades. Prediction / rollback: none. Determinism: hashes of the cell and the round, and one writer per slot. Headless server: stores the settings and runs no picks.
- An upper cascade cell is a long running mean, and it takes a new estimate faster only when the scene reports a change under it. Until 23 Nov 2026 a refresh that differed by more than 0.9 of the cell's irradiance replaced the cell, and a dim cell's refreshes differ by that much by chance. A parent cell also keeps its seat: the last level-0 voxel to write it used to win, a race. Both made soft patches of bounce light come and go on a still picture. A level-0 voxel keeps last frame's seat and normal as well, and the change signal leaves the camera out, so the patches do not crawl while the camera moves. A changed cell takes the fast rate only by its lamp share (the part of its light that is lamp light leaving the surfaces its rays hit) and one eighth of a refresh otherwise, so a room no lamp lights does not show ray noise while lamps move elsewhere; that room follows its light in seconds (`make moving-lamp-gate`). A pixel reads a voxel only within half a cell of its own plane, and a voxel at the end of a surface seats 3 cm onto it: a roof seam no longer lights the top of the wall under it, and the foot of a wall no longer reads the sky from under the floor. The rules, the numbers, the failure modes and the probes are in [sparse-radiance-cascades.md](sparse-radiance-cascades.md), under History and Voxel seat. Replicated state: none. Authority: the machine that shades. Prediction / rollback: none. Determinism: the seat no longer depends on thread order. Headless server: a server that does not shade runs neither.
- A static glTF level is traced as one level field ([glossary](../../lighting/GLOSSARY.md), [Bake](../bake.md)): one merged distance field at a 6 cm voxel with per-brick albedo. Lumen merges mesh fields into a camera clipmap for long rays only and keeps per-mesh fields near the ray origin. This uses the merged field at every distance and has no clipmap. Failure modes: a wall thinner than a voxel pair leaks, a hit takes the wrong brick colour, and a moved part keeps its old shape in the field. Probes: `capture.compare` against the glTF path reference (`geometry: shapes+gltf`), the direct view for shadow shape, and `GPU_MS` / `LIGHTING_MS` for the march cost. Replicated state: none. Authority: the machine that shades. Prediction / rollback: none. Determinism: the same triangles and settings bake the same bricks. Headless server: a server that does not shade does not load the field.
- The G-buffer pass tests depth EQUAL against the depth pass and writes no depth. With LESS_OR_EQUAL and depth writes, early fragment tests stored the depth of an alpha-masked hole before the shader discarded it; the surface behind then failed the test and its record stayed empty (all ones: white, at full emission). In Sponza every leaf hole was a small emitter at the top of the range, and bounce rays that met one flared a patch of the room for a few frames. Probe: the normal and depth views show such a pixel white.
- A one-sided surface seen from behind is the inside of a solid. The G-buffer stores the back's normal and a black albedo for it, and no emission. With the vertex normal, the front's, the back of a wall showed the light on its other side: from inside the void behind Sponza's gallery vaults the void was lit by the sun and the lamps. The test is the vertex normal against the face's own normal turned towards the eye. A two-sided material is not changed. Black, not only the turned normal, because a level field is an unsigned shell half a voxel to each side and a ray that starts 2 cm behind a lit wall steps through it; the light cache behind a wall can still hold that leaked light, and nothing draws it. Failure mode: a mesh whose vertex normals point away from its visible side draws black. Probe: the albedo and normal views.
- A glTF triangle whose `u` is negative is shifted by a whole number at load. The shaders read a negative `u` as "no uv". Sponza's tiled floor ran to u = -1.89 and drew untextured and black.
- A masked or blended material with a metallic-roughness texture shades with that texture's mean metallic. Its atlas alpha is the cutoff test, so there is no per-texel metallic there.
- Pixels read surface-cache texels directly (Lumen reads the cache only at ray hits).
- The lit-from offer keeps the claimer's plane. The offer word stores the two tangent offsets; `lighting_sc_offer_hit` writes them onto the plane the claim stored (`lighting_sc_centre` projects the cell centre onto that face). The cell centre itself is up to half a texel off the face. A ray from that centre starts inside the solid when the centre falls behind the face.
- ADR 0039 stage 3 (`surface_cache.sh_texel_detail`, on for High and Medium) seeds an empty fine world texel from the trilinear neighbour read of the 25 cm SH cells, evaluated at the texel's true normal. A missing, empty, stale, back-facing, or off-plane corner is left out and does not darken the blend. The read does not allocate and does not write the cell. Wright et al., Lumen, SIGGRAPH 2022, seed a card from the world radiance cache; this seed does not feed back into the cell. A pixel whose displayed indirect is that read shows the world cache. Screen-probe place, trace, gather, and filter are removed.
- ADR 0039 stage 4 (`surface_cache.sh_texel_ray_cut`, on for High and Medium) drops a fine world texel's own rays when that same live neighbour read is complete and the accepted corners agree within `LIGHTING_SC_SPARSE_RATIO`, the sparse-edge split already used when keys disagree. The stored seed is not an operand. Agreement here is Rec.709 luminance within that existing ratio. A 25 cm cell is the source and is not skipped. The read does not write the cell, so there is no cell-to-texel-to-cell loop. Contact, corner, and thin-wall picture gates stay parked.
- The fine band (`surface_cache.fine_lod_create` 6 m, `surface_cache.fine_lod_drop` 8 m, `surface_cache.fine_lod_lookahead` 2 m on High) claims 12.5 cm texels for surfaces a 25 cm cell already hit, by distance from the player, in every direction. The size does not change with distance. The drop distance is farther than the create distance. Lookahead stretches the band along motion and a turn. A still view does not. An off-screen fine texel past the drop distance is freed. The fill visit spawns the four children of a cell the frustum cannot see, and marks each one, and the parent, in `SHOWN.y`. That mark is not the estimator sample-count word. A failed claim leaves the parent unmarked so the next visit tries again. A marked child outside the frustum is a candidate in the tile-fill histogram under `surface_cache.fill_budget`. It does not take the cold-start rank, and it contends for one off-screen bin in eight. A child in every bin outranks cells that have already started filling, and the presented frame stops moving toward the path reference. A child the frustum can see claims its parent and takes no ray. At spawn, and again while the child is off-screen and short of four own sets, it stores the on-plane 25 cm cells' irradiance and variance as a prior: bilinear when those cells agree, the nearest cell when they disagree by the sparse luminance ratio. Off-plane corners are left out. The radiance is not clamped. The birth frame often runs before the parent has a sample, so the prior is replaced when the parent has gained a set, and it stops tracking once the frustum can see the child. A zero own-count used to leave compose trust at 0, so the pixel stayed on the coarse cell. A child that holds a prior has trust 1, and the pixel shows the blend from the first visible frame. The prior counts as at most four sets, and that weight fades as the child gains sets, so a settled parent cannot stay in the blend. At four own sets that pass stores the child's own field and clears the prior mark, on screen or off. Later off-screen samples keep that store on the current own mean until a pixel shows the child. Once a pixel shows the child, the screen filter is the fine wavelet. A retired child does not fill missing weight from the 25 cm cells. A neighbor that still holds the prior is not a tap, and the tap radius is the child's own luminance fraction. The prior's sample count stays out of the child's own sample count. The rank of a world cell is closeness times remaining error and measured change, and a lower shown count outranks a higher one while the count is under 48. A band child's packed word is that priority bucket without the cold-start rank. A screen texel the band did not spawn claims its parent and takes no ray. A band child's picture is that blend, stored in the filtered field. Other texels keep their own field and are not mixed back toward a parent seed. A create distance of 0 creates none. `LIGHTING_CACHE_SLOTS` is specialization constant 1 outside compose and stays 1,048,576 unless a pipeline overrides it. Compose compiles the count as a literal. The specialization left every slot mask dynamic and grew that module by 5540 bytes (252688 against the folded 247148), so the 248000 ceiling was not raised. Replicated state: none (the texels stay in the GPU cache). Authority: the machine that shades. Prediction / rollback: none. Determinism: the same pose, the same cache, and the same settings claim the same texels. Headless server: a server that does not shade leaves them uncomputed.
- ADR 0039 stage 5: screen-probe place, trace, gather, and filter are removed. Every indirect consumer reads the SH-L1 world cache. Texel detail stays a one-way seed from the cells. `probes`, `probe_rays`, `probe_tile`, `probe_refresh`, `probe_stale`, and `surface_cache.sh_probe_retire` parse, warn once, and do not schedule. `lighting_screen_probe_indirect` remains the compose call. The neighbour walk is out of that compile: maintenance requests the lattice and the drain fills it. A rejected, stale, empty, or detail-off read mixes a found parent or coarser world-cache cell, or that cell's SH irradiance, by trust. A coarse miss keeps the fine colour. Trust 0 with a found cell shows that cell, so the pixel does not go black and then pop. A mover is not scaled by sets/(sets+6); at the surface-cache cap its trust is 1. Low and gi-1bounce use the world cache at one bounce. Bounce 2 is `lighting_bounce_ok` inside the cache-ray shade, not another pass.
- Running-mean / MSME texels to a cap instead of Lumen's 4-frame accumulation.
- IC placement as a trace rate on a power-of-two grid, not records in space; no R_geo; grad E from the filtered field; constants inferred (S72V).
- A-SVGF lambda drives ray counts (A-SVGF has no ray-count rule); checks are measurement only (S74A, S76).
- A cell is populated by its set count, not by a non-zero mean (Schied, Peters and Dachsbacher, A-SVGF, HPG 2018, use `se < 0.05 * mean` as a resolved test; the `+ 1e-4` that made a zero mean pass is not in the paper). `lighting_sc_resolved` waits for `LIGHTING_SC_FULL_SETS` (64). A cell is settled only at that count, with the estimator agreeing and its relative noise under the denoise target (a real zero matches on agreement). Until then it is due every round, takes a whole set, and is ranked on the main list by its remaining error. The irradiance-cache rate and the flat-light rate apply only after that match. The capped trickle list is not filled. Below that, compose trust is the child's own sets over `LIGHTING_SC_FULL_SETS`. The pixel mixes the coarser cell by the rest, so a short lit count does not snap to full trust. A full count, including a real zero, is trust 1. A parent cell is refused when its normal faces the other way, when it sits more than half a cell off the surface, or when it is stale. The push uses that split: a black field with fewer than 64 sets and either no own samples or a dark target still takes the coarse prior, and a short count with a bright target snaps. Gather weights still scale by `sets / 64`. The doubled-size hash often misses, so the pixel then reads the 25 cm SH lattice when that lattice has sets. The ray cut does not drop a texel short of 64 sets, and two near-zero luminances are not agreement. A seed (`lighting_sc_set_seed`, the split-seed arm) does not write the own-sample count and does not take the texel off the ray list. A seeded texel with no samples stays due, and compose's empty-corner fallback keys off that count. A full count of a real zero is dark and resolved. `Renderer::lighting_under_trusted_pixels` reads `gstats.diag[57]` (`LIGHTING_DIAG_UNDER_TRUSTED`), the displaying pixels under that count. MCP `lighting_under_trusted` returns that count. Replicated state: none (the count stays in the GPU slot). Authority: the machine that shades. Prediction / rollback: none. Determinism: the same sets and the same mean produce the same resolved bit. Headless server: a server that does not shade leaves the count uncomputed.
- The displayed field steps toward its filter target by A-SVGF eq. 7, α' = (1 − λ) α + λ, with α = 1/16 and λ the block value from the same-seed check (noise already subtracted). Schied, Peters & Dachsbacher, HPG 2018, apply α' to the temporal blend of noisy samples. The MSME update already does that. This step is the departure: the same α' moves the filtered field. λ of 0 keeps the sixteenth. While a lamp is noted, and on the change frame before the ring is written, the settle does not skip the check. The block's pick takes it when it has a stored ray, and another stored texel in the block takes it when the pick does not. The check shades the live lamps. A lamp that left (`lighting_lamp_keep` is 0) still takes the target on that push.
- Shadow visibility shared per 12.5 cm cell for hits, invalidated per lamp range (S74A).
- 1-in-16 push refresh floor (S78B); kept-hit bounce refreshed with its re-trace (S78D); held strata keep exact directions (S78K).
- Going fully quiet (DDGI and Lumen always spend a fixed budget).
- Compose redraws only 8×8 blocks whose inputs changed, and while the camera is held a filtered field stays on screen past S72V10's two-frame stamp (the push idle and a frozen frame do not rewrite it). SVGF and Lumen composite every pixel every frame. A held frame reuses the bounce from the last full walk. An unresolved miss is not that bounce: packing black and adding one used to look like a stored colour, so a shadow pixel kept the first frame's miss until the drift pass after its field had filled. A full-trust read that is black is stored, so the sun band still skips a resolved zero. A later miss does not replace a stored colour. A block that still has no colour is queued for the next frame, because an idle dirty list would stop visiting it. Until the first drift pass a changed field is walked through frame 8 and then every third frame, so the open fill is not one step at frame 32 and the two frames `screen_hall` scores stay still. Every fourth frame a held texel that already has 16 sets, and whose field has split from its raw mean by the sparse ratio, steps a quarter of the way. Frame 32 stores a zero that never resolved.
- ADR 0026 CPU integration reference (`crates/fog-ref`): Hillaire's order is inject extinction and in-scattering, then front-to-back. Temporal reprojection is the identity, so the paper's history blend is not applied. Extinction is the closed-form optical depth of the slice, not a cell-centre sample. Indirect probes are not sampled. Compose of that reference is the F1 trilinear read of the integrated column.
- Froxel fog follows Hillaire, SIGGRAPH 2015, for the exponential slice edges and the per-slice extinction. History stays off on every preset, so the paper's temporal blend is not applied. The extinction image is one sample at the cell centre on the view ray. The in-scatter source averages eight local-volume samples on the line parallel to the view through that volume's screen position, which is what keeps the High 160×90×48 shaft inside the smear gate at stride 1 and stride 16. Compose applies the full column through 64 m plus the height-fog tail to the lit surface before tone. It does not stop the integral at the surface depth and does not upsample from neighbour columns. Indirect in-scattering from the world cache stays zero until lighting phase 3. The GPU pass keeps at most 8 local volumes and 8 point lamps.
- A small sun step (departure 14, [SUN](experiments/SUN-small-sun-step.md)) amortises indirect over bands. Schied et al., Spatiotemporal Variance-Guided Filtering, HPG 2017, and Wright et al., Lumen, SIGGRAPH 2022, recompute every pixel every frame. One compose dispatch writes direct everywhere and walks probes on the current band. Neighbour blend is the existing compose weights, not a per-lamp irradiance layer. After a point lamp holds, four frames shade every kept stratum. That skips the S69C halfway early-out for those frames.
- Planned: change-scaled ring-test wakes with group splitting (original combination).
- Flat ambient when bounce is 0 or GI is off is a constant, a classic hemisphere (sky toward the normal, ground away from it), a sun-height day lerp, or a time-of-day curve (night, dawn, noon, dusk). The curve also scales sky colour relative to its noon key. No new GI algorithm. Bounce 0 records no GI dispatch. Bounce 1 records the world-cache round. Bounce 2 lets a hit read that cache (`lighting_bounce_ok`) and does not add a pass. The count does not add a bounce algorithm.
- Direct specular follows ADR 0025 and glTF 2.0 Appendix B when `direct_specular` is on: GGX `D` with `alpha = roughness²` evaluated as `|n × h|²`, Filament `V_SmithGGXCorrelated` (`V = 0.5 / (gv + gl)`, not the fast approximation), Schlick `F`, Lambert diffuse `base × (1 − metallic) / π`, combined by Appendix B `fresnel_mix` (`(1 − F) · diffuse + F · D · V` for a dielectric, `F(base) · D · V` for a metal). The setting defaults off until the 4070 direct-pass cost is measured. Off keeps the Lambert weight `0.254647909` on irradiance. Bounce and the cache stay Lambert. No energy compensation and no roughness floor.
- Cone mode draws a metal's specular light (`cone_cascades.specular`, [plan section 22](cone-traced-cascades-plan.md)): the Appendix B metal lobe on the sun's and the lamps' light, and one specular cone through the voxel field along the mirror direction (Crassin et al. 2011), weighted by the split-sum environment term in Karis's analytic fit (Karis 2013, 2014). Departures: the dielectric lobe is not drawn; a roughness floor of 0.1 (Appendix B has none); the field stores diffuse light a face, not a view-dependent emission, so a reflection is diffuse-lit and no sharper than a 6.25 cm voxel; at roughness 0.6 and over the gathered probe light stands in for the cone (ADR 0019's rough band); no per-preset cap yet (ADR 0019 budgets reflections); the bounce stays Lambert.
- Cone specular networking. Replicated state: none. Authority: the machine that shades the picture. Prediction / rollback: none; nothing is kept over frames. Determinism: a function of the G-buffer, the field's light and the eye. Headless server: a server that does not shade leaves it uncomputed.
- Direct specular networking. Replicated state: none. The lobe is computed while the machine shades the pixel. Authority: the machine that shades the picture. Prediction / rollback: none. Determinism: the same normal, view, light, roughness, and metal produce the Filament lobe. Headless server: a server that does not shade leaves the lobe uncomputed.
- Ambient specular (`ambient_specular`, off in every preset, on in the mesh viewer): with `direct_specular` on, the direct pass adds to a metal pixel the ambient fill along its mirror direction (the hemisphere's sky colour above the horizon, its ground colour below, the blend wider as roughness grows), weighted by the split-sum environment term in Karis's analytic fit (Karis 2013, 2014). Departures: a two-colour hemisphere stands in for a prefiltered environment map; only the metal share is drawn (a dielectric keeps its Lambert fill), as the cone specular does; there is no occlusion of the fill. Networking: replicated state none; authority the machine that shades the picture; no prediction or rollback; determinism a function of the G-buffer, the fill colours and the eye; a headless server leaves it uncomputed.
- The shader GI bit stays off unless probes or the world cache allocated the buffers. Otherwise those buffers are the 4096-byte stand-in, and pixel reuse and bounce reads would index past it. The settings struct still records the request.
- Lamp picking (Talbot, Cline, and Egbert, EGSR 2005). Production screen pixels are ReSTIR DI (`restir_di`, default on) at every point-lamp count. Hits, fills, and cache rays still use this systematic picker. `gi-1bounce` samples bounce hits. The sun is not a sample. The live shader does not merge a pixel reservoir with pairwise MIS. The checker crate still has that merge.
- The winning sample's visibility is always retraced. An occluded reservoir is kept. The record stores the lamp index and `lamp_light` runs again this frame, so a moving lamp reconnects. Algorithm 5 can reuse a stored visibility bit; this does not.
- Temporal reuse reprojects with the previous camera in the change block (the motion vector). A sample is rejected when the stored depth is missing, when the depth gap is both over 2% and over 5 cm, or when the normal dot is at most 0.9. A mover bound does not reject by itself. GI off has no last camera, so it is a miss. A history miss no longer bumps the ray count to 4.
- The noise gate sets `pc.lamp.y` bit 18 (not a saved setting) so a still view keeps tracing. While that bit is set the pixel does not merge a reservoir: each frame is a fresh candidate set, and the displayed colour is a running mean of that sample, capped at 4096 samples (`LAMP_PICK_MEAN_CAP`, three full floats; an rgb9e5 mean truncated dark). The lobe off, the sample is `light * W * visibility`. The lobe on, the sample is the Appendix B outgoing radiance of that same sample (`pbr_eval` times the irradiance). That mean is the gate only. Production does not set the bit. At 8 positive point lamps or fewer (`LAMP_PICK_EXACT_LIT`) that gate row shades the sum. Bit 19 forces the exact sum inside the same shade (the gate's baseline, and `restir_di` off on a sampling pixel mode). Bit 20 is the fault injection: a uniform pick shaded at weight 1, which must fail s7. A quiet exact record is retraced. The 32-frame exact hold is gone, so a still restir-off frame keeps its shadow rays. A restir product pixel does not: bit 21 with bits 18–20 clear shades the reservoir on a quiet frame, including mode off and mode hits. The pairwise neighbour merge and the trusted-colour copy are not in the shader.
- Hits, fills, and cache rays do not reuse a reservoir. Their sample offset has no frame index, so a still hit does not crawl. `reuse` samples them with the same one-ray picker as `hits` (S78Q), so that cost stays off the lamp count. That hit sample does not accumulate, so bounce light is not the full sum. `gi-1bounce` is that picker for hits. Its pixels are ReSTIR.
- One visible sample of lamps that share a chromaticity reconstructs the sum (`light * W`, and `W * phat` is the unshadowed sum for a single canonical sample). Different colours do not. The exact-sum path is the full integral, including mixed colours.
- The pre-reservoir direct module is gone. One direct SPIR-V holds the exact sum, the noise-gate sample, and the broken picker. ReSTIR product pixels bind `restir-direct`. The value `reuse (experimental)` still parses and logs a warning. `direct.max_lights` caps the labelled exact walk and the hit picker. Production ReSTIR samples every lamp and does not read it. Presets leave it at 0. Probe: `gi_metrics` `lamps_shaded` (fresh shadow rays) and `Renderer::lighting_lamp_pick_counts` (`pixels`, `exact`, `restir`). `diag[52]` is the gradient-budget overflow. `diag[57]` is `LIGHTING_DIAG_UNDER_TRUSTED`. `light:I` (compose mode 6, lamp in bits 8–23) shades only that scene lamp on the exact reference (`restir_di` off, lamp pick off). The s7 grade is `genos-stress noise-gate`. Lavapipe default is 96×54 and 16 lamps, one bounce, world cache off, direct view. The owner command is `cargo run --release -p genos-stress -- noise-gate --size 1920x1080 --preset high --lamps 16 --out genos-debug/noise`. The live pass is the random path with the exact-sum hold off. The baseline is the exact sum inside that same reuse shade. `--broken` is the uniform fault injection and must fail. Thresholds are unchanged. `--preset` keeps that preset's GI and then forces the light cap off, ambient off, sky off, and compose reuse off.
- A-trous denoises the surface cache. It does not denoise pixel direct. Pixel noise stays in the picture on the many-lamp ReSTIR path. Hit and cache estimates that land in the cache are what the denoiser can resolve.
- ADR 0012's deterministic 16×16 light-tree cut, with no radiance history, is not built here and this does not amend that ADR. A GTX 1060 scales by lowering candidates and rays. There is no minimum candidate count.
- Mode off binds a 64-byte reservoir. Reuse with radius 0 allocates one 32-byte record per pixel (reservoir plus depth, normal, kind, and shaded direct). A radius above 0 allocates the previous frame as well (64 bytes per pixel). `direct.max_lights` is not a production point-lamp cap.
- `restir_di` (default on) is the production point-lamp shade for screen pixels. The sun and the four brightest near lamps each keep one disc shadow ray and the area mean. The area mean shortens its history when a mean of the last few samples drifts from it by more than half the unshadowed light, so a moving shadow edge (the sun, a box) does not leave a fading ghost. Before 21 Nov 2026 the history could only shorten once full (4096 frames), and the test compared a luma gap against a channel sum, so it never fired. Before it folds in a sample, the area clamp limits the area mean's visibility to the range of the previous frame's short means in the 3×3 around the reprojected pixel, plus 0.05 (`area_clamp`). Without it a soft sun edge kept the old light for tens of frames and left a ragged trail; `examples/stress/scripts/sun_shadow_trail.rhai` moves the sun for a second and compares the frame with the one settled at that sun. Snapping the long mean to the short mean on a drift cleared the trail as well, but it fires on unusual noise, flattened the penumbra, and failed `restir_di_matches_brute_direct_on_the_gate_scenes` (0.0564). A pixel whose area shadow ray (to the lamp, or 80 m toward the sun) passes through the old or new bounds of an occluder that moved this frame also starts a new area mean (`lighting_segment_near_change`). The near-change cap only covered points within a metre of the mover, and a low sun's shadow reaches metres past a box, so the pixels it uncovered kept the dark mean and left a staircase of old edges (`examples/stress/scripts/box_shadow_trail.rhai`: 3.5% of pixels before, 1.2-1.5% after). The moving penumbra shows single-sample grain while it moves. A pixel that was off the previous frame starts a new area mean. Before 21 Nov 2026 it read the same screen pixel's mean, which on a floor seen from above passes the depth and normal test, so a camera turn dragged another point's shadow with the screen (`examples/stress/scripts/spin_shadow_drag.rhai`). Only a missing last camera (GI off, first frame) still reads the same pixel. Every other near lamp is a cascade visibility sample: one disc ray per cell per frame, at the level whose shell contains the lamp, stored past the restir prefix (`CASCADE_DIRECT_AT` 164032, 16384 slots, two parities). The pixel multiplies that visibility by its own unshadowed `lamp_light`. The brightest lamp is not added from the cascade. The initial, temporal, and spatial passes, and `restir_live.comp`, are deleted. `restir_spatial_neighbors`, `restir_spatial_radius`, `restir_spatial_checkerboard`, `restir_candidates`, `restir_split_passes`, and `restir_resolution_scale` still parse and log once that they no longer dispatch. Departure from Bitterli et al. 2020: product pixels do not run RIS candidates, a temporal reservoir, or spatial reuse. The offline checkers `restir-ref` and `restir-gpu` stay. Specialization constant 0, with the keep-move constant clear, drops the area mean while the lamp's ball changed and scales that disc sample by the centre-to-aim distance ratio. There is no pairwise sample on that path. Off is the labelled exact sum: mode off already walks every lamp, and a sampling pixel mode gets the force-exact bit. `LampShadeGate::Exact` still sums every point lamp and does not bind the ReSTIR module. The picture gates keep `REF_ERR` 0.05 and `FRAME_STEP` 0.10. The sun trace and the synthetic fire stay in the direct loop. A GI hit with one to eight reaching point lamps sums them, one shadow ray each. More than eight keeps one systematic sample. Fills and cache rays stay on the current shade, including the probe-hit cut. History is one reprojected pixel when the product test passes: relative depth 0.02, absolute 0.05 m, normal dot 0.9. The accept, reject, and point-add counts are restir header words 43, 44, and 45. The C5 widening (relative 0.1, five taps) is not used. The graded colour is the mean of the unbiased sample `p(y) · V(y) · W`, visibility included. That mean is the three floats already stored in the reuse slot tagged `LAMP_GEO_RESTIR_MEAN`. Showing them adds no dispatch and no buffer. The shade's shadow ray re-traces the stored sample when the reservoir kept that lamp; a different lamp traces the stored one once. The mean resets when the surface fails reprojection. A changed lamp (header word 38's bitset; word 39 is only the any-bit early-out; word 37 is the previous record, xyz range rgb) keeps the mean where that lamp's previous or current ball reaches the shaded point. The kept colour and the reservoir weight are multiplied by p-hat now over p-hat then, from the unshadowed sums, and the stored count scales by min/max of those sums. The same weight is used on the side the lamp left. A sum that appears or vanishes, or a visibility flip, clears it. A range of 0 is an empty ball, so colour-to-0 does not touch pixels the previous ball missed. The 12-bit clear still runs where neither ball reaches. One reservoir slot is read and written in the same dispatch, so that mean keeps history only when reprojection lands on the same pixel. Two slots leave the previous frame alone. It stops at 4096 samples so a still surface converges. Past that cap the colour stays until the re-trace changes, so a moving occluder drops the old shadow on that frame. The average of one frame's unbiased sample stays unbiased while the integrand is fixed; correlation from temporal reuse changes the variance, not the expectation. Mixing the old visibility into the new one was the bias, and the re-trace drops those samples. The sun and the flame stay in the exact loop. Bitterli shows the current sample; the picture shows the mean. The reservoir M cap and the per-frame candidates stay. This is not a blur. The 32-frame mean was the frozen grain and is not this mean. The noise-gate hold-off bit keeps its own mean and is not the product path. No quality or millisecond claim. The 3 ms direct gate and the 5 ms GI-on light gate are not shown met. Probe: `restir_di` on the settings text, the debug menu, and `--restir-di`; pipeline names `restir-di`, `restir-spatial`, `restir-spatial-wide`, and `restir-direct`; `LIGHTING_MS` `restir_prepare`, `restir_initial`, `restir_temporal`, `restir_spatial`, and `restir_shade` when timestamps are on (`restir_prepare` is the prefix upload and sits outside `light`; `restir_shade` is the direct dispatch); `lighting_lamp_pick_counts` with `GENOS_LIGHTING_LAMP_PICK_DIAG=1` (`exact` stays 0 on the product flag, `restir_point_adds` stays 0, `restir` counts the reservoir sample, `history_accepts` and `history_rejects` are the live reprojection and a reset counts neither). `GENOS_RESTIR_REUSE=off` drops temporal and spatial reuse. Pass cost is settings, not a lamp-count fallback: `restir_spatial_neighbors` (default 4), `restir_spatial_radius` (default 2), `restir_resolution_scale` (default 1, one reservoir per pixel; 2 is one reservoir per 2×2, and each screen pixel still traces its own shadow ray). Scale 2 missed the picture gate on lavapipe (0.073) and one spatial neighbour missed the shadow row (0.063), so those stay knobs. `restir_candidates` (default 4), `restir_spatial_checkerboard` (default 0), `restir_split_passes` (default 0, temporal runs inside the initial dispatch and `restir_temporal` is then empty). The spatial neighbour loop is the checker's partial shuffle of the in-bounds window (`neighbor_count`): the same `uniform_index` draws, held in a swap table, not a 256-wide pool and not a short rejection sample. The dispatch is a 1D row, so a neighbour on another row is not in shared memory. Each pass is one dispatch up to Vulkan's minimum group count (65535 groups of 64); 1440p is one launch a pass. A 65536-pixel chunk was about fifty launches and did not move when a knob changed. Temporal, when `restir_split_passes` is 0, consumes the initial sample in registers. The direct shade waits on a compute barrier after the spatial store: one 1440p dispatch stays in flight on the 4070, and reading that store without the barrier moved the picture between runs. Spatial does not trace. Each neighbour is an unshadowed p-hat (`lamp_light`) and a depth/normal test. The product pass (4 neighbours) keeps those slots in scalars on `restir-spatial`, a separate pipeline from the light-tree pass, so the 17-wide merge lists are not private memory on that dispatch. `restir-spatial-wide` is the same merge when the neighbour knob is above 4. `restir_shade` is the whole direct dispatch. With GI on that dispatch also relights kept hits and cache rays, which walk the lamp list and trace; the screen reservoir still traces one point lamp. The next frame waits before it overwrites the prefix (compute read and write, and the transfer read of header words 43-46, to transfer write) and again before the passes (compute write to compute read and write). Both frames share one buffer. History is a real dependency, so a second scratch would not start the next frame sooner. The world submit copies the push constants before bit 21 is set, and every restir_words load sits under restir_pix, so that pass does not read this buffer. The ReSTIR passes do not trace visibility. `GENOS_RESTIR_COST=1` prints reservoir iteration counts and how many dispatches cover the grid. `tools/lighting/restir-times.sh` prints GPU stamps when `GENOS_RESTIR_TIMES=1`. Lavapipe time is not a gate.
- ReSTIR DI networking. Replicated state: none (the cascade visibility table stays on the shading machine). Authority: the machine that shades. Prediction / rollback: none. Determinism: the same pose, lamps, frame, and cell keys. A headless server does not shade.
- Networking: replicated state is none (the reservoir stays in that frame's GPU buffer). Authority is the machine that shades the picture. Prediction / rollback is none. The pick is deterministic for a mode, a seed, and a frame. A headless server does not shade.
- Stage F3 (Anthony 11 Nov): one same-seed check ray per `fill_check_rate` block (9, a 3×3) comes out of `fill_budget`. The seed is a hash of the cell key and does not include the frame, so a still scene retraces the same ray (A-SVGF, Schied, Peters and Dachsbacher, HPG 2018, eq. 6). Lambda is `min(1, |L_now - L_then| / max(|L_now|, |L_then|))`, then `max(0, d - 2 * fill_check_sigma)`. Sigma starts at 0, so the 2018 ratio stands until the knob is raised (Schied et al. 2019 subtract the sample's own variance; that subtraction is the knob). A check with no stored previous luma records the luma and does not raise lambda. A skipped check multiplies lambda by `fill_lambda_decay` (0.8). A-SVGF keeps lambda for a fixed window and then drops it; the decay is that window, as a per-frame multiply. Priority is closeness times (remaining error + `fill_change_weight` × lambda) on screen and on the ranked off-screen cells. A cell with no rays has remaining error 1. A world cell stores a short luminance variance on the estimator (Rec. 601 weights, seed `(0.15 * luma)^2`, then the texel short rate) so remaining error stays above `fill_target` until the mean settles. Variance left at 0 dropped the cell from the histogram after one ray. The budget is water-filled from the highest log bucket down (`crates/fill-ref/src/water.rs`). The fair pass gives a cell at most `fill_max_picks` (4) rays. Leftover rays pour onto the cells already chosen, up to 64 on a screen bucket and 16 rays off screen. A set is 64 rays, so that cap is not one set. A cell takes one of those grants in a round, not both. While the shown count is under 48, a lower shown count outranks a higher one; after that the rank is the variance bucket. The round never passes `fill_budget`. There is no settle mode: rays a converged screen does not take still go to the clipmap and to discovery. The device admits a bucket's extra ray in tile order; the checker admits it by hash of the id. Both stay inside the bucket and the budget. While lambda is high the MSME fold uses a shorter history, `rays * (1 - lambda * (1 - fill_window_floor))`, and the sped-up weight stops at `fill_catchup_max`. Lambda 0 keeps the calm weight. Departure from A-SVGF eq. 7, which mixes the temporal alpha: this shortens the ray window instead of the a-trous alpha. Probes: the five new keys are settings, `GENOS_LIGHTING_FILL_*` env mirrors, and World cache sliders; `gstats.rays` is rays launched; `gstats.pad4` is the check-ray count this round; the grad word's x is the cell's lambda. Failure if a moved cell does not out-rank a static one, if a round exceeds the budget, if lambda stays up on a static scene, or if a check ray's seed changes with the frame. The fill-ref tests lock those four. Replicated state: none (lambda and picks stay in the shading client's cache). Authority: the machine that shades. Prediction / rollback: none. Determinism: the check seed is a hash of the cell key, and the water-fill counts follow the bucket totals. Headless server: stores the settings and traces no check rays. A freed or reclaimed slot drops the previous occupant's lambda, luma, and seed before the next priority (`lighting_fill_seed`). The check ray's lamp pick is that seed, so a still scene does not mix the frame or the budget index into the sample. `fill_max_picks` is per cell. Check rays walk from `lighting_round()` and wrap, so the cap does not stay on the front of the table. A non-finite sample, including infinity, leaves lambda and the stored luma alone.

- Stage F4a (Anthony 11 Nov): an on-screen fill ray, not a check ray, may seed other cells under the same `fill_tile`. The five gates are the same-surface plane test (`fill_share_plane`, `fill_share_normal`, and the same axis), first-hit distance (`fill_share_min_hit`, 2 m), own-count expiry (`fill_share_cap`, 32 paths), the MSME firefly clamp, and the lamp-change stamp. The weight is the ReSTIR GI reconnection Jacobian (Ouyang et al., HPG 2021), cosine floor `fill_share_cos`, clamped at `fill_share_w_cap`. That clamped weight is the stored colour. Own-count expiry scales the confidence (`fill_share_conf` times `max(0, 1 - own_rays / fill_share_cap)`), not the colour. A fill seed's display weight is 0 once own rays reach `fill_share_handover` (High's default is `fill_warmup`). Seeds this pass did not write keep the 16-set handover, and the ray cap stays. High leaves `fill_share` at 0. With it on, the lavapipe late picture stayed above the F3 reference after the seed weight reached 0, so the default is off and the knob remains. The firefly clamp waits until MSME has a short mean (warmup rays, a started estimator, and a shown value) and uses the MSME luma; a zeroed estimator is not an upper bound of 0.1. The lamp stamp is the ring compared with `lighting_sc_updated`, the mean commit, not the visit word a bounce read refreshes. Departures: no visibility ray, no pairwise MIS, no reservoir, and one seed per receiver per frame (highest weight, then the lowest ray) instead of a summed `shared_count`. The seed is `lighting_sc_set_seed`. It does not increment the own ray count and it does not add a ray, so the round stays inside `fill_budget`. `fill_share` 0 writes none. `fill_share_receivers` (3) is the most distinct cells one sample seeds. A missing cell is not created. Ring sharing is not built. Probes: the ten keys are settings, `GENOS_LIGHTING_FILL_SHARE*` env mirrors, and World cache sliders; `--unfilled` draws the seed in green; `gstats.rays` stays the budget. Failure if a gated neighbour is seeded, if an open neighbour is not, if the seed confidence is 1, or if the ray count moves. The fill-ref tests lock those. Replicated state: none (the seed stays in the shading client's cache). Authority: the machine that shades. Prediction / rollback: none. Determinism: the same tile, the same hit, and the claim word (reconnection times the own-count scale, then ray index) pick the same seed. Headless server: stores the settings and writes no seeds. Blotch, correlation, and a faster fill curve are not measured on this machine.
- The tile fill rays world cells (`world_cache.cell_metres`, 25 cm on High) and coarser clipmap cells. A slot finer than that base cell does not take a fill ray, except a fine-band child (`SHOWN.y` set at spawn) that the frustum cannot see. That child is a candidate without the cold-start rank, and only in one off-screen bin in eight. The visit claims the world cell under a screen texel the band did not spawn, so the next round can schedule that cell, and compose reads that cell while the texel has no samples of its own. While a cell's shown count is under 48, a lower shown count outranks a higher one, so one slot id cannot pin the tile. After that the rank is the priority bucket from the stored variance, so the cell stays in the histogram once the countdown ends (`open_rank` in `genos-fill-ref` is the same rule). The world-cell deposit stores that variance; the texel MSME fold does not run for it. A cell takes one grant a round: the on-screen pour or the off-screen grant, and the lock is what stops the second emit. Remaining error stays up while the short variance is above `fill_target`. A fine band around the player (#285) is another candidate set in this histogram and this `fill_budget`, not a second compact walk. An on-screen world cell past the clipmap leash stays and takes rays; coarsen and evict apply off screen, because compose reads that base cell. A bounce ray whose 12.5 cm texel is empty reads that world cell (`lighting_sc_parent`), so the deposit is not direct light only. Probe: `Renderer::read_cache_cells` at 12.5 cm and 25 cm on the same wall point (`a_screen_wall_fill_ray_lands_in_the_world_cell`). Failure if the 12.5 cm texel holds samples or the 25 cm cell stays empty. Replicated state: none (the claim stays in the shading client's cache). Authority: the machine that shades. Prediction / rollback: none. Determinism: the cell key is the hash of the face point, the axis, and the base size. Headless server: stores the settings and traces no fill rays.
- Screen-tile fill stage F1 (`genos-fill-ref`, binary `fill-ref`) checks the F1 estimators on the CPU. `--tile-fill` defaults off. Stage F2 is the live world-cache scheduler (`sched` in that crate, `lighting_fill.glsl` on the device). Departures from Lumen's World Cache fill and from ReSTIR GI (Ouyang et al., HPG 2021): picks are need-weighted and water-filled instead of one uniform pixel per tile; cell size does not grow with distance; one path vertex; the reconnection weight is self-normalised, with no pairwise MIS, no visibility ray and no reservoir. `t_min` is 2 m and the weight clamps at 2. Replicated state: none (picks and deposits stay in the checker). Authority: the checker process. Prediction / rollback: none. Determinism: hashes of tile, frame and cell, and integer deposit sums. Headless server: the checker is headless; a game server does not run it.
- Stage C CPU reference (`genos-restir-ref`, binary `restir-ref`). RIS candidates, temporal reuse, and the balance-heuristic weight, checked against the brute-force sum. It does not shade a frame and it does not replace `lamp_pick`. The gated scene is an unoccluded receiver grid. `Scene::shadow` adds one box and is the bias check. Spatial reuse is the open-grid test; the gated config leaves it off so the still picture can pass `grid_worst`. History `M` is clamped to `m_clamp` times this frame's candidate count (default 20, `--m-clamp`; `0` leaves `M` unclamped). Departures are in `crates/restir-ref/src/lib.rs`. The GPU stages are [the ReSTIR DI plan](restir-di-plan.md). Replicated state: none. Authority: the checker process. Prediction / rollback: none. Determinism: one PCG32 stream and the draw order in `restir`. Headless server: the checker is headless; a game server does not run it.
- Stage C1 (`genos-restir-gpu`, binary `restir-gpu`) dispatches initial candidates only. `--initial` is off by default, so the live direct pass and a bare invocation are unchanged. `GENOS_RESTIR_INITIAL` mirrors the flag. The shader is one invocation in receiver order, the same PCG stream as the CPU reference. No temporal merge and no spatial merge. The dump is `candidate.json` in the restir-ref schema. Probe: `restir-ref diff` against `restir-ref run --no-temporal --spatial 0 --frames 1`. A seed of 2 must fail that diff. Replicated state: none. Authority: the checker process. Prediction / rollback: none. Determinism: the C1 PCG stream. Headless server: the checker is headless.
- Stage C2 (`restir-gpu --temporal`) adds temporal reuse on that stream. Off unless `--temporal` or `GENOS_RESTIR_TEMPORAL` is set, so the live direct pass stays the brute shader. History `M` is clamped to `m_clamp` times this frame's candidate count before the merge (default 20, `--m-clamp`, the same cap as `restir-ref`). `--m-cap N` is the fault (history `M` clamped to the absolute count `N`, weight scaled by the ratio) and must fail `restir-ref diff`. `--reset-after N` clears history after `N` completed frames, the way `Session::reset_temporal` does; the next frame's `M` is the candidate count. Probe: `restir-ref diff` against `restir-ref run --spatial 0 --frames N` (reservoir `W` relative error at most 1e-3, no lamp mismatches, and the four gate ceilings). The open-row reset check grows `M` past 2 with 2 uniform candidates, then the frame after `--reset-after` stores `M` 2. Replicated state: none. Authority: the checker process. Prediction / rollback: none. Determinism: the CPU PCG stream and draw order. Headless server: the checker is headless.
- Stage C4 (`--proposal tree` on `restir-ref` and `restir-gpu`) proposes one leaf from a BVH over the lamps. The node importance is the Conty Estevez and Kulla, HPG 2018, cluster bound (flux, horizon-clipped cosine, inverse-square distance to the bounding sphere). Point lamps have no emission cone. The walk draws one leaf per candidate and does not adaptively split a node. Off unless the flag is set, so the live direct pass stays the brute shader. `--tree-fault ignore-distance` drops the distance term and must fail the reservoir diff; the RIS weight stays unbiased because every lit lamp keeps support. The gate is `ref_err_near` against the brute sum (ceiling 0.05), not a bit match to the flat target CDF. The CPU walk and the lavapipe walk share one Newton square root so the same seed diffs at 0 reservoir mismatches. Replicated state: none. Authority: the checker process. Prediction / rollback: none. Determinism: the CPU PCG stream and the tree draw order. Headless server: the checker is headless.
- Stage C3 (`restir-gpu --spatial N`) adds one spatial pass on that stream. Off unless `--spatial` or `GENOS_RESTIR_SPATIAL` is set, so the live direct pass stays the brute shader. `N` defaults to 4 and the Chebyshev radius defaults to 2, matching `restir-ref run --spatial 4`. The neighbour list is the CPU partial Fisher-Yates in row-major order. The weight is the balance heuristic over that list. History for the next frame is the post-temporal reservoir. `--reverse-neighbours` keeps the draws and reverses the list, and must fail `restir-ref diff`. Probe: reservoir diff at 1 and 8 frames (no lamp mismatches, `W` relative error at most 1e-3). The multi-seed `grid_worst` of a spatial run is not this gate. Replicated state: none. Authority: the checker process. Prediction / rollback: none. Determinism: the CPU PCG stream, neighbour order, and balance weight. Headless server: the checker is headless.
- Fog is a froxel on the lighting preset ([design](../fog-and-volumetric-lighting-design.md), [ADR 0018](../../adr/0018-fog-and-volumetric-lighting.md), accepted). The grid is Hillaire, SIGGRAPH 2015: exponential slices from 0.10 m to 64 m, height fog as the closed form averaged across the slice, local boxes and spheres. The extinction image is the cell centre on the view ray, so a centre outside the volume stays empty. The in-scatter source averages eight local-volume samples on the line parallel to the view through that volume's screen position. History stays off on every preset. `froxel_temporal_smear_px` is the worse of stride 1 and stride 16 on the lavapipe column readback of the High yaw, and `fog_yaw_pop_rel` is that same readback; they are not a decision to enable history. `local_volume_leak` is the lavapipe extinction image of one box. Ignoring that box bound fails it. The column integral is the energy-conserving form `T * (S / σ) * (1 - exp(-σ Δs))`, then `apply_fog` composites `background * transmittance + in-scattering`. A neighbour whose picture depth is in another slice is dropped. Sun and point-lamp shafts take visibility from `trace::sees`, one ray per shaded cell, not a shadow map. The frame dispatches that preset grid unless `grid_width`, `grid_height`, `grid_slices`, or `samples` is set. Zero on an axis keeps the preset axis. A positive `samples` limits the cell count so a later auto-tune can shrink the grid. The frame does not shrink on its own. `froxel_ms_*` times the dispatched grid on lavapipe and stays `NOT-IMPLEMENTED`: the RTX 4070 ceilings are not graded here. VRAM is the lavapipe allocation of that grid. The CPU grade traces every cell and does not read the shadow-cell cache. Default grids are Low 64×36×24, Medium 96×54×32, High 160×90×48; fallback, day-cycle, and gi-1bounce allocate none. The path-traced reference marches the medium on the camera ray only: closed-form height fog, and delta tracking where a local volume overlaps. Surface bounces are unchanged. A clear scene is unchanged. Indirect in-scattering from the world cache is a stub and returns zero until `cursor/lighting-p3-capped-refresh` merges. The stub does not read a lighting schedule and does not change the GI passes. `debug/lighting` keeps the Fog page (keys only, no help text) and MCP `get_fog_settings`, `set_fog_settings`, and `get_fog_stats`. `fog-check --suite feature` grades lavapipe column and extinction readback. The CPU model is the shaft reference. Media and near use a local closed form and do not call `genos_math`. Smear uses the High grid. The frame dispatches `froxel_inject.comp` and `froxel_integrate.comp` after the depth prepass and before compose. Compose applies that column to linear light before tone. The compose header word is written on the device inside that dispatch, and cleared when the frame does not dispatch. `frame_column_abs` reads that frame's column buffer and compares it to the CPU shadowed integral. `frame_picture_unchanged` reads the composed picture. A missing frame dispatch or a compose that ignores fog fails those rows. `get_fog_stats` reports the frame's lavapipe timestamp in `pass_ms` (0 before the first dispatch). It is not an RTX 4070 measurement. History accepts and rejects stay 0.
- Replicated state: the fog settings, including grid width, height, slices, and the sample count (zero means the preset grid, dispatched in full), and the local-volume list (shape, position, extents, density, albedo, phase g). Not the history slot, not the column target.
- Authority: the machine that owns the scene writes the settings. Each client builds its own grid.
- Prediction / rollback: none for the grid. Settings follow the scene snapshot. A wrong volume is corrected by the snapshot.
- Determinism: extinction follows the settings and the camera. Shadow rays follow the tracer. History stays off, so it is not in the snapshot.
- Headless server: no grid and no picture. It replicates the settings only.

## Experiment index

E-numbered entries (E01-E25) come from the Engine chat and cover work with no S-number or chat-only findings and decisions; [history.md](history.md) is the chronological record of Anthony's feedback per build.

| ID | Date | Idea | Result | Commit / patch |
|---|---|---|---|---|
| [Native shading and a 1080p lighting budget](experiments/native-shading.md) | 2027-01-02 | Trace a bounded probe density and reconstruct normal detail from current lighting | Keep full-resolution edges and measure additional gathers | [Gather](../../../crates/render/shaders/cone_gather.glsl) |
| [Share visible surface work](experiments/shared-receivers.md) | 2027-01-02 | Reuse receiver classification and skip provably empty work | Keep the portable material path and current-frame visibility | [Resolve](../../../crates/render/shaders/cone_resolve.comp) |
| [Landscape ray queries](experiments/landscape-ray-queries.md) | 2027-01-01 | Test current shadow rays against instanced meshes | Use hardware traversal when available and share regional sky lighting with glass | [Scene lifetime](../../../crates/render/src/gpu/ray.rs) |
| [Nearby lamp blockers](experiments/nearby-lamp-blockers.md) | 2026-12-28 | Test one nearby structural triangle before the landscape walk | Keep the exact segment test and refresh every frame | [Lamp starts](../../../crates/render/shaders/cone_lamp_starts.comp) |
| [ROOM shadow contacts](experiments/ROOM-shadow-contacts.md) | 2026-12-16 | Follow the lamp through floor contacts and crossing shadows | Keep both outlines on the floor and [where a wall shades a box](experiments/ROOM-shadow-contacts.md#when-the-wall-shadow-reaches-the-green-box). | [Motion test](experiments/ROOM-shadow-contacts.md#regression-test) |
| [ROOM shadow corners](experiments/ROOM-shadow-corners.md) | 2026-12-16 | Filter the projected box edges together where they meet | All four corners lost their steps and spikes during the box and lamp drags. | [Corner test](experiments/ROOM-shadow-corners.md#regression-test) |
| [ROOM shadow lines](experiments/ROOM-shadow-lines.md) | 2026-12-16 | Keep the far depth local when a lamp shadow edge extends into a lit cell | Isolated dark pixels beyond the red box shadow fell from 70 to zero. | [Floor test](experiments/ROOM-shadow-lines.md#regression-test) |
| [PILLAR](experiments/PILLAR-bounce.md) | 2026-12-16 | Let world probes read finer lamp map tiles already present | The base of the front-right pillar had 13 brightness jumps during a vertical sweep and none after the change. | [Pillar test](experiments/PILLAR-bounce.md#regression-test) |
| [CONTACT](experiments/CONTACT-shadows.md) | 2026-12-16 | Filter the contact ray as it leaves a thin surface | The arch lost its dark stripes. The largest step in the ceiling shadow fell from 9.1 to 3.2 pixels. | [Stone and ledge tests](experiments/CONTACT-shadows.md#regression-tests) |
| [FOLDS](experiments/FOLDS-shadows.md) | 2026-12-16 | Let the contact ray resolve nearby folds | Large one-frame reversals fell from 187 to zero during a short Sponza lamp drag. | [Curtain test](experiments/FOLDS-shadows.md#regression-test) |
| [ARCH](experiments/ARCH-shadows.md) | 2026-12-15 | Use the mesh normal and the contact ray's first sample | Fewer dark dots and bright gaps. Some light remains under the lower fold. | [Arch](experiments/ARCH-shadows.md#repeat-the-check) and [banner](experiments/ARCH-shadows.md#light-leaking-through-the-green-banner) |
| [RANGE renderer](experiments/RANGE-renderer.md) | 2026-12-15 | Keep bounce in view when pulling back from Room | Four cell sizes. Preserve 2 m spacing at the editor poses. Fade at 88–120 m. | [Pitch and distance checks](experiments/RANGE-renderer.md) |
| [WALL renderer](experiments/WALL-renderer.md) | 2026-12-15 | Integrate wall visibility into the renderer and editor | Use dedicated storage sized for each cascade and the current gather grid. Check lamp movement and resizing on presented frames. | [Regression test](../../../crates/render/tests/cone_stability.rs) |
| [WALL parent](experiments/WALL-parent.md) | 2026-12-15 | Check visibility between probes and remove fallback across solids | No visible leak in the extended Room test across 31 camera positions and 96 frames of lamp motion. Analytic walls only. | [Shader patch](experiments/WALL-solid.patch) |
| [WALL](experiments/WALL-visibility.md) | 2026-12-15 | Reject bounce across analytic walls and reuse visibility | About 0.14 ms extra in Room. No mismatches in 85.5 million sampled decisions. The prototype uses a fixed buffer layout. | [GPU timings](experiments/WALL-times.csv) |
| [CLOTH](experiments/CLOTH-crossing.md) | 2026-12-14 | Isolate the white curtain flash in Sponza | Two frames account for over 99% of large bounce reversals. Neither full refresh nor lamp attenuation resolves it. | [Step counts](experiments/CLOTH-steps.csv) |
| [RANGE](experiments/RANGE-world-layer.md) | 2026-12-14 | Extend world layer reach and isolate wall leakage | Both layouts keep bounce after an 80 m pullback. Checking the range of probe keys prevents 80,973 failed insertions. | [GPU windows](experiments/RANGE-windows.csv) |
| [MESH](experiments/MESH-shadows.md) | 2026-12-14 | Reuse fixed sight lines and split dense lamp lists | Sponza crossing from 10.74 to 10.00 ms with three rays. Dense Room from 6.31 to 4.07 ms. Includes a startup image check. | [Trial patches](experiments/MESH-shadows.md#reproduction) |
| [SOFT](experiments/SOFT-moving.md) | 2026-12-14 | Share the search for blockers across the rays of a soft point lamp shadow | 5.32 to 3.25 ms behind the Room wall. Includes a crowded view, distant walls and a forced fallback. | [Trial patch](experiments/SOFT-beam.patch) |
| [CACHE](experiments/CACHE-visibility.md) | 2026-12-14 | Reuse point lamp visibility at an unchanged probe or surface | GPU costs, stop and restart comparisons, moving blockers, a broken control and camera limits. | [Trial patch](experiments/CACHE-visibility.patch) |
| [VISIBILITY](experiments/VISIBILITY-cascade-shadows.md) | 2026-12-14 | Use cascade probes and selective pixel rays for all point lamp shadows | Fewer reversals on the curtain. Faster moving lamps in Sponza, slower parked lamps and uneven softness. | [Trial patch](experiments/VISIBILITY-cascade.patch) |
| [STEADY](experiments/STEADY-lighting.md) | 2026-12-14 | Check for a mesh near the receiver and a wall between a probe and a face | Pillar reversals, interior and exterior checks, GPU cost and limits. | `7382a562`, `d48a0bf0`, `f63dff77` |
| [RAYS](experiments/RAYS-lamp-work.md) | 2026-12-14 | Share silhouette rays across each tile and use empty brick entries for coarse distances | Same moving ray counts. Includes matched images, GPU timings and the remaining Room corner. | `44684a22`, `320898c2` |
| [MOTION](experiments/MOTION-lighting.md) | 2026-12-14 | Trace lamp edges across cells, check walls at 8 km and light occupied voxels | High keeps the same ray and probe counts. Includes GPU frame times and matched pictures. | `cone_common.glsl`, `cone_gpu.rs`, `cone_light.comp` |
| [START](experiments/START-first-frame.md) | 2026-12-13 | Trace direct light until the first cone field is available | First presented frame lit in both wall replays. Indirect light still builds up. | `lighting/first-frame` |
| [BRICK](experiments/BRICK-lookup.md) | 2026-12-12 | Page the voxel field’s brick table on large sparse levels and preserve fine cells at the corners of the map | Prototype. 211 → 50 MiB in the sparse scene. Fine lighting restored at 8 km. Mixed frame times. Shadow sort shortcut rejected. | `c9736a8f`, `23b7a3a0` |
| [FRAME](experiments/FRAME-cost.md) | 2026-12-12 | Pack coarse bricks, skip unused distance reads and narrow the shadow edge search | Moving lamps improved. Five-sample shortcuts and alternating upper cones failed image checks. Includes a sparse 16 km extent test. | `29cf0692`, `6b835717`, `3c8b2ca8` |
| [HYBRID](experiments/HYBRID-distant-lamps.md) | 2026-12-12 | Transfer distant lamps to probe rays or cone emitters | Rejected for visible shadow and brightness errors. Moving lights got cheaper, parked lights did not reliably improve. | `bc02aff1`, `11a64c87` |
| [ROOM](experiments/ROOM-lamp-drag.md) | 2026-12-12 | Replay a paused lamp drag and cross the world layer boundary | Two picture gates. Close-wall glow remains. | `cone_map_trace.comp`, `cone_light.comp`, `cone_world.comp` |
| [E01](experiments/E01-splotch-diagnosis.md) | 2026-10-10 | Splotch diagnosis: which cause makes v2 blotchy (cache resolution, per-texel albedo, probe rays, still-scene a | finding | none (throwaway worktree; report /workspace/shots/gi2diag/SUMMARY.md on the box) |
| [E02](experiments/E02-stored-probe-hits.md) | 2026-10-10 | Probes keep 512 hits (8 rotating strata of 64) and re-light them every frame; no reset on lamp/sun/sky change | pushed | ae829f41 |
| [E03](experiments/E03-per-ray-projection-neighbour-borrow.md) | 2026-10-10 | Project each kept ray along its own direction; moving/uncovered probes borrow strata from last frame's 5x5 nei | pushed | 52712f9b, 0fb4294e |
| [E04](experiments/E04-lumen-probe-filter.md) | 2026-10-10 | Lumen-style direction-space probe neighbour filter, plus quick/mid/full gi-check tiers | pushed | 1c3d6d1f, a6432375, 46550f1 |
| [E05](experiments/E05-kept-ray-retrace-on-movers.md) | 2026-10-10 | When a moving box crosses a kept ray, re-trace it in the same frame instead of dropping it | pushed | defa10af |
| [E06](experiments/E06-contact-term.md) | 2026-10-10 | Full-resolution short-range contact term (Lumen-style) | rejected | not pushed |
| [E07](experiments/E07-hex-probe-grid.md) | 2026-10-10 | Hex-offset (triangular lattice) probe grid | parked (Anthony) | none |
| [E08](experiments/E08-turn-fill-and-cell-offset.md) | 2026-10-10 | Turn swim fix: trace missing strata from the probe in the same frame; pattern cell looked up half a cell in fr | pushed | 7ebb886, e14317f, edffa81 |
| [E09](experiments/E09-room-swim-spin-fixes.md) | 2026-10-11 | Room swim / spinning boxes: filter rounds 2/4/8 probes apart, 64 rays per light-cache patch; strata traced fro | pushed | b5fa8eb7, 1b1101e2, 839d4495 |
| [E10](experiments/E10-gpu-reference.md) | 2026-10-11 | GPU path-traced reference on hardware ray queries (independent of the engine) | pushed | 5bb08892, 86e90392, 6ce7fd48 |
| [E11](experiments/E11-surface-cache-stand-in.md) | 2026-10-11 | Stand-in test: pixels read a converged world light cache (world=1) to decide whether a surface cache is worth  | finding (go) | none (experiment runs W6/W7) |
| [E12](experiments/E12-flag-transport-cap.md) | 2026-10-11 | Bug: SC flags were capped at 127 on the Rust side (and lost precision in head w) | fixed (S19, 8526e44e) | 8526e44e |
| [E13](experiments/E13-adaptive-blend.md) | 2026-10-11 | World-pinned adaptive blur sized by noise, capped for near/large surfaces | on hold (Anthony), then judged unnecessary | none |
| [E14](experiments/E14-item1-change-aware-cells.md) | 2026-10-11 | Survey item 1: GIBS change-aware cells (dormant cells fire few change-detection rays) | pushed (flag 1048576, see S26-S41) | 6ce97ac6..d8101b09 |
| [E15](experiments/E15-item4-movers-gpu.md) | 2026-10-11 | Item 4: object-local texels for moving/spinning boxes | pushed as default with ba9adca0; targets still failing | f13d56ba, ba9adca0 |
| [E16](experiments/E16-few-rays-gibs-lumen-bundle.md) | 2026-10-12 | Lumen update order + GIBS extra rays + few rays per relight built together (S58A, S59C), then settle fixes (S5 | pushed | a4a7b23d, e7803342, eedd6671, c4c787d1 |
| [E17](experiments/E17-wrc-seeding-prefill.md) | 2026-10-12 | World space radiance cache first draft: running average of 32 rounds, scout rays around the camera pre-fill ce | pushed | aa1b245e |
| [E18](experiments/E18-denoise-perceptual-stop.md) | 2026-10-12 | Variance-guided surface-space denoise plus perceptual stop rule (S62A) | pushed, later superseded (S72C reverted the always-on version) | 052fba94 |
| [E19](experiments/E19-rate-based-scheduling-design.md) | 2026-10-12 | Rate-based updates: each surface's rate follows how much its light changes; budget is a ceiling, not a target | pushed (S64-S65) | 70d9017f..b5a72df4 |
| [E20](experiments/E20-sun-sky-share.md) | 2026-10-12 | Cache keeps sun/sky share separate from lamp light; sun/sky change rescales it at once (S63A); night->day blac | pushed | 0f288334, bfdb8900, 27afd41e |
| [E21](experiments/E21-perf-transfer-audit.md) | 2026-10-12 | Code audit: is CPU<->GPU transfer the bottleneck? | finding (no) | none |
| [E22](experiments/E22-s69c-kept-hit-relight.md) | 2026-10-12 | Kept probe hits relit only on their stratum's frame plus one rotating stratum (S69C) | pushed | 2f35eaa2 |
| [E23](experiments/E23-cost-waste-analysis.md) | 2026-10-12 | Profiling at the checkpoint: how much traced work changes the picture | finding | none (worktree ~/.cache/ge-perf at 6b4fe308) |
| [E24](experiments/E24-s72-fill-speed-direction.md) | 2026-10-12 | Fill-speed direction for S72: sparse fill, reuse, denoise, then regions refine together | decision | S72A-S72S |
| [E25](experiments/E25-s77-perf-steps-feedback.md) | 2026-10-12 | S76B-S77 one-at-a-time perf steps and Anthony's verdicts | record | dbb4777a..9e242987 |
| [P6](experiments/P6-probe-path.md) | 2026-10-10/11 | Screen probes (16 px tiles, 64 rays/frame in 8 strata), kept hits re-shaded every frame, Lumen-style probe fil | pushed (later default off; `GENOS_LIGHTING_WORLD=0`) | 6ce7fd48 and earlier (ae829f41, a6432375, b5fa8eb7, 1b1101e2) |
| [S26-S41](experiments/S26-S41-surface-cache-flags.md) | 2026-10-11 | Surface cache: world texels pixels read directly, running mean to cap, flag experiments (239882, 524288 camera | pushed (default from S54K) | 21cb8a41..d8101b09 |
| [S42-S54K](experiments/S42-S54K-movers-object-texels.md) | 2026-10-11/12 | Movers in the surface cache: mover expiry 240 frames, pixels near movers, object-local texels, mover upload fi | pushed | 1e7573a3, f13d56ba, ba9adca0 |
| [S56](experiments/S56-band-crossing-inherit.md) | 2026-10-12 | Texels at a new camera-distance size inherit converged light with full count; 10% hysteresis | superseded by S57 same day | 0624ee53 |
| [S57](experiments/S57-no-camera-distance-sizes.md) | 2026-10-12 | One texel size (12.5 cm pixels, 25 cm hit patches) at every distance | pushed (decision, Anthony) | 1dbbca64 |
| [S58A](experiments/S58A-lumen-update-priority.md) | 2026-10-12 | Lumen LastUsed - LastUpdated priority replaces round-robin sweep | pushed | a4a7b23d |
| [S59](experiments/S59-few-rays-gibs-settle.md) | 2026-10-12 | Few rays per relight with GIBS extra rays; higher settle bar (64 sets, 0.15 sd) | pushed | e7803342, eedd6671, c4c787d1 |
| [S60A](experiments/S60A-probe-hit-lamp-picks.md) | 2026-10-12 | Probe hits take at most 2 shadow rays, lamps picked systematically in proportion to unshadowed light | pushed | a2b41c52 |
| S61-S62 (deleted; see git history) | 2026-10-12 | World radiance cache (WRC, 25 cm cells) for hits; variance-guided denoise; WRC refresh budget; global light re | pushed (S62E reverted) | aa1b245e..4eb10b86 |
| [S63-S65](experiments/S63-S65-sun-share-rate-tiers.md) | 2026-10-12 | Sun/sky share per texel; rate-based scheduling (batch is a ceiling); two tiers (trickle under change 0.173, wh | pushed | 0f288334..b5a72df4 |
| [S66-S69](experiments/S66-S69-anti-lag-boost-relight.md) | 2026-10-12 | Budget boost after turns (S66A), neighbourhood clamp/anti-lag (S67A), read-since-relight slack (S68A), seed we | pushed (S68B reverted) | 782fe38b..2f35eaa2 |
| [S70](experiments/S70-gpu-driven-dispatch.md) | 2026-10-12 | Indirect dispatch for cache rays (S70A), no GPU->CPU counter reads in frame loop (S70B), resident scene buffer | pushed | 8758d467, 76245067, b0675659 |
| [S71E](experiments/S71E-display-ramp.md) | 2026-10-12 | Display ramp to hide convergence pop | reverted (S71F) | 3457f4b2 / revert 4aeeced6 |
| [S72A](experiments/S72A-sparse-fill.md) | 2026-10-12 | Only key texels get rays; others bilinear from keys | pushed (superseded by S72V) | d38d58ec |
| [S72B](experiments/S72B-restir-gi-texel-reuse.md) | 2026-10-12 | ReSTIR GI reservoir reuse on texels | reverted (S72H) | b0e76a3b / 43690446 |
| [S72C](experiments/S72C-denoiser-primary-stop.md) | 2026-10-12 | Denoiser as primary filter + stop on denoised noise | reverted (S72G) | 4c23e3e0 / ca01a371 |
| [S72D](experiments/S72D-coarse-to-fine-fill.md) | 2026-10-12 | Coarse-to-fine sparse fill levels | pushed (superseded by S72V) | e7de24d8 |
| [S72E](experiments/S72E-still-pixel-direct-reuse.md) | 2026-10-12 | Still frames reuse per-pixel direct light | reverted (S72F) | c35f8927 / d53603d1 |
| [S72I](experiments/S72I-confidence-spread.md) | 2026-10-12 | Confidence-weighted sparse spread, edge ratio 1.3 | pushed (superseded) | 597e31dc |
| [S72J](experiments/S72J-region-uniform-pages.md) | 2026-10-12 | 8x8-texel pages refine together | pushed (superseded by S72V) | 6d055836 |
| [S72K](experiments/S72K-smooth-page-bar.md) | 2026-10-12 | Smooth cross-page bar, count-based handover | pushed (superseded) | b802fa3b |
| [S72L](experiments/S72L-wide-anchoring.md) | 2026-10-12 | Wide significance-shrunk anchoring | pushed (superseded) | 2f1123fc |
| [S72M](experiments/S72M-first-reveal-seed.md) | 2026-10-12 | Seed first-reveal texels from probe light | pushed | 3db494ca |
| [S72N](experiments/S72N-seeds-apart-dark-fill.md) | 2026-10-12 | Seeds kept apart from own samples; growing WRC ranked by priority | pushed | cf4487e7 |
| [S72O](experiments/S72O-decorrelation.md) | 2026-10-12 | Per-texel commit timing decorrelated; stored-mean rectification | superseded by S72P | 5cc933d6 |
| [S72P](experiments/S72P-two-layers.md) | 2026-10-12 | Two layers: traced data (layer 1) never shown; shown field (layer 2) rebuilt per round | pushed (core design; layer 2 later SVGF in S72V) | f582015e |
| [S72Q](experiments/S72Q-smooth-stops.md) | 2026-10-12 | Layer-2 transmittance stops | pushed (superseded) | 61df885c |
| [S72R](experiments/S72R-msme-verbatim.md) | 2026-10-12 | GIBS MSME accumulator verbatim | pushed | 6f769a77 |
| [S72S](experiments/S72S-budget-shift-scaling.md) | 2026-10-12 | Budgets scale by GENOS_LIGHTING_SC_BUDGET_SHIFT; MSME warm-up | pushed | ec3d5e74 |
| [S72V](experiments/S72V-svgf-layer2-ic-placement.md) | 2026-10-12 | Layer 2 as SVGF a-trous + Gortler pull-push; irradiance-caching placement (V-V11 fixes) | pushed (checkpoint 6b4fe308) | d23a9218..6b4fe308 |
| [S73A](experiments/S73A-offscreen-prefill-guard-band.md) | 2026-10-12 | Guard-band scout rays claim fine texels just outside the frustum | reverted (11639205); kept on gi-v2-prefill | 097d67de |
| [S73B](experiments/S73B-lumen-feedback-prefill.md) | 2026-10-12 | All scout hits claim fine texels and stamp LastUsed | reverted (8b62829b); kept on gi-v2-prefill (22bcd47f) | 22bcd47f |
| [S73L](experiments/S73L-unfilled-on-screen.md) | 2026-10-13 | Count composed pixels whose surface-cache texel has no finished set | --unfilled, --unfilled-tint, --unfilled-dump, and the cap flags; GENOS_* mirrors; events in ./genos-debug/unfilled | 8ab2884, 16b4a69, 2058863, 73a49e0 |
| [S73S](experiments/S73S-raw-means-feedback-display-fill.md) | 2026-10-13 | Accumulation reads raw means (coarse blend k=2); display keeps dark fill | closed (PR #25); retry later vs path-traced 4070 after perf | PR #25 / `cursor/unfilled-prefill-bias-8bfe` |
| [S74A-cam](experiments/S74A-cam-last-camera-offsets.md) | 2026-10-12 | Fix: last-frame camera read from stale scene-block offsets | pushed | 81c00734 |
| [S74A-asvgf](experiments/S74A-asvgf-asvgf-change-adaptive-rays.md) | 2026-10-12 | A-SVGF same-seed 1-ray checks on 1/9 resolved texels, lambda drives alpha and rays | pushed | 81c00734 |
| [S74A-shadow](experiments/S74A-shadow-static-lamp-shadow-reuse.md) | 2026-10-12 | Hit shadow rays kept per 12.5 cm cell/lamp, invalidated by lamp epoch | pushed | 81c00734 |
| [S74B](experiments/S74B-pixel-direct-reuse-segments.md) | 2026-10-12 | Pixel direct light reused when point unchanged and no change bound touches its shadow segments | reverted (6a0debae) | bf0f2d2b |
| [S75](experiments/S75-lumen-direct-light-cache.md) | 2026-10-12 | Lumen surface-cache direct lighting for GI hits (TDL); A-SVGF SE 0.05 | pushed | d591abfa |
| [S76](experiments/S76-check-is-the-gate.md) | 2026-10-12 | Variance-aware lambda, deferred checks, lambda-proportional rays, hints only nominate | pushed | 78637784 |
| [S76B-D](experiments/S76B-D-confirm-escalate-ring-nominations.md) | 2026-10-12 | TDL and WRC confirm-then-escalate; persistent ring nominations, fair service, global check boost | pushed | dbb4777a |
| [S77A](experiments/S77A-wrc-16ray-check.md) | 2026-10-12 | WRC change refresh as 16-ray check | pushed | c146bf1c |
| [S77B](experiments/S77B-pixel-shadow-reuse.md) | 2026-10-12 | Per-pixel shadow reuse with check and escalate | reverted (9e242987) | cc0b4726 |
| [S77C](experiments/S77C-compact-what-changed.md) | 2026-10-12 | Compact visits unread texels with no check due 1 round in 8 | pushed | 14f1b644 |
| [S77D](experiments/S77D-dirty-page-atrous.md) | 2026-10-12 | Dirty-page a-trous with per-level storage | pushed | bc63443d |
| [S78A](experiments/S78A-list-driven-atrous.md) | 2026-10-12 | List-driven a-trous (indirect dispatch over active texels) | rejected (stash) | git stash in ge-merge |
| [S78B](experiments/S78B-atrous-change-driven.md) | 2026-10-12 | A-trous variance and push driven by change | pushed | a6e2c628 |
| [S78C](experiments/S78C-exact-head-reads.md) | 2026-10-12 | Float +0.5 rounding killed probe reprojection | pushed (bug fix) | c660c0db |
| [S78D](experiments/S78D-kept-hit-halfway-gated.md) | 2026-10-12 | Kept-hit halfway relight only with a reason | pushed | aaf7bb86 |
| [S78E](experiments/S78E-tdl-age-check.md) | 2026-10-12 | TDL past age is checked, not recomputed | pushed | 75810842 |
| [S78F](experiments/S78F-stale-wrc-check.md) | 2026-10-12 | Stale WRC cells take a due check | pushed | 6474a941 |
| [S78G](experiments/S78G-stop-at-cap-trickle.md) | 2026-10-12 | Stop at cap + 64/round trickle for unconverged (G2: stop at cap only) | rejected | g78/S78G.patch |
| [S78H](experiments/S78H-wrc-growth-trickle.md) | 2026-10-12 | WRC growth trickle 1024/round | rejected | not saved |
| [S78I](experiments/S78I-graded-lamp-change.md) | 2026-10-12 | Lamp change graded by its bound vs shown light | rejected | g78/S78I.patch |
| [S78J](experiments/S78J-pixel-direct-quiet-reuse.md) | 2026-10-12 | Per-pixel direct reuse in quiet frames | pushed | 18894551 |
| [S78K](experiments/S78K-held-probe-strata.md) | 2026-10-12 | Held probe strata + 1 check ray/probe | pushed | a6559e5e |
| [S78L](experiments/S78L-noise-aware-tdl-check.md) | 2026-10-12 | Noise-aware TDL check (sigma EMA) | rejected | g78/S78L.patch |
| [S78M](experiments/S78M-one-tdl-owner.md) | 2026-10-12 | One TDL owner per texel per frame | rejected | not saved |
| [S78N](experiments/S78N-pixel-reuse-with-changes.md) | 2026-10-12 | Pixel reuse in frames with changes (segment test) + 1/16 verify | rejected | g78/S78N.patch |
| [S78O](experiments/S78O-kept-hit-texel-index.md) | 2026-10-12 | Kept hits remember their texel | rejected | g78/S78O.patch |
| [S78P](experiments/S78P-gather-shared-memory.md) | 2026-10-12 | Gather bins in shared memory, one workgroup per probe | pushed | 8c763bb2 |
| [S78Q](experiments/S78Q-restir-di-pixels.md) | 2026-10-12 | Weighted lamp picking per pixel (ReSTIR DI): Q fused spatial, Q2 temporal-only, Q3 +RIS, Q4 RIS 8 cand + tempo | shelved (Anthony) | g78/S78Q4.patch |
| [S78R](experiments/S78R-held-probe-gather-skip.md) | 2026-10-12 | Gather skip for held probes | rejected | g78/S78R.patch |
| [S78S](experiments/S78S-counters-still-churn.md) | 2026-10-12 | Debug counters: what keeps still probes awake | pushed (debug tooling) + finding | S78S |
| [S78U](experiments/S78U-check-ray-noise-test.md) | 2026-10-12 | Held check ray is a test, not a rewrite | pushed | S78U |
| [S78V](experiments/S78V-se-stop-rule.md) | 2026-10-12 | SE stop rule for texels | rejected (noise) | g78/S78V.patch |
| [S78W](experiments/S78W-stats-device-memory.md) | 2026-10-12 | Shader stats in device memory; per-dispatch GPU times | pushed | S78W |
| [S78R3](experiments/S78R3-gather-hold-on.md) | 2026-10-12 | Gather hold on (re-test) | pushed (rough; idle A/B 6am) | S78R3 |
| [S78Y](experiments/S78Y-quiet-filter.md) | 2026-10-12 | Quiet probe filter | pushed (rough; idle A/B 6am) | S78Y |
| [S78X](experiments/S78X-atrous-work-lists.md) | 2026-10-13 | A-trous levels run dirty work lists | pushed (rough; idle A/B) | S78X |
| [S78X2](experiments/S78X2-atrous-dense-fallback.md) | 2026-10-12 | Dense a-trous when the dirty fraction is high | pushed | S78X2 |
| [S79](experiments/S79-half-res-atrous.md) | 2026-10-13 | Half-resolution a-trous, adaptive iterations, shared-memory tiles | Tried and failed. Half-res and tiles removed. Plain shader kept. Adaptive is an off-by-default knob | S79 |
| [S80](experiments/S80-screen-denoise.md) | 2026-10-13 | Screen wavelet of visible fine texels | preset high (`denoise_launch=screen`). The other presets keep the hash-slot wavelet | S80 |
| [S78Z](experiments/S78Z-verify-ring-wakes.md) | 2026-10-13 | Probe verification + impact-tested ring wakes | not pushed (no fix; postmortem) | g78/S78Z-verify-ring-wakes.patch |
| [S78T2](experiments/S78T2-texel-verify.md) | 2026-10-13 | Texel verification: rotating A-SVGF checks + ring wakes | not pushed (no healing; postmortem) | g78/S78T2-texel-verify.patch |
| [S78S2](experiments/S78S2-settle-floor-nbhd.md) | 2026-10-13 | Settle floor 16 sets @95% + neighbourhood re-check (A-SVGF adaptation) | not pushed (offset unchanged; postmortem) | g78/S78S2-settle-16-nbhd.patch |
| [S78B2](experiments/S78B2-msme-time-floor.md) | 2026-10-13 | Time-based MSME catch-up floor | not pushed (no healing; postmortem) | g78/S78B2-msme-time-floor.patch |
| [S78H2](experiments/S78H2-sharc-read-16.md) | 2026-10-13 | SHaRC read rule 16 sets for fine short hits | not pushed (no effect; postmortem) | g78/S78H2-sharc-read-16.patch |
| [WAKE](experiments/WAKE-neighbour-wake-design.md) | 2026-10-12 | Anthony's wake design: no wakes from shared field; real change wakes neighbours by coarse-to-fine ring tests w | planned (approved by Anthony) | none yet |
| [WAKE PR #31](experiments/WAKE-ring-tests-pr31.md) | 2026-10-13 | Ring tests + group split implementation attempt | rejected / not remerged (12-file conflict vs master; fps claims tip-specific) | PR #31 `7729ef55` (not on master) |
| [DEFER-SCURVE](experiments/DEFER-SCURVE-offscreen-lag-scurve.md) | 2026-10-12 | S-curve allowed quality lag for off-screen pages by priority | deferred | none |
| [DUMP](experiments/DUMP-gpu-dump-tool.md) | 2026-10-12 | Debug dump of GPU data from two consecutive frames per component (direct, bounce, coarse/fine WRC, probe resul | in progress | none yet |
| [RAYCEIL](experiments/RAYCEIL-world-cache-need-ray-ceilings.md) | 2026-10-12 | World-cache ray count is a per-cell ceiling from an A-SVGF check | rejected (moving +1.35 ms frame despite fewer rays; PR #8 closed) | PR #8 `42d480a6` (not on master) |
| [QUIET](experiments/QUIET-quiet-paths-compose-filter-compact.md) | 2026-10-12 | Compose redraws 8×8 blocks whose direct, probe SH, or filtered field changed | pushed (compose only; perf on the owner GPU) | this commit |
| [SUN](experiments/SUN-small-sun-step.md) | 2026-10-13 | Small sun step: one compose walks the band; direct every frame; four-frame catch-up | 4070 compose rose 2.78 to 3.17 before the single pass; retest decides merge | this change |
| [WORKCUT](experiments/WORKCUT-moving-scene-lighting-reduction.md) | 2026-10-13 | Moving-scene lighting work cut (regimes + sun amortisation stack) | rejected / superseded (sun via #36; phases 3–7 never landed; PR #24 closed) | PR #24 `878aa141` (not on master) |
| [S80-verify](experiments/S80-verify-budgets.md) | 2026-10-13 | Screen + world verify budgets for settled bounce; yaw-edge guard scouts | rejected / not remerged (no 4070 cost A/B; 12-file conflict) | PR #39 `69ed030c` (not on master) |
| [ADR0039-settle](experiments/ADR0039-settle-flicker.md) | 2026-11-09 | Static settle flicker. While a lamp is settling the live cell is the picture, including a texel that already has samples. Compose skips the probe evaluate there, and an agreeing fine texel does not relight | legacy settle0 is the baseline in that note. This branch has to drop settle0 max and popped. Step and snap no worse | this change |
| Lamp pick | 2026-10-26 | Pixel ReSTIR DI. Few lamps and a quiet view shade the exact sum, then hold. Above 8 lamps, pairwise MIS, one visibility ray, motion-vector reprojection. The s7 gate turns that hold off and shows a capped running mean of the unbiased sample (Bitterli shows the current sample; the mean is the gate only). `lamps_shaded` counts the fresh shadow rays | lavapipe: settled reuse matches the full sum; 12-lamp shadow rays do not grow with the lamp count. A few-lamp moving frame matches the full-sum cost and is not faster. `genos-stress noise-gate` is s7 (grade A at 96×54, 16 lamps, random path). `--broken` must fail. 1080p: `cargo run --release -p genos-stress -- noise-gate --size 1920x1080 --preset high --lamps 16 --out genos-debug/noise` | this change |
| [LSMOOTH](experiments/LSMOOTH-lighter-smoothing.md) | 2026-10-12 | Lighter smoothing | dropped (Anthony) | none |
| [ADR0039-settle](experiments/ADR0039-settle-flicker.md) | 2026-11-09 | Static settle flicker and the camera-step snap, ADR 0039 settings on and off | measured; no shader change. Flicker is the legacy relight and screen probes while the drain is open. The step's mean luminance change stays under 0.001 at 160×90 | this change |

# Architecture and component notes (history kept as written)

How GI, the lighting engine, works: direct light, shadows, global illumination, the reference it is checked against, and the checks. Each component lists our method, the published method it compares to (Lumen and papers, with links), how and why ours differs, current scores and open issues. The plan and budgets are in [GI design](../gi-design.md); the gate is in [Debugging](../debugging.md). Update this file whenever a method changes, in the same commit as the code.

Scores are gi-check numbers (linear luminance, share of the light) against the GPU path-traced references, at the commit named in each section. "P6" is the probe path (6ce7fd4: screen probes, light cache in push mode, `GENOS_LIGHTING_WORLD=0`); it was the GI default until S54K. Default now (no env, S54K): GI with the surface cache, `GENOS_LIGHTING_WORLD=3`, `GENOS_LIGHTING_WORLD_CAP=64`, `GENOS_LIGHTING_SC_FLAGS=6007050`, `GENOS_LIGHTING_SC_LOCAL=1`; P6 back with `GENOS_LIGHTING_WORLD=0`. GI v1 was removed on 2026-10-12 and there is no lighting-selection switch: plain `make stress` / `make run` run this lighting with the tuned defaults (see "GI v1 removed" below). "SC" is the surface cache (`GENOS_LIGHTING_WORLD=3`, branch `surface-cache`, flags in `GENOS_LIGHTING_SC_FLAGS`).

## Names (2026-10-12)

The lighting has one name scheme, `lighting`, everywhere. The old `gi2` names map one to one:

| Kind | Now | Was |
|---|---|---|
| Rust module | `crates/render/src/lighting_gpu.rs` (included into `gpu.rs`) | `gi2_gpu.rs` |
| Shaders | `lighting_place`, `lighting_trace`, `lighting_direct`, `lighting_gather`, `lighting_filter`, `lighting_compact`, `lighting_cache`, `lighting_compose`, `lighting_check` (`.comp`); `lighting_common`, `lighting_pack`, `lighting_cache`, `lighting_cache_slots` (`.glsl`) | `gi2_*`; `lighting_direct.comp` was `gi2_light.comp` |
| Rust items | `Lighting` (the GPU state, `Gpu::lighting`), `lighting_*` functions, `LIGHTING_*` constants | `Gi2`, `gi2_*`, `GI2_*` |
| GLSL items | `lighting_*` functions, `LIGHTING_*` constants and offsets | `gi2_*`, `GI2_*` |
| Renderer API | `lighting_still_frames`, `lighting_probe_samples`, `settle_stats`, `picture_settled` | `gi_v2_*`, `tier_stats` |
| Log lines | `LIGHTING_MS`, `lightingsc` (surface cache trace), `lighting:` | `GI2_MS`, `gi2sc`, `gi2:` |
| Test | `crates/render/tests/lighting_frame.rs` | `gi2_frame.rs` |
| Env | `GENOS_LIGHTING_*` | `GENOS_GI2_*` (deprecated aliases, one warning per name for one release); `GENOS_LIGHTING_DEBUG` also accepts `GENOS_GI_DEBUG` |

`gi-check` keeps its name (it is the tool), as does `GENOS_GI_CHECK_BOUNCES`.

No environment variable is needed: `make stress` and `make run` run the tuned defaults baked into the code (`LIGHTING_DEFAULT_WORLD` = 3, the surface cache; `LIGHTING_DEFAULT_SC_FLAGS` = 6007050). There is no lighting-selection switch (`GENOS_GI` is gone). The remaining variables are optional debug and tuning knobs:

- Debug and traces: `GENOS_LIGHTING_DEBUG` (per-round counters; reads GPU counters back, so not for fps runs), `GENOS_LIGHTING_SC_TRACE` (surface cache claims and relights per readback), `GENOS_SCENE_DELTA` (resident scene and mesh field delta runs). The dump, the counters, the MCP commands, the stuck and pop checks, the headless path, and the overlays are inventoried in [the debug standard](debug-standard.md). That file is the reference other systems match.
- Tuning (A/B only): `GENOS_LIGHTING_WORLD` (0 probe path P6, 3 surface cache), `GENOS_LIGHTING_SC_FLAGS`, `GENOS_LIGHTING_SC_LOCAL`, `GENOS_LIGHTING_SC_SETTLE`, `GENOS_LIGHTING_WORLD_CAP`, `GENOS_LIGHTING_TILE`, `GENOS_LIGHTING_CACHE_HZ`, `GENOS_LIGHTING_CACHE_PICKS`, `GENOS_LIGHTING_FILL`, `GENOS_LIGHTING_YOUNG_ONLY`, `GENOS_LIGHTING_MOVED_DROP`, `GENOS_LIGHTING_URGENT`, `GENOS_LIGHTING_BORROW`, `GENOS_LIGHTING_ASYNC` (async compute light cache, off by default), `GENOS_LIGHTING_ATROUS_DIRTY` (a-trous work-list dirty fraction, default 0.25; `0` dense sweep, `1` lists up to the cap), `GENOS_LIGHTING_DENOISE_RES` (`full` or `half`; high stays `full`), `GENOS_LIGHTING_DENOISE_ADAPTIVE` (off on high), `GENOS_LIGHTING_DENOISE_VARIANCE` (relative luminance deviation, default 0.02), `GENOS_LIGHTING_DENOISE_TILES` (shared-memory wavelet tiles, off on high).

Older entries below quote the names of their time (`GENOS_GI2_*`); read them through the table.

## Sources

- [W21] D. Wright, "Radiance Caching for Real-time Global Illumination", SIGGRAPH 2021 Advances. https://advances.realtimerendering.com/s2021/index.html
- [W22] Wright, Narkowicz, Kelly, "Lumen: Real-time Global Illumination in Unreal Engine 5", SIGGRAPH 2022 Advances. https://advances.realtimerendering.com/s2022/SIGGRAPH2022-Advances-Lumen-Wright%20et%20al.pdf
- [KN] K. Narkowicz, "Journey to Lumen", 2022. https://knarkowicz.wordpress.com/2022/08/18/journey-to-lumen/
- [DOC] Lumen Technical Details (UE5 docs). https://dev.epicgames.com/documentation/en-us/unreal-engine/lumen-technical-details-in-unreal-engine
- [SRC] UE 5.4 cvar defaults (mirror). https://indxzero.github.io/ue544cvarwiki/
- [ReSTIR GI] Ouyang et al., "ReSTIR GI: Path Resampling for Real-Time Path Tracing", HPG 2021. https://research.nvidia.com/publication/2021-06_restir-gi-path-resampling-real-time-path-tracing
- [DDGI] Majercik et al., "Dynamic Diffuse Global Illumination with Ray-Traced Irradiance Fields", JCGT 8(2), 2019. https://jcgt.org/published/0008/02/01/
- [SHaRC] NVIDIA, "Spatially Hashed Radiance Cache" (RTXGI 2.x). https://github.com/NVIDIA-RTX/SHARC
- [NRC] Müller et al., "Real-time Neural Radiance Caching for Path Tracing", SIGGRAPH 2021. https://research.nvidia.com/publication/2021-06_real-time-neural-radiance-caching-path-tracing
- [SVGF] Schied et al., "Spatiotemporal Variance-Guided Filtering", HPG 2017. https://research.nvidia.com/publication/2017-07_spatiotemporal-variance-guided-filtering-real-time-reconstruction-path-traced
- [ReBLUR] D. Zhdan, "ReBLUR: A Hierarchical Recurrent Denoiser", Ray Tracing Gems II ch. 49, 2021. https://link.springer.com/chapter/10.1007/978-1-4842-7185-8_49
- [GIBS21] H. Halén et al., "Global Illumination Based on Surfels", SIGGRAPH 2021 Advances. https://advances.realtimerendering.com/s2021/index.html
- [GIBS24] Apers, "Shipping Dynamic GI in Frostbite", SIGGRAPH 2024 Advances. https://advances.realtimerendering.com/s2024/content/EA-GIBS2/Apers_Advances-s2024_Shipping-Dynamic-GI.pdf
- [MSME] T. Stachowiak, multi-scale mean estimator (kajiya renderer, the estimator GIBS cites). https://github.com/EmbarkStudios/kajiya
- [A-SVGF] Schied et al., "Gradient Estimation for Real-Time Adaptive Temporal Filtering", HPG 2018. https://cg.ivd.kit.edu/atf.php
- [NRD] NVIDIA Real-time Denoisers (ReBLUR, ReLAX). https://github.com/NVIDIA-RTX/NRD
- [IC] Křivánek et al., "Radiance Caching for Efficient Global Illumination Computation", IEEE TVCG 2005.
- [LT] Conty Estevez, Kulla, "Importance Sampling of Many Lights with Adaptive Tree Splitting", HPG 2018. https://doi.org/10.1145/3233305

Research notes with the cvar values: `/workspace/research/lumen-digest.md` (agent box).

## GI pass times

`--gi-metrics` records one sample per collected lighting frame: pass times `direct`, `atrous`, `compose`, `trace`, `filter`, `gather`, `resolve`, and `lighting`, plus work counters `rays`, `cache entries refreshed`, and `lamps shaded`. `resolve` is gather + filter + compose and is not added again into `lighting`. Files land in `<out>/gi/`. MCP `gi_metrics` reads the window and writes p50 and p99. `GENOS_GI_METRICS` applies only when `--gi-metrics` was omitted. The picture path is unchanged. The lamp-pick diag bit, which only counts fresh shadow rays, is set only while metrics are on. The gate scripts are `debug/lighting/scripts/gates/`. The inventory is [the debug standard](debug-standard.md).

- Replicated state: none. The samples stay on the machine that drew the frame.
- Authority: the machine that shades the picture.
- Prediction / rollback: none.
- Determinism: the counters follow the frame inputs. The timestamps are device-dependent.
- Headless server: a server that does not shade leaves the counters at zero.

## Settings

Presets, per-feature toggles, quality knobs, the scene text, Rhai, the debug menu, the launch arguments (`--preset`, `--bounces`, `--ambient`, `--time-of-day`), and the MCP commands are in [toggles.md](toggles.md). The struct is `LightingSettings` on the scene. High is the tuned path this document describes. A feature that is off skips its passes and its buffers.

## Terrain range

The [cone shader](../../../crates/render/shaders/cone_common.glsl) can address probes up to level 15. At 512 m per cell the signed key holds 128 cells in each direction. Reserving three cells for neighbours and rounding leaves 64 km along each axis. Level 12 used to lose distant probes beyond about 8 km.

The [terrain stream](../terrain.md#camera-residency) sets the horizon in `scene.eye.w`. A zero value disables the fade. Both full composition paths blend lit surfaces toward the sky at the horizon. The [direct and bounce checks](../terrain.md#check-the-horizon) show the unfaded contributions. The larger probe range leaves shadow tracing distances and terrain casting unchanged.

## Direct shadow detail in flight

The cone renderer evaluates the lamp's intensity, falloff and angle per
pixel. When the 6.25 cm soft shadow edge projects to less than one pixel,
the renderer blends from pixel visibility to the visibility gathered at
nearby probes. At a quarter pixel it skips the extra map and contact
queries. Projection uses view depth for perspective cameras and the
height of the view for parallel cameras. A magnified scope keeps full
detail. The lamp stays in the lighting calculation across both boundaries.

An empty airborne field has no voxel sun shares. A populated field keeps
six bits beside the landscape addresses, one for each face direction.
The first solve marks directions where any static surface sees less than
the full sun. Later sun updates can set more bits. Only a new field clears
them, so a redundant bit costs another lookup. Where a bit is clear,
every matching face has the same full visibility and the pixel can skip
the eight neighbouring samples. Both paths still check moving objects and
landscape triangles for sun occlusion. The landscape shadow bits used for
bounce stay separate.

The resolve and fill passes unpack a visible surface's material once.
Keep its eye and offset separate for landscape shadow rays. Adding them
before transforming to local coordinates loses small details far from the
origin. The gather tile includes the neighbouring samples needed by the
ground filter. Metals, two-sided surfaces and shadow edges retain their
direction and visibility tests. Compare the sum of `shade`, `resolve` and
`fill` in `CONE_MS` with `GPU_MS lighting_total` on the same frames.

Run `cargo test -p genos-render --test cone_stability a_lamp_stays_lit -- --nocapture`
to measure the largest brightness step on a wall through a round trip.

## Terrain bounce

The renderer measures roof areas once for a given set of landscape
casters. Moving the camera changes their distance scores and anchor
positions. Rechecking every triangle on each move used to stall the editor.
Each caster keeps its roof measurement across changes to nearby tiles.
A different pose, footprint or material sidedness requires a fresh
measurement. During a flight between towns, checking every roof again
could add 45 ms to a frame.

Terrain snapshots share immutable vertex and index records with the stream.
Within one snapshot, repeated models share local positions, colours and
texture coordinates. Each instance supplies its own transform, tint and
material. The worker derives face normals from the triangle positions.
The renderer retains the most recent distant snapshot's immutable mesh
streams by caster key, so the next snapshot can borrow them. Local
updates leave that cache intact. Replacing the distant set drops unused
streams. Check `RENDER_US scene` on a flight for CPU stalls.
Run `cargo test -p genos-render --lib cone_field::ground` to exercise
instance sharing and material changes.
Run `cargo test -p genos-render --lib a_lighting_job_can_finish` to check
shared storage and lighting after the stream evicts a tile.

The renderer chooses the regions to refresh and takes one snapshot of
the meshes that overlap them. The cone field worker rasterizes the local
ground and each missing distant region from that snapshot. The stream can
evict tiles immediately. Only one build can run per renderer. A completed
build for a different world is discarded. The local field stays visible
while the replacement uploads and shades.
The shared distant cache can retire a displaced region before upload if
the new field needs its space.

The camera predicts separate centres for the near clip and the distant
roof scores. Flight steps up to 8 m per axis contribute to velocity.
Larger jumps clear it. The near clip leads by at most 2 m. Roof scoring
looks one measured build ahead, capped at 32 m per axis. A flight through
empty space keeps the existing GPU field when all region offsets match.

For each replacement, the renderer traces four edge rays per surface,
then visibility links and finally the direct contribution. After the
frame fence signals, it reads the GPU duration and the first cone pass.
It uses that pass to estimate preparation cost per group of 64 surfaces
for each step. Work above the moving estimate reduces the next batch
quickly. Spare time increases it more slowly. The target is 18.5 ms
to leave 1.5 ms for changes in the view. The minimum batch keeps updates
moving under load. Devices without timestamps use fixed initial estimates.
This is a soft budget. The initial field and immediate light changes
can still exceed it.

With `GENOS_GPU_TIMES=1`, compare `LANDSCAPE_MS` groups and elapsed time
with `GPU_MS`. Check `LANDSCAPE_READY` for total build time and validity.
A smaller batch can delay the handoff. Run
`cargo test -p genos-render --test gate_presented hard_day_night`
to check a sudden switch from the first frame through handoff.

Visible direct shadows use the current frame. For a replacement field,
seven exchanges and two filters process up to 65,536 surface updates per
frame. A light change invalidates a partial replacement solve. The previous
frame keeps its descriptors and buffers until its fence signals.

For an existing field, cloud drift and small solar turns share the
GPU budget with replacement work. The renderer measures sunlight,
uncached lamp rays and exchanges separately. It schedules groups of 64
surfaces, starting with the near field. Exchanges and filters run in
whole passes. Only the final filter publishes light to the gather.
The soft target ranges from 0.6 to 3 ms. A whole pass or the minimum
progress requirement can exceed it.

During a refresh, later steps set one pending flag. The renderer keeps
the current sweep and reads the latest weather for each batch. Once
the weather stops, one final sweep covers the whole field with that
weather. On a stable field each sweep needs at most 16 direct batches
and nine exchange and filter passes. A new weather grid, a large solar
change or a lamp change still triggers an immediate solve.

Use `GENOS_GPU_TIMES=1` to compare `RELIGHT_MS` with `GPU_MS`.
The group count for exchanges includes each pass. Run
`cargo test -p genos-render --lib relight_tests` to check progress
under continuous requests and
`cargo test -p genos-render --test gate_presented cloud_over_the_floor`
to check the reflected light as the cloud arrives and leaves.

With 32 or more scene lights, eight GPU threads share the lamp list for
each surface. They sum the contributions in a fixed order. Smaller scenes
use one thread per surface. Both paths test all lamps that reach it.
Run `cargo test -p genos-render --test gate_presented splitting_a_lamp`
to compare the reflected light from one lamp and 35 lamps of equal
combined intensity. For flight performance, compare the slowest frames
and count frames over budget with `GENOS_GPU_TIMES=1`. Stationary
`lighting.cone_stats` samples can miss the entire region update.

Run `cargo test -p genos-render --lib landscape_preparation_tests` for
prediction, completion and invalidation. Use
`cargo test -p genos-render --test gate_presented landscape_bounce_stays`
to compare the first replacement frame with the settled wall.

Both landscape filters always include the receiving surface. A lifted
edge ray can meet a sloped board and put its own sample behind the
clipping plane. Apply that plane only to neighbors. Otherwise an isolated
sample can skip the final write and the gather can read an unwritten
RGB9E5 word from a distant region.

To check for missing writes, temporarily store packed magenta
`vec3(60000., 0., 60000.)` when the filter weight is zero. Inspect thin
fencing, roof edges and shutters after the first solve and after cloud
changes. No magenta should reach the image. A clear zero-filled buffer
can hide this defect.

When the local field moves, the renderer keeps the filtered light of
reused distant regions with complete visibility links. It still shades
new regions and refreshes the others when lighting or geometry changes.
Run `cargo test -p genos-render --test gate_presented landscape_hangars_relight_on_return`
to check that a changed sun and sky reach previously visited hangars.
Repeatedly solving all regions on field swaps caused long lighting
frames during flight. Check `GPU_MS` lighting across the swaps.

For a flight over a populated landscape, set `--gpu-times 1` and inspect
the `scene` column in `RENDER_US`. It includes snapshot preparation and
finished field handoff. It used to include hundreds of milliseconds of
synchronous ground rasterization when the camera changed regions.

The lighting cache checks terrain mesh vertices and colours only for tiles
that intersect the local field or a resident distant field. Streamed patches
affect only the local field. Shadow casters can block sunlight from outside
either field, so the cache still checks all their keys. Checking every loaded
terrain vertex used to cost about 69 ms per stationary frame at Long Rise.

The cone renderer samples nearby ground in world space. A wall can pick up
the colour of sunlit gravel even when the gravel is outside the view. The
[ground samples](../../../crates/render/src/cone_field/ground.rs) enter
the same voxel field as other diffuse surfaces. The [light pass](../../../crates/render/shaders/cone_light.comp)
uses the incident light, the orientation of each voxel face and the linear
diffuse reflectance. A change in sun direction refreshes the stored sun
visibility. Opaque landscape triangles can block the sun at the reflector.
Their shadow bits stay separate from the sun shares used for direct light,
so direct shadows still use the pixel position.

- A terrain model samples its repeating base colour through the mesh UVs.
  The material factor, vertex tint and metallic fraction determine the
  diffuse colour. Height in alpha leaves that colour intact.
- A heightfield uses the linear colours of the terrain samples. Refined
  patches blend colour and height toward the parent. Fine grain, mapped
  normals and parallax stay in the visible material.
- The field covers a 32 m cube on a 25 cm grid. Upward faces with
  a vertical normal component of at least 0.5 share the heightfield's XZ
  grid. Downward faces use the same grid from below. Steeper faces project
  along X or Z, whichever has the larger normal component. Each sample
  carries its actual surface area, orientation and diffuse colour. Refining
  the field places the smaller samples on that same plane.
- The worker scans inward from each of the six directions separately.
  Within a column it keeps the outer surface and each layer at least 25 cm
  behind the last one kept. A thin floor panel replaces the gravel under
  it. A roof and its floor can both reflect light. Opposite faces survive
  even on a 7.5 cm canvas wall. A double-sided material supplies both
  orientations. A single face still blocks light from behind.
- Coverage fades over the outer 6 m. The [terrain sky light](#terrain-sky-light)
  supplies the estimate outside both fields. The heightfield itself still casts no sun shadow.

A hangar can extend beyond the entire near field. On first approach the
renderer looks for broad downward faces on resident opaque meshes. It ranks
their projected areas by distance squared and caps each area at the mesh
footprint or 1,024 m², whichever is smaller. A double-sided roof counts
from below. This needs no room tags or previous visit.

The [landscape cache](../../../crates/render/src/cone_gpu/landscape.rs)
stores multiple 256 m cubes on a 1 m grid. Nearby roofs share a region.
The renderer snaps anchors to 16 m and checks priorities again after
16 m of travel along any axis. Regions sample opaque models and terrain
meshes. Streamed heightfield patches stay local.

Set `cone_cascades.landscape_cache_mib` to 0–1024 MiB. Zero disables
distant regions and keeps the near field. The renderer reserves the
configured size (default 128 MiB, capped by the device storage buffer
range) when it has a region to store. Near fields have separate buffers.
Use `cone_stats` to compare occupied bytes with the reservation and see
how many regions the renderer retained. A higher priority roof can evict
lower priority regions when space runs out.

Completed paths stay in the same GPU buffer across near field changes
while geometry and coverage match. The light passes evaluate the current
lamps and sky against those paths. The gather picks the closest covering
region and blends near detail into distant light from 6 to 12 m along the
largest axis from the eye. The near field boundary also limits its
contribution. The first field still needs time to load and trace.

In a field with sides or undersides, the [landscape pass](../../../crates/render/shaders/cone_landscape.comp)
also computes diffuse light at the individual surfaces. Nearby faces can
share a voxel even when one faces outside and one faces inside. Each near
sample traces 128 cosine-weighted directions. The coarser distant grid
uses 64 directions per sample. Both sets cover the hemisphere. Each
surface uses the same rotation on every visit. Each visibility step
traces half as many pairs on the distant grid. This change affects
diffuse visibility only. A narrow opening may get fewer samples.

When a hardware triangle scene is ready, the reflector checks the
segment to a point lamp or the ray to the sun against it. Both structural
geometry and trim cast shadows. The software tree provides the same
check while hardware tracing is unavailable. The directional links
still use the software tree to find the nearest face and its normal.
Each exchange and filter can process independent regions together.
A barrier separates the stages so all receivers see the completed pass.

The [lighting key](../../../crates/render/src/cone_gpu/light_key.rs)
includes the atmospheric grids. The runoff window travels with the
camera and affects only the presented material. Slow daytime changes
use the existing probe rotation while the landscape updates in batches.
This includes small changes in local air extinction up to 0.001 per km
when the sun is high enough and the weather grids are unchanged.
Lamp edits interrupt that work, even when daylight changes in the
same frame. Changes to mesh or analytic blockers invalidate the point
contributions and force the resident solve. Moving occluder proxies
update during the gather. Rebuilding geometric links for a new field
still takes time.

The initial field fills progressively over 16 frames, with eight rays
per near sample and four per distant sample each frame. During flight
the renderer traces the replacement in spare field buffers. The current
field stays visible until the replacement finishes. Camera prediction
includes the time to trace the paths.

A ray stops at the nearest opaque triangle, a nearer
streamed tile or a solid blocker. The triangle normal selects the face toward
the origin. A hit with no matching reflector absorbs the ray. A flat apron
that continues beyond the grid can use a coplanar sample on the border.

A distant sample can hit one bright reflector and leave a round spot on
an otherwise dark yard. When at least three connected samples contribute
to a filter pass, the distant grid limits the brightest sample to the
luminance of the second brightest. The near grid keeps its original peaks.
Compare the same camera with `cone_cascades.bounce=0` and then with only
`cone_cascades.direct_lamps=0` to isolate these spots.

Direct point lamps also check the segment from the receiver to the bulb
against the landscape triangle tree. The gather pass removes blocked
lamps before nearby pixels share the list. Unmatched edge pixels and
startup frames check their own paths. This works on first approach with
sun and bounce disabled. Run
`cargo test -p genos-render --test gate_presented distant_point_lamp`
to compare a blocked lamp with the same lamp after hiding the blocker.

For example, a landscape mesh named `wall` can have an opaque sibling
named `wall.solid` at the same transform. Point lamps without shadow maps
fade the shadow of the trim on `wall` between 50 and 100 metres from the
camera. Beyond that they trace only the structural tree. Leave doorways
and window openings in the solid mesh. A collision panel that covers a
window will also stop light. Meshes without a matching sibling keep their
full geometry. Mapped lamps, sun and diffuse paths traverse both trees,
which share the original triangle storage.

The landscape tree stores binary visibility. Glass with effective opacity
below 50% lets light through, even when the pane has solid collision.
This approximation omits tint and partial absorption.

Only directions that escape reach the [environment](#terrain-sky-light).
Sun and point lamps have their own shadow checks at the reflector. Seven
passes exchange diffuse radiance along the saved paths. Changing the lights,
sky or horizon reuses the paths. Moving a landscape model rebuilds them with
the field. The final [gather](../../../crates/render/shaders/cone_gather.glsl)
uses the geometric normal and distance from the plane. Both the gather
and the path lookup reject samples 1.5 cm or more from the plane. A
sample on the slab below a narrow joint can otherwise darken both panel
tops across a 25 cm cell. Four short rays
along the plane locate barriers to interpolation, such as a wall cutting
across a continuous slab. These rays start 2.5 cm above floors and
ceilings and 6 cm out from walls. A smaller offset on a corrugated wall
can isolate every strip between ribs. The wider offset lets indirect
light blend across shallow relief. It can also smooth the bounce behind
a thin projecting lip. The plane test still uses 1.5 cm.
The side of flush trim can round behind the adjoining wall. For nearly
perpendicular faces, the detail lookup accepts the same 1.5 cm tolerance
and still checks the barriers. Otherwise a single column of trim can
fall back to a bright probe inside the building.
To reduce blotches from the finite ray count,
two five-tap passes smooth indirect light along the surface axes. They
reject neighbors off the plane and stop at barriers. Ambient occlusion still acts on the received
light at the pixel.

The directories cost about 448 KiB nearby and 1.75 MiB at distance.
Each field adds 328 bytes per sample. The 16-bit links allow 65,532
samples per field. If the near field exceeds that limit, the worker
removes outer layers in 25 cm steps until the inner cube fits. It keeps
all orientations within the cube. The 6 m fade starts at the new boundary.
The voxel field still uses all samples.

Check `lighting.cone_stats` under `field` when a lamp lights the outside
of a closed wall. In Veyra, set the eye to (−80745.727, 61.26443, 74390.773),
yaw to 37.575706 and pitch to −0.066 radians. At the join between the red
and white houses, 93,533 surface samples previously left zero near visibility
samples. This view now retains 63,794. Check the shaded plaster and the
vertical trim beside the brown shutters. Light still passes through the slats.

If a distant field exceeds 65,532
samples, it keeps upward surfaces in 8 m tiles beneath roofs and one ring
of adjacent tiles. It retains walls and undersides. A distant field still over
budget contributes no samples. The voxel estimate fills uncovered areas.
Expect less reliable enclosure there. Thin trim and very small
openings can fall between samples. The paths describe the static field.
Moving objects retain their separate visibility pass.

At the default `cone_cascades.theta=2` the nearest cascade has eight
direction bins. One stacked case could block an entire bin and leave a
sharp rectangle on the canvas. In terrain scenes the [trace pass](../../../crates/render/shaders/cone_trace.comp)
now traces the four child directions in each of those bins, each at half
width. It averages radiance, transmission and the first moment into the
existing record. This adds near-field tracing work without growing the
tables. Finer angular settings and the farther cascades keep one trace
per bin.

On Wayland run the following checks of the presented indirect view.
The close wall checks average 6,240 pixels. The floor check samples strips
along the joint and on both panels.

```sh
cargo test -p genos-render --test gate_presented -- dense_landscape terrain_bounces terrain_under_a_roof landscape_side landscape_walls landscape_floor_joint landscape_bounce_stays landscape_hangar --nocapture --test-threads=1
```

- `terrain_bounces` switches the UVs between red and blue gravel and blends a
  streamed patch to its parent colour. The downward-facing canopy intercepts
  skylight too, so the sun-off control keeps the canopy in place.
- `terrain_under_a_roof` adds the roof top over the same underside. The wall must follow
  the floor colour in shade. Lowering the sun lets light in through the opening.
- `landscape_side` puts a textured panel behind the camera. Its two sides
  are 10 cm apart. Before side capture, red, blue and sun off all gave
  RGB (48, 47, 47). The wall must follow both the colour of the face toward
  it and the sunlight on that face. The `landscape_faces` knockout removes
  the side reflection.
- `landscape_hangar` starts 80 m outside a 20 m hangar. It reads the central
  36 pixels of the rear wall at nine positions on approach and retreat.
  It switches off daylight, restores it and closes the door in the same
  world. The large apron exercises the sample limit. On lavapipe, the red
  channel stayed at 29–30 with the door open and fell to 0 when closed.
  Use `--features knockout` and `GENOS_KNOCKOUT=landscape_distant`
  to reproduce the bright rear wall on first approach.
- `landscape_hangars_relight_on_return` places three hangars 400 m
  apart. It reads the rear walls every metre from 100 m to 6 m, changes
  the sun direction, intensity and sky, then repeats the approaches.
  It also drops the budget to 6 MiB to force eviction and then to zero
  to check near lighting alone.
- `landscape_walls` rotates a hangar 45 degrees. Its walls are 7.5 cm thick.
  The `hangar::dense_landscape` test adds 4 floors to exceed the near field
  limit and disables the distant cache. The sealed wall previously read
  RGB (11, 7, 9) from the sky. The wall now reads (0, 0, 0) in each
  control and admits both sources when open. Run with `--features knockout`
  and `GENOS_KNOCKOUT=landscape_visibility` to reproduce the leak.
- `landscape_floor_joint_keeps_the_panel_tops_bright` exposes a lower slab
  through a 2 cm gap under uniform skylight. The joint reads 1 in the
  green channel. Both panel edges rose from 36 to 60, matching the
  interiors at 60. Run with `--features knockout` and
  `GENOS_KNOCKOUT=landscape_plane` to restore the old 6 cm tolerance.
- `landscape_bounce_stays_steady_when_the_field_moves` moves the eye 4 m
  and compares the first presented wall after replacement with the wall
  16 frames later. Across 6,240 pixels the mean absolute channel change
  fell from 5.35 to 0 on the RTX 4070. The limit is 1 level out of 255.
  Use `GENOS_KNOCKOUT=landscape_ready` with `--features knockout` to show
  the eight-direction estimate on the first frame again.

See [the lighting probes](debug-standard.md#terrain-bounce) to inspect a scene.

## Terrain sky light

With a terrain horizon, the uncovered part of a cone that escapes below
the horizontal plane sees sky radiance multiplied by `ambient_ground`
(linear RGB clamped to 0–1). This estimates distant ground reflection.
Glossy cones blend across the horizon according to their width. In open
space without a terrain horizon, the sky surrounds the scene.

Run `cargo test -p genos-render --test gate_presented terrain_sky -- --nocapture`
on Wayland. The test compares indirect light on the lid and side of a case
with open sky, terrain and white ground. The direct view checks that the
sun lights only the lid.

## Terrain model shadows

The cone renderer tests sunlight against visible opaque `terrain-model`
triangles. [Landscape](../../../crates/render/src/landscape.rs) builds
local triangle trees at import. Pose and visibility changes update the
tree over their bounds in the mesh field. The [sun query](../../../crates/render/shaders/landscape_sun.glsl)
keeps the eye separate from the pixel offset to preserve detail far from
the origin. It starts 3 mm off the geometric surface and skips the first
millimetre of travel. One ray gives a hard edge. Cutouts and the heightfield
itself do not cast through this path.

Static source glTF draws sample the linear red channel of
`occlusionTexture` with its chosen UV set and strength. The upper seven
bits of the G-buffer colour alpha carry occlusion. The low bit still
marks two-sided faces. Occlusion attenuates indirect light. Direct light
and emission keep their own values.

Run `cargo test -p genos-render --test gate_presented landscape -- --test-threads=1 --nocapture`
on Wayland. The tests hide a neighbouring caster while keeping a self-shadow,
then isolate indirect and direct light on a mapped surface. Set
`GENOS_SCENE_DELTA=1` to report the resident triangle storage and visible
subtrees when the tree changes.

## Moving occluders

The cone renderer reads up to 12 rigid boxes or cylinders from
`World::moving_occluders` each frame. Give each shape a rigid world pose and
local half extents. A cylinder runs along local X and its other two extents
are its radius. The sun uses the filtered outline at the receiving pixel.
Diffuse light uses a local estimate of how much of the sky the shape covers.
These shapes leave the static probe field and point lamp maps unchanged.
Use the direct and bounce views to inspect each contribution separately.

A wheel once used a world-aligned box that grew as the tyre rotated.
Coarse probes could darken an entire patch of road and miss the new
contact. Run `cargo test --release -p genos-render --test cone_moving_shadow a_rolling_wheel`.
It reads the next presented frame after a spin, move and removal under
sunlight and again under sky light alone. With the `knockout` feature,
`GENOS_KNOCKOUT=cone_moving_occluders` removes the shadow and fails the check.

## Frame overview

One frame, passes in order (`crates/render/src/lighting_gpu.rs`, shaders `lighting_*.comp`); every pass has at most one trace site:

1. `lighting_place`: one screen probe per 16 px tile on the G-buffer.
2. `lighting_trace`: this frame's stratum of each probe's rays, re-traces of kept rays that cross a change, fills for newly seen surfaces, and the light cache's rays (async queue).
3. `lighting_light`: direct light with traced shadows at every pixel and every hit.
4. `lighting_gather`: each probe bins its kept rays by direction.
5. `lighting_filter`: three probe-space filter rounds, then SH.
6. `lighting_compact` / `lighting_cache`: the light cache (or surface cache) relights a batch.
7. `lighting_compose`: pixel = emitted + direct + interpolated probe (or cache) irradiance. Every compose compile, flags on or off, omits the neighbour walk. Maintenance enqueues the texel and requests the lattice. A gather dispatch on the cache timestamp fills both before compose. Compose loads the lattice blend at the pixel corner. The rgb9e5 seed is the handover copy. The lavapipe check is that `main` in every compose specialization does not reach that walk. The picture stays in the output buffer. A frame whose camera, meshes and lamps match the last one (surface cache on, picture small enough for the block list) dispatches only the 8×8 blocks a producer marked: the direct pass when the surface point, direct light or emission changed; the surface-cache push when a texel's filtered field changed and that texel was read by a block. The list is an indirect dispatch. Nothing marked means no groups. `GENOS_LIGHTING_COMPOSE_ALL=1` forces a full compose. While that camera holds, a filtered field keeps being shown after S72V10's two-frame stamp would have dropped it (see Deviations).

## Scene representation and tracer

- **Ours:** one software tracer over mesh SDF instances (`mesh_field.glsl`): sparse 8³ bricks of byte distances near the surface, one coarse byte per brick elsewhere, sphere-traced in object space after clipping to the instance bounds. All GI rays (probe, cache, shadow) use it.
- **Reference:** Lumen software RT uses per-mesh SDFs near and a global SDF far; hardware RT uses a BVH [W22, KN].
- **Differences:** no far global SDF yet; the design wants world-anchored far bricks instead of camera clipmaps (clipmaps change with the camera). No hardware path yet.
- **Open:** far field (long rays) and hardware RT are not built.

## Direct light and shadows

- **Ours:** `lighting_direct.comp` lights pixels and ray hits in one loop. Pixel direct uses the Appendix B mix when `direct_specular` is on (default off, until the 4070 cost check). Hits, fills, and the cache stay irradiance. `direct_specular=off` is the Lambert picture. Screen pixels (`restir_di`, default on) keep the sun and the four brightest near lamps on one disc ray each, with the area mean. Every other near lamp is a cascade visibility sample at the shell that contains it, times this pixel's unshadowed `lamp_light`. The initial, temporal, and spatial passes are deleted. There is no pairwise sample on that path. `restir_di` off and `LampShadeGate::Exact` are the labelled sum. A GI hit with one to eight reaching point lamps sums them. More than eight, and the fills and cache rays, stay on systematic samples. The sun's exact ray aims at one point on the solar disc. The flame stays on the centre.
- **Reference:** Lumen uses virtual shadow maps for pixels and shadow-map lookups plus traced rays for surface-cache texels, up to 8 lights per 8×8 card tile [W22]; MegaLights samples many lights stochastically and denoises. Many-light trees [LT].
- **Differences:** the sun and the four brightest near lamps (`RESTIR_EXACT_NEAR`) are traced exactly, one disc sample and the area mean. Every other near lamp is a cascade visibility mean, one disc ray per cell per frame, times this pixel's unshadowed `lamp_light`. The brightest lamp is left out of that table so it is not counted twice. Departure from Bitterli et al. 2020: product pixels do not run RIS candidates, a temporal reservoir, or spatial reuse. The offline checkers `restir-ref` and `restir-gpu` still do. A GI hit with one to eight reaching point lamps is summed lamp by lamp. More than eight keeps one systematic sample, so the shadow-ray cost stays one ray on a many-lamp hit and rises from one ray to the lamp count on a hit that eight or fewer lamps reach. The exact-lamp mean is the disc sample's visibility times the centre irradiance, cap 4096. A changed lamp that reaches the pixel reweights that mean. The design's deterministic light-tree cut per tile is not built. The shadow cell cache is unchanged. World-cell light lists stay out.
- **Scores (P6):** direct view matches a `bounces: 0` trace to about 2 %.
- **Open:** light tree for many lamps. The exact shadow is the disc sample above. A spherical emitter's falloff is not this.

## Screen probes (final gather)

- **Ours:** one probe per 16 px tile (smaller below 720p, about 45 rows), placed on the G-buffer at the tile centre or the first of four inner points that has a surface. 64 rays per frame per probe, in 8 strata (frame f traces stratum f mod 8), so a probe sees 512 directions. Pixels take the 4 nearest probes weighted by plane distance and normal (`lighting_compose`).
- **Reference:** Lumen places probes on G-buffer pixels on a 16 px grid, refines adaptively down to 4 px where interpolation fails, jitters placement and directions every frame, 8×8 octahedral rays, BRDF-guided product importance sampling (about 4×), and a 10-frame temporal filter [W21 s.33-52]. Irradiance caching [IC] is the origin of the adaptive refinement.
- **Differences:** fixed strata instead of per-frame jitter (no crawling noise; error is a still pattern). No importance sampling and no adaptive refinement yet.
- **Scores (P6):** settled mean 0.033-0.042 per view (limit 0.043 with GPU refs); room 48 px swim 0.0025 (target 0.0006, MISS); light structure 0.0143 (target 0.010, MISS); close-up 0.0106 PASS.
- **Open:** bounce swims while the camera turns (Anthony, 11:27) because the probe grid slides with the screen; adaptive probes; BRDF importance sampling.

## Kept hits (temporal reuse of visibility, not light)

- **Ours:** a probe keeps the hits of its last 8 strata. Each frame every kept hit is shaded again (`lighting_light`), so no light is carried over: a lamp that moves or switches shows in full next frame. A probe that slid on its surface takes strata from last frame's neighbours within 2.5 spacings on the same plane (parallax-corrected). Kept rays crossing the bounds of a moved object are re-traced; strata nobody traced (newly seen surfaces) are filled from the probe this frame.
- **Reference:** Lumen accumulates *radiance* over 10 frames with per-pixel depth rejection and a fast-update mode for pixels whose rays hit movers [W21 s.98-100]. ReSTIR GI [ReSTIR GI] reuses path samples (visibility and radiance) with reservoir resampling and validation rays. SVGF / ReBLUR [SVGF, ReBLUR] accumulate radiance with variance-guided rejection.
- **Differences:** we reuse visibility only, so light changes have no lag and no ghosting; the cost is fewer effective samples than a 10-frame radiance history while moving. Closest to ReSTIR GI's sample reuse with re-shading, without resampling weights.
- **Open:** importance resampling of kept hits (ReSTIR-style) could raise effective samples.

## Probe filter

- **Ours:** `lighting_filter.comp`, Lumen's recipe: 3 à-trous rounds (neighbours 2, 4, 8 probes apart) over 3×3, same direction, depth-only weight, neighbour ray used only if its hit seen from this probe is within 10° after clamping its distance to our own. Last round projects to SH (bands 0-2, cosine-convolved).
- **Reference:** Lumen: 3 passes of 3×3 neighbours, depth weight, 10° hit angle, hit-distance clamp [W21 s.57-63].
- **Differences:** à-trous spacing (2/4/8) instead of adjacent neighbours, to spread residual noise into blotches wider than the light varies (helps grid redraw and blotch).
- **Scores (P6):** blotch PASS (limit 0.023).

## Light cache (ray-hit irradiance, push mode)

- **Ours (P6 default, `GENOS_LIGHTING_WORLD=0`):** a hashed cache of world patches (1M slots, 16-slot search) keyed by position, axis normal and size (25 cm × 2^level beyond 8 m from the eye). Ray hits read it to get the bounce (multi-bounce by feedback). Each round relights a batch of 16384 patches with 64 rays each, young patches first; each relight replaces the value (no running mean). Patches unread for 1800 frames are freed.
- **Reference:** SHaRC [SHaRC] (hashed world cells, accumulate then resolve); NRC [NRC]; Lumen's surface cache radiosity at hits [W22]; DDGI probes [DDGI].
- **Differences:** replace-on-relight keeps it noisy per patch but unbiased and lag-free; ray hits average over many patches so the noise mostly cancels.
- **Scores:** lights-only return (lampret, limit 0.002): hall 0.0002, room 0.0001 PASS.

## Surface cache (default since S54K, `GENOS_LIGHTING_WORLD=3`)

- **Ours:** the light cache with fine texels that pixels read directly (bilinear over the 4 nearest texels on the pixel's axis plane): one size, 12.5 cm, at every distance (S57; before that 6.25 cm within 2.5 m of the eye, 12.5 cm to 8 m, then 25 cm × 2^level); ray hits read 25 cm patches, also one size at every distance (S57; before, doubling past 8 m). Each texel accumulates 64-ray sets as a running mean up to a cap (64). Texels start from a pooled Gaussian of their lit neighbours and from the lit texel twice the size. Relight budget: one batch of 16384 per round. Best flags 239882: slanted surfaces (|n| not axis-aligned) use the probes; texels read keep relighting at the cap with rotating ray sets (multi-bounce keeps arriving); hit patches replaced each relight (push-style, removes the hit-cache bias).
- **Reference:** Lumen's surface cache: mesh cards fixed by geometry, resident pages sized by distance (5-20 cm), lighting updated within a fixed per-frame budget by priority = LastUsed − LastUpdated (direct 1/32, radiosity 1/64 of the atlas per frame), radiosity accumulated over at most 4 frames, lighting resampled when a page is reallocated, unused pages kept 256 frames [W22, SRC]. In Lumen pixels never read the cache directly; it is only read at ray hits, behind the screen-probe temporal filter.
- **Differences and why:**
  - Pixels read texels directly: this is what removes the screen-probe swim (texels are world-anchored), so texel noise and drift are on screen; Lumen hides cache noise behind the final gather.
  - Running mean of up to 64 sets instead of Lumen's 4-frame accumulation, because the texel is shown directly.
  - Camera only orders updates (flag 524288, S31, testing): once a texel has a set its lit-from point is frozen (no restart when a nearer reader appears), and a texel claimed at a new size (the eye crossed a size ring) starts from the light and count (up to 16 sets) of the lit texel at the next size up or down, as Lumen resamples lighting on realloc.
  - Per-texel estimator (flag 1048576, S32, testing), after GIBS [GIBS21] and the multi-scale mean estimator in Barré-Brisebois et al., Ray Tracing Gems ch. 25, `MultiscaleMeanEstimator.hlsl`: besides the long-term mean each texel keeps a short-term mean (blend 0.08) and short-term luminance variance. The long-term blend is at most `1 / (n + 1)` for the first 16 sets, then the listing's catch-up. The short mean and the long mean integrate the unclamped set, so a small emitter stays in the short mean and catch-up does not spend the long mean on one later set. A noted lamp takes the new set whole. Fireflies above `0.1 + short mean + surface_cache.firefly_sigma * deviation` still limit the stored variance (default sigma 8, biased). Catch-up divides by the wider of that moment and the set's own. Converged texels whose sets agree (inconsistency < 0.3) go dormant: the sweep relights them one round in 8 to notice change, freeing budget for the rest (GIBS: dormant surfels fire only change-detection rays). Our ray count per relight stays 64; GIBS varies rays per surfel instead.
  - **Decision (S57, Anthony 2026-10-12): no camera-distance texel sizes.** The bands (6.25 cm within 2.5 m, 12.5 cm to 8 m, 25 cm and up past it, and the ray-hit patches doubling past 8 m) are removed. Every band edge was a ring that followed the camera; crossing it re-keyed texels into new cells that started with few samples, which Anthony saw as coarse grain on walls and floors while running that cleared only after he stopped. Inheriting light across the edge (S56, below) softened it but could not remove it: the new cells still converged from the start, and the far band's 25 cm cells were the ray-hit patches, which hold at most 3 one-relight sets (flag 131072). Lumen's cards are placed by geometry and keep their resolution through camera moves (its distance-based page sizing is a residency budget with hysteresis and resampling), and none of the surveyed papers keys cell size to the eye. Detail and effort now come only from the light and the schedule (below); the camera only decides residency (texels unread for 1800 frames are freed) and update order (young texels first).
  - Band crossings (S56, superseded by S57 the same day; Anthony saw a ring where quality dropped as he came closer): the size bands (6.25 cm within 2.5 m, 12.5 cm to 8 m, 25 cm and up past it) stay, but a texel claimed at a new size now inherits the old size's converged light bilinearly at its centre (the 4 nearest texels of the size up, or the 2 x 2 finer texels it covers) with their full sample count (to the cap), not one texel's light and at most 4 sets. Its own sets then blend in by count, so a crossing never shows fewer samples than before, in either direction. Band edges have 10 % hysteresis: inside the margin a pixel keeps reading the size its surface is already lit at. Debug view `texels` colours the size each pixel reads (red 6.25, green 12.5, blue 25 cm, magenta coarser; dim under 4 sets). Approach run (quick): grain 0.0059 -> 0.0052 (worst frame 0.0087 -> 0.0071), recovery 71 -> 49 frames, soaked end against fresh 0.0175 -> 0.0142; trail 0.0372 -> 0.0421 (passes, limit 0.05).
- **What decides history and effort per texel (after the bands went), and where each comes from:**
  - Change-aware history and dormancy, after GIBS [GIBS21] and Stachowiak's multi-scale mean estimator [MSME] (flag 1048576): a texel's long-term mean speeds up only when its short-term mean moves away from it; a converged texel whose sets agree goes dormant and is relit one sweep in 8 to notice change. Not yet: GIBS's variable ray count (more rays for unconverged or high-variance cells); ours is a fixed 64 rays per relight.
  - Relight budget, after Lumen's surface cache update [W22]: a fixed batch of 16384 texels per round, young texels (new, or near a change) first, then the mature ones in turn. Not yet: Lumen's priority LastUsed − LastUpdated (relight what was read most recently and updated longest ago); ours is a round-robin sweep (item 2, the scheduler).
  - Read rule at ray hits, after SHaRC [SHaRC]: a near hit reads only a texel with at least 4 sets and size small against the hit distance; otherwise the 25 cm patch.
  - First light of a new texel, after Lumen's ResampleLighting [SRC] (flag 524288): bilinear from the lit 25 cm patches with their count, short (4 sets) near a change or under changing light.
- **Scores (S41, flags 1812746 = 239882 + 524288 + 1048576, commit after a2fbf3e8):** settled room-a 0.0405 (bias -0.001), corner 0.0421 (+0.009), contact 0.0372 (+0.007), lamp-wall 0.0344 (+0.007), hall 0.0371 (+0.012), close 0.0204 (+0.006). Room: world swim 0.0019 PASS (settled-per-pose 0.0012 = the reference's own), grid redraw 0.0008 PASS, 48 px swim 0.0010 (target 0.0006), blotch 0.0151 PASS, close-up 0.0093 PASS, structure 0.0102 (target 0.010), end 0.0026 FAIL. Still shimmer 0 and 600-frame still drift 0. Turn: arrival 0.0027 / walking 0.0050 PASS, onset 0.0051 PASS, held 0.0050, return 0.0067, end 0.0073 FAIL. Lights-only return: hall 0.0032, room 0.0023 (limit 0.002; push 0.0002). Spin 0.1096 / flicker 0.0519 FAIL, mix 0.0116 / 0.0117 FAIL.
- **Earlier scores (S27, flags 239882):** settled room-a 0.0385 (bias +0.009), corner 0.0424 (+0.013), contact 0.0374, lamp-wall 0.0328 (-0.003), hall 0.0371 (+0.013), close 0.0212. Room: blotch 0.0110 PASS, structure 0.0079 PASS, close-up 0.0082 PASS, world swim 0.0042 FAIL (settled-per-pose 0.0056; was 0.0006 before relighting at the cap), grid redraw 0.0050 FAIL, end 0.0036 FAIL. Still shimmer (60 still frames) 0.0000. Lights-only return: hall 0.0020, room 0.0022 (limit 0.002). Spin 0.1075 / flicker 0.0529 FAIL; mix 0.0116 FAIL.
- **Camera trace (S30, 239882 vs S31 with 524288), per readback while turning:** claimed 542 / 602, offer restarts 234 / 0.6; still: 0 claimed, 0 restarted, relit 16k (budget always full).
- **Open:** slow drift of texels at the cap (continual relighting moves the mean; swim settled-per-pose 0.0056); holding converged texels (flag 262144) fixed the drift (0.0006) but raised blotch to 0.0207 and close-up to 0.0165. Next: Lumen-style priority (relight what was read and is oldest, LastUsed − LastUpdated) with converged texels relit only when their inputs change. Moving and spinning boxes (Lumen recaptures cards of movers and relies on screen traces for them). Bounce darkness was fixed by push-style hit patches; Lumen's equivalent is radiosity reading last frame's indirect at hits.

- **Read rule at ray hits (S40):** after SHaRC [SHaRC]: a hit closer to its ray's origin than size × √3 reads the finest lit texel that satisfies t > size × √3 and holds at least 4 sets; otherwise the 25 cm patch, which falls back to its lit neighbours, never black. SHaRC instead continues the path past a too-close cell; we cannot afford another bounce there, so we pick a finer cell.

## Scheduling and change response (S62-S68, 2026-10-12 overnight)

- **Ours:** rate-based relighting (S64): each texel has a due interval from how much its light changes. It is due every round while it is unsettled, near a mover, or reached by a moved lamp. Otherwise the interval is 240 / (1 + 16 x inconsistency) frames, 30 at most while the light changes, and 600 when the texel is dormant. The batch is a ceiling, not a target: priority orders texels only when more are due than the batch holds. Two tiers (S65A) sit above that. Texels whose change is under LIGHTING_SC_TRICKLE_THR (0.173, found by bisection; table in SUMMARY.md) get one 16-ray entry from a small trickle list (4096). Texels above it get whole 64-ray sets, ranked by change. The change is the larger of the estimator's inconsistency and the moved-lamp delta at the texel (S65C, from the lamp's old and new position, range and power). Sun and sky light are stored as a share per texel (S63A) and rescaled by the global sun/sky level, so a day-to-night change is right on the first frame without relighting. The WRC (25 cm) cells keep accumulating under change with an EMA floor and are never reset (S62D). Anti-lag (S67A, after ReBLUR and A-SVGF history acceleration): when the short mean is more than 3 sd from the long one, the long mean moves to it. A neighbourhood variance clamp (2 sd, as TAA clamps history to the neighbourhood's colour box (Karis, UE4 TAA)) applies while the light changes. A texel read within 2 frames counts as read since its relight (S68A, Lumen LastUsed - LastUpdated [W22]). Without that slack, texels read every frame were relit every other round.
- **Reference:** Lumen updates the surface cache within a fixed budget by priority [W22]. GIBS fires change-detection rays at dormant surfels and varies rays per surfel [GIBS21]. SHaRC keeps a radiance cache with a stale-entry rule [SHaRC]. ReBLUR and A-SVGF speed history up where the signal changes.
- **Differences:** ours relights only what is due, so the GPU idles when little changes; Lumen always spends its budget. The trickle tier is our version of GIBS's change-detection rays.
- **Current:** a cell stays due every round until it has 64 sets, the estimator agrees, and its relative noise is under the denoise target (a real zero matches on agreement). It takes a whole set on the main list, ranked by that remaining error, inside the same ray-budget ceiling. The 4096 side list is not filled, so a low-change cell is not dropped to zero rays. A resolved A-SVGF cell is not parked for 900 frames with no rays. An on-screen cell stays in that ranking when the compose stops reading it and when its interval has not elapsed, so a still frame spends the budget instead of tracing zero rays. The host settle bit does not cancel the round. A matched off-screen cell keeps the slow interval and one 16-ray entry when its change is under 0.173. Replicated state: none. Authority: the machine that shades. Prediction / rollback: none. Determinism: the same noise and the same budget rank the same cells. Headless server: a server that does not shade leaves the schedule uncomputed.
- **Scores (640x360, S68A de906b50 vs S67A cb215ee2):** turn error area 0.0573 -> 0.0425, light move 0.0262 -> 0.0205, turn frames to under 2 % 120 -> 60, rays per round 444k -> 446k, fps 50.4 -> 49.5. Threshold 0.173 against no trickle tier: 56 % fewer rays per round, +15 % fps, flicker 0.0052 -> 0.0030.
- **Open:** the error after a turn is a dark bias (frame 1 -13.5 %, 16 -4 %, 60 -1.8 %). Cutting the seed's weight from 8 sets to 2 made it worse (S68B, reverted), so the early sets are dark as well as the seed. The likely cause is that bounce light builds up over rounds after a reveal, because hits read texels that are not lit yet. A temporary budget boost (S66A) fires for about 3 rounds after a turn and does not change the time to correct.

## Radiosity and multi-bounce

- **Ours:** ray hits read the light cache's irradiance at the hit (last round's value), so each relight adds one bounce: infinite bounce by feedback. In SC, hit patches are 25 cm and replaced on each relight.
- **Reference:** Lumen radiosity: one 4×4 hemisphere probe (16 rays) per 4×4 card texels, jittered over 4 frames, plane and hit-distance weighted interpolation, accumulated over 4 frames; hits read this frame's direct plus last frame's indirect [W22]. DDGI gets multi-bounce the same way through probe feedback [DDGI].
- **Bounce split (S35, `GENOS_GI_CHECK_BOUNCES=1` references against a one-bounce engine, flag 2097152):** share of the picture from bounce 2 and later, reference / push engine: room-a 0.584 / 0.579, corner 0.873 / 0.857, contact 0.832 / 0.821, lamp-wall 0.661 / 0.661, hall 0.342 / 0.336, close 0.427 / 0.422. The first bounce is slightly bright in the dark corner and contact views (corner +15 % in push, +6 % in the surface cache; it is the gather, P6 has it too) and later bounces 1-1.6 points short there. The earlier 3-4 % darkness is gone.
- **Differences:** per-patch 64-ray hemispheres instead of shared 16-ray card probes; no spatial reuse between texels except pooling.
- **Open:** card-space probes for the bounce (Lumen's radiosity) would share rays between texels.

## Dynamic objects

- **Ours:** each frame lists the bounds of objects that moved, came or went (presence list up to `MOVER_PRESENCE_CAP` = 1024 for claim/on-mover drop; compose uses the O(1) table). Kept rays crossing them are re-traced; light-cache patches near a change (1 m) are relit first and run short means (2 sets) in SC.
- **Reference:** Lumen: movers are in the SDF/BVH, their cards are recaptured, pixels whose rays hit movers switch to fast temporal update with stronger spatial filtering [W21 s.99, W22]. ReSTIR GI validates reused samples with visibility rays.
- **Differences:** we invalidate by ray path (exact) rather than by hit velocity.
- **SC movers (S42-S49):** occluders that moved in the last 240 frames are movers; pixels inside a mover's bounds and within 1 m of this frame's changes show the probes, texels near a change are relit first with 2-set means. While only the light changes (lamps move), texels stay shown and lag a little, as Lumen's surface cache does (S46/S47; swapping every pixel to the probes swapped methods and was most of the mix error).
- **Scores:** P6 passes trail, mix, spin. SC (S49): mix 0.0084 / 0.0087 (target 0.0055), spin 0.0871 / flicker 0.0470 (the spinning green box is not caught as a mover; Anthony judges spin by eye). S54K (headless gi-check, not comparable bit for bit with the windowed rows): the movers never reached the GPU before S52 (the change block upload stopped after the changes); fixed, object-local texels pooled and trusted by sets (S53), texels kept shown next to movers (S54K): spin 0.0716 / 0.0397 (S49 headless 0.0861 / 0.0460), mix 0.0092 / 0.0095 (S49 headless 0.0084 / 0.0087, worse). Quick tier not yet run on the S54K defaults.
- **Movers (2026-10-14 / 2026-11-19):** the object-attached texel pool, its table, and its buffers are removed. A mover is a G-buffer sample and a world cell. `surface_cache.attach_movers` and `mover_texels` still parse and are not read by the device. See `mover-attached-cache.md`.

## Contact term

- **Ours:** none at full resolution; contact comes from probe rays (16 px) and the filter's hit-distance clamp.
- **Reference:** Lumen's full-res short-range AO / bent normal (screen traces of about 16 px), applied after the temporal filter [W21, W22].
- **Open:** contact rows pass but corner contact is the weakest settled view; a full-res contact term is planned (design rec. 3).

## Temporal and history

- **Ours:** no radiance history in the screen path (visibility only, see kept hits). The SC holds per-texel running means (that is a history, world-anchored, reset per texel on change or under changing light).
- **Reference:** Lumen's 10-frame full-res temporal filter, per-pixel rejection, no global reset [W21]; SVGF / ReBLUR.
- **Open:** SC lights-only return is at the limit (0.0020-0.0022): stale light lingers in texel means after lamps move and come back.

## Reference path tracer

- **Ours:** `crates/debug/src/reference.rs` (CPU) and the GPU reference (`GENOS_REFERENCE_GPU=1`): primary rays per pixel centre, shadowed direct light at each vertex, cosine bounce, Russian roulette after 3 bounces, traced to 0.05 noise or 2048 spp, cached by scene, pose and size. Furnace, closed room and inverse-square checks hold it honest.
- **Reference:** standard unidirectional path tracing (PBRT).
- **Differences:** the GPU refs read 0.002-0.004 higher error for the same engine than the old CPU refs (old corner leak), so the settled mean line is 0.043 with GPU refs.

## gi-check grades

- **Ours:** `genos-stress gi-check` (see [Debugging](../debugging.md)): settled views against references (mean, bias, blob, contact, open wall), moving views, repro, camera, trail, flick (moving flicker and still shimmer), turn (arrival, onset, held, return), room (world swim, 48 px swim, grid redraw, blotch, structure, close-up, end), mix, spin, lampret (lights move and return; end against the soaked baseline, limit 0.002). approach (S56: run 9 m at 5 m/s up to a lit wall in the hall across the texel bands; grain of each moving frame against its pose settled, metrics::blotch at 2 px, limit 0.0056; onset 0.0045; frames held until the grain is under 0.003, limit 120; soaked end against the end pose settled fresh, blob limit 0.016; limits provisional, from S56B with ba9adca0 failing grain and end). Window titles name the run, GI mode, flags and test, plus REF while a reference renders. `GENOS_LIGHTING_SC_TRACE=1` prints the surface cache's claims, restarts, frees and relights per readback.
- **Reference:** Lumen is checked visually against the path tracer; we gate numerically.
- **Fill run (S71D/S71G, time to fill; Anthony 2026-10-12: pop-in is fine when the screen fills near-immediately, smoothing would be lag, so S71E's display ramp was reverted):** `fill.rhai`, the turn pose settled, then a cut to the unseen side held 120 frames (reveal/) and settled (reveal_end/), then a sun move 12:00 -> 15:00 held 120 frames (light/) and settled (light_end/). Score: frames until mean |L - settled| (linear luminance, 320 x 180) stays under 0.005, target 30 (provisional, MISS not FAIL); the note gives the gap at frames 0/10/30/60 and the share of pixel-frames stepping more than 0.01 from their 9-frame average (pop-in, not graded). With turns (turn run) and night->day (dnout frames to 2 %), time to good is the main lighting score. Older builds: run `fill.rhai` with their binary and score with `gi-check --score-only --only fill`.
- **Open:** the still shimmer row (frame to frame, 60 frames) reads 0 for every build; the drift Anthony sees is slower than 60 frames at 8-bit, so a longer-window row (first vs last of ~600 still frames) is next.
- **ADR 0039 stage 2 cell energy and lamp timeline:** cell energy is the summed 25 cm irradiance over the CPU bounce irradiance, and the bounce picture over the bounce reference, at least 0.9. Linger is that bounce on the 120th draw after the lamps go out, at most 0.05 of the lit bounce. Lag is the same ratio on the 300th draw after the lamps come on, at least 0.9. The picture and the `f{frame}` cell dump are that same draw. The harness is `examples/stress/tests/cache_energy.rs`. It sets `surface_cache.sh_cells` itself and reads the flag back after `apply_env`. A path trace whose noise is outside 0..=0.02 is blocked and is not a pass. A trace that reaches the 600 s or 4096 spp cap still passes when its noise is at or under 0.02, including a converged final pass. A nonfinite or missing trace is blocked. A longer offline trace of the same setup, bounded at 2400 s, is [cache-energy precompute](cache-energy-precompute.md). The open floor may also raise that offline sample cap to 262144. Neither bound changes this 600 s and 4096 spp call. The CPU weight model is not this measurement. The oracle's `energy_mean` sums the full picture, direct light included, and stays a separate report (`docs/systems/lighting/oracle-harness.md`).

```sh
cargo test --release -p genos-stress --test cache_energy -- --ignored --nocapture --test-threads=1
```

- **ADR 0039 stage 2 cache-only blotch:** the 0.014 mean is `genos-stress room-blotch`, recorded in [room-blotch.md](room-blotch.md). The gi-check room row still passes at 0.023. The grade does not path-trace, and it does not reuse an open-floor reference.
- **ADR 0039 stage 3 SH texel detail:** `surface_cache.sh_texel_detail` (on for High and Medium) makes an empty fine world texel show the trilinear neighbour read of the 25 cm SH cells at the texel's true normal. Compose reads that value through `lighting_screen_probe_indirect`, including when the denoiser is off. Maintenance requests the lattice at the pixel corner and enqueues the texel by distance. A gather dispatch fills that lattice and the texel's centre seed before compose, in the same frame. Compose loads the full-float corner blend at that corner. Coverage loads the same blend. The rgb9e5 seed is the handover copy, not the picture. The 8192 texel list keeps the nearest shells. A lattice key probes sixteen slots in a 16384-entry table and does not clear a different key. Place, compact, and the lavapipe fixture still run the live read. A corner is left out when it is missing, has no samples, is stale, faces the other way (`dot <= 0`), or its stored point is more than half a cell off the query plane. Left-out corners add no weight. A black mean with samples is light and does darken the blend. The lookup axis is the dominant axis: cells stay keyed by that axis. The tilt uses the true normal. The read does not allocate. `claim` stamps only an accepted corner, and the seed, the coverage test, and a slanted screen pixel pass claim false. An axis-aligned ray hit still tilts the one owning cell. The rejected four-cell lattice stays off. The corner weight is the trilinear weight times `dot(stored normal, query normal)`. Equal stored normals cancel that dot; mixed facing normals do not. An empty fine texel this setting covers does not take resample or the hit patch, even when the neighbour read accepts nothing. A stale, back-facing, or off-plane cell is not copied back in. Resample and the hit patch stay when the texel is not a detail candidate: detail off, a mover (not seeded), own samples, or a coarse size. SH cells on with texel detail off still runs the hit patch. The parent walk is off for every texel while texel detail is on. A mover is not a detail candidate and is not seeded. With texel detail on, a mover pixel shows the stored corner blend at its current world position and true normal, claim false, and does not write a world texel or an object texel. Compose loads the corner ids. The hash walk is the gather dispatch before compose. A rejected read (missing, empty, stale, back-facing, or off-plane) mixes the parent or coarser world-cache cell, or that cell's SH irradiance, by trust. Trust 0 shows the coarser cell. Detail off uses that same fallback. Low and gi-1bounce use the world cache at one bounce. A slanted screen pixel returns this read and does not run the texel writers. An empty slant uses the coarser cell. A lamp change drops a stored seed before the cells are copied again. The detail mark is a negative confidence. Sun word z stays the in-progress quarter's sun luminance and is not the mark. `lighting_sc_seed` refuses a negative confidence when the neighbour read is empty, on every return, including default High denoise, without waiting for the lamp clear. Unmarked parent, resample, and hit seeds stay positive. The stored magnitude stays, so resample does not replace the rejected seed. The setting does nothing unless `surface_cache.sh_cells` is on. Screen-probe place, trace, gather, and filter are removed. Counters: `gstats.diag[0]` is every displaying compose pixel, `diag[1]` stays 0, `diag[2]` stays 0 because probe irradiance is removed. Maintenance runs the same function and does not add. `cells_only` can increment `diag[0]` and then show the stored corner blend, because `covers()` does not read that toggle. The claim stamp is written by the gather dispatch. The lavapipe proof is `cargo test -p genos-render --test texel_detail_prod`. It dispatches the compose function with the head `lighting_passes` packs, including the read-only specialization (`LIGHTING_SC_WRITES` false) after the writing compile has planted the slots. It does not present a swapchain image. Zero presents is not a full frame. It is not an accuracy gate and not a 4070 time. What is still open is [adr-0039-remaining.md](adr-0039-remaining.md). The design for the six axis copies, the dominant-axis seam, and the same-facing leak is [adr-0039-cell-gaps.md](adr-0039-cell-gaps.md). It is not built.
- **Networking for SH texel detail:** replicated state: none (the seed and the probe-read skip are GPU cache on the client that draws). Authority: that client. Prediction / rollback: none. Determinism: the dispatch is deterministic for the same cache contents and the same settings; pictures are not cross-device deterministic. Headless server: does not run the lighting pass.
- **ADR 0039 stage 4 SH texel ray cut:** `surface_cache.sh_texel_ray_cut` (on for High and Medium) tells `lighting_compact_hold_texel_rays` to leave a fine world texel off the ray lists when `lighting_sh_gather` accepts every corner it looks up and those corners, and the texel's own samples when it has any, sit within `LIGHTING_SC_SPARSE_RATIO`. The comparison is that live read. The seed at `LIGHTING_SC_SPARSE_AT` is not read, so a texel cannot converge by matching the copy the cell already wrote. No own samples means the cell is the estimate and the texel does not start another. A missing, empty, stale, back-facing, or off-plane corner, a corner split past that ratio, a stale texel, a nearby move, and an object-local texel keep their rays. A lamp change that reaches the texel since it was sampled is a miss, so a small dim is not frozen by the sparse ratio. A noted lamp takes the new set whole, and the drain flag does not. A quiet stored field steps toward the filter target by α' = (1 − λ) α + λ, where α is 1/16 and λ is the block value from the same-seed check (noise already subtracted); λ of 0 keeps the sixteenth. A lamp that left (`lighting_lamp_keep` is 0) takes that target on the push. A stored field the filter has left by `LIGHTING_SC_SPARSE_RATIO` takes the target on that push as well, and the first stored field marks the blocks that read the texel. Compose does not evaluate screen probes for a covered pixel, and the picture stays the filtered field or the neighbour read when no field is stored. A texel with no stored field shows the neighbour read. The push starts the stored field from that read and moves it toward the filter target. There is no hold. Detail off writes the filter straight through. A slot larger than `LIGHTING_WRC_CELL_SIZE` is a world cell and is never held: compact has already listed it, and this read does not write it. The setting does nothing unless `surface_cache.sh_texel_detail` is on, which itself requires `surface_cache.sh_cells` and world mode 3. Detail off, the ray-cut bit off, and Low keep today's rays. Screen-probe place, trace, gather, and filter are removed. The ray-cut comparison is Rec.709 luminance within the existing ratio. It is not an RGB match and it is not the whole SH field. `gstats.diag[38]` counts texels held. `gstats.diag[39]` counts the rays those texels did not list. The lavapipe proof is `cargo test -p genos-render --test texel_ray_cut`. It dispatches the hold on planted slots. It does not present a swapchain image and it is not a frame time.
- **Networking for SH texel ray cut:** replicated state: none (the skip is a schedule decision on the client that draws). Authority: that client. Prediction / rollback: none. Determinism: the same cache, the same settings, and the same frame inputs keep or list the same texels; pictures are not cross-device deterministic. Headless server: does not run the lighting pass.
- **ADR 0039 stage 5:** screen-probe place, trace, gather, and filter are removed. Indirect light is the SH-L1 world cache. Texel detail is a one-way seed from the cells. `surface_cache.sh_probe_retire` is a deprecated alias: it parses, warns once, and does not schedule. `lighting_screen_probe_indirect` remains the compose call. The neighbour walk is out of that compile: maintenance requests the lattice and the drain fills it. A rejected, stale, empty, or detail-off read mixes a found parent or coarser world-cache cell, or that cell's SH irradiance, by trust. A coarse miss keeps the fine colour. Trust 0 with a found cell shows that cell, so the pixel does not go black and then pop. A mover is not scaled by sets/(sets+6); at the surface-cache cap its trust is 1. Low and gi-1bounce use the world cache at one bounce.
- **Networking for the removed screen-probe passes:** replicated state: none. Authority: the machine that shades. Prediction / rollback: none. Determinism: the same G-buffer and the same world cache produce the same indirect. Headless server: a server that does not shade does not run the passes.

## Reference check

- **Ours:** `make lighting-ref-check` (`genos-stress lighting-ref check`). Each catalog checkpoint is scored against the CPU path trace. The report is `./genos-debug/refcheck/<timestamp>/` (or `--out`): side by side, a heatmap, `metrics.json`, `frames.tsv`, and a summary that says why the verdict was given. Owner mode and lavapipe-small share the frame indices. The scene clock is `--fixed-dt` (default 1/60 s); wall time is logged and does not choose the pose. On a bounced picture the gates are the blurred relative error and the mean luminance ratio. FLIP is reported there and does not change the verdict. FLIP still gates direct-only, where p99 at or under 0.90 is the edge floor: both pictures already sample the pixel centre and antialias is off. Relative error divides by max(Yr, 0.25 times the picture mean, 0.02). That fraction is not scaled by the reference noise. Room-a's blurred error of 0.134 needs a person. The blurred-error fail line stays 0.12. Raw per-pixel error at or under the reference's own noise is not a fail. Hall, hall-moving, and corner stay fails. Thresholds are `crates/lighting-ref/lighting-ref.conf`. `BASE=<sha>` compares with `./genos-debug/reference/<sha>/metrics.json`. Generate writes that file from the reference noise so the comparison works before a live capture. A check that scores pictures replaces it with those candidate metrics. A value in the band, a one-sample trace, or two metrics that disagree needs a person and does not auto-pass. On a bounced picture FLIP is left out of the verdict reasons. The settle cap is recorded in the shot note and does not change the verdict. The planted-defect self-test runs without a window and is written to `self-test/`. How to run it, the scenes, and the blind spots are in [the reference check](reference-check.md).
- **Reference:** the path tracer is unidirectional path tracing. LDR-FLIP follows Andersson, Nilsson, and Akenine-Möller 2020 with the departures named in `crates/lighting-ref/src/flip.rs`.
- **Differences:** full effort is a lighting-settings overlay, not a second ground truth. Sponza is listed and skipped. Hell-100 is one 25 m section. `direct-only/hall` traces zero bounces and renders with bounce count 0 and ambient off; it is the normalisation control, and a luminance ratio far from 1 stays a fail. `gi-check` remains the scripted gate.
- **Networking:** replicated state is none (pictures stay in the run directory). Authority is the machine that runs the check. Prediction / rollback is none. The path trace is deterministic for a commit, a scene, and a sample count. Live frames share one index list and one fixed scene step; the pixels are not cross-device deterministic. A headless server does not run this check.

## Fill speed: sparse fill, reuse, denoise (S72, 2026-10-12)

- **S72A sparse fill** (flag 16777216 off): only key texels (even cells on both in-plane axes) of fine texels get rays; the rest show the bilinear mean of their 1-4 keys and are promoted to own rays when a key is missing, off-plane or keys differ by more than `LIGHTING_SC_SPARSE_RATIO` (1.6). Smoke: due backlog 35-50 % lower than S71G at the same per-frame budget; fps unchanged (light pass is per-pixel bound).
- **S72B ReSTIR GI reuse** (reverted by S72H: neighbour reuse without visibility spread correlated low-frequency blotches): one-sample reservoir per fine texel (`LIGHTING_SC_RES_AT`, slot is 160 B). A relight resamples its rays (target luminance x cosine), its own history (dropped under local change / changing light) and two coplanar same-size lit neighbours; the resampled estimate is blended 50/50 into the set mean. No retrace validation (change flags only); no Jacobian (same plane).

- **S72C denoiser primary + earlier stop** (flag 67108864 off): the S62A variance-guided, luminance/plane edge-stopped pool now runs at every set count (was: below 24 sets) and records its variance gain; `lighting_sc_settled` stops a texel when its noise / sqrt(gain) is under the perceptual target, so texels stop at "the denoised result is good enough".

- **S72D coarse-to-fine fill** (fixes S72A never refining non-keys when still): texels have levels (4-apart 2, 2-apart 1, rest 0); every level is relit, young texels weigh 4x/2x/1x by level, so a backlog fills the coarse grid first. A texel short of 4 sets shows the next level up's interpolation (2-apart keys, else 4-apart), mixed with its own sets as they come; only a luminance step between keys (an edge) promotes it to its own light at once.

- **S72C** denoiser-primary + stop on pooled noise: reverted by S72G (baked low-frequency blotches, stopped texels while the error was low-frequency). **S72E** still-frame direct reuse: reverted by S72F (no light-pass gain measured).
- **S72I confidence-weighted spread**: the keys' interpolation carries their confidence (sets / 4, the 4-apart keys at half), weighed against the texel's own sets, so own rays overwrite unconverged spread; `LIGHTING_SC_SPARSE_RATIO` 1.6 -> 1.3 so more edges (penumbras, contacts) get their own rays.

- **S72J region-uniform refinement** (flag 128 off; Anthony: uniform low or uniform high beats a patchwork, refine whole regions together). A page is 8 x 8 texels of one size on one plane; a hashed table (`LIGHTING_SC_PAGE_AT`, 65536 pages x 3 rotating rounds in the cache keys buffer) holds each page's fewest sets among its read texels. A texel more than `LIGHTING_SC_PAGE_LEAD` (2) sets ahead of its page waits, so a page's texels converge at the same rate and the budget flows to the pages behind; near a change still goes first. Quality differs only by page (texel size follows distance, so near vs far), never texel by texel.

- **S72K still-scene pops** (video of S72J, everything still: 8 x 8 pages popped as squares, coarse base then sharp pages): (1) the page gate's bar is the page minima interpolated between page centres plus a per-texel dither of up to one set, so neighbouring pages advance together and a page's texels do not step at once; edge (promoted) texels are not held to pages. (2) The coarse-to-own handover is by sample count: own weight n / (n + 2 c f), c the keys' confidence (half for 4-apart keys, half again across an edge), f fading to 0 at 16 sets; the base is the keys' current values, so both converge. (3) A texel with no sets that shows its keys' interpolation now counts in the pixel's bilerp (it used to drop out and pop in with its first set); edges blend the same way instead of switching. (4) Flags 2^23 and up now reach the GPU (head 3.w); before, the CPU capped them, and flag 16777216 turned every lower flag on.

- **S72L wide anchoring + first fill** (flag 33554432 off; Anthony: squares compound as regions converge to their own noisy means). Every texel's shown value (the pool, now at all set counts) is the wide same-plane mean (16 taps 2-16 cells out, weighed by sets) plus its own difference shrunk by significance d^2 / (d^2 + (2 sigma)^2), sigma its mean's standard error; noise-level differences stay with the neighbourhood, real steps pass, detail grows in as sigma falls. In the pixel read, a corner with no texel and no lit parent takes the hit-size patch or its lit neighbours, and corners with nothing are left out of the blend rather than handed to the screen probes texel by texel (probes only where most of the pixel has nothing).

- **S72M first-reveal seam** (video: screen-aligned tearing on the side the camera turns to): the newly revealed strip had texels claimed but unlit, no lit parent, so its pixels showed the screen probes while the rest showed texels, a method seam along the screen for the rounds until they lit. Now such a texel (fine, nothing lit at or above it) starts from the pixel's probe irradiance as one set, so the picture is the surface cache from the first frame and refines by count.
- **S72N seeds apart, dark fill**: a texel's first light from elsewhere (resample of the next sizes, the coarser cells, the hit-size patch, the pixel's probes) is a seed kept beside its own mean (SPARSE_AT .y rgb9e5, .z confidence), never counted as its own samples; it joins the coarse-level interpolation as the prior of the count-based handover, and the texel is scheduled as unlit (its page waits for it). The coarser-cell fallback is bilinear (a nearest 50 cm / 1 m parent showed squares). Flag 134217728: the old seeding. Dark fill: growing WRC cells that rays read are ranked with the texels by staleness instead of the first-come background list (1024 a round in hash order, so the same cells won and the rest waited), and while under half their cap their samples weigh k^2 so bounce light that arrives late is not held at 1/n. Flag 67108864 off. Audit: the mover-bounds probes (flag 4194304) are inert while LIGHTING_SC_KEEP_NEAR is set.
- **S72O decorrelation and rectification** (13:43: tearing fixed, squares still build up, less): texels of a page no longer move in step. While refining (8 to 64 sets) each texel sits out one round in four on its own hashed phase; the page-bar dither spans the 2-set lead (was 1); the quarter of the hemisphere a relight starts from turns per texel and set; sets retaken after the second pass are new rays. The wide regularisation is edge-aware and connected: four directions a texel (axis or diagonal by hash), walked 2/4/8/16 cells, each stopping at a missing or off-plane cell or a step beyond 4 standard errors, taps weighted by sets and a Gaussian in standard errors. The stored mean (not only the shown value) is pulled toward that regularised value by 1/(sets+1) a round below 64 sets, so early per-region noise cannot lock in; real steps are many standard errors and stay. Flag 268435456 off.
- **S72P two layers** (Anthony 13:48, supersedes the S72O stored-value smoothing, which is now inactive): layer 1 is the traced data (texel means, WRC), never shown as is; layer 2, shown, is rebuilt from it per texel each round (texels shown in the last 30 frames) into WORLD_AT .y with its support in SPARSE_AT .w. Eight directions walked 1/2/4/8/16 cells, same plane only, stopping at a missing/off-plane cell (visibility) or a real step (over 3 standard errors and 12 % from the last tap, or 4 sigma and 24 % from the start), so the radius shrinks across shadow edges, contacts and creases and widens on flat light; taps weigh sets x r x Gaussian(8 cells), stale taps a quarter. The display hands over from a texel's seed to the field by the field's support. Ray density follows the light: past 16 sets, texels where layer 2 found flat light (no edge within 4 cells) are relit one round in 4 (level 0) or 2 (level 1); keys, edge texels, near-change and changing-light texels keep their rate. Flag 536870912 off.
- **S72Q smooth stops**: S72P's hard direction breaks popped (pop share 0.33 % / 0.72 % against S72O's 0.11 % / 0.19 %: a far tap's whole weight flipped as noise crossed the threshold). Now a step from the last tap scales the direction's transmittance by exp(-x^2) (x the step over max(3 sigma, 12 %)), the difference from the start scales the tap the same way (4 sigma, 24 %), and a direction ends below 1 % transmittance; Gaussian 6 cells. The flat-light ray thinning also runs while the sun moves (still not near a change or a moved lamp): S72P used 19-25 % more rays than S72O in the still run because the stress scene's sun moves and the thinning never ran.
- **S72R history suppression, stage 1 (MSME)**: the texel accumulator is the multi-scale mean estimator verbatim, one update per 64-ray set: firefly cap y <= 0.1 + short mean + 8 sigma; short mean rate 0.08; variance rate 0.04; rho = |long - short| / sigma; inconsistency rate 0.08; k = clamp(smoothstep(0, 1, rho max(0.02, iota - 0.2)), 1/256, 1) vbbr; vbbr -> clamp(0.5 short / sigma, 1/32, 1) at rate 0.1; never a hard reset. Newborns start with short mean = mean, inconsistency 1, vbbr 1. Free hint from the existing change records: a mover near the texel raises k to at least 0.5, a moved lamp to its delta at the texel, at most 0.9. This replaces the S59-S68 extras (plain-mean warm-up, young EMA floor, 3-sigma anti-lag, change alpha, neighbourhood clamp, restart after changing light); flag 1073741824 brings them back. Variance and rho are luminance scalars (Rec. 709). Not added: the A-SVGF same-seed re-trace (extra rays), unless big changes visibly lag. Sources: Barre-Brisebois et al., "Hybrid Rendering for Real-Time Ray Tracing", Ray Tracing Gems ch. 25 (2019), pp. 25-26; Halen, Brinck et al., "Global Illumination Based on Surfels", SIGGRAPH 2021 (EA SEED); WickedEngine ShaderInterop_SurfelGI.h and jure/webgiya (newborn seeding); Lumen, SIGGRAPH 2022 (fast update when traces hit moving objects, MaxFastUpdateModeAmount 0.9); Schied et al., "Gradient Estimation for Real-Time Adaptive Temporal Filtering", HPG 2018 (A-SVGF, the stage-2 option). Notes in /workspace/research/history-suppression.md.
- **S72S scaling down, MSME warm-up** (Anthony 14:03: the method must scale down to a GTX 1060-class GPU; with far fewer rays the picture stays even, with no popping, blotches or patchwork, and only builds up more slowly; nothing may depend on a minimum ray count). Every per-round budget (texel room and base, trickle, WRC refresh, scouts, reveal bursts) is divided by 2^GENOS_LIGHTING_SC_BUDGET_SHIFT (0-7, head 3.w bits 9-11); list layouts are unchanged. The design rules this keeps: layer 2 rebuilds from whatever texels have sets (unlit taps are skipped, not stopped at), seeds and the coarse levels cover the rest, page evenness and handovers count sets rather than rounds, and thinning and scheduling are by priority within whatever budget there is. S72R's verbatim MSME popped during fill (pop share 2.8 % at frames 20-80 against 0.15 %): with the variance starting at 0, sigma was about 0, so k was about 1 and a young texel's mean jumped to each new set. Now the variance starts at (0.15 luminance)^2 and k is at most 1/(n+1) below 16 sets (the change hint still overrides it).
- **S72V layer 2 as SVGF, irradiance-caching placement** (Anthony 14:15: moving lights and objects still left soft blocky mottling; use the papers' definitions and structure). After the cache pass, seven dispatches over the slots (lighting_atrous.comp): (0) variance per Schied et al. 2017 sec. 4.2, the texel's MSME moment variance, or with < 4 sets a 7x7 spatial moment estimate x 4/sets (Falcor SVGF reference); (1-5) five a-trous levels (Dammertz et al. 2010), B3 kernel (1/16, 1/4, 3/8, 1/4, 1/16), step 2^i cells, w_l = exp(-|dl| / (4 sqrt(g3x3 var) + eps)), w_n = max(0, n.n)^128, w_z with sigma_z 1, variance filtered with w^2; the WRC cells run the same levels on their own grid; (6) pull-push (Gortler et al. 1996): fine value weighted by its mask, WRC bilinear for the rest, written to the displayed field. Layer 1 is never written by layer 2 (no SVGF feedback). Only WRC cells and texels shown in the last 30 frames are filtered (the rest carry mask 0) [inferred]. S72V3 (Anthony 14:25, d23a9218 very splotchy, slower): each level's certainty is Gortler et al. 1996's pull weight min(1, sum h w) with the unnormalized kernel (4 x normalized), not the normalized-convolution average, so sparse IC sites saturate after a level and the 25 cm WRC only fills real holes (it had 3/4 of every texel: the splotches and a darker picture); a settled IC site (16+ sets, no local change) is relit one round in 4 [inferred rate] (records kept until the light changes, Ward 1988). S72V4 (Anthony 14:26, close-up: regular wavy stripes on floor and ceiling, smeared wall blotches, dark): the IC lattice itself was in the picture; only the lattice texels were traced and the rest had no data, and a-trous over a sparse lattice is not an interpolation (SVGF assumes a sample at every pixel). Now every texel is traced and the IC spacing g sets its rate, one round in min(g^2, 16), so the rays per area are those of the lattice [deviation: IC places records in space]. S72V5 (Anthony 14:26-27, "have we missed something?"; two wiring faults found with diagnostic builds: identity layer 2 was bright, the push alone already dark): (1) the a-trous taps addressed cells from the texel's stored position, which is where its claimer stood (a pixel's bilinear corner claims the neighbouring cell), so about half the texels had every tap shifted by a cell; the texel's cell now comes from its key (lighting_sc_true_cell); (2) the input weight t/4 [inferred] is gone: a texel with samples counts fully, as a pixel in SVGF (whose filter has no count weights). With t/4 the texels kept short under changing light lost to the settled ones around them and to the 25 cm WRC in the push, which darkened lit areas by about half and drew the WRC's blocks. S72V6: the real fault behind S72V-V5's dark, blocky, striped picture: the a-trous stage number was ORed into push-constant bits 1-3, and bit 3 is the gather's "changes this frame", set on most frames with moving lights or objects. Every stage then read 4-7: the variance pass and the first levels never ran, the push found no certainty, the field stayed empty and pixels showed the texels' seeds (25 cm parent bilinear, darker). A diagnostic build showing the push weight W found it (W was 0 everywhere). The stage bits are now cleared before the stage is set. S72V7: with the filter running, dawn (sun x1) showed camouflage plateaus: texels relit at different times hold their light in different sun scales (the pixels apply each texel's sun/sky gain), and the luminance stop kept those groups apart. Each texel's light (and variance, by the gain squared) is now carried to now before the levels; the field is light as of now and shown without a gain. S72V8: where a texel has no field yet it shows its own sets before its seed; a seed is a first-fill guess and must never outlast real samples (under S72V-V5's empty field, pixels kept their first-fill seeds: the picture filled once and never refined, and the seeds' 25 cm parent bilinear drew the ripples and streaks). S72V9: the IC rate and the settled 1-in-4 apply only while the light is quiet (IC records hold for static light; Ward 1988, Krivanek et al. 2006 recompute records when it changes). At dawn with the sun at x1, texels relit at different rounds held light of different moments and the luminance stop kept the groups apart (camouflage patches). Cost: under a moving sun the ray count is the unthinned one. S72V11: per record instead: the thinning holds while the global light since the texel's relight has changed by under 5 % (lighting_sc_global_change) [inferred threshold]; S72V9's frame-wide quiet test is never met with the sun running (still smoke: 744k rays a round settled against 87k). S72V10 (Anthony 15:05: texels entering the screen when walking backwards or turning must fill quickly): a field is shown only if the push wrote it this frame or the last (stamp in a-trous buffer B .w). A texel back on screen after more than 30 frames off it held the field from when it left; for its first frame it now shows the 25 cm WRC as of now (bilinear, lighting_sc_wrc_now), then its rebuilt field; the Lumen-priority scheduler already relights it first (read now, updated long ago). Not done: a velocity- and rotation-extrapolated frustum margin (guard band) to pre-claim texels off screen: the G-buffer is rastered at the screen size, and claiming cells by extending visible planes past the edge would create texels inside walls the planes run into [needs a guard-band G-buffer or a ray-validated claim]. Placement: irradiance caching (Ward et al. 1988; Ward & Heckbert 1992; Krivanek et al. 2006 sec. 5.1-5.2): R = min(R_geo, E/|grad E|), neighbour clamp R_i = min(R_i, R_j + |p_i - p_j|), clamped to [1, 64] cells, influence a R with a = 0.25; a texel is traced only on the power-of-two grid (1-8 cells) of spacing a R'; near a change every texel is traced. Replaces S72Q layer 2, the S72O stagger, pages and the sparse levels (all off under SVGF); MSME (S72S) kept. Flag 2147483648 (head 3.w bit 8) turns it off. Deviations, flagged for Anthony: w_z uses half a texel instead of the screen depth gradient; texels without data join as normalized convolution (Knutsson & Westin 1993) with mask min(1, sets/4) (WRC sets/16) [inferred]; no feedback of level 1 into history; no R_geo term (S72V2: a missing texel is unseen, not the surface end, and the first try held R at 4-8 cells so nothing thinned; Ward's harmonic mean ray distance needs per-ray hit distances kept); grad E is the central difference of the filtered field instead of Ward & Heckbert's hemisphere gradient; a, R_min, R_max chosen [inferred]; change-adjacent texels traced regardless [inferred].

- **S74 cost cuts (2026-10-12 16:05-16:25; S73A/B reverted to the checkpoint tree first, pre-fill kept on branch gi-v2-prefill)**.
  - *S74A last-camera fix*: the CPU copied last frame's eye and basis from bytes 48/528/544/560, an older scene-block layout (scene_data.glsl: eye 16, right 96, up 112, forward 128). Scouts saw a moving camera every frame (4096 scout rays a round when still) and the probes' reprojection (lighting_gather.comp) read garbage. Fixed.
  - *S74A A-SVGF change-adaptive rays* (Schied, Peters & Dachsbacher 2018; Schied et al. 2019). Every round, in each 3 x 3 block of fine texels one resolved texel (hash of block and round) re-traces the brightest ray of its last relight with the same seed (direction, lamp pick). A darker miss would hide a lamp change. This runs every frame; there is no 'nothing changed' skip. While a lamp is noted, and on the change frame before the ring is written, the settle does not skip it. The block's pick takes the check when it has a stored ray, and another stored texel in the block takes it when the pick does not. The check shades the live lamps. lambda = min(1, |L_now - L_then| / max(L_now, L_then)) (A-SVGF eq. 6), written to the block's 9 texels; MSME blend alpha' = (1 - lambda) alpha + lambda (eq. 7). The displayed field uses the same alpha' for its step toward the filter target (α = 1/16). The paper's alpha' blends noisy samples; the step is the departure. A lamp that left still takes the target on the push. Resolved = lambda < 0.05 and the MSME standard error sqrt(var / n) < 0.03 x mean (ReBLUR-style); resolved texels take no rays besides checks. Lamp and mover hints only nominate checks (every resolved texel there). Age floor: not relit for 900 frames -> scheduled as before (Lumen recaptures oldest pages slowly). Deviations: lambda -> rays = a whole set with probability min(1, lambda / 0.25) a round [inferred; A-SVGF has no ray-count rule]; 1-ray checks spread as a box over the block, no a-trous on the gradients; checks are measurement only (A-SVGF reuses them as samples); thresholds [inferred]; ray luminance normalised by max(L_now, L_then, 0.1 x texel mean).
  - *S74A static-lamp shadow reuse for hits* (cached shadow pages with invalidation, as UE Virtual Shadow Maps): a light-cache or probe hit's shadow ray to a scene lamp is kept per 12.5 cm cell, facing axis and lamp, tagged with the lamp's epoch, which moves when the lamp changes, when a change bound of the frame lies within its range (suns: any change) or when the traced world is replaced. Deviations: visibility shared within a cell (hits only, never pixels); invalidation per lamp range, not per page.
  - Next (Anthony 16:22): Lumen surface-cache direct lighting (Wright et al. 2022: per card page, fixed budget, priority from LastUsed - LastUpdated). Flag: in Lumen the cached direct light is read by GI ray hits; the screen's own direct light is deferred-shaded per pixel (shadow maps / ray-traced shadows), not read from the surface cache. A screen read of 12.5 cm texels would blur shadow edges. S74B's per-pixel reuse was reverted for this.
  - Future option (Anthony 15:55, parked until spare performance): S-curve lag bound for off-screen pre-fill (gi-v2-prefill).
## GI v1 removed (2026-10-12)

GI v1 (radiance cascades, the world probe tier, `stage_tier`, the v1 `kick_light` paths, `light.comp`, `scene.frag`, `tier.glsl`, `ssaa.comp`, `lighting.rs`, `probes.rs`, `probe_tier.rs`, `field.rs`, `shadow.rs`, their tests and bench columns, and the `GENOS_GI` switch and stress `gi` knob) is gone. Removed with it: SSAA (it drew through the v1 fragment shader; panel code 2 now means FXAA), the live-readback switch, `TierStats` (replaced by `SettleStats` from `Renderer::settle_stats()` (`settled`, `still_frames`, `cache_rays`)), and the debug views that showed v1 data (cascade, probes, light field). Debug views now: full, direct, bounce, albedo, normal, depth, light, texels.

Historical v1 numbers (for comparison only; v1 cannot be run any more). Full tables were in the deleted baseline doc (master `0874229d`, tag `gi-v2-baseline`, zanven-pc, RTX 4070, 2026-10-10); recover from git history:

| v1 check (320x180, CPU reference) | mean_rel | bias |
|---|---|---|
| hall | 0.043 | +0.001 |
| room-a | 0.198 | +0.107 |
| doorway | 0.040 | +0.016 |
| corner | 0.272 | +0.272 |
| noon / night | 0.055 / 0.058 | -0.026 / +0.049 |

v1 flicker gate (worst frozen max_delta, limit 0.004): 0.046 FAIL (hall). v1 light settle after a lamp colour change: 92 frames. The gi-check v1 comparison columns are dropped; their last values are in SUMMARY.md (work log) under the S5x/S6x rows.

## Fault ledger (short; the full ledger with first-seen points is in the work log SUMMARY.md)

Every failing grade of the surface cache, where it first appeared and which planned item should fix it. Re-checked before any push.

| Grade | Now / limit (S49, quick) | First seen | Expected fix |
|---|---|---|---|
| room end, soaked vs baseline | 0.0025 / 0.0020 | S26all, flags 239882, b1d7e956, 2026-10-11 | item 2 scheduler |
| turn held / return / end | 0.0052 / 0.0067 / 0.0073, limit 0.0020 | S26all 239882 (0.0045 / 0.0037 / 0.0043); longer settle (900) does not help | item 2 scheduler |
| lights-only return (lampret) | see SUMMARY (S47 0.0034 / 0.0025) / 0.0020 | S29lr239882, cf916c36 (0.0020 / 0.0022) | item 4 change detector |
| spin error / flicker / end | 0.0871 / 0.0470 / 0.0058, limits 0.027 / 0.020 / 0.002 | S26all 239882 (0.1075 / 0.0529) | item 4 object-local texels; judged by eye |
| mix still / turning / end | 0.0084 / 0.0087 / 0.0036, limit 0.0055 / 0.002 | S26all 239882 (0.0116) | item 4 |
| room light structure (target) | 0.0106 / 0.0100 | S34b estimator (239882 was 0.0079) | item 2 |
| approach grain while running (S56) | 0.0052 / 0.0056 (ba9adca0 0.0059); grain climbs 0.0027 -> 0.0071 over the run | ba9adca0, Anthony 2026-10-12 | under investigation (what grows with time moving) |
| room 48 px swim (target) | 0.0010 / 0.0006 | P6 itself 0.0025 | item 5 |

Fixed: camera regeneration (settled-per-pose 0.0056 -> 0.0012) and grid redraw (0.0050 -> 0.0008) by the estimator; offer restarts on camera moves (234 -> 0 per readback) by 524288.

### S78B: a-trous variance and push driven by change

Per-level counts (still scene, frames 300-600, of ~110k filtered texels): the
variance stage recomputed 75k a frame, because a spatial estimate (WRC cells,
young texels) was redone every frame, and the push (4 WRC lookups, 4 gradient
reads, 4 R clamps) ran for every filtered texel. Now a spatial estimate is
redone only when its own value moved or one of its 7 x 7 inputs did (stamp
slot 22.z, held for 2 frames), and the push only when its level 5 or a +-1
neighbour's moved (stamp 22.w), when it leans on the WRC (W < 1), or one frame
in 16 by hash. No new memory. Still 21.2 -> 19.6 ms (a-trous 3.46 -> 2.14),
moving 26.9 -> 25.7 ms (6.14 -> 4.83). [deviation: the 1-in-16 refresh is a
small fixed floor kept for the +-4 R clamp, which has no reverse links. A mean
that has crossed `LIGHTING_SC_SPARSE_RATIO` from the stored level rebuilds that
level even when one frame stayed under the 1% step, and the push stores that
filter on the same frame.]

### S78C: probe reprojection was off (float rounding of the head parity)

The change head's z holds `probe_runs & 1 + 2 * flags`; with the default flags
(6007050) it sits above 2^23, where floats step by 1, and every reader took
`uint(z + 0.5)`: an odd value + 0.5 rounds to the even one above. The view
parity read 0 every frame, so the gather's picks always wrote and read
different blocks, no probe stratum was ever reprojected, and 7 of 8 strata
were re-traced and re-lit as fills every frame (3.6M fill hits a frame in a
still scene; GPU counters). The same rounding toggled sc flag 1 every other
frame. All head reads now take the exact integer (`uint(z)`).
Still 19.6 -> 12.5 ms (trace 3.9 -> 0.6, light 8.5 -> 4.6; 48 -> 72 fps),
moving 25.7 -> 18.3 ms (38 -> 52 fps); pictures within 0.002 mean luminance.

### S78D: kept hits relit halfway only when they should be

A kept probe hit was relit when its stratum was traced and again halfway round
(LIGHTING_KEPT_RELIGHT), whatever happened: ~1.0M hits a frame in a still
scene. The halfway relight now needs a reason: a moved lamp reaching the hit
since its trace (lighting_wrc_lamp_changed), the sun / sky gain moving by more
than 1 %, or a mover nearby (as before). Still 12.5 -> 11.55 ms (light 4.57 ->
3.62), moving unchanged (18.3 -> 18.6, the lamps move everywhere there); pop
0.074 / 0.107 %. No new memory. [deviation: the bounce part of a kept hit now
refreshes with its re-trace, every LIGHTING_STRATA frames, unless lit above.]

### S78E: texel direct light past its age is checked, not recomputed

An entry of the texel direct-light cache past LIGHTING_TDL_STALE (600 frames)
with its signature unchanged was recomputed in full (all lamps, shadow rays)
from the budget. It now takes the S76C check (picked lamps at the texel
centre): within 10 % it is kept and its age restarts, else it is dropped and
recomputed. A confirming check also restarts the age of a signature-changed
entry. Timing unchanged at 600 frames (still 11.52, moving 18.7 ms); it removes
an age-only recompute wave every 600 frames. No new memory.

### S78F: stale WRC cells take a check, not a whole set

A WRC cell older than LIGHTING_WRC_REFRESH_FRAMES (180) was given a whole set
from the background list on age alone (607 cells a frame in the still scene).
It now takes the S77A 16-ray check when its deferred check is due (confirm
doubles the deferral, a miss escalates to a set). Growing cells (below their
cap, read) are unchanged here. Still 11.52 -> 11.20 ms, moving 18.7 ms; pop
0.073 / 0.110 %. No new memory.

### S78J: per-pixel direct light reused in quiet frames

Every pixel ran the lamp loop and its shadow rays every frame (2.05M pixels at
1080p, ~2 ms in a still scene). A pixel now keeps (signature, packed light) in
the work buffer (+8 B a pixel, 7.9 MiB at 1080p, fixed per resolution); the
signature hashes its surface point (1 mm), normal, sidedness and the epochs of
its lamps (lighting_lamps_sig, as the texel direct light). In a frame with no
change listed and no mover (lighting_pix_quiet) a matching pixel shows last
frame's light with no rays. Any mover anywhere relights every pixel: a moving
object's shadow can reach any pixel, and shadow reuse across movers tore edges
before (S77B). Still 11.2 -> 9.4 ms (light 3.49 -> 1.56, 80 -> 93 fps);
moving unchanged (18.8 ms); pop 0.088 / 0.115 %. The 32-frame exact-sum hold is removed: a still frame retraces the exact sum, and ReSTIR keeps sampling. The signature reuse for a non-exact quiet pixel stays. A ReSTIR pixel does not load the near point lamps that loop skips.

### S78K: held probe strata, confirmed by one check ray

A probe standing where it stood when its current stratum was last traced
(place pass: 1 mm, same normal) holds that stratum's hits: one ray a frame (by
hash) is re-traced as the check against the kept hit (miss/hit, 2 % of its
distance, normal), and rays whose path crosses a listed change are re-traced
as before. A failed check marks the probe for full traces over the next
LIGHTING_STRATA frames. The held hits are lit as the halfway relight (S78D:
only for a reason). No new memory (flags in the stratum and probe normal w).
Still 9.42 -> 8.33 ms (trace 0.61 -> 0.29, light 1.56 -> 0.90; 93 -> 103 fps);
moving unchanged (18.9 ms: there the moving lamps relight the kept hits);
pop 0.077 / 0.114 %. [deviation: a static held stratum keeps its rays' exact
directions instead of being re-traced with the same directions.]

### S78P: gather bins in shared memory
The gather's binning round runs one workgroup per probe (one thread per ray
index). Each thread writes its 8 strata's (cell, light x w, w x t) to shared
memory; thread c then sums cell c and writes it once. Before this, every ray did
read-modify-writes to the cell tables in VRAM. The sums and outputs are the same
(only the summation order differs). Cell table 1 no longer holds the distance
sums afterwards (the filter overwrites it). Gather time: 1.25 -> 0.91 ms still,
1.62 -> 0.95 ms moving. No added VRAM.

### S78X2: dense a-trous when the dirty fraction is high

S78X's work lists help a still scene (~5-18k dirty texels of ~108k filtered:
the million-thread dispatch returns after one uniform read) and regress a
moving one. Each mark does a contended `atomicAdd` on that level's single
counter, and the dispatch then walks slots in append order, so the 5x5 taps
lose the coalescing of the dense slot sweep. The 65536 cap falls back only
after that compaction, and only when the list overflows. S78A had already been
rejected for the same locality cost.

Levels 1-5 now keep the lists while last frame's fullest level was at or under
`GENOS_LIGHTING_ATROUS_DIRTY` (default 0.25 of the filtered texels) and run the
dense sweep above it. `0` is always dense, `1` is the S78X lists up to the
cap. The decision is last frame's fraction: the mark that crosses the line is
already inside the filter. `GENOS_LIGHTING_DEBUG` or `GENOS_LIGHTING_SC_TRACE`
prints `lightingatrous` (dirty fraction, mode `list`/`dense`, threshold,
filtered count). Owner's S78X moving regression, RTX 4070, 1920x1080: a-trous
6.6 -> 9.4 ms, 42 -> 37 fps. This fallback is not re-timed here.

### S79: half-resolution a-trous, adaptive iterations, shared-memory tiles

The moving stress scene's sun changes every frame, so a dirty-block skip of the
a-trous (tried in PR #26) still filters every block. S79 tried a half-resolution
bounce wavelet, fewer iterations on stable texels, and shared-memory tiles.

Half-res and tiles are removed. On the RTX 4070 at 1920×1080 they were slower
than the scalar full wavelet (half moving 17.8 ms vs full 11.7, tiles 18.3 vs
11.6). The hashed lattice does not shrink the dispatch, and the lavapipe-safe
tile kernel disables the work lists. Adaptive stays an experimental knob, off
on every preset: the retest at 476ec13 missed the picture bar (mean 2.8 / p99
11–13 against 1.5 / 10) and still-atrous got slower (3.13 vs 2.7). Medium is
the full-resolution scalar wavelet at 3 iterations. The plain pipeline,
compiled without the adaptive branch, put high back to about 8.0 ms against
GI's 7.8 ms moving. Numbers and the five-line postmortem are in
[S79](experiments/S79-half-res-atrous.md).

### S80: screen wavelet

`denoise_launch` is `hash` or `screen`. Preset high uses `screen`: one 8×8
group per picture block. The other presets, and full effort, keep `hash`,
the baseline GI slot wavelet. `--denoise-launch` and `GENOS_LIGHTING_DENOISE_LAUNCH`
override the preset. The screen launch runs the same variance, à-trous, and
push on the visible 12.5 cm cells and on the active cells in their à-trous
footprints. One pixel claims each hit cell and lists those taps. A still
camera with nothing moving reuses the list and appends cells claimed after
that build. Compose bilerps that field with the same weights as the hash
launch. A plane or normal weight on the screen blend alone moved the hall
off the hash picture. The launch is one 8×8 group per picture block, not
one group per 64 slots of the million-slot table.

The G-buffer stays the GI packing. A geometric axis in the flag byte
changed medium as well as high (the lookup replaced the shading normal on
every preset) and did not remove the Sponza banner squares, so it is not
used. The screen gather keys a cell with the shading normal, the same key
the hash compose uses. A 4070 moving-camera check put hash and screen within
0.15% on every flicker and speckle measure. Screen is faster: Sponza went
from 8.75 fps to 21.3 fps. That is why preset high uses the screen launch.
The earlier still-hall cross-process compare stayed outside the GI tip floor
(high still p99 11.2 against 1.3, Sponza atrium 33 against 2). The GI tip
picture gate pins `denoise_launch=hash`.

Papers, the deviations, and the owner GPU commands are in
[S80](experiments/S80-screen-denoise.md). Lavapipe does not time the GPU.

## Research notes

- [Path to 200 fps (research)](research/path-to-200fps.md) — 5 ms moving-frame budget on a 4070; trimmed 2026-10-19.
