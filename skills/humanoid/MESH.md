# Humanoid mesh: body authoring and the bare-body gate

Follow this guide when building any human or humanoid character body before adding clothing, armor, props, or a rig.

## 0. Load References Before the First Body Edit

1. Load matched front and side full-body anatomical references (`mesh-references`), record the primary subject with `subject_set`, and register `region_set` crops for:
   - full body (front and side),
   - head and neck (front and side),
   - torso and shoulders (front and 3/4),
   - hands and wrists,
   - feet and ankles.
2. Verify proportion ratios against the references before detailing:
   - Total height: 7.2 to 7.5 head heights for an adult male.
   - Shoulder width: roughly 2.0 to 2.3 head widths (never a narrow pinhead on a barrel torso).
   - Crotch/pelvis bottom near 0.48 to 0.50 of total height; fingertips near mid-thigh; elbows near waist/navel; wrists near hip/greater trochanter.
   - Segment lengths, measured joint to joint along the A-pose limb (not heights, which the A-pose hides): shoulder joint to elbow about 0.31 m and elbow to wrist about 0.26 m at 1.76 m (ANSUR II), so the upper arm is about 1.2 times the forearm. The soldier v2 cage passed every width, depth and height landmark with its elbow loops 5 to 6 cm too high (upper arm 0.25 m, forearm 0.30 m); the S3 skeleton check found it. Place the elbow loops by this length before the rig.

Plan for [motion review](../mesh-critique/GATES.md#soft-bodies-in-motion)
before subdivision. Save the bind views and stable loops for the neck,
armpits, pelvis, joint creases, finger and toe webs, lid margins and lip
returns. Include the hidden sides. Redistribute short, crowded edges
before binding. Preserve the opening and test each side independently.
Revisit these rows on the saved rig before fitting clothes.

## 1. Build One Continuous Skin Volume

A body is **one connected skin shell** from crown to toes. Do not leave separate floating cylinders or ovoids jammed together at the neck, shoulders, hips, wrists, or knuckles.

- **Preferred route (sculpt then retopo):**
  1. Enable `group op: live_mirror` (`axis: x`) so left and right stay symmetric during block-out.
  2. Block primary anatomical volumes (cranium, jaw, neck, ribcage, abdomen, pelvis, clavicle/trapezius bridge, deltoid caps, upper arms, forearms, palms, thumbs, fingers, thighs, calves, heels, insteps, forefeet) so adjacent volumes overlap cleanly at every joint.
  3. Fuse the skin volumes into one manifold clay shell with `voxel_remesh {union: true}` (keep only intentionally separate anatomy such as `eyeball_l/r`, `iris_l/r`, `hair`, and `teeth` out of the union).
  4. Blend all primitive seams with `select_smooth` (`taubin` / `relax`) and broad `clay` strokes, then fit gross silhouettes to the front and side references with `conform_warp`.
  5. Sculpt anatomical landmarks (Section 2), then run `retopo` (or clean quad topology) with joint edge loops circling the shoulders, elbows, wrists, hips, knees, ankles, eyes, and mouth.
- **Template quad route (used for soldier v2, `docs/plans/soldier-v2.md` S1; replay lists in `tools/character/soldier_s1/`):**
  1. Torso: one `lathe` (44 segments, a ring every 3 to 5 cm, radius = half the front width at that height), `select_scale` z by the depth/width ratio (about 0.72), delete the two n-gon caps, `select_fill {grid: true, span: 14}` top and bottom. The 44 ring then gives 24-vertex holes: a 6 × 6 patch on the top grid (neck), on each side wall (arm) and in each half of the bottom grid (leg; leave one column each side of the centre as the crotch).
  2. Neck: the head template's neck ring has 28 vertices (8 cage columns a side), so open an 8 x 6 patch on the torso top grid (28 edges), `add_template {kind: head}` with its neck ring 4 to 5 cm above, and `loop_bridge {segments: 4}`. (Before 2026-12-08 the ring had 24 vertices and the patch was 6 x 6.)
  3. Arm and leg: a 24-segment `lathe` with three rings at the elbow and the knee, rotated onto the joint line; delete its caps; `loop_bridge` to the hole. Foot: grid-fill the ankle ring (`span: 6`), extrude it down in 3 steps, extrude the front wall forward in 5 steps, then scale each foot ring.
  4. Hand: `add_template {kind: hand, side: left, scale: 1.04}` (19 cm), rotate it so +Z is the hand direction and +Y the back of the hand, `loop_bridge` the wrist ring to the forearm end ring (both 24).
  5. Build the +X half only, then `symmetrize {axis: x, keep: "+"}`. Everything above is quads; the body gate passed with 1 island, 0 folds, 0 degenerate faces at about 7,200 faces.
- **`symmetrize` tears the seam when an edit moved a centre-line vertex off the plane.** A thigh `select_scale` with its pivot at the thigh centre pushed crotch vertices to x < 0; the next `symmetrize` dropped 8 faces and left a 24-edge hole, with no error. Scale about a pivot on the plane (x = 0), or keep proportional edits away from it, and run `describe` after each `symmetrize`.
- **A whole-body smooth removes the masses you added.** Proportional moves of 1 to 2 cm (chest, buttocks, calves) were gone after one `taubin` at `scale: 0.06`. Smooth first, then add the masses; give the masses with `select_shrink_fatten` and a `proportional` radius (it moves along the normals, so it does not leave a step), and smooth after that only locally.
- **Measure the proportions, do not trust the silhouette score alone.** Slice the mesh at each landmark height (edge crossings, not a vertex band: rings are 3 to 5 cm apart) and compare the width and the depth with the references and the ANSUR II tables. The soldier's script is `tools/character/body_landmarks.py`.
- **The numbers can pass on a mannequin. Judge by eye against the plates at the same scale.** The soldier cage passed every landmark width and depth while it was a smooth tube figure with thin arms and a head 6 cm behind the plate. Put each render over its plate at the plate's scale (`tools/character/plate_overlay.py`: crown row, sole row and centre column of the plate; `--mirror` when the plate faces the other way) and read the three views (front, side, back). The side view showed what the front hid: the chest, the belly and the head stand ahead of the ankle (the plumb line runs ear, shoulder, hip, ankle), and a cage built round x = z = 0 puts them 3 to 6 cm too far back. Move the upper body forward with a wide `proportional` radius.
- **Shape a lathe limb ring by ring.** A lathe makes its rings in vertex-id order, 24 ids a ring. `tools/character/ring_profile.py --chunk 24` scales each ring in its own frame (side and front factors, plus a push for the deltoid cap) from a profile along the limb. Grouping rings by distance along the axis fails once a joint is bent or a ring was moved.
- **Masses read; lines do not, at cage density.** With faces 2 to 4 cm across, `select_shrink_fatten` with a `proportional` radius gives pectorals, deltoids, glutes, calves, palm pads and the sternocleidomastoid. A crease (the lower pectoral border), and toes, need the S4 multires level: separate toe extrusions made folded faces (adjacent walls back to back), a longitudinal loop cut ran round the whole body through the grid fills, and a local `select_subdivide` left triangles at its border.
- **Direct quad-modeling route:**
  - Extrude limbs continuously out of properly routed shoulder, hip, wrist, and ankle loops, or join clean equal-count boundary rings with `loop_bridge` and record seams with `seam_add`. Never stab an unbridged cylinder into the side of a torso or hand block.

## 2. Required Anatomical Landmarks

Every region must read as human anatomy in grey clay with no texture and no clothing:

- **Head and neck:** Build the head from photographs and measurements as in [HEAD.md](HEAD.md), with the head and ear recipes in [mesh-editing](../mesh-editing/SKILL.md). Neck flows continuously from jaw underside and mastoid into sternocleidomastoid and trapezius; never a thin pipe stabbing into a floating sphere.
- **Ears stand off the head, and are shaped like ears.** Until 2026-12-09 the `base_head` ear was a disc set into the skull (3 degrees off it); the first standing ear was then an oval dish with a closed rim round it, and the user saw both at once. The template ear now follows `ear_outline` (a question mark: broad round top, widest above the middle, narrowing to the lobe, a near-straight front edge) on 12-vertex rings: the attachment is the ear's front edge along its full height and moves in under the flap toward the back; the helix rolls over (three rows, so no face pair turns past 155 degrees) only from the front top over the top and down the back, fading above the lobe; the scapha, the antihelix ridge up the back and over the top, the helix crus, tragus and antitragus as bumps; the concha a deep bowl low and forward behind the tragus. About 6 cm tall, leaning back 11 degrees, the back third 2 cm further off the head than the front. Tests: `base_head_ear_reads_as_an_ear` (height, stand-off, lean, concha depth) and `base_head_ear_is_shaped_like_an_ear` (upper over lower width at least 1.2, concha floor below and in front of the middle, back third standing off more than the front third); the dish ear fails the second at 1.01. A standing ear brings two more things: the groove behind it turns the skin past 100 degrees between faces at cage density (the fold check judges the ear and 1.5 cm round it at 155 degrees), and in the head's UV island it stretched faces 68 times (each ear is its own island, cut round its root, along its free helix rim and down its back into the concha; the head's stretch limit is 1.9). On a built body, swap the ears in place with `tools/character/soldier_s1/ear_swap.py`. Open: a faint band across the back of the head at ear height, in the template's row layout before the ears (back line probe 18.1 degrees, now 16.3), goes with the S4 head pass.
- **Shoulders and torso:** Continuous flow from trapezius to clavicle to deltoid cap to pectoral insertion and latissimus/armpit fold. Include sternum/pectoral planes, ribcage taper to waist, iliac crest, glute separation, scapulae, and spine furrow.
  - **Shoulder landmarks (1.78 m):** acromion (shoulder top) at 1.45 to 1.47 m; biacromial breadth about 0.41 m (ANSUR II 0.415 m) and bideltoid breadth about 0.51 m; a short trapezius slope off the neck, then a round deltoid cap on the acromion line that wraps the joint front, side and back, with the clavicle reaching it. The glenohumeral joint (the arm root) sits about 3 cm under the acromion and 1.5 to 2 cm inside its tip. A long sloping trapezius that runs out to a low, wide arm root reads as droopy shoulders. Neck front length (chin to sternal notch) about 0.11 to 0.12 m. `tools/character/body_landmarks.py` checks acromion height, bideltoid breadth, neck front length and head breadth, and the joint-to-joint segment lengths (upper arm 0.29 to 0.33 m, forearm 0.24 to 0.28 m, clavicle 0.14 to 0.19 m, thigh, shin) with the joints placed as the S3 skeleton fit places them. Widths and heights passed on the soldier v2 cage with the elbow 5 cm too high and the shoulder joints 11 cm behind the sternal notch; only the segment check caught it.
- **Arms:** Distinct deltoid-to-biceps/triceps notch, medial/lateral elbow landmarks (olecranon), tapered brachioradialis forearm, and a slightly flattened oval wrist with ulnar/radial styloid transition.
- **Hands and wrists:** Continuous bridge from forearm to wrist to sculpted palm (thenar eminence at thumb base, hypothenar pad on pinky side, slight palmar cup and metacarpal arch). Thumb exits from the lower anterior palm angled ~45° forward/down (never sticking straight out the flat side). Four distinct tapered fingers bridged continuously from the palm with knuckle/phalange breaks (never disconnected cylinder pegs).
  - **Hand proportions (adult male, hand length 0.19 m):** palm (wrist crease to the middle MCP) about 0.10 m, middle finger about 0.09 m; the thumb's CMC joint sits on the thenar eminence about a third of the way down the palm, and its metacarpal (about 4.6 cm) is inside the palm mass; the free thumb starts at the MCP (proximal phalanx about 3.1 cm, distal about 2.5 cm); at rest the thumb tip lies beside the middle of the index finger's proximal phalanx, a little to the palm side. A thumb that leaves the side of the palm near the wrist and reaches past the index PIP reads as a long extra finger (the old `base_hand` did this; `base_hand_thumb_has_adult_proportions` now checks it).
- **Legs:** Continuous hip/pelvis-to-thigh transition (no jagged cylinder intersection across the groin), distinct quadriceps/hamstring mass, patella/knee plane, gastrocnemius calf taper, and Achilles tendon above the heel.
- **Feet and ankles:** Narrowed ankle with higher medial and lower lateral malleoli, rearward-projecting heel (calcaneus), sloping dorsal instep, medial plantar arch (never a flat extruded L-slab or creased underside), and a wider forefoot ball tapering to the toe contour.

## 3. Mandatory Bare-Body Stage Gate (Before Clothing, Rig, or Subdivision)

Do not add a single clothing slot, weapon, or bone until the bare body passes ALL three checks:

In the engine repository, run `cargo run -q -p genos-character --bin check-form -- DOC --surface body --references`.
Add `--separate NAME` for each detached child. This checks the saved mesh
and requires both credited reference views. See [the form check](../../docs/systems/mesh-kernel.md#check-a-saved-character)
for the scope and the repeatable test.

1. **Automated skin gate.** Inspect the document's parts first. List only intentionally detached anatomy in `separate`. A missing name stops the check before it can report skin faults. For `assets/source/soldier/body_cage.gmesh`, use
   ```json
   {"command": "evaluate", "body": "body", "separate": ["eyeball_l", "eyeball_r"]}
   ```
   Require:
   - `body.skin_islands == 1` (zero detached arms, deltoids, legs, hands, or fingers),
   - `body.degenerate == 0`,
   - `body.folds == 0` (zero folded faces over 100°),
   - `body.sliver_fraction <= 0.02`,
   - `body.references >= 1`.
2. **Shaded AND wireframe visual inspection:** Render all 9 views with `render_view {part: "body"}` (both shaded clay AND `wire: true` at every joint) and open every PNG:
   - Full bare body: front (`yaw: 0`), 3/4 (`yaw: 35`), side (`yaw: 90`), back (`yaw: 180`).
   - Close-ups (`center` + `extent`): head/face, shoulders/armpits (solid + wire), hips/groin (solid + wire), left/right hands and wrists (watch `backfacing == 0`), and feet/ankles (3/4 + side).
3. **Honest fault list (`mesh-critique`):** Write every remaining defect honestly (`region | fault | severity | proposed edit`). Fix every `high` fault before taking the `body_done` checkpoint.

## 4. Guard the Bare Body Through Dressing, Subdivision, and Rigging

- **Never use `subdivide` to fake detail or hide bad joints:** Catmull-Clark subdivision turns featureless tubes into denser featureless tubes and turns folds into twisted claws. Fix topology and `junk_report` before any subdivision.
- **Never cull covered skin when slots are removable:** If the character exposes removable clothing slots in the viewer or game, keep the bare body complete underneath. Only cull covered skin on a permanently fused, non-removable outfit.
- **Re-check the bare body after dressing and clearance passes:** `push_inside`, `select_shrink_fatten`, and `subdivide` can crumple hands, wrists, or limbs hidden under gloves/sleeves/boots. After dressing and before final sign-off, re-run `evaluate {body: "body", separate: [...]}` and inspect `render_view {part: "body"}` (plus `editor_viewer` with all gear slots hidden) so the bare body still passes every gate.

## 5. Practical Pitfalls

- **Check the face for bands before any sculpt, and make the check fail on what you see.** A row of the head cage that turns against the rows around it shows as a band in smooth and flat shading (on the soldier: from the lateral eye corner to the ear, and along the jaw), and every head built on the template keeps it; an S4 sculpt bakes it into the master. A height probe (umbrella curvature minus its 1-ring mean) passed at 0.35 mm on a head whose band was plain to see: a band is a turn in the surface, not a bump. Measure the face-normal second difference across rows (`cheek_band_degrees` in `crates/meshkernel/tests/templates.rs`: |n(prev) - 2 n(face) + n(next)| over the cheek, temple and jaw quads) and confirm it fails the head you are looking at before you trust it to pass a fix. Look at a flat-shaded 3/4 close-up (`render_view` `hard_edges: 1`), a low side view, and a curvature render of the head subdivided twice (`subdivide {levels: 2}`): a straight cage edge between two inset poles shows there as a thin line. The line check is `base_head_side_has_no_streak_line`: on the subdivided head, the kink of each mesh line at a regular vertex (its turn less the mean turn of its two neighbours on the line). The 7-column head had 22.7 deg on the edge from the eye corner to the ear root; the temple column brought it to 17.1. Smoothing does not remove a band that follows the cage layout: hard locks, lighter creases, even row spacing, feature-weighted Taubin, bi-Laplacian fairing and lifting the line along its normals all left the soldier's band in place or made a ridge, because the skin stays pulled straight between the two fixed poles. Add a control column (or row) between the poles; the soldier's band went away with a temple column in `base_head`. A template fix reaches an existing body with `tools/character/refit_template.py`, or, for a change to a few points only, with `tools/character/template_delta.py` (it moves each matched body vertex by the template change and keeps the body's own edits). Run both probes on the head as placed in the body too (apply the inverse placement first): a probe on the template alone does not show what the swap and the neck blend did. The kink probe region must cover the mouth corner and the jaw; a short coordinate search (move one cage point 2 mm, keep the move when the probe drops) found the soldier's mouth-corner line (12.3 to 9.0 deg) faster than by hand.

- **Finger roots.** Trace each knuckle back along the hand. Leave a
  shallow valley between neighbours and taper the ridges towards the
  wrist. On the palm side carry the pads past the knuckles and round
  each web into both fingers. Stagger the three openings against a
  photograph. If triangular patches catch the light, refine the local
  faces and carry their weights and texture coordinates through the
  split. Check [web deformation](RIG.md#fitting-a-new-rig-to-an-existing-mesh) and the
  [lit result](../mesh-critique/GATES.md#poses-and-animation).
- **Hands need finer voxel resolution than the torso:** A whole-body `6–7 mm` `voxel_remesh` leaves only ~2 voxels across a pinky finger and produces pinched tips. Author one anatomical 5-finger hand separately, `voxel_remesh` it at `~3.2 mm`, mirror it across `X`, and join both wrists to the forearms with `loop_bridge` so all 5 fingers stay full and rounded inside `skin_islands == 1`.
- **Hair needs full anatomical coverage and tiered volume:** Do not use a single thin sphere over the crown — it leaves the occiput, temples, and nape bald. Duplicate the scalp along an anatomical hairline (forehead, temples, tapered sideburns in front of ears, clean arch over ears, and back down to the nape), relax the rim with `select_smooth_curve {boundary: true}`, apply tiered `select_shrink_fatten` (e.g. `+5 mm` fade on sides/nape, `+12 mm` volume on top), blend the transition with `select_smooth`, and close the rim with `select_solidify`.
- **Check `brush_stroke` parameters:** Pass `"mirror": "x"` (a string axis, never boolean `true`). For fine strokes (`radius <= 6 mm`) on dense meshes, pass `on_surface: false` and `spacing: 0.5–0.6` so spatial-index snapping does not stall.
- **Verify texture V-orientation in the live GPU viewer:** Vulkan UVs place `v = 0` at the top of the image. Always inspect a live GPU `capture` of the textured character (both dressed and bare) before sign-off.
