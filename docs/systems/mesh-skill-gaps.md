# Mesh skill-gap ledger

One entry per modelling technique: how well the agent and its tools do it
today, what is known to be missing, which numbers judge it, and what to try
next. Treat each technique as a separate skill with known gaps. A stage is
time-boxed: when its gate passes, move to the next stage even if the result
diverges slightly from the reference. The reference is a guide, not a 100%
target, unless a task says so.

Gap classes used in retros: (a) tool too rigid, (b) tool missing, (c) right
tool missed, (d) tool not doing what it claims.

## Slivers on machined parts

- **Missed check (c).** The [revolver replay](../plans/on-mars-3d-revolver.md#sliver-repair) passed `check` with 412 sliver faces. Use `junk_report` with `all: true, by_part: true, top: 0` to rank the whole assembly in one call.
- **Construction (a).** [Bounded refinement](mesh-kernel.md#prevent-thin-faces-in-a-prism-or-lathe) plus simpler bevels cleared all 412 warnings. The assembly grew from 2,344 to 3,662 triangles. The guard, spur and top strip lost their rounded highlights. Evaluate the close view before applying that tradeoff elsewhere.

## Curved hard-surface grips

- **Missed check (c).** The [revolver trial](../plans/on-mars-3d-revolver.md) found 6 folds on a prism that passed `check`. One extra `junk_report` in the same batch caught them before subdivision.
- **Construction cost (a), resolved for elliptical sections.** The [native loft replay](../plans/on-mars-3d-revolver.md#native-loft-replay) reduced the grip from 40 commands to 1 and the vase from 37 to 1. The 204-triangle grip kept 0 folds and 0 slivers. Use [loft](mesh-kernel.md#loft-a-curved-part) when section centers and radii vary. Use a lathe for a circular profile on one axis.
- **Open question.** The same collar produced 0, 15 and 0 backfacing pixels at adjacent image sizes. Isolate raster coverage before changing the mesh.

## Blockout and outline fitting

- **Level:** working. `conform_warp` (biharmonic) takes a head blockout to
  outline p95 of about 3.5 mm front and 4.6 mm side, with no row banding.
- **Gate:** `outline_deviation` p95 under about 6 to 8 mm in each view, no
  glaring wrong mass, and face ripple (`ripple_report`, face box) with no
  banding pattern. Read its heat map: red on the midline features (brow, nose,
  lips) is form, not ripple; full-width horizontal stripes are banding.
- **Metrics:** outline p95 and max per view, ranked spans, face ripple at 4,
  8, 16 and 32 mm, ring roughness.
- **Known gaps:**
  - The per-round ripple guard counts the features the fit adds as ripple. On
    a featureless blockout, use a loose `ripple_tolerance` and judge with the
    heat map. (a)
  - The lower-face ledge (jaw-taper kink) seen after the warp: region-scoped
    Taubin smoothing (`select_smooth` mode taubin, scale 30 then 50 mm, fade
    10 to 15 mm, box over the lower face, ears excluded) removed it. Face
    ripple at 16 mm went from 8.4 to 5.6 degrees (b1 was 5.0) and at 32 mm
    from 17.2 to 11.9. Outline p95 went from 3.5 to 4.6 mm front and from
    4.6 to 5.8 mm side, which is within the gate. Re-running the warp
    afterwards brought the ledge back (16 mm ripple 7.3), because the warp
    concentrates the jaw-corner taper there. So smooth last, or lock the
    cheeks. The cube-sphere refit was not tried; smoothing won inside the
    time box. (a)
  - Silhouette gaps with no mesh edge within reach (a neck that is too short)
    are skipped, not grown. Extrude first. (b)
  - Superseded: the per-slice row map with landmark feature windows. Row maps
    band along UV-sphere rows by construction, and it was deleted.
- **Try next:** cotangent weights instead of inverse edge length; a ripple
  guard that compares against a smoothed copy of the round's own target
  rather than the round's start (not done yet: use `ripple_box` plus a loose
  `ripple_tolerance` and the heat map meanwhile).

## Neck and nape

- **Level:** working. The rebuild ran entirely through live MCP commands:
  - `select_bisect` on a plane tilted from the nape to under the chin, then
    delete the faces below it. This leaves one 62-vertex loop.
  - `select` `by: boundary`, then `select_fill`, then `select_extrude` with
    `segments` 4.
  - Flatten the cap with a `select_scale` of y to 0, and blend the middle
    rings between the tilted top and the flat bottom.
  - Delete the cap, then `relax`.
  - `conform_warp` with the head locked. Side outline p95 is 2.9 mm and max
    6.7 mm, with nape +3 and neck-back -2.
  - The bottom is one clean open ring of 62 vertices at y = -0.21 (re-flattened after the warp, which tilts it): the
    future head/torso seam.
- **Known gaps:**
  - `select_extrude` with `segments` needs faces; a boundary loop
    has to be filled first and the cap deleted after. (a)
  - ~~Taubin on an open tube shrinks it. (d)~~ Misdiagnosis: a cylinder test (`tests/smooth_open_tube.rs`) shows Taubin keeps an open tube's radius within 1%; the shrink came from the junction-box smoothing plus `select_relax`. (c)
  - Growing the neck needed fill → extrude → delete cap. Fixed: `select_extrude` (and `segments` for a stepped run) now extrudes a selected open boundary loop directly; the direction defaults to the averaged normal. (b, fixed)
  - The warp's ripple guard counted the intended fit as ripple, so tight fits stopped early. Fixed: the guard now scores only ripple not explained by a smoothed copy of the displacement (`ripple_excess_deg`). (d, fixed)
  - The first bullet above is superseded by the fixed (b) entry.
  - Jaw-corner dents (hd2-c6-jaw, accepted): region-scoped edits fixed them.
    The edits were Taubin 12 mm on both dense/coarse seam strips; relax plus
    Taubin 20 mm on the jaw corners and the chin underside; relax plus Taubin
    25-30 mm on the neck front. Then a warp refit with the head locked
    (pull 0.01), and the ring re-flattened. Outline was unchanged (front
    4.6/13.3, side 2.9/6.7). Face-box 4 mm ripple max went from 29.9 to 11.9,
    16 mm max from 37 to 24.
  - Neck-front vertical folds and a sawtooth shading line under the chin,
    where the dense face patch meets the coarse mesh, are left. Relax and
    Taubin do not remove them, and smoothing the whole neck pushed side p95
    to 9.4 mm. Likely a density/topology problem: retopology later. (a)
  - The warp tilts the open bottom ring about 4 mm on each refit, so it has
    to be re-flattened every time. (d)
- **Try next:** loop cuts on the tube for more rings before sculpting; even
  out the loop spacing at the cut.

## Face loops: eye and mouth sockets

- **Level:** not started on hd2.
- **Gate:** a ring of loops round each eye and the mouth, landing on the
  front-photo landmarks (eye corners, mouth corners) within about 3 mm.
- **Try next:** cut the loops with the knife or loop tools at the landmark
  pixels, then `conform_warp` with pins on the ring vertices.

- **hd2-d1-eyesockets / hd2-d2-mouth (5:15 AM AEDT):**
  - Eyes: `outline_snap` 8 points per eye on head-f (shifts up to 8 px),
    then `outline_patch` `open` 0.4, 4 rings. The rings circle each opening
    (27 rim vertices), and the corners land on the eye-corner landmarks by
    construction (front projection).
  - Socket: a 4 mm proportional push back (radius 16 mm).
  - Mouth: `outline_patch` with `parting` corner to corner (depth 3 mm,
    4 rings), then relax plus Taubin 8 mm. The corners sit on the
    mouth-corner landmarks.
  - Outline unchanged (front 4.6/13.3, side 2.9/6.7).
    `surface_quality exclude_intended` shows no faults at the eyes or mouth.
  - `ripple_report` can't gate a face with openings or partings: it scores
    the intended lip crease and the hole rims (4 mm p95 19°, max 90°), and
    has no `exclude_intended`. (a)
  - The blockout has no nose, cheek or brow relief, so the sockets sit on a
    flat mask. The face reads flat until the nose stage. (gap in the earlier
    blockout)


## Eyelids and eyeball

- **Level:** not started. The plan is a seated sphere as the eyeball, with
  lids built over it from the socket ring.
- **Gate:** the lid margin sits on the eyeball with no gap or intersection
  from the front and side views.


- **hd2-d3-eyelids (5:20 AM AEDT):** `add_feature` `eyeball` parts eye-l
  and eye-r, radius 12 mm, centred about 15 mm behind the brow surface.
  Each eye's 27-vertex rim (`select` `by: boundary` ∩ box) was
  `select_shrinkwrap`ed onto its eyeball (offset 0.8 mm, falloff 7 mm). The
  lid margin sits on the ball with no gap in the close-up
  (`v1/D3-eye-close.png`). The outer corners are thin, sharp slivers: no
  canthus fold, no lid thickness. (a: no lid-thickness op at the time;
  `select_solidify` now gives a sheet a rim; `inflate_part` only puffs a
  closed part)
- `render_view` ignores `radius`. A close-up needs `extent` (world span),
  which isn't in the skill doc. (c)

## Nose, lips and ears (feature modelling)

- **Level:** blocks only. The ears are boxes, and the nose and lips are the
  warp's bumps.
- **Gate:** each feature's outline spans under 4 mm, plus a three-quarter
  render that reads as the feature.
- **Known gaps:** no tool shapes an ear beyond a block; the
  feature-modelling skill notes are thin. (b)


- **hd2-d4-nose (5:30 AM AEDT):** the blockout had only a broad ridge
  there (nose tip 6 mm short, no sides).
  - Four box-scoped proportional `select_move`s: cheeks beside the nose
    back 4 mm (radius 12 mm), tip forward 6 mm (radius 18 mm), subnasale
    back 8 mm in two passes (radius 6-7 mm).
  - Then relax plus Taubin 8-15 mm on the nose-cheek strips.
  - Side p95 went from 2.9 to 2.1 mm; the nose tip and subnasale left the
    worst-span list.
  - The hard box edges left vertical creases beside the nose. Smoothing
    reduced them but some remain. A box select with a full move inside it
    makes a crease at the box wall: the proportional falloff only starts
    outside the box. Better: select a point and let the radius do the
    falloff. (c)
  - No nostrils or alar wings yet. `add_feature nostril` is a floating
    part, and the skill says openings should be cut instead. (b: no
    nostril-opening op on an underside this small)
- **hd2-d5-lips:** `layer_along` along the upper and lower lip centrelines
  (world points from `probe`).
  - A first try (height 2 mm, width 7 mm) overshot the lower lip by 7 mm
    and folded faces, so it was reloaded. `height` and `width` hit harder
    than their names suggest. (d: undocumented scale)
  - 1 mm / 0.8 mm, width 4 mm: upper lip within 2 mm, lower lip 1.7 mm.
  - `surface_quality exclude_intended` shows no faults on the face.


- **Ears (5:40 AM AEDT, not accepted; hd2-d5-lips stays the head):** two
  time-boxed attempts, both rejected.
  - Attempt 1: `outline_snap` a 14-point ear outline on head-s, then
    `outline_patch` dome (`bulge` 0.35, `mirror` true). Only one side was
    patched: `mirror` mirrors the outline in the view plane, not to the
    other side of the head. It also left an open loop and pushed the ear
    17 mm out. (a/c)
  - Attempt 1b: `bulge` 0.15 kept the mesh closed, but the patch over the
    coarse side mesh (about 15 mm edges) and the old box stub came out as
    spikes. (a: `outline_patch` needs a dense, clean base; the stub has to
    be deleted first)
  - Attempt 2: subdivide the stub area, relax plus Taubin, scale. Cracks
    and spikes at the subdivision border; the block stays boxy. (d:
    `select_subdivide` on a partial selection leaves T-junction spikes)
  - Try next: delete the stub; densify the side (loop cuts) before
    patching; or build the ear as its own part (an `ear` feature shell, then
    `select_solidify`) and bridge it in with `loop_bridge`.


- **Partial subdivide (5:45 AM AEDT, #509):** the ear spikes were a real
  bug in the subdivide tool. A triangle beside the patch, split on one edge,
  got two quads around a centre that sits on the midpoint-to-corner line.
  That made 180° corners and two-face vertices, and they shaded as spikes:
  79 straight corners and 87 folded quads in the ear area. (d, fixed)
  - The per-case transitions were replaced by red-green refinement with a
    closure pass.
  - A property test covers 60 random partial splits on three meshes. The
    old code fails it on trial 0; the new code passed in the first round.
  - The same area now has 12 straight corners and 17 folds. After relax and
    Taubin it has 4 and 8. The leftovers were already in d5 (6 straight, 16
    folded on the coarse side), so they are not from the subdivide.
- **hd2-e1-ears (5:55 AM AEDT, accepted close):** the ears are their own
  parts, joined to the head at a shared ring.
  - Stubs deleted and the holes filled. The side was subdivided twice, then
    relax plus Taubin; saved as hd2-e0-sides.
  - `outline_patch` `open` 0.55 from head-s with `opposite: true`. That
    cuts a ringed ear-root opening on both sides in one call (40 and 46
    rim vertices).
  - Each ring was extruded outward and back in 3 steps (taper 1.12), filled,
    scaled to an ear plate, the cap subdivided, then relax plus Taubin.
  - **Shared-seam prototype:** parts `ear-l` and `ear-r` hold their ring
    vertices plus the ear. The ring is also saved as a selection,
    `seam-ear-l` / `seam-ear-r`. The head is not a part, so the "head" side
    of the seam is the same vertex ids by construction. One ring, no weld,
    closed mesh (3 boundary loops: neck and eyes).
  - Gap: there is no first-class seam object that records both parts
    pointing at one ring. (b)
  - Front outline p95 6.2 / max 21.5 mm. ear-l is 21.5 mm inside after an
    over-correction. ear-r is +6.9.
  - The ears are oval plates with no helix, antihelix or concha. The cap
    rim shows a zigzag from the subdivided n-gon fill. (a: `select_fill`
    makes one n-gon; a grid fill would give quads)
  - The asymmetric rim counts (40 vs 46) come from the head's asymmetric
    side mesh, not from `opposite`.


- **Grid fill and part seams (7:20 AM AEDT, #510):** two new tools, each
  with fault tests.
  - `select_fill` with `grid: true` fills a hole with a quad grid. Choosing the corners
    where the rim turns sharpest folded quads on an uneven hole, which the
    test caught. It now tries every starting corner and keeps the one with
    no folds and the squarest worst corner. (d, caught before release)
  - Part seams are one named ring that both sides hold. `check` fails on a
    broken or mismatched seam; an open one (its other side not built yet)
    is listed but passes.
- **hd2-e2-seams / hd2-e3-ears (7:25 AM AEDT, accepted close):**
  - New part `head` (9358 vertices): every vertex on a face outside the
    ear and eye parts.
  - Seams `ear-l` (80) and `ear-r` (92) join each ear to `head`. Seam
    `neck` (62) joins `head` to `root` and stays `open` until the torso
    exists.
  - The rings are twice the original rim counts (40 and 46) because the
    side subdivision split the ring edges.
  - The ear caps were refilled: the subdivided n-gon (a star centre of
    valence 40 or 46, plus two rings) was deleted and grid-filled with
    `smooth` 4, giving 19 × 19 and 22 × 22 grids. The star point and the
    zigzag rim are gone.
  - Left ear moved out 7 mm and up 2 mm. Front outline p95 6.9 → 5.2 mm,
    max 16.5 (ear-l now 16.5 outside, ear-r +6.9).
  - Gaps:
    - New vertices do not join the part they fill, and there is no
      command to add vertices to an existing part. I had to remove and
      re-add the ear parts; the seams, which refer by name, survived. (b)
    - `seam_check` lists an open seam edge by edge (62 lines); it should
      give one summary line. (a)
    - The outline-deviation ear span jumps between anchors (-98 / -86)
      as the ear moves, so the per-span number swings from inside to
      outside on a 7 mm move. (a)
- **hd2-e4-sides (7:40 AM AEDT, accepted close):**
  - The two side-hole star poles left from e0 (valence 22 and 19,
    triangle fans) were deleted and grid-filled, with seam rings left
    alone. Disk depth was chosen per side so the rim came out even: 68
    gives 17 × 17, 36 gives 9 × 9.
  - The `head` part had to be removed and re-added to take the 320 new
    vertices (same gap as the ears).
  - Seams intact, outline unchanged (front p95 5.2, side 2.1). A Coons
    patch on a convex side reads slightly flat or lumpy next to the ear.
- **Nostrils (7:50 AM AEDT, not accepted, reverted to e4):**
  - On the coarse nose underside, `nostril_cut` 6 × 8 × 4 mm made
    rectangular slots, one with a notch: the opening is the outline of
    whole faces.
  - After subdividing the underside twice it made staircase holes. It
    picks faces whose centre lies inside the ellipse instead of cutting
    the ellipse. (d: the reply implies an elliptical opening)
  - Fix: knife the ellipse outline into the surface (or snap the rim
    vertices onto it), then inset and extrude. Two attempts, time-boxed.
- **Tooling round #511 (8:00 AM AEDT):**
  - Every test file now gets its own temp directory; a guard test stops
    hand-built temp paths.
  - `part_add_verts`, and a `part` option on both fills, close the e3/e4
    remove-and-re-add workaround. (b, fixed)
  - `nostril_cut` cuts the oval into the surface. (d, fixed)
  - An open seam is one summary line in `seam_check`. (a, fixed)
  - The 3 open loops in `check` are confirmed: the neck (62, the `neck`
    seam ring) and the two eye openings (27 each, about 12 mm in front of
    the eyeball centres). No non-manifold edges and nothing else open.
- **hd2-e5-nostrils (8:05 AM AEDT, accepted):** `nostril_cut` 6 × 8 × 4 mm
  at (±9.5, −51.5, 113.5) mm, facing (0, −1, 0.15). Clean oval openings
  with a lip on the unchanged coarse nose underside. Topology and seams
  unchanged.
- **Face-front retopology (8:20 AM AEDT, not accepted, stays at e5):**
  - Baseline: e5 masked ripple, with eyes and the new `nostril-l` /
    `nostril-r` parts left out, is 4 mm 5.7/47.3, 8 mm 8.6/52.1,
    16 mm 16.1/56.3, 32 mm 18.4/67.3.
  - R1: relaxed 12 times, then reprojected onto a duplicate of the
    original face (part `face-ref`, deleted afterwards). Eyes, nostrils
    and boundaries excluded. Ripple 5.2 / 8.6 / 15.6 / 17.7; no visible
    change.
  - R2: Taubin 10 over the face and forehead, leaving out eyes, nostrils,
    mouth and ears, with fade 1 cm. Ripple 5.7 / 8.4 / 15.7 / 18.3;
    no visible change.
  - The streaks are a ripple 8–16 mm across in the surface itself, not
    uneven spacing. Reprojecting brings them back, and smoothing strong
    enough to remove them would wear away the features.
  - Missing tool: region remesh to even quads, or a smoothing pass that
    removes only ripple of a chosen size while keeping the form. (b)
- **Eyes e6 (7:29 AM AEDT, accepted close):** opened the lids on hd2.
  - Each eye opening (27-vertex rim) was scaled 2.2 × 2.6 in x and y about
    its bounds, shrinkwrapped onto its eyeball part (0.8 mm offset), and
    the 17 mm ring around it was relaxed 6 times with the rim and eyeball
    held.
  - Visible opening (front view): about 14 × 5.4 mm before, about
    18.7 × 7.8 mm after (corrected 7:40 AM; first logged at half size, see
    below). The rim loop spans 21 × 12 mm because it wraps the ball. The
    lid rim now sits on the eyeball, so the eye reads as an open almond.
  - First try (proportional scale with a 12 mm falloff, then wrap) pushed
    the surrounding skin out in x and y only, making a raised jagged ring.
    Reverted. (a): proportional scale has no option to keep the moved
    skin on the surface it started on.
  - The opening shrank back from the asked 2.2 × 2.6 to about 1.35 ×,
    because wrapping onto the sphere pulls the rim inward. The landmarks
    give 28.2 mm (left) and 29.2 mm (right) corner to corner, so the eyes
    are still about two thirds of their width. Missing tool: a
    lid-opening command that slides the rim over the eyeball to a target
    width and height. (b)
  - Lid thickness and corner folds were not done in the time box.
  - Front 5.2/16.5, side 2.1/4.4 mm (unchanged). Masked ripple 4/8/16/32 mm:
    4.8/7.8/14.9/16.4 (e5 was 5.7/8.6/16.1/18.4). `seam_check` passes.
- **Jaw e7 (7:31 AM AEDT, accepted):** fixed the front outline JAW-R span.
  - One vertex move of 3 mm in +x on a 5 mm sphere at (0.0745, -0.056,
    0.049), with a 12 mm smooth falloff and the right ear left out.
  - JAW-R went from 11.2 mm inside to 4.0 mm (no longer in the top 3).
    Front p95 went from 5.2 to 4.4 mm; max is still 16.5 (left ear).
  - Discarded tries: 8 mm on a 12 mm sphere overshot to 17.1 mm outside;
    4 mm gave 7.5 and 5.6 mm outside. Each try needed a reload, because
    native documents have no undo. (a)
  - Aiming at the span by hand took four tries. Missing tool: a move that
    takes an `outline_deviation` span and closes its gap. (b)
  - Masked ripple 4/8/16/32 mm: 4.8/7.8/15.0/19.3. The 32 mm band rose
    from 16.4 because of the jaw bump.
- **Eye size check (7:40 AM AEDT):** the "7 mm" eye opening was a
  misreading, not a bad trace or scale. (c)
  - `render_view` `extent` is half the image height (the skill doc says
    so). I read it as the full height, so every close-up size from d3 on
    was halved.
  - Opening rim loops per stage (x × y span): d1 17.3 × 5.5 and
    15.8 × 5.6 mm; d3 14.7 × 5.2 and 14.6 × 5.7 mm; e7 21.3 × 12.0 and
    21.0 × 12.9 mm.
  - Landmarks on `head-f` at 4250 px/m: eye-outer-l 600 to eye-inner-l
    720 is 120 px, 28.2 mm; eye-inner-r 872 to eye-outer-r 996 is 124 px,
    29.2 mm. The eye centres sit at about ±32 mm against the mesh's ±34 mm.
  - The real gap: the d1 sockets were cut about 60% of landmark width, and
    the eyes are still about two thirds. Next eye work sizes the opening
    from the landmarks.
- **Band smoothing f1 (7:58 AM AEDT):** new `select_smooth` with `mode: band`
  used on
  the face streaks and the chin. Saved as `hd2-f1-band.json`.
  - Pass 1: the face box (x ±70 mm, y −100 to 90 mm, z > 0), without the
    eye, nostril and ear parts, at 6–20 mm with a 10 mm fade.
  - Pass 2: the same box, but also without spheres of 22 mm round the
    eyes and the nose-and-mouth box, at 8–30 mm with a 12 mm fade.
  - Masked ripple 4/8/16/32 mm: e7 4.8/7.8/15.0/19.3, f1 3.7/6.6/13.1/18.4.
    The outlines did not change (front 4.4/16.5, side 2.1/4.4).
  - Forehead streaks are gone in the render; faint ones remain under the
    eyes. An 8–30 mm pass over the whole face (no holds) took out more
    (5.0 at 8 mm), but it crumpled the upper lip and the lid rims, so it
    was not kept. The crease gate needs a fine fit, and this mesh's 3 to
    4 mm edges are too coarse for one near the lips. (a)
  - Chin: the front of the chin cleared at 4–16 mm. The sawtooth along the
    chin's underside edge did not move under band or Taubin smoothing. It
    is long, thin triangles alternating across the turn, a triangulation
    fault rather than position noise. Missing tool: region remesh or edge
    flips to even triangles. (b)
- **Eyeball check and lid_open g1 (8:10 AM AEDT, not accepted):**
  - The eyeball parts measure 23.8 mm across (radius 11.9 mm), which is
    anatomical. Their centres were at x −34.0 and +32.5 mm, y −3.9 mm.
  - Landmarks, with the inner-canthi midline at 796 px and the nostrils
    tying the image to the mesh, put the eye centres at ±32.4 mm and
    y −5 mm. I moved eye-l by +1.5 mm in x.
  - The cornea apex is at z 102.8 mm: 4.5 mm behind the brow and 5 mm
    behind the cheek. That placement is plausible.
  - `lid_open` refused a fissure wider than the ball. I fixed it with a
    test (562674bb). Rim points past the ball's front cap are now the
    corners: they are held on the skin in front of the ball's middle,
    never inside it.
  - The run gave openings of 27.9 × 9.5 mm (left) and 28.9 × 9.5 mm
    (right). 5 and 8 rim vertices are corners; off_ball and deepest_inside
    are 0.
  - In the render the eyes read close to the right size. But the skin round
    the rim is crumpled, with spikes near the corners, and the 4 mm ripple
    max went from 47° to 142°: a fold.
  - Relax and Taubin smoothing round the eye did not remove it, and a
    wider falloff (18 mm) did not either. Two suspects: the skin that
    `lid_open` pushes out of the ball radially, and too few rings round a
    27-vertex rim. The fix needs a region remesh round the eye, and lid
    thickness and corner folds come after that.
  - Saved as `hd2-g1-lids-wip.json`. f1 is still the accepted state.
- **Face loops and lid slide (8:08 AM AEDT):**
  - `rim_rings` (PR #513, 5d19dbd3) adds even concentric loops round a
    selected rim, projected back onto the surface as it was. On a sphere
    hole with 3 rings over 6 mm, the steps between rings are
    2 mm ± 0.5 mm. No face folds, there is still one open loop of the same
    length, and the faults are refused. A general isotropic remesh is kept
    away from the eyes and mouth because it would destroy these loops.
  - `lid_open` sliding the skin along the original surface (with a
    clearance check against the ball, a falloff of at least twice the
    largest rim move, and skin following the nearest rim edge rather than
    a blend from across the opening) is parked on `mesh-lid-slide-wip`.
    Its ringed-eye test still fails: the 4 mm ripple max goes from 23° to
    85–95°. With a test eye whose skin wraps the ball, it starts at 86°
    (the crease where the wrap meets the flat skin) and reaches 171°, a
    fold about 10 mm from centre on the diagonals. The corner rim moves
    (about 7 mm) are much bigger than the lid moves, and the skin can't
    follow that difference without folding. (a)
  - Not started: rings and lids on hd2, lid thickness and corner folds,
    the chin region remesh, the span-targeted move, undo persistence.
- **Premise lesson, eyes (8:20 AM AEDT):** two `lid_open` fixes failed on
  the same premise: that a too-small opening can be widened afterwards by
  deforming it. The rim moved about 7 mm at the corners and about 1 mm at
  the lids, and no falloff or tangent slide let the skin follow that
  without folding. The real defect came earlier: d1 cut the sockets at
  about 60% of landmark width. When a feature is the wrong size, cut it
  again at the right size. Don't stretch it. `mesh-lid-slide-wip` is
  parked.
- **Eyes h1 (8:20 AM AEDT, accepted close):** re-cut both openings from f1.
  Saved as `hd2-h1-eyes.json`.
  - The eyeballs were moved 40 mm back so the cut could not touch them.
    Then `outline_patch` `open` 0.364, 4 rings, depth 8 mm, on `head-f`.
    The outline is an almond in image pixels, sized so that the opening
    (outline × (1 − 0.364)) is corner to corner at the landmarks: 28.2 and
    29.2 mm wide, 10 mm high, tilted to the corners. The eyeballs then
    went back, with eye-l moved 1.5 mm in x.
  - The 4 patch rings are the orbicularis loops.
  - Clean-up: deleted 2 orphan pieces of the old rim (5 and 7 faces) and
    welded one coincident vertex pair. A 7 mm sphere at each outer corner,
    where the side of the face turns away and the rings folded, was
    smoothed (Laplacian × 10).
  - Seated only the central rim (within 9 mm of the ball's front) on the
    ball, with a 0.8 mm offset and a 5 mm falloff. The corners stay on the
    skin.
  - `rim_rings` on these rims was not kept. Pressing outward at the sharp
    almond corners crossed the patch's own rings, giving 4 degenerate faces
    and a 4 mm ripple max of 176°. Its outward direction is unstable at a
    sharp corner, and it is not needed after `outline_patch`, which lays
    the rings itself. (d: `rim_rings` holds on a round hole, not on a
    pointed one)
  - Gate: 3 open loops (neck and two eyes), seams OK. The 4 mm ripple max
    is 47.5°, the same as f1. Masked ripple 4/8/16/32 mm: 4.7/7.6/14.6/15.6.
  - Gaps: small kinks at the outer corners; a pocket at the inner corner,
    where the rim stands in front of the ball's edge; no lid thickness or
    corner folds yet.
- **Rim junk gate (8:40 AM AEDT):** new `junk_report` (PR #513, 8a91f5e4
  and c9e5de68). It flags degenerate faces, slivers and folds by region,
  including bow-tie polygons. Fault test: a flipped vertex, a sliver and a
  collapsed face on a sheet are each flagged, worst first, and only inside
  the scope.
  - It catches what the 4 mm ripple missed. h1 reads 47.5° on ripple, but
    `junk_report` within 22 mm of each eye gives 29 and 34 folds (up to
    178°) and 45 and 51 slivers, mostly 6 mm in from the outer corners
    (x ±40 mm, z ≈ 101 mm), where the patch meets the ball's edge. f1
    already had 22 folds per eye, so the old sockets were never clean
    either. The mouth box shows 12 folds at the lip corners (not yet
    looked at).
  - Clean-up tried on h1, none of which cleared it (folds stayed at
    23–31 per eye):
    - Laplacian × 15 at the corner clusters.
    - `select_smooth_curve` on the rims plus relax on the ring skin.
    - Seating with no falloff.
  - Re-cutting from f1 with the outline corner at 0 or 0.3 and 3 or 4
    rings leaves 26 to 42 folds per eye straight after `outline_patch`.
  - So the folds come from `outline_patch` itself where the outline's
    corner lies on surface turning away from the view (the outer canthus
    on the side of the face). The likely culprit is its border triangle
    strip or the membrane depth blend. (d: `outline_patch` claims rings
    that follow the outline; on oblique surface they fold.) Next: a fault
    test for `outline_patch` on an oblique patch, then the fix there,
    before more eye clean-up. h1 stays the accepted size.
- **Stacked CI (6:00 AM AEDT):** stacked PRs do get CI (`pull_request`, no
  branch filter).
  - `lint-from-master` failed on `document.rs` over 100 KiB from #453
    upward. The split landed at #453 and was merged forward through 43
    branches with merge commits, with clippy, tests and the size check at
    each level.
  - #504's extrude-direction commit had never been merged up. It came
    forward at #505 through the 3-way merge of the unsplit file.
  - `tests/outline_snap.rs` is flaky: a per-process temp PNG shared by
    two parallel tests. It failed once at two levels and passed on rerun.
  - The other red checks are the house runners out of disk; they were
    not rerun.

## Sculpting

- **Level:** brushes exist (smooth, inflate, crease, move) but are not yet
  used on hd2.
- **Gate:** form detail at 4 to 8 mm without raising the ripple index outside
  the sculpted region.

- **outline_patch on a slope (8:29 AM AEDT, tool fix, #513 `f2c62801`):**
  the h1 outer-corner folds were `outline_patch` itself. Fault test: an
  opening on a sphere 0/45/60/70° off the view, gated by `junk_report`
  0 folds and 0 degenerate faces; it failed at 45°. Three view-frame causes,
  each now in the surface's own frame: clearing depth measured from the
  front-most rim point (the far side of a sloped opening was not cleared);
  opening rings laid in the view plane (now stepped in 3D and projected onto
  the surface as it was); and cut leftovers, an outline corner 0.1 mm from
  an old vertex (now joined) and near-flat cut quads that fold when fanned
  (now split on the other diagonal). Domes and parting lines keep the
  membrane. (d: `outline_patch` assumed the surface faces the view)
- **Lesson, provenance (8:29 AM AEDT):** the h1 outlines could not be
  recovered after a server restart: commands were not kept anywhere. (c)
- **Saved history (8:37 AM AEDT, tool, #513):** `save` now writes
  `<path>.history.json` beside the document (journal with arguments and
  replies, last 8 undo and redo states) and `load` reads it back. Fault
  tests: undo and redo across a fresh store, the bound, and a damaged or
  missing file (the document still loads, no stale undo). An audit record
  and undo, not a build recipe.


- **Eyes i1 (8:41 AM AEDT, close; rim seating not done):** re-cut both
  openings from f1 with the fixed `outline_patch`, saved as
  `hd2-i1-eyes.json` (with its `.history.json`). Almond outlines from the
  eye-outer/eye-inner landmarks at 4250 px/m, sized for `open` 0.364
  (4 rings, 8 mm depth, `head-f`), with the eyeballs 40 mm back during the
  cut. Openings 27.3 × 10.5 and 28.6 × 10.9 mm against 28.2 and 29.2 × 10.
  - Gate: `junk_report` within 30 mm of each eye found 0 folds and
    0 degenerate faces (h1 had folds of up to 178°), with 11 and 22 slivers
    of 3–8°. 3 open loops (neck and two eyes), no non-manifold edges.
    Masked ripple p95/max 4 mm 4.9/47.5°, 8 mm 6.7/52.1°, 16 mm 12.7/53.2°,
    32 mm 16.3/67.3°. The 4 mm max is the same as f1.
  - Render: the openings read at the right size. Left: the rim stands
    proud as a puffy ring, small spikes on the upper rim, and a gap between
    the ball and the inner corner. Lid thickness, seating and corner folds
    come next.
  - Mouth: `junk_report` within 30 mm finds 20 folds (122–123°) at the lip
    corners, around (±0.011, −0.047, 0.115).

- **render_view framing (8:43 AM AEDT, tool fix, #513 `66aeb063`):**
  `extent` always worked. `radius` was read only with `frame: feature` and
  was silently ignored otherwise, which gave the whole-head "close-ups".
  Now `radius` alone frames the close-up, `extent` wins when both are
  given, and `radius` with `frame` all or selection is refused. (a)
- **Rim seat j1 (8:45 AM AEDT, accepted):** from i1, the rim within 9 mm of
  each ball's front was shrinkwrapped onto its eyeball (offset 0.8 mm,
  falloff 5 mm): 21 and 23 vertices. This made one fold (105°) at the
  right eye's lower inner corner, which a 3 mm relax removed; the
  eyeballs are untouched. Saved as `hd2-j1-seat.json` (+ history).
  - Gate: `junk_report` within 30 mm of each eye shows 0 folds and
    0 degenerate faces, with 12 and 26 slivers. Ripple is unchanged
    (4 mm 4.8/47.5°). Render `J1-eye-l34`: the rim sits on the ball. The
    inner corner still shows the socket wall past the ball, and the rim
    is still a raised ring.
- **Lip corners (8:46 AM AEDT, not changed, needs a decision):** the 20
  `junk_report` "folds" at the lip corners are where the walls of each
  mouth-corner pocket meet a 14-gon end cap at 111–123°. That is a sharp
  concave corner, not crumpled skin. Replacing each cap with a
  `select_fill` `grid: true` grid gave folds of up to 131°, so I undid it.
  `junk_report` cannot tell a pocket's end from a fold, and does not
  honour intended feature lines. (a: too rigid)

- **junk_report skip_intended (8:48 AM AEDT, tool, #513 `4b57f6b1`):**
  with `skip_intended: true` (off by default), fold edges marked by
  `feature_mark` are counted in `intended_skipped`, not `folds`. Test: a
  sheet creased 130° with half the crease marked.
- **Correction, "lip corners" (8:49 AM AEDT):** the 20 folds I logged at
  (±0.011, −0.047, 0.115) are the **nostrils**, not the lip corners. Each
  is the 14-gon floor of a `nostril_cut` blind hole meeting its walls at
  111–123°. There is no n-gon at the mouth. I put the 30 mm `junk_report`
  sphere at y −0.05 and read it as the mouth, and didn't render it to
  check. The mouth is at y −0.079 (mouth-corner landmarks at px 1028).
  (c: missed. Check a finding's location with a close render before
  naming it.)
- **Lip corners k1 (8:50 AM AEDT, accepted close):** at the real corners
  `junk_report` found 13 and 15 folds of up to 173°. 20 of them are the
  closed lip parting, where the upper lip's underside meets the lower
  lip's top back to back. That is a true crease, so I marked those 20
  edges (`feature_mark`, faces facing up against down). The 2 and 5 left
  at the corner tips were crumpled skin; a Laplacian smooth in 2–2.5 mm
  spheres there cleared all but one (108°, right corner tip). A wider
  relax did not help.
  - Gate (skip_intended): left corner 0 folds, right 1 (108°), no
    degenerate faces, 3 and 4 slivers. Ripple unchanged (4 mm 4.8/47.5°).
    Render `K1-mouth`: the parting reads as one line. Saved as
    `hd2-k1-lips.json`.
  - Gap: the corners are still a pinched tuck, not a rounded turn of the
    lip rings. Rebuilding them needs the lip loops cut and re-bridged
    round the corner; no tool does that yet. (b)

- **Lid margins l1 (8:52 AM AEDT, close; corner folds not done):** from
  k1, each eye's rim (40 and 51 edges) was extruded 1.5 mm back (−z) to
  give the lid margin thickness. Only the new rim within 9 mm of the
  ball's front was shrinkwrapped onto the ball (offset 0.3 mm, 22 and 24
  vertices); the corners stay on the skin. The extrusion folded the right
  eye's outer corner, where the skin faces sideways (4 folds, up to 118°);
  a 3 mm Laplacian smooth there, with the eyeball left out, cleared them.
  Saved as `hd2-l1-lids.json`.
  - First try, rejected: shrinkwrapping the whole new rim pulled the
    inner corner onto the ball as a stretched flap.
  - Gate: `junk_report` 0 folds and 0 degenerate faces at both eyes, with
    12 and 27 slivers. 3 open loops. 4 mm ripple p95 5.1 (was 4.8), max
    47.5°. Render `L2-eye-l34`: the margin rolls in to the ball.
  - Gaps: one extrude direction (−z) does not suit a rim that wraps round
    the head; an extrude along each vertex's own inward normal (toward the
    ball) is missing (b). The socket wall still shows past the ball at the
    inner corner (caruncle area). No lid crease or canthal corner folds yet.

- **select_push_toward (9:00 AM AEDT, tool, #513 `d4d36f98` and the follow-up):**
  push vertices along their own line to a point, sphere or part, with
  `distance`, `offset` and `proportional`. Fills the l1 gap "extrude along
  each vertex's own inward line" (b). Five tests: sphere target keeps each
  vertex's direction and stops at the offset, a point is never passed,
  falloff fades out, a long push doesn't flatten the neighbours, a part
  target lands a sheet on a ball through the command.
  - First use, rejected: pushing each whole eye rim onto its ball with a
    5 mm falloff flattened the socket wall onto the ball (39 and 62 folds,
    6 and 7 degenerate faces); undone. The falloff then scaled the full
    `distance`, so neighbours near the ball reached it. Now neighbours take
    their share of the nearest rim vertex's actual move. (a: too rigid)
  - The whole-rim push was also wrong anatomy: canthi sit on skin past the
    globe. (c: missed)
- **Lids m1 (9:05 AM AEDT, close):** from l1. Inner corners: the corner
  rim (6 and 8 boundary vertices, 6.4–8.4 mm off the ball) was extruded
  3 mm toward the ball centre, and the new edge pushed onto the ball
  (`select_push_toward` part, offset 0.6 mm): a recessed caruncle strip
  now hides the socket wall. The central rim was already on the ball from
  l1. A notch in the right eye's lower lid edge went with a 3 mm Laplacian
  smooth (eyeball left out). Lid crease: `layer_along` −0.7 mm, 1 mm wide,
  2 mm shoulder, about 7 mm above each upper lid margin. Saved as
  `hd2-m1-lids.json`.
  - Gate (skip_intended): both eyes 0 folds, 0 degenerate faces (14 and 30
    slivers, were 12 and 27); 3 open loops; 4 mm ripple 5.6/47.5° (was
    5.1/47.5). Renders `M2-eyeL-in`, `M4-eyeR`, `M4-eyeR35`, `M4-face`.
  - Gaps: the caruncle is one flat strip of faces that reads as a plank
    from 30°; a rounded caruncle needs a loop cut across it and a small
    push (b: no "fill a corner gap with a rounded patch" tool). The crease
    is faint at this skin density (about 2 mm edges above the lid). No
    canthal corner folds yet (time-boxed).
- **rim_rings at pointed corners (9:20 AM AEDT, guard, #513):** new test:
  a 28 × 10 mm almond hole on a domed sheet, its rim laid on the curve.
  Three 4 mm rings folded 20 faces at the two tips (about 70° corners).
  Four fixes were tried and none cleared the tips: smoothing the outward
  directions (46 folds), a miter at the tips (20, then 118 with skin
  pressed along each vertex's own line), pressing the skin by distance to
  the rim as a curve (skin clean, but the ring quads at the tips still
  flip: 20–22), and that press with a miter (48). One vertex per ring at a
  tip cannot hold a band round it. `rim_rings` now refuses a rim that
  turns more than 100° at a vertex, naming the vertex and pointing to
  `outline_patch` or `select_smooth_curve`; the test checks the refusal
  and that nothing changed. Gap: rings that hold round a pointed corner
  need extra vertices inserted at the tip (a round join), not only an
  offset. (b)
- **Eye rims m1 review (9:22 AM AEDT):** m1 passed `junk_report` and the
  ripple gate, but the rims render jagged and spiky with lumpy rolls, and
  the inner-corner strip shows a flat gap and a socket edge at 35°.
  Neither gate measures how evenly a loop turns or how smooth the band
  beside it is. (c: missed)
- **loop_report (9:50 AM AEDT, tool, #513 `cabf5958`):** opt-in gate for
  a loop's turn jag and the face bend of the rings beside it. Tests: an
  even sphere-hole rim passes (jag ≈ 0), a zigzag rim fails on jag, a
  lumpy ring beside an even rim fails on its ring bend (vertex-normal
  variation missed that sawtooth, because the averaged normals cancel; the
  face bend catches it), a selection that is not a loop is refused.
- **Eye rims n1 (9:58 AM AEDT, close, ~40 min):** from m1. Each rim
  curve-smoothed (`select_smooth_curve` 0.5 × 3); the rim plus 3 rings
  Taubin-smoothed at 4 mm (fade 1.5 mm), then plus 7 rings at 6 mm (fade
  3 mm), eyeballs out. Caruncle strips subdivided and pushed 0.8 mm away
  from the ball (`select_push_toward`, negative distance) and relaxed.
  Saved as `hd2-n1-rims.json`.
  - `loop_report` left/right: turn mean 31/27° → 18/19°; ring-1 bend p95
    52/53° → 30/27°, ring-2 33/39° → 23/27°; jag p95 192/177° → 64/72°,
    all of it at the caruncle strips' ends (a hairpin in the boundary by
    construction). Neither eye passes the 20°/25° limits.
  - Gate: 0 folds, 0 degenerate faces, slivers 11 and 29; 3 open loops;
    4 mm ripple 5.4/47.5°. Renders `N3-eyeR`, `N3-eyeL`, `N3-eyeR35`,
    `N3-eyeL-35`, `N3-face`: the margin reads as one roll and the spikes
    beyond it are gone.
  - Left: the caruncle still reads as a flat wedge with a step at 35°, and
    the boundary's hairpin is jagged. The pushed bulge was too small to
    show. A proper caruncle is its own small part (a rounded lump seated in
    the corner) with the rim closed onto it, not a strip extruded from the
    boundary. (b: no tool seats a small rounded part and closes a rim
    segment onto it)
- **Caruncle p1 (9:47 AM AEDT, close, ~25 min):** from n1. The extruded
  caruncle strips (65 faces) were deleted, back to the l1 corner rims. Each
  corner got its own part, `caruncle-l` and `caruncle-r`: a 12 × 8 UV
  sphere scaled to a 1.6 × 3.6 × 3.0 mm ellipsoid (`select_scale`), its long
  axis turned 43.8° about y (`select_rotate`) to run from the corner rim to
  the eyeball, set 0.5 mm toward the ball. Each corner rim (boundary ∩ a
  4.5 mm sphere, 12 and 20 vertices) was curve-smoothed (0.5 × 3) and pushed
  onto its caruncle (`select_push_toward` part, offset 0, 2 mm falloff; max
  move 0.8 and 1.9 mm). No seam: the lump's vertices don't share a ring with
  the rim, and a part seam needs one. Saved as `hd2-p1-caruncle.json`.
  - `loop_report` left/right: jag p95/max 64/139 → 36/54° and 72/170 →
    69/103°; turn mean 18/19 → 14/18°. The left eye's worst jag is now at
    its outer corner (46.6 mm out), not the caruncle. Rings unchanged
    (30/41, 23/24 and 27/43, 28/29). Neither passes the 20°/25° limits.
  - Gate: 0 folds and 0 degenerate faces at both eyes (slivers 10 and 22);
    3 open loops; 4 mm ripple 5.1/47.5° (caruncles left out like the
    eyeballs). Renders `P3-eyeL-35`, `P3-eyeR-35`, `P3-eyeL`: the wedge and
    the socket wall behind it are gone; the corner holds a rounded mound.
  - Gap: the caruncle reads as a separate pebble, because there is a shading
    break where the rim meets it, and a hairline gap shows above the left
    one. Blending it needs the rim's last ring stitched to a ring on the
    lump (a bridge between two parts' loops) or a seam made from the rim
    itself. (b: no tool bridges a part's loop to a boundary loop)
- **Outline setup search (9:47 AM AEDT):** the front 4.4/16.5 and side
  2.1/4.4 mm numbers come from the hd2 e-series (e3 to e7), whose documents
  carry no outline and have no history file (history started at i1). The
  `head-f`/`head-s` regions in `hd2-2a-lm.json`, `hd2-b1-lm.json` and
  `hd2-e7-jaw.json` hold only crop, landmarks and checklist. Nothing on the
  box or in the repo (tests, docs, skills, `/workspace/ge-live`,
  `/workspace/hd2-eyes`) holds the `outline_extract` `erase`/`crop` boxes
  or the outline points those runs used. The H3 overlay
  (`hd/v1/H3-dev-f.png`) shows the outline then stopped at the chin
  corners and skipped the neck. A fresh `outline_extract` on the full
  photos includes the neck and shoulders (front p95 64 mm), so those
  numbers can't be compared. (c: the outline points weren't saved with the
  document; save them in the region next time)
- **Stored outline baseline B0 (10:26 AM AEDT):** `outline_extract
  store: true` now keeps the outline points, extract settings and ignore
  boxes in the region, so `outline_deviation` reruns against the same
  outline (`/workspace/ge-live/base.sh`: front crop 0,0,1589,1040 with
  three added boxes and the neck cut below −0.0715; side crop
  0,0,1549,1340, cut below −0.0945, both chin-cropped). Applied to
  `hd2-e7-jaw`, `hd2-f1-band` and the caruncle document and saved with it
  as `hd2-q1-base.json`, so later stages compare against one baseline.
  - Front p95/max: e7 4.7/16.7, f1 4.8/16.7, q1 4.8/16.7 mm. Side: e7
    2.1/3.3, f1 2.1/4.4, q1 2.1/2.9 mm (the lower lip went 4.4 → 2.9).
    The old 4.4/16.5 front number is close to B0 but was never stored, so
    it is retired.
  - The front max is not the head. Both worst spans (left +16.7, right
    +11.5 mm, render `Q-ears-zoom.png`) sit where the photo's outline dips
    into the slot between the top of the ear and the skull; the mesh has no
    slot there. The measure walked the outline's normal along the slot wall
    and through the head, so it read up to the reach. With the grazing fix
    (straight distance to the mesh edge when the normal runs beside it or
    runs out of reach, `grazing_samples` 10 of 510) the number is now the
    slot's depth, which is real but covers a hair-wide area. The first
    head number below it is the jaw: right −8.7 (in, high), left +7.1 mm
    (out, low). (c: the outline measure read a slot wall as a gap)
- **Caruncles blended, q3 (10:40 AM AEDT):** each caruncle lump lost its
  back half, was shrunk 0.7 and moved 1.2 mm out and 0.8 mm forward into
  the corner (it had sat behind and outside the rim's corner arc, so a
  bridge would have folded back), then `loop_bridge` (2 rows) joined its
  inner half-ring (9) to the rim's corner arc (13 left, 17 right), the join
  was smoothed and the dome flattened to 0.55. Gate: 0 folds at both eyes
  (a fold of 125° at the right half-ring end went with one local smooth),
  3 open loops, ripple 5.3/47.5°. Renders `Q4-carL`, `Q5-carR`: a mound
  running into the corner on the left; the right keeps a pinch at its
  top. The rim loop now runs through the strip, so `loop_report` jag went
  36/54 → 89/157° (left) and 69/103 → 91/169° (right) at the two turns
  where the strip meets the rim. (b: no tool rounds the turn a bridge
  leaves in an opening's loop)
- **Chin spikes, q4/q5 (10:55 AM AEDT):** the 4 chin folds were the worst
  of a row of notches along each side of the jaw's underside (`Q-chinR`,
  `Q-chinL`). `region_remesh` (no projection, mouth loops protected, 20 mm
  spheres) cleared both: chin 4 folds → 0, 0 degenerate (`Q4-chin-both`).
  The first build left flat triangles: fan triangulation of faces with
  corners in a straight run (left by earlier edge splits), carried on
  because the guards allowed a new triangle as flat as the old one. Fixed
  with a fixed shape floor, a best-corner fan, repair flips and refusal of
  any flat result. (a: the guard was relative, so it let flatness spread)
- **Bridge hairpins (11:00 AM AEDT):** the eye-rim jag after the caruncle
  bridge (89/157 left, 91/169 right) is a real hairpin: splitting the
  caruncle ring at its centre leaves chain ends whose tangent runs
  sideways, so the opening's loop reverses in one step at a rim end or a
  caruncle end whatever arc is chosen. Boundary-only curve smoothing with
  carry (new) moved the hairpin and folded (2 folds of 158°); moving the
  caruncle 1.1 mm in, a wider rim arc and a centred caruncle all kept a
  153–158° jag, the last with 7 folds; all undone. (b: no tool resamples
  a chain or splits a ring where it faces its partner's ends)
- **Lid-margin jag gate (11:10 AM AEDT):** the eye gate now measures the
  lid-margin arcs only, leaving out the caruncle bridge strip (boxes
  x < -27.5 mm left, x > 26.5 mm right): left n29 jag p95/max 51/54°
  (worst at the outer corner, -46.6 mm), right n36 29/30°. Same on q1 and
  q5/q6, so the caruncle work did not touch the lid margins; the full-rim
  number (77–91/167–169°) is the logged bridge hairpin.
- **Jaw spans and cheek/jaw lump, q6 (11:40 AM AEDT):** `conform_warp`
  took no span target, so a warp for two jaw spans moved the whole
  outline. (b: added `spans`, which holds every sample outside the named
  spans.) Whole-volume warp on head-f with `spans: [jaw-l, jaw-r]`: jaw-r
  -8.7 → 2.1 mm, jaw-l 7.1 → 5.4 mm, chin-l 3.5 → 2.5, front p95 4.8 → 4.4,
  side unchanged (2.1/2.7). It deepened an existing crease under each
  cheek mass to 9 folds (4 mm ripple 123°). A width table per height and
  depth (measure script) showed the lump as a cheek mass with a valley
  10 mm deep between it and the ear root, ending in an undercut at the
  jaw. Band smooth (30 mm, laplacian, fade) over the valley on each side,
  a 4 mm proportional push of the left cheek mass, and 20 mm smooths of
  the creases: folds 0 there, whole-mesh folds 294 → 245, ripple
  4 mm 47.5 → 23.5°, 8 mm 52.1 → 32.6°, front right-lower 11.5 → 5.8.
  Renders `A9-sideL`, `A9-sideR`: the crease is a soft dimple now; the
  cheek still reads fuller than the jaw below it. (a: smoothing only
  softens a lump; nothing reshapes a mass to a target profile across a
  band)
- **Ear anatomy, q7 (11:20 AM AEDT, accepted close):** one reference
  subject (subject-a side photo, a right ear, public domain). Both ears are
  the grid-filled plates on their seam rings, so anatomy went on with
  existing tools only: `layer_along` ridges on points read with `probe`
  (helix 3 mm, antihelix 2.5 mm, tragus 3 mm; 2 mm wide, 2.5 mm shoulder),
  a 4 mm proportional push for the concha, then `select_smooth` taubin
  (scale 5 mm, fade 4 mm) on the ear part. Renders `e1-sheet`, `e2-sheet`
  show helix, antihelix, concha and tragus on both sides.
  - Flare: ear plates stuck out 8 mm past the outline at the top. A
    `select_rotate` about the front-back axis on the top 35 mm (pivot at
    the lobe, proportional 14 mm), -11° on ear-l and net 5° on ear-r:
    ear-l 7.9 → 5.8 mm, ear-r 7.3 → -5.6 (worst moved to the lower edge),
    front p95 4.6, max 15.2, side 2.1/2.7. Seam rings and open loops (3)
    untouched, gate ripple 5.6/23.5°.
  - Ear folds (`junk_report`, skip intended): ear-l 75 → 49, ear-r 84 → 50,
    all in the coarse wall between the ring and the plate; not cleared. (a:
    no tool rebuilds that wall as even quads between a ring and a plate)
  - No lobe shape beyond the plate's taper, and no front-back thinning of
    the helix. The `layer_along` points need the surface x, so each point
    came from a `probe` call. (b: a `layer_along` with a view direction
    instead of world points would avoid the probe step)
- **Neck column, q7 (11:30 AM AEDT, accepted close):** the neck was 4 coarse
  loops (20-45 mm quads) with spikes and a ledge at the nape, so smoothing
  alone could not round it. `select_subdivide` on the neck faces fully
  inside two boxes (the seam-ring faces stay unsplit, so the 62-vertex ring
  is untouched; `seam_check` still lists only the open-ring note), then
  `select_smooth` relax (4 repeats, fade 10 mm), taubin (30 mm, fade 12 mm)
  and a front-throat `select_smooth` `mode: band` (6 to 30 mm). The side view reads
  as a rounded column and the ledge is gone (`n4-sheet`, `n6-sheet`).
  Gates unchanged: ripple 4 mm 5.6/23.5°, outline front 4.6/15.2, side
  2.1/2.7. Left: soft vertical creases in the front throat, 346 slivers from
  the subdivide in the neck region, folds under the jaw, no
  sternocleidomastoid. (a: no tool re-meshes a coarse tube evenly between a
  protected ring and a free end)
- **Nostril dome, q7 (rejected, reverted to hd2-q7-neck):** each nostril is a
  pocket whose floor is one 14-gon. Two `select_inset` (`region: true`) steps with the
  inner ring moved 0.8 then 2 mm along the floor normal made a dome, and the
  new vertices joined the nostril part with `part_add_verts`. The dome sits
  inside a 9 mm hole, so the renders show nothing, and folds in a 9 mm sphere
  went 10 → 21/18 (17/17 after a local relax). Dropped as hidden detail with
  a net fold loss. A dome would need the pocket walls remeshed first.
- **Gaps from the ear, neck and nostril stages:**
  - Ear-wall folds (ear-l 49, ear-r 50) sit in the coarse wall between the
    seam ring and the plate. (a: no tool rebuilds that wall as even quads
    between a ring and a plate; next try `region_remesh` with the ring
    protected)
  - `layer_along` takes world points, so each point needed a `probe` call.
    (b: a view-direction form, points in view offsets, would skip that)
  - `select_smooth` takes `scale` or `factor` with `repeat`, never both, and
    the error only says so after the batch is rejected. (c)
- **Lip volume and ear walls, q8 (11:50 AM AEDT, accepted close):**
  - Lips (hd2-q8-lips): two `layer_along` strips (upper 2 mm, 8 mm wide;
    lower 2.5 mm, 10 mm wide, shoulder 4 mm, points from `probe`), then
    taubin 6 mm over a box on the mouth (fade 4 mm). The strips alone gave
    4 and 5 folds at the corners; the taubin took them back to 0 left /
    1 right. Front view now shows an upper and a lower lip with a roll. The
    lower strip put the lower lip 5.6 mm forward of the side outline (it was
    2.5); two proportional moves back (2.8 mm, then 1.5 mm) left 3.8 mm, and
    a harder push moved the silhouette 6.9 mm low instead. Side p95 2.1, max
    3.8 (was 2.7): over the gate on one span, left there. (a: no tool sets a
    lip's forward position against the profile; the lower lip is lumpy in the
    34° render)
  - Right mouth corner fold (108°) not fixed. Its quad is one of a fan of
    sub-millimetre faces at the slit tip (0.4 mm apart). Moving the tip
    vertex 0.4 mm in any axis keeps 1 fold; `region_remesh` on a 3.5 mm
    sphere gave 2 folds (160°), undone. No loop re-route tool was built.
    (b: re-route the loops round the corner; a slit tip needs its own
    fan-free topology)
  - Ear walls (hd2-q8-earwall): `region_remesh` on each ear part (the seam
    ring is its border, held): ear-l 800 → 1196 faces, slivers 59 → 17,
    ear-r 24; folds unchanged (48 / 52). They lie in the underside
    (x -72 to -80 at z -21), under the plate, and not on the visible surface.
    The new vertices join the part with `part_add_verts` over a box. Seams
    intact. Front max went 15.2 → 10.4 mm (the slot above the left ear),
    p95 4.8.
  - Lid-margin jag unchanged: left 51/54°, right 29/30°.
- **Lower-lip profile, mouth corner, round join (12:15 PM AEDT, not landed):**
  - `conform_warp` on head-s with `spans: [lower-lip]`, three tries
    (pull 0.02, tolerance 0.5 mm; pull 0.05 with detail_pull 2 and a 8 mm
    detail reach; default tolerance said "already within tolerance" because
    `tolerance` is in world units, so 0.0005 is 0.5 mm). Every kept round
    made the span worse (3.8 → 4.8 → 6.0 mm) while the round score said
    "no longer improving"; all undone, side stays 2.1 / 3.8. The span's worst
    sample sits at the slit, where the silhouette is the lip contact line,
    so a whole-volume pull on it moves the neighbouring vertices instead.
    (d: a kept round raised the span's own max; the round is accepted on the
    sum of p95s, which did not move)
  - `select_weld` (new: merge by distance among the selected vertices only,
    3 tests, skill entry) merged the 9 sub-millimetre vertices at the right
    mouth corner into 2 and the fold went 108° → 128°, so it was undone. The
    fold is the slit tip itself: the upper and lower lip faces meet in a
    wedge with nothing round between them. A fix needs a rounded commissure
    built as new topology (a loop re-routed round the corner), and the
    re-route tool was not built. (b)
  - Round join for `rim_rings`: tried averaging the outward directions along
    the rim (four passes, two neighbours either side) behind a `round` flag,
    with a pointed-hole test on the almond sheet. 12 reversed edges stayed at
    each tip with and without the averaging: the almond's tip is three
    collinear rim vertices 1.25 mm apart, and the old rim, ring 1 and ring 2
    land within 0.4 mm of each other there, so the quads between them invert.
    Reverted, not committed. Next try: fan extra vertices into the tip
    (split the rim edges there) before offsetting, or offset the rim as a
    polygon with a mitre limit. (a)
- **Face status, end of this pass (hd2-q8-earwall.json):**
  - Done: eyes cut to size, lids with thickness, inner corners blended,
    lid-margin and rim gates; ears with helix, antihelix, concha and tragus
    and a flare of about 20°, ear walls remeshed (seams intact); neck as a
    rounded column on the open 62-vertex seam ring; lips with volume;
    outline against the subject photos front p95 4.8 / max 10.4 mm, side
    2.1 / 3.8 mm.
  - Gates: eye folds 0 / 0, mouth-corner folds 0 / 1, chin 0, open loops 3,
    ripple 4 mm 6.4 / 23.5°, 8 mm 8.7 / 32.1°, lid-margin jag left 51 / 54°,
    right 29 / 30°.
  - Known gaps: right mouth corner fold (slit tip wedge); lower lip 3.8 mm
    over the side outline and lumpy at 34°; lid-margin jag at the left outer
    corner; folds on the hidden underside of both ear plates (48 / 52); neck
    front throat creases, slivers and jaw-underside folds; nostrils are
    holes with no dome (rejected); no sternocleidomastoid, no ear lobe
    shape; no loop re-route tool; `rim_rings` still refuses pointed rims.
    Renders: `hd/v1/face-final-sheet.png` (face, front, side, 3/4).
- **Body pass start, torso rings (body/b1-torso-rings.json):**
  - References are in `/workspace/ge-live/refs/marine/README.md`. They are
    PFC Melendez (front and 3/4, 2005), the M16A4 with ACOG from two other
    Marines, and Muybridge plate 557 (front and side at the same moment) for
    proportions. No public-domain front and side pair of a fit man in his
    twenties was found.
  - Scale: the head is 247 mm chin to crown, so 1.78 m is 7.2 heads.
  - Block-out so far: three rings extruded down from the open neck seam ring
    and scaled to the trapezius and shoulder widths. The torso is not
    finished and is on hold while the workflow is decided (ring block-out
    or sculpt then retopology).
  - Gap: vertices from an extrude don't join the source vertex's part. The
    neck ring is in `head`, but faces extruded from it count as `root`, so
    every new body faces needs a manual `add_part`. A `part` option on
    `select_extrude` (as `select_fill` has) would
    fix it. (a)
  - Gap: `select_separate` duplicates the selected faces and deletes the
    originals, so separating faces next to a seam ring makes new ring
    vertices and breaks the shared seam. To make a part on a seam, use
    `add_part` on the vertices (ring included), then `seam_remove` and
    `seam_add` with the new side. A part-assign command that moves faces
    into a part without splitting vertices is missing. (a)
  - Gap: no lattice or cage deform. Shaping a torso is one
    extrude-scale-move call per ring at hand-worked widths, which is slow
    and gives a neck-shaped oval cross-section everywhere. A cage with a
    few handles, or a profile sweep through target sections, is what an
    expert would reach for. (b)
- **Sculpt pass 1 on hd2 (sculpt/s0 to s2, 5 Dec):**
  - `voxel_remesh` of head, ears and nostrils at 1.5 mm: 119,981 vertices,
    3 loops capped, 44 non-manifold edges, 2.8 s through MCP.
  - Gap: surface nets doesn't fix thin walls, and ears or flaps narrower
    than a cell come out holed or fused. 44 non-manifold edges are left
    where the ear walls are thinner than 1.5 mm. (a)
  - Gap: `voxel_remesh` reports `mean_gap` and `max_gap` of about 1e-16,
    which can't be right after a 1.5 mm remesh; the gap is measured
    against the wrong surface. (a)
  - Gap: the remesh keeps the old mesh's wide banding (cranium bands
    about 8 mm apart, vertical streaks under the eyes). Taubin at 12 mm
    took out the cranium bands; the face streaks survive a 5 mm pass. (b)
  - Gap: `clay_strips` leaves a hard step along both sides of a stroke
    (the square tip's edge), and `clay` leaves a facet edge where its
    plane meets a convex surface. Both need a smoothing stroke after.
    A softer cross-falloff for strips and autosmooth on clay would fix it. (b)
  - Gap: `reference_compare` landmarks need `marks` (mesh points per
    landmark). There is no way to find them on a fresh remesh but probing
    by hand, so before/after compares are outline-only. (a)
  - Gap: the capped eye holes sculpt as flat lids over the eyeballs. The
    socket and lids must be sculpted or the eyes masked before strokes. (b)
  - Gap: `refine` rebuilds a whole-mesh edge map each round: about 1 s
    for a stroke on 192k vertices. It also only reaches faces within
    reach of the path, so a projected stroke drawn off the surface misses. (b)
  - Gap: the sculpt index is rebuilt for every stroke (about 0.2 s at
    192k vertices); keeping it across strokes needs a mesh change counter. (b)
  - Fixed: the headless server drew the lit scene every frame with no
    client, holding about 3.5 cores. It now rests between MCP requests
    (5 s after each) and idles under 1%.

## Sculpt pass 2 on hd2: primitive blockout (b0 to b3)

- **Fixed:**
  - `landmark_marks` missed every outline landmark, because the rays
    graze the silhouette. They now snap to the nearest vertex in the view
    plane, within 12 mm.
  - The brush index was rebuilt for every stroke. It is now kept while the
    mesh is unchanged.
  - Taubin brush steps at λ = 1 grew lumps under dense dabs. They are now
    capped at 0.5.
  - Smooth strength above 1 now means that many passes per dab.
- **Open:**
  - conform_warp's ripple gate rejects warps right after a smooth unless
    `ripple_tolerance` is given.
  - Clay and crease leave hard lines in the curvature view (nasolabial,
    nose sides) that several smooth strokes only soften.
  - A neck shelf at the back survives smooth strokes.
  - Outline drifts as features are sculpted: side p95 went 1.46 at b0 to
    3.12 mm at b3. Re-warp gently, or pin features, before retopology.
  - Stage files: `/workspace/ge-live/sculpt/b0..b3.json`.
- **Pass 3 (b4, soft tissue):**
  - Side outline is now 1.67 / 2.08 mm, under the 2.1 / 3.8 baseline.
  - Front outline is 8.12 / 10.62 mm until ears are attached.
  - Open:
    - Sculpting ears with brushes on a disc: rim strokes tear and the
      concha cuts through.
    - No command imports parts from another document, so the q8 ears
      can't be reused directly.
    - Clay at the jaw silhouette makes a lump instead of widening it.
- **Pass 4 (b5, layered realism):**
  - New tools:
    - `import_parts`.
    - Brushes stay on their side of a thin part and skip grazing dabs. A
      test stroke on a thin rim used to move the far face 36 mm; it now
      leaves it untouched.
    - Per-feature crop sheets: a box script, not yet a command.
  - Missing:
    - **A way to add photo landmarks.** They live only in the region
      (21 front, 18 side) and are set outside the tools. The 40 to 60 point
      set needs a `region_landmarks` command (name to pixel) or a detector.
    - **A per-feature compare command.** It would crop named boxes from
      the mesh render and the photo, and score each pair (edge IoU or mean
      distance between edges).
    - **A region-scoped proportional warp.** `conform_warp` scopes only by
      part, so widening the lower face alone needs a `selection` scope or
      a falloff box. The large-radius grab moved the jaw silhouette only
      a little.
    - **Layered sculpt.** There are no skull, muscle and fat layers to
      toggle or compare, so stages are kept only as saved files.
    - **A cupid's bow and lip-line tool.** Lips need a profile curve
      (`select_loop_profile` along the vermilion border).
- **Pass 5 (b6, layered rebuild):**
  - New tools:
    - `add_landmarks`: 63 landmarks (36 front, 27 side).
    - `conform_warp` `scope` (sphere or box, smoothstep falloff).
    - `feature_compare` with an edge gap and a recess-mask shape term.
    - Long commands run as jobs (`timeout_s`, `job_status`).
  - Weak spots in `feature_compare` (dose-response on b5a):
    - A 3 mm sideways nose shift lowered the score both ways (37.9 to
      36.1 and 28.5); the masks catch nasolabial and eye-corner shading
      too.
    - A mouth moved 4 mm down raised it only 1.4%; lips 1.4 times taller
      raised it 10%.
    - Next: per-feature masks limited to the feature (fissure, lip line,
      nostrils) or semantic mesh landmarks found by geometry.
  - Missing or rough:
    - `voxel_remesh` drops part membership.
    - The image reader caches by path, so a re-render to the same file
      looks unchanged.
    - A view's `ignore` list replaces the region's stored ignore box
      instead of adding to it.
    - The smooth brush skips grazing dabs at the crown, so a crest along
      the top needs a box laplacian. The box edge leaves a step unless the
      box is wide.
    - A voxel-union fold (a skull overhanging the neck cylinder) doesn't
      smooth out: it needs a remesh to weld, then clay and laplacian.
    - Save a numbered stage every few edits with the doc command
      `{"command":"save","path":"/workspace/ge-live/sculpt/b6e.json"}`
      (stages b6e to b6i). A restart then loses little.
    - The crown regrows after a whole-head `conform_warp`. The side
      photo's crown (hair) outline pulls a spike back up. Smoothing it off
      again raised the side outline from 0.83/1.25 to 3.96/4.58 mm. Next:
      an ignore box over the side photo's hair, or a crown ignore on the
      warp, so outline and form agree.
    - Front-projected crease or pitched clay under about 3 mm on a 2 mm
      mesh leaves ragged or pitted strips (lip line, nostrils). Nostrils
      aren't cut yet. Next: local subdivision before small creases.
    - `landmark_marks` casts marks from the photo, so the landmark gaps
      start near 0. They only measure drift from later edits.
    - Temples can't score: the photo's dark mask there is hair and
      shading, and a filled temple has no recess (IoU 0 by design).

- **Ear benchmark (ear1, from 3:02 PM AEDT):** one subject-a ear growing out
  of a head patch, built as a thin flap joined only along its root.
  - **Why the earlier ears were blobs:** each one capped an oval plate onto a
    full ring cut round the ear root (`outline_patch` or a scaled cap on a
    ringed opening). The whole ear perimeter was fused to the head, so there
    could never be a free rim or daylight behind it. `outline_patch` is built
    to put a dome onto an existing surface; on a free sheet it removed 173
    faces and its new faces did not appear (undone). Fix in the method: build
    the ear as its own sheet, then bridge only a root loop cut from its back
    (concha back and front root) to a matching hole in the head patch.
  - Added: `render_view` `light_dir` and `wire` (ad1e2980); `loop_to_outline`
    (d60d040d); `add_primitive` straight into the open doc and
    `loop_to_outline` `relax` (this commit).
  - Gaps still open: no "fill an outline with rings" for a free sheet;
    `select_inset` with `region: true` refuses a second inset on a fitted grid ("normals
    cancel"); uniform Laplacian bunches rings at a pole; `select_smooth`
    `repeat` is capped at 100; `select_rotate` has no "origin" pivot.
  - **Tool justifications (artist route, why it fails us, kind):**
    - `render_view` `light_dir` + `wire`: an artist rotates the studio light
      and turns on the wireframe overlay in the viewport; we had neither, so
      topology and photo-matched lighting could not be judged. Blender-
      equivalent (viewport overlay, studio light rotation).
    - `loop_to_outline` (+ `relax`): an artist snaps a loop to a grease-pencil
      stroke (LoopTools GStretch) or drags vertices one by one over a
      reference image; for us that was ~50 calls and folds at concave
      spots. Agent-native: one measured edit against the reference, with the
      LoopTools Relax step built in.
    - `add_primitive`: Shift+A in Edit Mode adds a primitive into the current
      mesh; we needed a doc, a save and `import_parts`. Blender-equivalent.
    - `select_solidify`: the Solidify modifier, applied. `inflate_part`
      (the old `thicken_part` name is gone) only inflates a closed part along
      its normals by amount × radius (a no-op on the ear sheet). All three
      stay: solidify for a sheet, shrink/fatten for a selection in world
      units, inflate_part for a named part with a relative amount.
  - **Resolution versus tool (ear1):** helix roll at ~4 mm edges read as a
    soft broad ridge and the crus end folded; after one `select_subdivide`
    (~2 mm) the same stroke gave a crisp rolled rim: resolution was the cause.
    Antihelix Y at 2 mm read but lumpy; at 1 mm it was crisper but
    `layer_along`'s flat top and hard shoulder left ledges and a washboard in
    the scapha, fixed by a 3 mm Taubin pass: past 2 mm the stroke profile,
    not resolution, limits it (an artist uses clay strips then smooth: we
    did the same). A local subdivide leaves a small step at its border.
  - Still weak: the front root seam where the ear's front rim meets the
    cheek reads as a hard vertical step (needs a blended crease along the
    join); `layer_along` path points need the front-surface x, so each
    stroke needs a probe batch first.
  - **Ear join gaps (round 2):** `select by loop` stops at poles, or runs past a
    bridge into the skin when `max_turn` is raised, so isolating a bridge loop
    needed edge ids from a saved doc and `select by ids`. `selection_load` of a
    saved edge loop returned an empty selection after the loop was bridged.
    `select_smooth_curve` refuses two loops in one selection. Bridge loops
    after unequal `loop_bridge` zigzag (jag up to 186°) until
    `select_smooth_curve` ×25; taubin afterwards re-roughens them, so curve
    smoothing goes last. No tool added this round: all edits were existing
    tools combined as an artist would.
  - **Ear round 3:** `selection_load` is not a bug: it restores only the
    component of the current `select_mode` (a loop saved in edge mode loads
    empty in face mode, silently). Worth a warning in the reply, not a fix.
    Re-bridging with matched loop counts (68/68, `resampled` 0) left the 40
    border poles unchanged: they belong to the hole boundaries' own sides
    (25 valence-6 on the skin hole from the irregular skin grid, 15 on the ear
    side), so the fix is a cleaner hole in the skin, not a different bridge.
    No tool changed: `select_smooth_curve` on one loop at a time is two calls
    and was not worth a change.
  - **Ear pole fix (round 4):** artist route: Grid Fill / LoopTools Bridge between
    two regular rings, with the irregular skin staircase one ring away from
    the seam. Done with existing tools only (`select_extrude` of the hole
    loop + `select_scale` for a regular inner ring on each side, `select_tris_to_quads`
    on the ear-side tri fan, `loop_bridge` equal counts), no tool added.
    Findings: (1) `pole_report` lists at most 40 poles but reports the true
    totals in `poles_on_border` / `poles_in_reach`: earlier "40 poles" in this
    log was the list cap, the true border counts were 68-83. A `truncated`
    flag on the list would stop that misreading. (2) The ear-side seam loop had
    valence 6 everywhere because of leftover triangles from the first bridge.
    (3) `select_extrude` on an edge loop needs a direction even for a
    zero-length in-place extrude (a 0.2 mm nudge works).
  - **Collateral damage on the ear doc (round 5): edits leaked into the skin
    behind the ear.** Measured against ear1-08: the skin moved up to 3.2 mm at
    stages 09 and 11 and 4.0 mm at stage 22, with edge stretch 0.30 to 3.04.
    Diagnosis per edit is in `ear/RESULT.md` (a: tool leak, b: too little local
    geometry, c: wrong area picked). Root cause is structural: nothing in the
    kernel said where an edit was allowed, so proportional falloff, taubin
    and box selects reached skin that was never meant to change. A post-hoc
    "did anything else move" evaluator would only report it; the kernel has to
    prevent it.
  - **Ledger: vertex groups + kernel lock (`group`, `within`).**
    *Artist route:* Blender vertex groups (named, overlapping, weight 0..1),
    Hide (H) and Mask (M) in sculpt mode, face sets; edit with the rest hidden
    or masked. *Why it fails us:* our mask is one per-vertex scalar, parts are
    nested and exclusive, selections are not saved with the doc, and nothing
    stops a brush, smoother or remesh from touching what a prior step must not
    change. *Equivalent:* Blender vertex groups + mask + hide, enforced.
    *Design:* one `group` command (set, add, subtract, intersect, grow, shrink,
    soften, cleanup, info, list, rename, delete, lock, unlock, of, stitch,
    mirror, live_mirror, apply) instead of a `region` argument on every tool;
    a kernel wrapper around every command snapshots the mesh and, when a
    lock is active (`group op:lock`) or the command carries `within`, puts
    every weight-0 vertex back bit-identical, scales moves by weight, and
    refuses (rolling the whole command back) any command that deletes a locked
    vertex or adds, removes or rewires a face of only locked vertices. This
    covers every present and future mutating command, including remesh and
    subdivide, by construction. Groups are ad hoc, task-named, overlapping,
    saved with the doc, and rendered by `render_view groups`. `info` reports
    size, bbox, border length and jaggedness, face aspect (p50/p95),
    quad-corner skew from 90° (p50/p95/max), and interior inside-offset
    from a smooth quadratic fit of the border plus a near 1-ring of
    neighbouring surface (p95/max; outliers off the border plane are
    dropped). `surface_quality` accepts `group` as a scope and, when a
    group is named, echoes those same figures. Overlaps, and connected
    components with per-island vertex and face count, centroid and distance
    from the main piece; islands are flagged, not refused (`cleanup` drops
    small ones). The key is `within`, not `region`, because `region` already
    means a reference crop. Overlaps: `selection_save` (session only, no
    weights) and `mask` (one scalar) are kept; groups are the persistent,
    named, enforced form. No existing tool is renamed or merged.
  - **Ledger: `select_smooth tangential:true`, `group stitch`.** *Artist route:*
    Blender's Smooth with "relax" / Laplacian Smooth with volume preserved, or
    the Relax brush, which evens spacing without shrinking the shape.
    *Why:* laplacian and taubin move vertices along the normal as well, so a
    relax on the skin strip behind the ear would flatten the mastoid crease.
    *Equivalent:* Relax. `group stitch` is that relax run over only the group's
    border strip (grown rings minus shrunk rings): the "edit inside, then
    re-stitch the border" step for connected features. Open-border vertices
    stay fixed.
  - **Ledger: `select by hidden_by`.** *Artist route:* delete the skin the new
    part sits inside (select by Select Through + lasso, or Boolean difference),
    then bridge at a clean root. *Why:* our lasso takes only visible faces
    and a Boolean is heavier than needed. *Equivalent:* Select faces inside a
    mesh (ray parity) with an optional reach for faces covered along the
    normal. For separate parts: place the part, `select by hidden_by`, delete,
    join at the root.
  - **Ledger: mirror modes.** *Existing:* `symmetrize` (mirror one half over
    the other, one shot), `mirror` (copy and weld), `select by mirror`, and a
    `mirror` axis on brush strokes. Together they cover only a one-shot
    "apply"; nothing keeps two sides exact while editing and nothing refuses a
    half-applied symmetric edit. *Live mirror* (Blender Mirror modifier): one
    half is authored, the other is locked while a command runs and rebuilt by
    `symmetrize` after any command that edited geometry, so it is read-only and
    exact; `apply` makes both halves ordinary. *Symmetric editing* (Blender
    X-mirror editing): a group flagged `mirror` stands for both sides; a
    position edit on one side is copied exactly to the partner, and the whole
    edit is refused, nothing applied, with the vertices listed, when a moved
    vertex has no partner, a partner is locked, or both sides moved
    differently; topology edits through a mirrored group are refused.
    Summary reports mirror pairs with the pair-match max and p95.

  - **Live finding (ear1-23 density pass):** with a group lock, `region_remesh`
    (and any command that adds faces from new vertices) was refused:
    "would add a face of only locked vertices". New verts were missing from
    the weight map, so they defaulted to 0 (locked). Fix: vertices created
    by the command are part of the edit (weight 1 for enforcement) and are
    added to the active / `within` groups at weight 1 after the command.
    Pre-existing weight-0 verts stay bit-identical; a new face made only of
    already-locked verts is still refused.

  - **Live finding (ear1-24 mastoid restore):** `select_shrinkwrap` nearest-point
    onto an imported ear1-08 `skin` target, mastoid locked, moved all 792 verts
    but tore a hole at the ear root: verts in the auriculocephalic concavity
    snapped to the target's ear-hole rim. A later along-normal wrap of the
    flush set (3-ring sulcus excluded) avoided far hits (max move 5.4 mm) but
    still flipped 10 faces where unmoved strip verts met neighbours that moved
    about 4 mm. The tool needs a max-distance and/or a normal-cone limit so a
    hit on a far or back-facing facet is refused and the vertex stays.
    `select_push_toward` with `target: {part}` and a `distance` cap is the
    workaround today. Also: `select_delete` refuses isolated leftover verts
    after an `import_parts` (no faces selected); three such verts remained
    from the 08 skin import.

## Character asset: clothing layers, rig, clips and paint

From the soldier build (Iraq-era US infantry: ACU, IOTV, ACH, M4; six
layers, 20 bones, five clips, a 1024² texture). The full session log is
kept beside the asset under `genos-debug/soldier/`, not in the repository.

- **Level:** working end to end. A layered, rigged, animated and painted
  character can be built, checked and shown in the editor with the tools.
- **Gate:** `layer_check {poses: clips, summary: true}` with no failing
  pair, or only pairs with zero surface crossings (see below); each clip
  key drawn with `render_view {clip, time}`; the asset opens in the mesh
  viewer with its texture, slots and clips (`editor_viewer`).
- **Metrics:** rest penetrating vertices per pair, worst clip frame count
  and depth, support-hand error to the handguard, foot slip per stance,
  UV stretch p95 and texel density ratio.
- **Fixed (were gaps in that session):**
  - Clips, part colours, texture and named selections are saved; `save`
    names every `Mesh` field, so a new one cannot go unsaved. (d)
  - `layer_check` judges every clip key, can judge only clips, and has a
    one-line-per-failing-pair summary; reach 0 is refused. (a, d)
  - `render_view {clip, time}` draws a pose; posing was an offline script
    with its own skinning. (b)
  - `import_document` brings a weapon in on a bone; it was file surgery. (b)
  - `transfer_weights`, selection `set_weights`, `set_bone_parent`,
    `remove_slot`. (b)
  - `select_scale {axes}`, `select_taper`, `select_mirror` (winding
    fixed), selection `flip_faces`: a diagonal limb taper took about 80
    commands. (a)
  - Loop-cut vertices join the parts of the edge they split; a magazine
    bend moved only its end cap. (d)
  - `push_inside` refuses a pair where one part nests in the other. (a)
  - Reply size: id lists over 64 come as ranges, `checkpoint` replies with
    one checkpoint, `islands {summary}`, `quiet: true` per batched command.
    Replies were the biggest context cost of the session. (a)
  - Placed documents draw part colours and the texture and survive the
    editor rebuilding the world; the mesh viewer shows texture, slots and
    clips and an agent drives it with `editor_viewer`. (b, d)
  - Scene edit and camera tools declare vectors as numbers. (d)
  - The kernel and checks build at opt-level 2 in dev: a debug kernel test
    run took over ten minutes.
- **Known gaps:**
  - `layer_check`'s reach rule flags a hand above another limb's sleeve and
    armpit sleeve vertices against the vest rim (walk@0.825, 5 vertices at
    18–20 mm) with zero surface crossings. It needs a crossing count, or a
    rule that exempts inner vertices outside the outer part's opening. (a)
  - Thin layers 1–2 cm apart cross under linear blend skinning at the
    shoulders whatever the weights; the session culled the covered skin.
    Dual-quaternion skinning or corrective shapes are missing. (b)
  - No root motion in clips: a root translation is faked with a far pivot
    rotation cancelled in the pelvis. A translation channel per key. (b)
  - No IK in the kernel: two-bone arm and leg IK ran in a script. (b)
  - No way to see what the editor's scene `camera` and `screenshot` show
    after the orbit camera moves; a screenshot on a Retina display was
    over 16 MB. Not reproduced here. (d)
  - Texture painting is offline (a Rust bake through the UVs). A bake
    or paint command on the document is missing. (b)

## Soldier v2 + Assets Browser session retro

From the Iraq-era US Army infantryman build (`assets/meshes/soldier.json` +
`assets/meshes/m4_rifle.json` + `assets/meshes/soldier_albedo.png`; 22,034
triangles, 10 removable slots, 21 bones, 11 game clips, 2048² UCP texture)
plus the editor Assets panel (`Assets` toolbar button / `Ctrl+Shift+A`).

- **Fixed in this session:**
  - Raised Mesh Viewer CPU `TRIANGLE_BUDGET` from `20_000` to `120_000` in
    `crates/editor-dock/src/window/viewer_shade.rs` so high-detail dressed
    characters above 20k triangles are not silently truncated mid-render. (a)
  - Added project-wide Assets browser panel (`crates/assets`,
    `crates/scene-program/src/asset_panel.rs`, `crates/editor-dock`,
    `editor/src/main.rs`) detecting native `genos-mesh-document` `.json`
    assets and opening them directly into the Mesh Viewer (`Open in viewer`
    or second click). (b)
- **Known gaps discovered:**
  - `unwrap_uvs` (LSCM) on closed shells without seams can produce `1e+144`
    UV coordinates (`stretch_mean: null`), causing `pack_uvs` to divide all
    islands down to `0` (`scale ~ 1e-145`). Workaround: run
    `project_uvs {projection: "box", size: 1.0}` before `pack_uvs` on
    multi-part characters without manual seams (produced 10,944/10,944 mapped
    faces, `stretch_p95: 1.49`, `used: 0.70`, `0` mirrored). (d)
  - `set_texture` with the same path after overwriting the PNG on disk does
    not bump document `revision` (even after `set_texture {path: null}` in
    the same batch, because `same_except_selection` compares before/after the
    whole batch), so the Mesh Viewer keeps the stale cached texture.
    Workaround: call `set_texture {path: null}` in one MCP call, then
    `set_texture {path}` in the next. (d)
  - `mesh_commands` refuses calls without a loaded workbench scene even when
    editing native `mesh_doc_*` documents. (a)
  - Parameter naming drift across transform commands: `select_taper` takes
    `axis: [x, y, z]`, `select_mirror` takes `axis: "x"|"y"|"z"` (or
    `normal`), `select_scale` takes `factor` (not `scale`), and
    `select_rotate` takes `degrees` (not `angle`). (a)
  - Mesh Viewer top-bar clip status (`HELD AIM_IDLE 0.00 S`) can touch the
    `MESHES` button on narrower windows when a long clip name is held. (a)
  - MCP `screenshot` captures only the 3D scene framebuffer and omits the
    `genos-ui` dock, Assets panel, and Mesh Viewer overlay. (d)

## Soldier v3 (High-Poly USMC, Marksman ADS, Skinning, and Viewer Performance) Retro

Follow-up review and overhaul of the Iraq-era US Marine (`assets/meshes/soldier.json`,
44,244 vertices, 43,922 faces, 87,844 triangles, 10 removable slots, 21 bones, 11 clips)
and the docked `Assets` + `Selection` Inspector workflow.

- **Honest self-critique (what went wrong on the first pass):**
  1. **Calling 11k vertices / 22k triangles "high detail"**: The initial pass built limbs,
     pouches, helmet, and M4A1 parts from coarse primitives (~12-seg cylinders and 8-vert
     cuboids) and stopped at 22,034 triangles after raising `TRIANGLE_BUDGET` to `120_000`.
     Part count (`137` parts) was mistaken for silhouette and surface resolution, leaving
     visible faceted quads and too few edge loops around shoulders, elbows, wrists, and knees.
     Fix: applied creased Catmull-Clark `subdivide` (`levels: 1`, 1,770 hard-edge creases) to
     reach 87,844 triangles (2× joint edge-loop density while keeping crisp gear bevels).
  2. **Joint pinching, seam tearing, and clothing clipping during animation**:
     - The first pass ran independent weights on body and clothing layers and never gated on
       `layer_check {poses: clips}` or `check` skin/pose failures (`952` `far_dominated`
       vertices, `16.40x` armpit edge stretch, `11.09x` inner-thigh cross-leg tearing, and
       17 failing `layer_check` pairs including 158 body-through-blouse and 60
       body-through-trousers vertices).
     - Linear blend skinning (LBS) collapsed wrists and elbows when the IK solver placed ~95°
       of axial twist at a single elbow/wrist joint.
     - Fix: added rest-pose clearance (`select_shrink_fatten` + `push_inside`), computed
       side-locked smooth anatomical weights with 8-pass mesh-edge Laplacian weight diffusion,
       transferred body weights in lockstep onto all soft clothing layers (`blouse`, `trousers`,
       `gloves`, `boots`, `kneepads`), and distributed arm axial roll across `upper_arm`,
       `forearm`, and `hand`.
  3. **Weapon hold and aiming biomechanics**:
     - Initial clips guessed Euler angles by eye with `weapon.position` offset 5.9 cm from
       `pistol_grip` and left `hand_r` / `hand_l` unrotated, detaching both hands from the gun.
     - The first IK pass kept the stock too low and outward (`eye2ACOG = 154 mm`, left elbow
       bent at 111°), so the Marine held the rifle crosswise instead of aiming down sights.
     - Fix: added `move_bone` to center `weapon` on `pistol_grip`, then solved world-stabilized
       Marksman ADS (`aim_idle`, `fire`, `crouch_idle`, `crouch_walk`) with arms extended
       forward (`elbL = 157°–165°`), stock seated high-inboard on the shoulder pocket,
       hands locked on pistol grip and vertical foregrip (`0.0 mm` keyframe error), and
       right eye aligned down the ACOG sightline (`8.5–12.5 mm`).
- **Fixed in this session:**
  - Added `move_bone` (`crates/meshkernel/src/skin.rs`, `document.rs`, `tests/clips.rs`,
    `crates/debug/src/commands.rs`, `skills/mesh-editing/TOOLS.md`) so a bone's rest pivot
    and tail can be adjusted without rebuilding skin weights. (b)
  - Docked `Assets` panel (`Leaf::Assets`) beside `Viewport` and `Selection` Inspector,
    replacing the floating popup, with asset metadata and `Open in viewer` in `Selection`. (b)
- **New engine and tooling gaps discovered:**
  - **Mesh Viewer CPU rasterizer bottleneck (`viewer_shade.rs`)**: While the main 3D editor
    viewport runs on Vulkan GPU, the Mesh Viewer skins every vertex and software-rasterizes
    triangles on a single CPU thread into UI `Paint::Rect` runs. Even in `--release`, animating
    an 88k-triangle character drops viewer FPS heavily; in `debug` builds it freezes long
    enough to trigger Wayland/Hyprland "Application not responding" dialogs. Needs GPU mesh
    rendering (or threaded skinning + texture upload instead of CPU `Paint::Rect` runs). (c)
  - **Synchronous `transfer_weights` and `save` on the UI thread**: `transfer_weights` in
    `crates/meshkernel/src/skin.rs` runs brute-force O(N × M) closest-point search on the main
    thread (blocking Wayland for >15 s at 44k verts), and `save` writes the full multi-entry
    `.history.json` synchronously on the UI thread (~132 MB after subdivision). Both need a
    spatial index (BVH/KD-tree) and background/async execution. (c)
  - **Missing kernel weight-smoothing and built-in two-bone IK commands**: Eliminating armpit
    and crotch stretch required an external Laplacian weight-diffusion pass and
    two-bone IK solver. Adding `smooth_weights {iterations, factor}` and a clip IK helper to
    `meshkernel` would make high-detail character rigging self-contained. (b)

## Soldier bare-body audit (stripped-slots review and structural guards)

Inspecting `assets/meshes/soldier.json` in the GPU Mesh Viewer with all 9 gear slots hidden
exposed severe bare-body anatomy and topology defects hidden underneath the uniform:

- **What was broken on the bare body:**
  - **27 disconnected islands (`part_seams: 0`)**: arms, deltoid caps, legs, torso, head, ears,
    hair, eyeballs, irises, palms, and 10 individual finger cylinders were separate overlapping
    primitives jammed together instead of one continuous skin shell.
  - **Featureless primitives everywhere**: smooth vertical-grid cylinder torso with zero
    clavicles, pectorals, ribcage, abs, iliac crest, scapulae, or spine; narrow pinhead on a
    cylinder neck; flat extruded L-slab feet with a horizontal sole crease and no heel/arch/toes;
    disconnected cylinder-peg hands.
  - **Destroyed wrists and hands**: `junk_report` on the bare body flagged `536` folded edges
    (worst `178.1°` at the hands), `1,282` slivers (`6.6%`), and `127` backfacing pixels per
    hand after `push_inside` / `select_shrink_fatten` and Catmull-Clark `subdivide` crumpled the
    low-poly wrist and finger primitives.
  - **Zero references or regions**: `subject: None`, `references: []`, `regions: []`; the whole
    body was rushed in ~14 minutes (`00:11` to `00:25`) and declared `body_done` before burying
    every flaw under 9 clothing and armor slots.
- **Root causes fixed structurally:**
  1. **Added `evaluate {body, separate}` bare-body integrity gate** (`crates/meshkernel`,
     `crates/debug/src/commands.rs`): fails automatically when bare skin has more than `1`
     connected island, any degenerate faces, any folded edges over `100°`, or more than `2%`
     slivers, and reports `references`, `regions`, and `part_seams` counts.
  2. **Added `render_view {part, hide_slots}`** (`crates/meshkernel`,
     `crates/debug/src/commands.rs`): lets agents render bare-body clay and wireframe close-ups
     without deleting or mutating clothing slots.
  3. **Added full-body authoring guide and hard stage gate**
     (`skills/mesh-editing/CHARACTER-BODY.md`, linked from `skills/mesh-editing/SKILL.md` and
     `skills/README.md`, plus bare-body joint-continuity rules in `skills/mesh-critique/SKILL.md`):
     mandates references first, one continuous skin volume (`voxel_remesh union` + sculpt +
     `retopo` or clean bridged loops), concrete anatomical landmarks, shaded + wireframe joint
     close-ups, keeping bare skin intact under removable slots, and re-checking the bare body
     after dressing and subdivision.

## Soldier bare-body rebuild retro (following CHARACTER-BODY.md)

- **Scores (before -> after on `assets/meshes/soldier.json`):**
  - Bare-body `skin_islands`: `27` -> **`1`** (`41,719` faces, `eyeball_l/r`, `iris_l/r`, `hair` in `separate`).
  - Bare-body `folds`: `536` (worst `178.1°`) -> **`0`**.
  - Bare-body `sliver_fraction`: `0.066` (`1,282` slivers) -> **`0.00465`** (`194` slivers).
  - Full-mesh topology: `0` non-manifold edges, `0` boundary loops, `0` degenerate faces, `0` inconsistent winding.
  - UVs: `117,405 / 117,405` mapped (`0` incomplete, `stretch_mean 1.38`, `stretch_p95 1.54`, `2048x2048` albedo).
  - References & regions: `0 / 0` -> **`2` matched refs / `4` regions**.
- **Where skills or tools slowed the session:**
  - **`brush_stroke` `mirror` silently ignores booleans (`crates/meshkernel/src/document/select.rs:1452`):** Passing `"mirror": true` instead of `"mirror": "x"` returned `None` with no error and sculpted only one side. Should reject non-string `mirror` values. (b)
  - **`brush_stroke` `on_surface: true` + small `radius` (`<= 6mm`) stalls >120 s on >50k-face meshes:** Spatial-hash BFS over 5 mm cells when a dab sits off-surface timed out; passing `on_surface: false` and `spacing: 0.5-0.6` cut the same call from >120 s to <1 s. (c)
  - **Whole-body `6.8mm` voxel remesh is too coarse for fingers:** Only ~2 voxels spanned a pinky finger, producing pinched tips and damaged fingers after fold cleanup. Building hands separately at `3.2mm` voxel remesh, mirroring across X, and joining at the wrists with `loop_bridge` yielded symmetric 5-finger hands inside `skin_islands == 1`. (a)
  - **O(N × M) `layer_check` and `transfer_weights`, plus unbounded `.history.json` growth:** Both operations exceeded 120 s on dense meshes, and an 88 MB `.history.json` blocked the Wayland event loop long enough to trigger Hyprland ANR `SIGKILL` (exit 137). Running heavy edits on a private headless Weston worker and syncing saved checkpoints to the visible GPU viewer kept the desktop window responsive. (c)
  - **Vulkan UV V-axis orientation (`v = 0` at top):** Baking with `1.0 - v` flipped the atlas vertically and mapped head/torso/vest onto black background; live GPU `capture` exposed it immediately. (a)
