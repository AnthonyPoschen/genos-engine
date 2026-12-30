# Check the shape before adding detail

Use these checks on a curved shell or a fitted assembly. Run them while a correction still affects one part. Keep a replayable batch or saved document for each accepted state. Compare the same views after each change. A passing `check` cannot prove silhouette, contact or texture orientation.

## Establish the envelope

1. Mark the centerline, maximum section, mating planes and extreme points in two aligned views. Reserve the space behind openings.
2. Start with a sparse cage. For a rounded body use a `loft` with stations at changes in width or height. Its local axis is Y. Each section gives height, X and Z center, then X and Z radii.
3. Check the front, side and an oblique view with `render_view`. Compare the cage and the smooth preview. Look down the long axis for flat caps. Count vertices at the extreme if a rounded tip looks clipped.
4. If a seat or control must fit inside, block it in now. Hide the near skin and inspect from inside. Check clearance to both the wall and the future trim.

## Fit one joint

- For a turned housing, trace one ordered `lathe` profile of [radius, height] pairs. For a bore, return along the inner wall and set `closed: true`. Sight through the opening.
- For a saddle on a round rail, use the rail section for the underside of a `strip`. Match the rail's facet positions and phase. Check both ends and the middle. Measure signed gaps on the mating surface. Report the sample count, worst gap and deepest penetration. Zero samples prove nothing.
- Check the opposite end separately. Inspect the post cap from the side and below. On one test fan, a post corner lay 16.40 mm from a 15 mm hub axis. The topology check passed. Moving the post 2 mm put that corner inside the hub at 14.87 mm. Only allow this overlap for a fixed joint.
- Route a cable between known fittings. Check the inside bend and both endpoints before adding collars. Look across the gap under a strap.

## Repeat and inspect

Check coarse spacing first. Fit one detailed unit and include its hardware. Use [a straight or circular array](TOOLS.md#repeat-a-station) for identical copies. Keep the shared center separate. Inspect the nearest neighboring pair for interference before refining every copy. Check the count, radii, angular intervals and hardware seating from the saved mesh. For moving parts check clearance over their travel. Use independent parts for independent motion.

## Recess a panel on a dome

Select the patch in wireframe. Count the boundary edges and inspect each corner before an inset. Run `select_inset` with `region: true` on the patch. Use `round_outline` to soften the corners. Place support rows outside and inside the intended groove. Use negative `relief` for the step down and an equal positive value on a later inset to bring the center back up. Inspect a grazing view before adding a latch. A stair step at the edge can pinch after smoothing. Change the patch selection first. Reserve cylindrical projection for a surface with constant radius.

## Clean up a sparse cage

Check row direction in wireframe before changing density. Follow silhouettes and planned openings. At a pole, check where a loop stops. Dissolve a redundant edge only if the adjacent faces still support the turn. Place a single misplaced vertex with `select_slide`. Specify a direction toward its neighbor and an `amount` fraction from 0 to 0.9.

For crowded rows on a smooth surface, select the edges that run **across** those rows. To redistribute horizontal rings along a loft, select the longitudinal edges. Use `select` with `mode: edge`, `by: ids` and explicit `edges`. Derive the pairs from current faces. Verify the end rings before moving anything. Do not select the cross edges.

For a loft with matching flat stations, select the shell part in edge mode. Use `{"command":"select_space","axis":"y"}` for stations perpendicular to Y. This skips edges within a station and gives each station a shared height. Choose X or Z for other axis-aligned lofts. Exclude caps with interior vertices, branches and deliberate support loops. Check for a change in profile at fixed heights.

For free curves run `{"command":"select_space"}` on one or more disjoint chains. This spaces vertices by approximate arc length on a cubic curve. Open ends stay fixed. The lowest vertex ID anchors a closed loop. Stop at hard corners, support loops and mounting planes. Split the selection into separate passes if two chains share an anchor. Use a smaller `factor` for a partial move.

Compare `ratio_before` and `ratio_after` (worst longest-to-shortest edge ratio within a chain) and `max_move` in world units. Compare the new silhouette to the original at fixed heights. Check section planarity separately. Equal arc lengths on unequal paths can warp a planar ring. If a ring warps, undo and use the axis option or fit whole stations. Inspect the smooth preview under a grazing highlight. Reject a flatter profile or a new crease even when the ratio improves.

## Detail and finish

Establish the pad thickness and corner radius before adding a border or fabric relief. Inspect the smooth preview for pinches. Give housings and bezels real depth. Put small markings on the inset face. Check the image and the housing independently. For gauges see [upright graphics](../pbr-materials/SKILL.md#upright-graphics-on-a-panel).

## Bend a round rail or cable

Place circular sections before connecting them. Use the side view to locate the start of the bend, its changes in direction and its endpoint. Check the lateral offset in a perpendicular view. Aim each ring normal along the local path. Keep straight spans free of extra rings.

Use a `tube` primitive for a solid capped sweep. Each section gives [x,y,z,tx,ty,tz]. The last three numbers point forward along the local tangent. Give one `cuts` count per span. Each cut adds one intermediate ring. `segments` controls the circumference. This example turns from +X toward +Y.

```json
{"command":"add_primitive","part":"handle","primitive":{"kind":"tube","radius":0.012,"segments":16,"sections":[[0,0,0,1,0,0],[0.3,0,0,1,0,0],[0.4,0.1,0,0,1,0]],"cuts":[0,6]}}
```

Inspect the inside bend for compressed faces. Check the tip end-on. At each specified center, measure vertex distances from the ring plane and the requested radius. A single displaced vertex can pass topology checks. Compare the last chord with the end tangent. For an exact straight exit, include a short final span along that tangent. Check distant spans for collisions. A tube has no bore.

## Build hardware at two scales

Start from the seating plane. For a hex nut use six flats. Preserve most of each flat when rounding the corners. Check an end view and a low side view. The shoulder needs enough width to separate the hex outline from the round stud. Keep a visible lip on the base. Check that the bottom sits on its mount.

For a short exposed thread at assembly distance, try a `lathe` with two narrow valleys in the outer profile. Put a small flat on the tip and slope its edge. Keep enough width between grooves for a highlight. Check the installed size before adding turns. These rings cannot mate like a helical thread. For a macro shot that shows pitch, model a helix separately.

When the unit needs independent editing, name the main part. Attach the other pieces with `set_part_parent`. Keep the common support outside this tree. Use [a named array](TOOLS.md#repeat-a-station). Move one copied root as a test. Check that its hardware follows and the source and neighbors stay fixed. Undo that move.

## Turn a polygon into a round shoulder

For a close view, look for the shape of the highlight where the vertical flats end. On a machined nut the highlight can curve down across each flat. A six-segment lathe carries the same six corners all the way to the bore.

Use a denser lathe with `flats` and `flat_radius`. The radius is the distance from the axis to each flat, half the width across opposite flats. It limits all profile rows. Give the body a radius slightly below the sharp corner radius (flat radius divided by cos(π / flats)). This leaves small round corners. Taper the top through the flat radius to form the curved shoulder. Return through a smaller round recess and bore. Keep the bore clear of the stud and check the dark line between them.

Use at least three segments per flat and a multiple of the flat count. Choose an even number per flat to put a vertex at its center. Keep the seat separate so its lip can be wider. Start the stud inside the recess. Give each groove a root, two slopes and a short crest. For the terminal chamfer, remove enough of the end radius to see the diagonal in profile. Compare top, grazing and installed views under the same light. Run `{"command":"junk_report","all":true,"by_part":true}` after adding the last component. A clean report on the stud alone can hide slivers on the seat.

Try the [replayable flange](flange.json) in a fresh document. It builds one fastener on +Z, rounds only the nut, adds the common plate and repeats the unit around an offset pivot. In an engine checkout run the following commands from the root. Use a fresh output name on each run.

```sh
cargo run -q -p genos-meshkernel --example mesh_do -- flange-doc.json skills/mesh-editing/flange.json --full
target/debug/examples/mesh_do flange-doc.json '[{"command":"select","mode":"vertex","by":"part","name":"seat"},{"command":"render_view","part":["seat","nut","stud"],"frame":"selection","size":640,"yaw":36,"pitch":32,"hard_edges":52,"png":"detail.png"}]' --no-save
```

Compare the shoulder before and after the single `subdivide` step. Keep a supporting ring near the base and shoulder to control shrinkage. Recheck the actual bore clearance and seating after smoothing. The supplied close-up version costs 56,256 triangles with the plate. Omitting that step costs 25,152. At small screen sizes, use a simpler profile and fewer segments. The plate has a central opening and no drilled bolt holes.

## Fit a complete assembly

Save the detailed unit at a convenient scale. Record the attachment point and a second landmark such as a blade tip. Measure their distance on the model and in the target view. Select the entire tree in vertex mode and check its bounds. Keep the host out of the selection. Apply `select_scale` with a single `factor` equal to target distance divided by current distance and the attachment point as `pivot`. Move that point to the host with `select_move`. Keep an angled reference separate from a true elevation.

Check span in the aligned view, depth in a perpendicular view and contact in a section through the joint. Check that every child followed and the host stayed fixed. A uniform scale preserves proportions, including any mistakes. If the housing fits but the tips miss, revisit the blades. Keep a mechanical joint independently selectable. Only weld a boundary that should become continuous skin.

See the [handwheel batch](handwheel.json) for a complete fit. It builds a hub at the origin with the rear mounting plane at X = 0. The collar belongs to the bent spoke and the spoke belongs to the hub. Put that relationship in place **before** the array. All four spoke roots then belong to the hub without three extra parenting commands. Add the common rim once.

In a fresh document, compare `selection_inspect` before and after the last two transforms. The Y and Z spans shrink from 2.4 to 0.24 m. The back of the hub lands at X = 0.42 m. For a different mount, change the uniform scale and final translation. Test the following on a disposable copy or with `--no-save`.

```json
[
  {"command":"select","by":"part","name":"spoke_3","mode":"vertex","descendants":true},
  {"command":"select_move","delta":[0.105,0,0]},
  {"command":"set_part_parent","name":"collar_3","parent":null},
  {"command":"select","by":"part","name":"collar_3","mode":"vertex"},
  {"command":"select_move","delta":[0.045,0,0]},
  {"command":"parts"}
]
```

The spoke and collar move together first. After detaching, the collar advances another 45 mm alone. Check an oblique view where the separated parts clear the silhouette of the rim.
