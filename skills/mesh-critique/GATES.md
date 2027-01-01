# Stage gates: what to check before you call art done

Use this file at the end of every art stage: a body, clothing or kit, a rig, a weapon, a material, a bake. Do every step. A stage is not done until each step passes.

The soldier rebuild of 8–9 Dec 2026 is the source. Each numeric gate passed while the user could see the fault. The rules below stop that.

## 1. Calibrate every check on the fault you can see

- Before you trust a check, run it on the version that shows the fault. The check must FAIL on it. If it passes, the check measures the wrong thing. Fix the check first.
- Measure what the eye sees, not a proxy:

  | Fault | Wrong proxy (passed the fault) | Right measure |
  |---|---|---|
  | Band or streak across a face | Bump height (0.35 mm, passed) | Normal turn between rows (degrees), and the turn along a mesh line between two poles after two subdivisions |
  | Elbow too high | 16 body widths and depths (all passed) | Joint-to-joint lengths: upper arm, forearm, clavicle, thigh, shin |
  | Shoulder too wide | Breadth slice that cut through the arms | Breadth 1.5 cm under the acromion, against the plate |
  | Kit hovering off the body | No poke-through (0 of 190 pairs, passed) | Contact: the share of the mounting face within 2 mm of its mount, and the largest gap |
  | Smooth surface on a low mesh | Probe on the template only | Probe on the part as placed in the asset |

- Add the new check as a test or a gate script in the same PR, so the fault cannot come back.
- Measure on fresh inputs. Regenerate every derived file a check reads (baked clips, built meshes, fit shapes) from the current sources before you trust the number. A rig round once read a 56° chest twist from a stale bake in its own folder; the real worst case was 23°. Print the source commit or file time of each input in the check's output.
- When an upstream asset changes, rerun the downstream gates. A skeleton, a template or a weapon socket change makes every gate that uses it stale: moving the neck joint to C7 tilted the twist axis 17° and put the eye 4.4 cm off the sight line, while the animation gates still showed their old pass.
- Every stage that measures the same quantity uses one definition, in one shared function or script. Two gates that measure a twist about different axes give different numbers for the same pose.
- Production gates measure the production assets as a game uses them: the weapon the character holds with its fitted options, the worn layers. A gate that reads a test fixture passes or fails for the wrong reason (a carry gate on the test rifle reported a 6 cm miss that was not there).
- A build or install script owns every value in the file it writes. When you fix an installed file by hand, fix the script too, or the next rebuild drops the fix (the pistol's grip rotation was lost this way).

## 2. Look, at the angles where faults hide

- Open every render yourself before you report. Describe what the pixels show, not what the numbers say.
- Render these views. Use a new file name for each round, because a viewer can show a cached old image.
  - Full figure: front, side, back, three-quarter.
  - Grazing angles: a low side view of the face, and a view along each surface that carries kit. A hovering pouch or helmet rail shows only at a grazing angle.
  - Flat-shaded and curvature renders of the face and hands. A shading band shows there first.
  - Wireframe on every joint join (neck, shoulder, hip, wrist, ankle).
  - For materials and weapons: a lit render through the real renderer with the environment light (`ambient_specular`), a full view and close-ups at 30 cm.
- Overlay the render on the reference at the same scale (front, side, back). Compare outlines along the shoulder line, the chest and belly profile, and the limb lengths, not only the overall area.

## 3. Show before and after

- For each fix, put the before and the after side by side in one image, with a label and the measured number on it.
- If a fault is not fixed, label the pair NOT FIXED and say why. Never close a stage on a check that passes while the fault still shows.

## 4. Check this list of faults seen before

### Fitted assemblies

Use [the assembly checks](../mesh-editing/ASSEMBLIES.md) before repeating a unit.

- A rail passed topology with one vertex 22.5 mm out of its ring plane. Measure the radius and axial error of **every** ring vertex. Check the last chord separately.
- A fairing had more even edges but a formerly flat row warped by 5.2 mm. Compare fixed-height sections and report the maximum profile change.
- A clean stud hid slivers on the plate. Run `{"command":"junk_report","all":true,"by_part":true}`. Inspect the far side of each joint. A positive clearance can be a floating mount.
- An upright UV check needs an asymmetric image. [Invert one dial](../pbr-materials/SKILL.md#upright-graphics-on-a-panel) to prove the picture check can see it. Mapped face counts stayed green in both versions.

### Display

- **A dry river or blank mirror in an HDR capture.** Compare the window
  with the saved image at the same eye. An earlier HDR capture missed
  the Humvee mirror, glass and toolbar together. If controls are also
  missing, check [HDR compositing](../../docs/systems/hdr-output-design.md)
  and repeat with `GENOS_HDR_OUTPUT=sdr` before changing the mesh.
  Check the waterline against a
  pier or bank and the wake against a moving hull before editing the bed.
  This checks the SDR frame. Use the compositor to check the live window.

- **Blue noise on unrelated surfaces.** If the road, vehicle and terrain
  all show saturated speckles, compare the visible window with the editor
  capture before changing normals. On HDR10, the SDR capture missed a
  channel-width error in FXAA. Follow the [display check](../../docs/systems/renderer.md#checking-fxaa-on-hdr-displays).

### Plant layers

- A textured palm passed the glTF loader but failed in Flora Studio.
  [Check the brush and the rendered layer](../genos-engine/SKILL.md#a-projects-assets)
  with the same placement. With one group hidden, the neighbouring planting
  and ground must stay visible.

### Vehicles and roads

- **A driveable bridge can dam the river.** A raised roadbed carried the
  wheels but filled the space between the piers. Inspect the span from
  water level. Check depth across the channel and clearance under the
  beams. At the same X and Z, probe the [support height](../../docs/systems/terrain.md#static-scenery)
  above and below the deck. Drive across both joins and check tyre contact.

- **A yard stays blurry at mip 0.** Check the [visible surface and its texels per meter](../pbr-materials/TERRAIN.md#budget-detail-in-meters).
  A 2080 px yard image covered 208 m. Each 20 mm stone occupied just 0.2 texels.
  Measure the exported UVs, inspect the same walk view and check the site marks from above.

- **A clear windscreen can hide a blocked mirror.** From the actual driver
  eye, turn towards each mirror and capture the view. Cast segments to
  the centre and points just inside its rim against the exported cabin.
  Report visible and tested counts per side. One utility vehicle passed
  the forward road check while a pillar blocked all 33 right mirror samples.
- **A spinning tyre can change its shadow without moving the hub.** Hold
  the camera and hub fixed and compare the ground at 0° and 45° of spin.
  Move the wheel and check both footprints on the next frame. A world-aligned
  box grew as the tyre rolled, and sparse lighting missed the new contact.
  See the [sun and sky checks](../../docs/systems/lighting/README.md#moving-occluders).
- **Road markings flicker from the air.** At a fixed angle, compare
  two nearby camera heights over the same straight section. Check the
  change in brightness on the pavement and inspect the road at eye
  level too. A separate paint layer can compete for depth. Paint baked
  into the pavement still flickers if a sharp atlas neighbour keeps
  subpixel lines unfiltered. Run the [stripe check](../../docs/systems/renderer.md#distant-texture-detail).
- **Gravel disappears between vertices.** Compare the exported road surface
  with the packed ground at triangle centres and edge midpoints. Use the
  renderer's triangle diagonal. Sampling only the road vertices missed
  19 mm of ground above the gravel where a drainage ditch began. Inspect
  the shoulder with lane paint hidden as well.

### Body and head

- Inspect lit eyelid, nasal bridge and lip edges at close range in engine.
  Clean UVs missed bright streaks on Pinkett. Hold the mesh and colour
  fixed and toggle the roughness map. Use the [Pinkett check](../../docs/systems/mesh-kernel.md#two-view-portrait-fitting) only with its calibrated camera.

- In the [front-only retry](../../docs/plans/pinkett.md), the mesh passed intersection checks with a visible horizontal ridge across the nose. Inspect the bridge under side lighting and compare profile depth separately for the nose and mouth. Check short-strip UVs from stored world coordinates. Millimetre-scale strands amplify rounding.

- A transferred groom can pass every contour check while it sweeps across the photographed part. Inspect both sides and the sideburn tips. After removing a beard, check the [lower chin and cheek stripe](../../assets/source/fresh-portrait/repair.jpg) in bare colour and from below. Use the [paired portrait checks](../../docs/systems/mesh-kernel.md#review-a-second-attempt-on-the-same-portrait).

- A clean shave exposed black corners on the [B20 mouth](../../assets/source/dunlin-b20/studio.jpg). Compare colour alone, clay and the lit mouth with hair hidden. A passing profile score cannot detect paint spilling out of the oral cavity. Check the lip seam again in the target viewer.
- Separate closed skin from open hair strips. In [B19](../../docs/plans/dunlin-b19.md#repeat-the-checks), check each strip against its boundary pattern and prove that the skin and eyes remain closed. Compare UV area and stretch after export. One colour sample per strip collapsed all its UV faces.
- Reopen the saved head with every expression at rest. In B18 both keys opened at full weight and the second included the first. Check each corner relative to the seam centre across different faces. Run [the saved-key test](../../docs/plans/dunlin-b18.md#repeat-the-test) on the cage and check intersections again after subdivision.

- Mark diagonal shadows on the flat cage and check both possible quad splits. For a stripe that crosses several faces, compare the steepest adjacent turns in the same sampled patch on both sides. In [B17](../../docs/plans/dunlin-b17.md), two cheeks with zero slivers and identical whole-head fold totals turned 79.5° and 20.9°. Recheck lid visibility after smoothing.
- Check position and direction separately. B15 passed its pose checks with four six-edge facial junctions. The [B16 audit](../../docs/plans/dunlin-b16.md) exposes those junctions, abrupt edge bends and spacing changes. Check the raised and lowered brow against the neutral cage. Inspect new poles on the moving cheek.
- Check ears separately on every head rebuild. The facial mask excluded both B14 placeholders. Run the [ear test](../../docs/plans/dunlin-b15.md#repeat-the-study) and record misses, attachment continuity and lobe intersections. Compare against the previous accepted ear as well as the latest head.
- Walk the lip loop and test the corners in motion. A [B14 trial](../../docs/plans/dunlin-b14.md) passed the blink and stretched a mouth edge 3.05× on jaw opening. Compare gap, maximum stretch and intersections on the cage and after subdivision. Inspect the low view for missed rays even when mean depth improves.

- **Pinched eye corners.** A collision-free blink with no slivers can
  fold the two sides of a corner back on each other. B12 reached
  169.6° at the outer corner. Use the [same rest boxes](../../docs/plans/dunlin-b13.md#repeat-the-test)
  in pose. Compare open and closed turns, pole locations and edge
  stretch. Check the frontal seal at both resolutions. One B13 trial
  closed on the cage but leaked after smoothing.

- **Forehead dent after fitting.** A good mean profile hid a local
  reversal at the top of the measured interval. Compare centre depth
  with both sides over consecutive heights. Check the transition into
  the temples under grazing light. The [B12 test](../../tools/mesh/test-build-face.sh)
  detects the 0.85 mm recess on B11 and checks the corrected curve.
- **Mouth opens through a stretched cheek.** Inspect the edge ratios
  at the boundary of the jaw weights in a combined smile and opening.
  B12 reached 1.62 times rest there without a collision. A tapered
  boundary reduced the peak to 1.52. Check dental motion, detached
  parts and thin triangles at the corners after subdivision.

- B11 improved scan depth while crossing the eyeballs, then passed
  rest checks while a blink overstretched the lid. Check both subdivision
  levels in motion. Compare the original portrait outline separately from
  donor depth. See [facial transfer](../humanoid/HEAD.md#transfer-facial-volume-while-retaining-the-sitter).

- **Gaze transition clearance.** Dunlin B7's closest lid gap was 0.089 mm
  between keys during a change of gaze. Inspect [lid follow and strain](../humanoid/ANIMATION.md#check-gaze-and-blink)
  at intermediate times. Repeat the closure rays from the camera as the
  head turns. Separate sampled clearances from continuous guarantees.

- **False blink closure.** The first Dunlin B6 blink showed no intersections
  yet exposed the globe to 43 frontal rays per eye after subdivision.
  Repeat the [gaze and blink checks](../humanoid/ANIMATION.md#check-gaze-and-blink)
  on the moving surface. Report both closure and corner compression.

- A wider eye can still look startled. Compare lid coverage at the pupil
  and both flanks with an open-eyed reference, then check socket depth
  in profile. The first Dunlin B5 trial exposed 24.75 mm of globe but
  overshot the eye depth by 4.42 mm. Repeat the [lid checks](../humanoid/HEAD.md#verify-the-eye-and-nostril-openings)
  after correcting the fold. A resting gap alone cannot validate gaze.

- Compare the [mouth and cheek sections](../humanoid/HEAD.md#check-the-turn-from-the-mouth-into-the-cheek)
  under side light. B3 passed every aperture sample with paired dents
  beside the nose and a flat patch above the lip. Require an oblique
  view and three nearby rows of skin hits. Discard a section that
  catches the inside of the mouth. Check where the steepest turn moved.
  B4 reduced the drop beside the lip but made the centre too pointed.
  Inspect the full section and both side lights. Recheck the first
  visible surface at the mouth corner and nose wing in profile.

- Check [eye and nostril openings](../humanoid/HEAD.md#verify-the-eye-and-nostril-openings)
  with the part visible at each sample and the floor depth relative to
  the rim. Dunlin B2 gave a plausible eye depth on solid skin. An early
  B3 passed the angle check with two overlapping pairs inside the nose.
  Inspect native sections and test overlaps again after smoothing.

- Check both axes of [paired portrait landmarks](../humanoid/HEAD.md#compare-the-surface-inside-the-silhouette).
  A front ray can improve while the side ray hits a different region
  of the same part. Check the horizontal section before moving the
  feature again. Compare the eyelid wire and flat view with smooth clay.
  Zero slivers did not catch the stepped eyelid in Dunlin B2.

- Check the hit part of each portrait ray before interpreting depth.
  Isolate the bare head in the measured document. Hiding a helmet in
  the render can leave it in the probe. Dunlin's forehead read 11.27 mm
  forward on the cover and 2.63 mm behind on skin. Reject the wrong
  hit and repeat with the same camera. Check the
  [blockout](../humanoid/HEAD.md#review-the-blockout-before-adding-features)
  from below and behind the jaw even when both outlines pass.

- B10 matched the inner shelf while crossing the nearby return. Run
  intersection checks on the cage and after subdivision. Compare reserved
  oblique views with misses counted. Check the lobe separately even when
  every view improves. See [B10](../../docs/plans/dunlin-b10.md).
- A side depth fit misses the back of the ear. In B9 the second fit
  reduced mean error by 63% but still left a wide rear gap. Compare the
  underside and rear with a scan and measure the lower lobe span in
  [the ear workflow](../humanoid/EARS.md).
- B7 preserved facial sections while the ear read as a smooth oval. At
  B8 target positions only 2 of 14 relief comparisons passed. Repeat the
  [portrait check](../../docs/systems/mesh-kernel.md#check-a-portrait-against-a-registered-baseline)
  with both ears, then check the [rear return](../humanoid/EARS.md) and
  the lobe from below. B8 passed all 14 with a visibly pinched lower edge.
- Probe the ear notch and both flaps from the side. H1 put the notch ahead of the tragus even with clean geometry. Check the [ear landmarks](../humanoid/EARS.md) on both sides.
- Check the evaluated lid surface for visible globe from front and oblique views. Test intermediate frames for contact and strain. Recheck inside the mouth with jaw, lip and tongue tracks combined.

- Check non-adjacent face intersections across the head and eyes together, before and after subdivision. A clean sliver and fold report missed 209 overlapping face pairs at the lids in H1. See [socket checks](../humanoid/HEAD.md#test-the-returns-behind-the-lids-and-lips).

- **A painted eye can pass the depth test.** Require a cornea hit on
  the eye part with lids open. Compare [moving margins](../humanoid/HEAD.md#moving-eyes-and-lips)
  in untextured close-ups through a blink and speech. Watch for exposed
  globe, doubled irises, teeth crossing lips and pulled mouth corners.
- **A convincing front and a flat profile.** Compare untextured front,
  profile and three-quarter views at the same scale. Use [paired depth
  measurements](../humanoid/HEAD.md#measure-a-face-in-two-views) for the
  eyelids, nose wings, grooves and mouth corners as well as the centre
  line. Compare the skull with hair hidden, then check the silhouette
  against the reference with the style enabled.

- **A shelf beside the neck.** With armour off, trace the top edge of
  each outfit from outside the ear to the outer shoulder. Look for a
  notch where the sleeve rises again. Dunlin's old blouse dropped only
  4–7 mm in the rear view. The corrected drop was 39–41 mm. Choose
  landmarks from the subject's reference before setting bounds.

- **A crease from lip to nape.** Follow the chin turn across parallel
  sections from the centre to the jaw corner. A horizontal crease can
  continue behind the ear even on a single closed head. Check that the
  edge rises towards the ear and fades before the nape. After smoothing,
  check the jaw corner again. For a bright line under one eye, compare
  the depth change at the inner lid with the highlight under fixed light.
  Inspect the ear rim from behind for a separate tube end.

  Run `cargo test --release -p genos-tools --bin dunlin -- --include-ignored`
  in the engine checkout with `mesh_do` built. The [Dunlin checks](../../docs/plans/dunlin-review.md#shape-and-fit)
  caught both the flat shoulder line and the chin crease. They measure
  this character in its standing pose. Repeat the lit review after baking.

- **Step at the nape.** Orbit below the helmet rim and repeat with the
  helmet off. Follow the outline from crown to collar in clay. On Dunlin
  two closed solids passed topology but left a ledge. Continuous rings
  removed it. [Check the projection](../pbr-materials/SKILL.md#4-read-the-maps)
  separately, especially behind the ears.

- **Ear colour breaks at the temple.** Dunlin passed the single-shell
  check and looked convincing from the front. Close profiles showed
  bright patches on both lobes. Compare each lobe with nearby bare skin
  in [unlit colour](../pbr-materials/SKILL.md#4-read-the-maps), then check
  the folds from the side and behind in the lit view. In the engine
  checkout, `cargo test --release -p genos-tools --bin dunlin ear_colour -- --include-ignored`
  checks colour continuity, surface variation and bowl contrast.
  It cannot detect a seam caused by geometry or baked occlusion.

- **Raised skin in front of the ear.** Inspect the assembled head with
  both ears. Three closed pieces passed individually while the ear rims
  intersected the skull. Even after joining them, the cheek rose 5.65 mm
  before reaching the flap. Check the shared edges, the profile across
  the whole strip and the depth of the fold behind the tragus. Run
  `cargo test --release -p genos-tools --bin dunlin -- --include-ignored`
  for [the Dunlin measurements](../../docs/plans/dunlin-review.md#ear-attachment).

- **Generic success with broken skin.** Read `evaluate` with `body` set to the actual part. Generic evaluation passed on a body with 60 folds. A successful tool call can return `ok: false`. For fixed outfits check one continuous surface at a time. Inspect each finger root in clay and wireframe. An island count of one still allowed folded webs.
- **Right-facing profile.** For +Z forward, a side reference faces left on screen. Check [the overlay](../mesh-references/SKILL.md#load-and-check) before editing a profile. A reversed reference made a correct nose look misplaced.

- **Startled neutral face.** Inspect the face without headwear from the front and three-quarter view. On the soldier the visible iris circles, high rectangular brows and parted lips read as surprise even when the jaw profile passed. Compare how much of the upper iris the upper lid covers against a neutral reference at the same gaze angle. Check the hairline and brow edges under moving light.

- **Face band:** a straight streak from the outer eye corner to the ear. It follows the head template's row layout, and smoothing makes it sharper. Fix the template's control rows (the temple column), not the surface.
- **Ears:** a flat disc is a fault. An ear needs a helix rim, antihelix, concha bowl, tragus, antitragus and lobe. It is about 6 cm tall, from the brow line to the nose base, tilted back about 15°, and stands 20–30° off the head.
- **Ears, satellite dish or rings round a funnel:** concentric rings closed round the concha are a fault, even when every ridge measures right (helix, antihelix, crura, concha depth). On a real ear the helix and the antihelix are C shapes open at the front: the concha opens forward between the tragus and the helix crus (the incisura anterior), the helix crus splits the concha into cymba and cavum, and the helix rim fades into a soft lobe. From behind, the concha's back wall leaves the skull near square and the scapha then turns back; a flat plate hinged at the front is a fault. Trace the outline and the ridge lines from a real side photograph, and gate the outline, the open incisura and the back sections against it (`target/release/ear-gate` on `head-template-v2`). Ridge checks alone pass on rings.
- **A ring at the front ear root:** at the front the ear has no root edge. The tragus and the helix crus run straight into the cheek and temple skin; a groove or a step round the front of the ear reads as a ring. A groove belongs only behind the ear (the postauricular sulcus) and where the helix root meets the scalp. Gate it on the side-view profile across the front edge, tragus to helix crus: no groove deeper than 0.15 mm (the first v2 ear had 0.74 mm).
- **Folds at the top of the ear root:** where the free ear meets the attached front, the cage loops can cross between two spokes and leave faces folded flat (174 degrees) under the helix root. Clay and curvature hide it under the helix. Gate: the templates test's ear-zone fold check (160 degrees), `target/release/fold-probe` on the template or on the body.
- **Heavy chin, soft jaw (reads as dopey):** the face can pass every face proportion and outline score and still read soft and dull. The soldier's head of 2026-12-11 had no convex turn at the mandibular angle (4.5 degrees in 10 mm), a lower jaw border that faded into the neck (11.6 degrees), and a throat 19.6 mm under the chin with a pad of fat between them. The user saw "a really fat chin". A fit adult man has a clean lower border of the mandible from the angle (visible under the ear) to the chin, the throat nearly level with the chin's lower point, a straight submental line, a hollow behind the ramus under the ear lobe, a slight hollow under the cheekbone, and sternocleidomastoid lines down the neck. Gate it with `target/release/jaw-gate` (bands in `assets/source/head/MEASUREMENTS.md`); look at a side view and a low side view, where the jaw line shows first. At cage density a border is about one row of vertices out and the next row in; smoothing the field over more than one ring removed it.
- **Thumb:** the free thumb starts about one third of the way down the palm from the wrist crease. Its metacarpal is inside the palm mass. At rest the tip reaches the middle of the index finger's first segment.
- **Back of the hand:** a gentle arch across it, a rounded thumb-side edge, and four smooth knuckle bumps. A flat box is a fault.
- **Shoulders:** a short trapezius slope off the neck, then a near-flat shelf at the acromion on the plate's shoulder line, a clavicle ridge, a deltoid cap, and a pectoral mass with a lower border and an armpit fold. A long slope from a thick tube neck is a fault.
- **Torso profile (side view):** the chest leads, the abdomen is flat below the rib cage, and the lower back has a lumbar hollow. A belly that bulges past the chest is a fault.
- **Segment lengths for a 1.78 m adult male:** upper arm 0.29–0.33 m, forearm 0.24–0.28 m, thigh 0.40–0.46 m, shin 0.38–0.44 m, clavicle 0.14–0.19 m.
- **Mirrored weights:** on a mirrored body, each vertex's weights must equal its mirror's. A left/right gap in pose volumes means the weights are not mirrored.

### Clothing and kit

- **Remembered option with a missing mount.** Inspect both host and
  attachment together, host off, incompatible host, then host restored.
  Check the visible surfaces and restored frame. A hidden accessory may
  still read as selected. See [slot ownership](../humanoid/SLOTS.md#turn-a-fixed-outfit-into-options).
- **Contact and layer checks disagree.** A pouch back had zero sampled
  penetrations against the vest but the wider layer probe found webbing
  under it. Report the exact mounts tested and any unresolved pairs.
  Inspect at grazing angles before interpreting a ray depth as visible
  protrusion. Closed volumes inside clothing can also trigger this test.

- **Overhanging tread.** Look straight at both outsoles and along each
  heel. Project every lug corner, including the bevel, into the actual
  lower rim. A convex hull only works on a convex sole. Check that each
  block intersects the sole and reaches the ground. Dunlin had 8 of 20
  blocks past each rim, up to 17.16 mm, with clean topology.

- **Empty contact sample.** Require `judged > 0` on each pair. A glove checked against a distant face reported zero gap and zero penetrations. Test against the actual mount. See [slot checks](../humanoid/SLOTS.md) for rest and motion coverage.
- **Unexercised checks.** A static export can show green skin and pose rows with zero bones and zero poses. Record both as untested. Check that any motion claim names the actual clip and sampled times.

- **Floating shoulder pads.** Inspect the arm-down phase of a walk as well as the bind pose. If the gap opens as the arm swings, compare the pad weights with the underlying sleeve. Test `transfer_weights` from the sleeve to the pad on a copy, then repeat the same frames and per-top contacts.
- **Shadows left by removable gear.** At the same camera and mip level, compare a loaded panel with every optional pocket hidden. Look for a dark footprint on the panel or belt. A geometry contact check misses baked shadows. The material pass for a mounting surface must exclude the removable object even if they share an atlas. Probe both sides of the cloth. In the soldier kit bake the eight mount regions averaged 0–0.042 ambient occlusion before the fix and 0.497–0.993 afterward.
- **A wider neck can cross all three collars.** Repeat the layer and exposed-face checks with each top and with the helmet on. Inspect the failing vertex list. A contact under the chin can survive a clean neck section and a passing jaw score.
- **Collar:** a shirt collar has a stand close to the neck and a fall that folds over it, with points at the front. A wide tube 7 to 20 mm off the neck reads as a coat collar and pushes the neckline through the vest. Gate the blouse with the vest on at rest (`layer_check` 0) and look at the neckline from the front, the side and the back.

- **Contact:** every pouch, panel, holster, strap and helmet item sits on its mount. Straps wrap the webbing, belt loops go round the belt, rail clamps sit on the rail, and the NVG mount is fixed to the shell.
- **Cloth volume:** the low mesh already carries the garment's silhouette: ease over the body, a collar, cuffs, trouser volume, cargo pockets, and a boot shaft and sole. A skin-tight suit is a fault.
- **Inflated top:** a top 20 to 30 mm off the skin all round reads as a jumper full of air. Measure the ease (gap to the layer under it) by region: torso 8 to 15 mm, sleeve 5 to 8 mm for a loose blouse, 2 to 4 mm for a T-shirt or a combat shirt.
- **Gear floats with the top off:** with the top slot `none`, every vest, belt and pouch must come down onto the body (fit shapes per top, `humanoid/SLOTS.md`). Run the contact column of the combination gate with each top, not only the default.
- **Slot off:** turn each clothing slot off in the viewer. The skin under it must come back. On the soldier the torso skin was on both the coat and the trousers, and the whole leg on the boots, so the body was gone with the coat and trousers off.
- **Openings:** look up each sleeve from the hand, up each trouser leg and down the collar. An open tube with hidden skin inside reads as a missing limb. Close the cuff on the wrist with an inner hem band, and keep skin drawn inside (`humanoid/SLOTS.md`, `soldier-s3b openings check`).
- **Eyewear:** the lens wraps along the brow curve, and the glasses rest on the nose bridge, with the arms over the ears. A flat rectangle is a fault.

### Weapons and materials

- **Curved panel widths.** Check the same vertex pairs before and after subdivision. V5 had no slivers and a 3 mm cage rim, yet a smoothed corner spanned 4.50 mm. For axis-aligned cylindrical panels in an engine checkout, run `python tools/mesh/rim_width.py --help`. Use separate tolerances for the cage and the smooth result. Preserve the original rim IDs. For rounded corners, also use `--max-turn` on complete rim loops. In V6 adding two rows still left 90° corners until we rounded the boundary in arc and height coordinates. One pass reduced the peak turn to 54.77° on the cage.

- **Native normal consumption.** A bake with zero misses can still display a flat normal. Capture the same view twice with only the normal map changed. Use the material checks in [PBR materials](../pbr-materials/SKILL.md#compare-a-high-to-low-transfer). In an engine checkout run `python tools/mesh/check_normal_views.py --help`. Identical frames must fail. A positive difference shows sensitivity, so inspect the direction of highlights and check for seam errors too.
- **Sharp UV edges.** Check that each hard edge has a UV split on the final triangles. In the V5 bake, three sharp edges shared UVs despite zero overlapping texel centres. Check the packed file after reopening. Compare the high source, raw low and baked low in the same light. Check the silhouette separately because the common-pixel score excludes it.
- **Selective smoothing.** Run the actual part and crease commands on one copy, then the same levels without creases on a second copy. Keep the whole-mesh stress test separate. Check untouched parts by vertex coordinates and face IDs. Compare each version with the same cage at the same camera, then check intended contacts. In V4 the controlled creases raised side overlap from 96.19% to 97.35% at the same triangle count.
- **Reversed inset rim.** Check the base before trusting the smooth preview. A deep inset across skewed rows in V4 produced four folds over 160° that disappeared at level two. Nonzero `select_inset.relief` now rejects collapsed or reversed rim edges. Run `cargo test -p genos-meshkernel --test papercuts relief` in the engine checkout. This check does not detect every possible self-intersection.

- **Backfacing pixels at a silhouette.** Isolate the suspect part. Run `render_view` at the same pose with the original size and one pixel either side. Check winding, boundaries and folds separately. The V2 rod once reported 199 pixels at yaw −90° and size 900, zero at 899 and 901. An exact depth tie on an edge caused that error. The [raster regression](../../docs/systems/mesh-kernel.md#shared-edge-pixels) checks the fix and a reversed face. Keep the original resolution in the comparison.
- **Subdivision can expose new slivers.** Save the assembled cage. Run the whole-asset sliver check below, then run `{"command":"subdivide","levels":2}` on a copy and repeat the check. Use the same pose and thresholds. Compare the base and smooth silhouette, a wire close-up, and the reflection along each bevel. Record `slivers` for affected faces, `sliver_triangles` for thin fan triangles and `min_angle_deg` for the worst angle. V2 passed at base level and had 261 affected faces with 402 thin triangles after smoothing.
- **A closed part can float.** Check intended contacts on the base mesh and the smoothed assembly. Try `{"command":"contact_check","parts":["rod"],"under":["rail"],"reach":0.01}` with the actual names and a reach suited to the part. Record samples judged, inside count, depth and gap. Zero samples leave contact untested. Inspect a grazing view and check whether the mounting surfaces still meet. V2 lost contact after subdivision despite zero boundary edges. The [V3 trial](../../docs/plans/on-mars-3d-revolver-v3.md) moved a support row and checked the assembled result.

- **Slivers across parts.** Run `{"command":"junk_report","all":true,"by_part":true,"sliver_deg":10,"fold_deg":160,"top":0}` for the hard-surface study. Use the same thresholds on each replay. Inspect the leading parts individually with `part` and a positive `top`. Check long strips, bevels and cap fans in wireframe. The revolver passed `check` with 412 flagged faces. Compare matched clay views and silhouette masks before accepting a repair. Record the triangle cost and any lost highlights.
- **Bevel and fold test.** Before subdivision, run `{"command":"junk_report","part":"grip","fold_deg":160,"sliver_deg":10}` with the actual part name. Inspect the worst faces in wireframe. A revolver grip passed `check` with 6 folds over 160°. Narrowing the bevel removed the folds but raised the sliver count from 53 to 85. Recheck both counts after each change. If a closed part reports backfacing pixels, repeat at adjacent image sizes and angles. A resolution-sensitive count needs investigation before you alter the shape.
- **Water motion.** Compare fixed views at two time offsets, including the suspected loop length. Inspect a strip near the far bank as well as the foreground. A near-field picture check passed while the last 19 m of a 61 m channel stayed still. Check the waterline at a fixed post and compare `scene.water_sample` at that point. A moving reflection alone can leave a boat level. See the [river checks](../../docs/systems/renderer.md#moving-rivers).

- **A roof hides the floor from indirect light.** A canopy facing down
  can cast a correct shadow while a roof facing up erases the floor's
  reflected color. At Long Rise, check the wall beside the cases inside
  the hangar as well as the threshold. Run the [roof test](../../docs/systems/lighting/README.md#terrain-bounce)
  to check color transfer in shade and whether the roof blocks sunlight.

- **Shadows on the floor but flat props.** At Long Rise the yard tint
  contained shelter shadows while a brace left the crate fully lit.
  Reverse the sun and check both the brace and a neighbouring receiver.
  Inspect the edge close up at the actual world coordinates. Compare
  indirect light with and without the occlusion map on the same UVs.
  [Run both landscape checks](../../docs/systems/lighting/README.md#terrain-model-shadows).

- **Equally bright sides.** Check the face normals against the sun, then
  orbit to include the sunlit side. At Long Rise the sun grazed the case
  handle and missed the visible end. With the sun off, both sides were
  as bright as the lid because [sky light reached them from below the
  terrain](../../docs/systems/lighting/README.md#terrain-sky-light).

- **Overlapping UVs.** Coverage and stretch passed on Dunlin while a
  4096 bake reused 196,238 texel interiors. Follow [Read the maps](../pbr-materials/SKILL.md#4-read-the-maps)
  on the exported mesh. The count fell to zero after splitting the charts.

- **Budget:** spend most of the face budget on the silhouette (bevels, round tubes, the stock profile). A mesh at a quarter of its budget that reads boxy is a fault.
- **Wear:** wear sits on high and handled edges only. Chalky outlines on every edge are a fault. Anodised aluminium wears to grey-silver, not white.
- **Markings:** stamped text is a recessed engraving with dirt. It must not wear bright. Proud letters on a face that coincides with the game mesh do not bake at all (the bake takes the nearest surface).
- **A solid wall behind an opening:** an ejection port, a vent or a window that shows a flat dark face 4 mm in reads as paint, not as an opening. With the bolt locked back the M4's port showed a black wall, so an empty rifle did not look empty. Cast rays through the opening in each state of the mechanism and require the depth and the part the eye must see (`port_view`).
- **Controls:** a trigger whose finger face is convex is backwards. Put each control (magazine release, bolt catch, selector) where the photograph shows it.
- **Options float:** every slot option sits on its mount: magazines at one seat depth with the catch notch at the catch, clamps on the rail, a suppressor on the barrel. Gate each option on its socket, not only the default.
- **Texture sampling.** When a close-up shows square blocks, check the
  source, the resolution used to pack the atlas, the displayed mip and
  the sampler. Filtering alone cannot recover missing texels.
- **Facets on smooth skin.** A settled colour mip can contain reduced
  occlusion. Compare [the material channels](../pbr-materials/SKILL.md#4-read-the-maps)
  before subdividing. In the engine checkout run
  `cargo test -p genos-scene-program --features mesh packed_occlusion_keeps`
  to check both the lit and isolated occlusion atlases.
- **Metallic:** metallic is 0 or 1, with at most a one-texel edge. Half-metal patches read chalky.
- **Black under the kit:** an AO bake against the whole outfit makes the cloth under the carrier, the belt and the pouches black (no light, and full cavity dirt). It shows as soon as that slot is off. Bake the hidden regions (`*_under_*` parts) against the garment and the body only, and render each top with the armour slot off.
- **Square blocks on a character that the map does not have:** the soldier's camo drew as flat blocks the size of a face while the atlas was sharp. The streamer kept a coarse mip because it read the mip demand from one triangle (fixed: it reads the finest of many). Compare a crop of the atlas with the render before you judge the map.

### Soft bodies in motion

Do this for every deforming surface, including skin, fabric, flexible
gear and soft props. Repeat after changing the surface or its motion.

1. Freeze a baseline. Save the mesh, bind wireframe, clip list and
   cameras. Run the [deformation probe](../../docs/systems/mesh-checks.md#animated-surface-deformation)
   with `--rest --heatmap`, then `--all-clips --fps 30 --heatmap` on
   the saved asset. Include transitions, short actions and secondary
   layers. Check that the reported clip names match the intended set.
   Use separate output directories for each set and view.
2. Start with the whole surface. Include detached and hidden parts.
   Use `--group-by part` or `--group-by bone` and explicit limits to
   record the worst time in each region and the number of newly affected
   faces. A blink can dominate every global warning while a hand pinches
   in the same frame. Account for unmatched and overlapping faces.
   Compare the **Clip max on bind** rows
   from front and back. They show each face at its own worst sample.
   A single worst frame can hide a second fault elsewhere. Compare
   compression and stretch, then use `--peak` for twist, shear, crowding
   or a fold. Distinguish elongated faces already in bind from new
   clumps, narrow corners and bends across a quad's diagonal.
3. Keep the face IDs, affected count, clip and time. Include the rows
   on both sides of each hot patch. Replay the peak and neighbouring
   frames in wireframe and clay, with the same view, scale and colours.
   Rotate under overhangs and inside seams. Inspect contact separately
   for gaps and crossings. A bright pixel inside a closing fold and a
   wide band of visible strain deserve different priorities.
   For a short-lived fault, record matched clay playback through entry,
   peak and release. Use the same camera path, light and sample times
   on both exports. For quarter speed at 24 fps, evaluate 96 poses per
   second of motion. Show the source time and inspect the saved frames.
   Keep a wider view alongside the close-up to catch changes in volume.
4. Look for dents that span many faces even when individual faces pass.
   Trace stable landmarks across the fold, measure their
   [deviation from the chord](../../docs/systems/mesh-checks.md#animated-surface-deformation)
   and inspect the section from the side. Calibrate a local limit on a
   known bad pose and a reviewed improvement. Check the silhouette too.
   Trace another section across the hidden side. A single trace can
   miss a second pocket or a crease that moved one row over.
5. Isolate the cause. Check both triangulations of suspect quads at
   rest. Space dense rows and move poles off the crease first. If the
   fault appears only in motion, isolate one driver at a time and compare
   adjacent **exported** weights, pivots and rotation axes. Check the
   effect of pruning small influences. Spread the change along connected
   edges, especially short ones. Never smooth across a gap just because
   the two surfaces approach each other.
6. If a weight field cannot follow the bend, fit offsets over a range
   of poses in the local joint frame. Anchor the patch boundary and
   landmarks. Penalise stretch, compression and abrupt normal changes
   on both diagonals. Preserve the intended contact length and outer
   contour. For simulation, inspect constraints, contact thickness and
   solver convergence at the failing step. Retest without the suspect
   driver or constraint to confirm the diagnosis.
   If a ridge follows the patch boundary, include a second fixed ring
   in the normal comparison. This constrains the slope across the join
   without moving the neighbouring contact surface. Check for area
   loss when both principal directions shorten together. In a fit,
   penalise the squared shortfall below a chosen area fraction. Check
   shear separately when one direction lengthens as the other shrinks.
   Recalibrate on the actual export after combining the drivers.
7. Recheck the exported surface at the same times and at higher sample
   density around short events. Inspect the full set again for strain
   transferred to a neighbour, the other side or a transition. Review
   overlapping drivers, blends and loops in playback. Hold back poses
   from the fit. Combine rotation, bend and load in new directions and
   check the return to rest. Save a regression that fails on the original
   asset. Record which motions, layers and sample times you covered.

**Closed seam with crushed ends.** A knee held 137 mm of centre contact
while the ends of the crease reached 18× compression. Check the flanks
and the centre independently. Measure signed gaps or triangle crossings
between non-neighbouring surfaces. Distinguish an intentionally embedded
root or joined insert from a new crossing on exposed skin. A clean strain
map alone cannot rule out penetration between distant faces.

**Contact between samples.** When two surfaces pass quickly, test
crossings at each pose used for slow playback and at the clip keys.
A 10 Hz sweep missed both passes of the thighs in a sprint. At 96 Hz
eight poses crossed, even though every face stayed below 2× stretch.
Select opposing patches in bind space, keep the original vertex IDs
and evaluate only those vertices with `genos_character::deformation::sampling_copy`
when the mesh allows it. Run `genos_character::human_checks::crossing_quads` on the
posed patches. Include approach and separation on both sides of each
event. Record the sample rate and the first failing time. This checks
strict crossings at samples. For grazing or sustained contact also
measure signed separation.

For simulated or procedural motion, capture evaluated positions with
stable IDs and call `DeformationScan::fields` in bind vertex order for the
selected region. Keep a per-face maximum across samples. Validate contact
and the rendered shape separately. If the surface remeshes, establish
correspondence before comparing strain. A clip scan alone cannot check
simulation, runtime blending or collisions.

### Poses and animation

- Test a backward elbow as a negative control. Check neck and collar stretch after IK even when sight and joint targets pass. Compare peak speed changes with printed limits. Two reloads passed at 3.67 degrees per tick against 2. See [aim poses](../humanoid/ANIMATION.md#aim-offset-poses).

- Check the angle between elbow-to-wrist and wrist-to-middle-knuckle at keys and between them. An 85° swing cone let a 76° palm bend pass during a rifle switch. [Calibrate the joint frame](../humanoid/RIG.md#calibrate-the-joint-frame) and release or change the grip when the reach fails.

- **Pinch across a single quad.** A sprint passed the edge and average
  face normal checks while a quad folded 87° across its diagonal.
  [Sweep the clip and save the peak heat map](../../docs/systems/mesh-checks.md#animated-surface-deformation).
  Compare bind and posed wireframes, then check the [silhouette](../humanoid/RIG.md#catch-compression-in-motion)
  without texture. A smooth-looking heat map can still hide a broad hip dent.
- **Toes still extended in flight.** Check the [loaded and airborne feet](../humanoid/ANIMATION.md#release-the-toes-after-push-off)
  independently. A valid plant on one side says nothing about the other.

- **Gap at the hinge, crossing farther up the limb.** A knee retained
  98.3% of its measured volume while the surfaces crossed by 16.8 mm.
  [Measure the continuous contact strip and signed gap](../humanoid/RIG.md#measure-the-inside-of-a-closing-joint)
  through both sides of the motion. Reject a second pivot or inflated
  outer contour in clay even if strain and contact pass.
  For a [low crawl](../humanoid/ANIMATION.md#low-crawl) inspect opposite
  arm and knee contacts after the final skin corrections.
- **A lump travels along the upper arm or thigh.** A walking hip
  passed its edge check while adjacent faces turned through 178°.
  [Check local turns and the outline](../humanoid/RIG.md#catch-compression-in-motion)
  in a view anchored to the limb. Include idle, the stride extremes
  and the frame between them.
- **Fingers look plugged into a flat palm.** Dunlin passed connectivity
  and fold checks with three short, sharp notches. Look across the
  knuckles in an open hand from both sides. Measure how far each web
  extends past the neighbouring joints and how far the skin dips
  between the knuckle peaks. Compare at the original camera angle
  after baking. In the engine checkout, run
  `cargo test --release -p genos-tools --bin dunlin motion -- --include-ignored`.
  The [finger root comparison](../../docs/plans/dunlin-review.md#finger-roots)
  shows the landmarks and the limits of this check.
- **A thumb that looks like another finger.** Compare the open palm,
  back, profile and pinch at the same scale, bare and gloved. A full
  stride can look convincing with four tubular fingers and a thin thumb.
  Check the sloping knuckle line, web valleys, mound at the thumb base,
  pad width and nail orientation. Inspect both sides of each web for
  reversed triangles at full extension and halfway through the curl.
- **False contact in profile.** Sample the saved deformed mesh. Test
  both distal pads against the opposite triangles and inspect a second
  angle. A thumb can touch the middle of the index while the pads miss.
  Dunlin's first pass missed by 5.75 mm bare and 4.02 mm gloved.
  [The measured comparison](../../docs/plans/dunlin-review.md#hand-and-motion-review)
  includes the command and limits. Require a separate open frame and
  a release. A small gap at one key says nothing about the approach.

- **Hip swing and crouch balance.** The earlier [walk](../../docs/systems/animation.md#pelvis-motion-in-a-free-walk) passed the head check while the hips tilted late and travelled too far. Check the front view and measure lateral travel and roll separately. The [crouch](../../docs/systems/animation.md#free-crouch-walk) passed foot placement with 288 mm of wrist swing. Inspect arm height, swing, and clearance over the opposite knee during direction changes.

- **Double bounce in a walk.** The soldier passed foot and loop checks while its head rose twice per step and dropped at 0.665 m/s. Check [head height and speed](../../docs/systems/animation.md#head-motion-in-a-free-walk) across the whole cycle. Include a frozen head and a second rise with plausible travel in calibration. Compare the rendered walk and the active animator with a stationary camera.

- **Glove crossing the thigh kit.** Finger curl can bring a glove through the kit while the palm trajectory and foot checks stay unchanged. The first curl pass increased the number of crossing samples from two to eight on backward diagonals. Run the [glove clearance check](../../docs/systems/animation.md#glove-clearance) on the previous and current clips. Include the last few frames before the loop boundary.

- **Frozen fingers on a swinging arm.** The first 44 unarmed soldier clips had no fingertip travel relative to the palms. World-space tip motion includes the arm swing. Use the [free-hand check](../../docs/systems/animation.md#free-hands) for the clips, then inspect the dressed animation. A passing span leaves wrist angles, glove intersections and the timing of each curl untested.

- **Aim leans toward the gun:** a rifle aim must keep the torso upright and bladed: the spine and the chest bent at most 3° to the side (summed), the head rolled at most 10°, the torso leaned at most 10° forward (from the hips), the shoulder line 20 to 35° (the left shoulder forward), and staggered, planted feet. The soldier's aim bent the torso 14.5° toward the stock and rolled the head 18.5° while every twist, butt and eye gate passed. Measure the side bend and the head roll, not only the twist.
- **Neck stretched to align the head:** the A7 aim bent the neck bone 45° to the side and turned the head 45° back, so the head stayed level over the stock. The head's sum on the chest was only 7° to the side, and every aim gate passed, but the neck skin stretched to 3.9 times its rest length. Measure the neck on the chest for the head and for the neck bone (an S-curve hides in the sum): flexion at most 20°, side bend at most 10°, twist at most 15°, and report the skin and collar edges against 1.15 times rest on the dressed body (`body_rom_gates.rs`; a gate once the neck has two bones: with one bone a natural head turn stretches the chin skin 1.2 to 2 times). Fix it with the body: raise the butt in the pocket, cant the rifle, blade and lean from the hips, and tilt the head forward over the stock.
- **Clavicles shoved forward instead of a torso turn:** the A6 carry turned the left clavicle 55° forward to bend the left elbow onto the handguard. The shoulder looked dislocated. Keep each clavicle within 15° forward and 10° up, and turn the torso instead (the chest 10° to 25° right of the root, the spine takes about half).
- **Floating rifle in the carry:** the carry held the butt 5.5 cm off the vest so that the receiver cleared the pouches, and the rifle floated 5.4 cm in front of the kit. Measure the signed gap from the stock and the receiver to the worn armour and pouches: the least gap at most 0.5 cm, pressed in at most 3 mm, within 1 cm of it over at least 8 cm along the bore.
- **Steep aim bent from the hips:** the A7 grid bent 46° to 48° forward at the hips aimed 45° down and leaned 25° to 30° back aimed up. Aimed down, bend the knees and keep the torso lean at most 25°; aimed up, lean back at most 10°. Tuck the pelvis and round or arch the back over it.
- **A range copied into a script or a gate:** the neck's and the clavicles' ranges lived as constants in `tools/character/animation/src/upper/measure.rs` and `body_rom_gates.rs`, and they drifted from each other and from anatomy. The ranges are the skeleton's joint limits now: the generators, the gates and `genos-assets check` read them, and the gates fail on any joint the clips ask past its limit (`past_limits`). A stance preference that is tighter than the joint (the aim's clavicles at most 15 forward and 10 up) is a named style goal in the generator, not a limit.
- **One neck bone:** the neck skin stretched to 3.9 times its rest length with one neck bone. With `neck_1` and `neck_2`, gate the neck skin and the collar at 1.15 times rest in every aim, carry and action pose (`STRETCH` lines).
- **A stale copy of a socket:** a script that keeps its own copy of an asset's socket (`Context::pocket` in `tools/character/animation/src/upper.rs`) goes stale when the asset changes. The tops stage moved the shoulder pockets 4 cm inboard, and the editor's aim put the butt 2.7 cm off the worn pocket while the script's gate said 0.5 cm. Measure on the asset (the engine gate), and print the asset's commit with the copy.

### Nanite readiness

Run `genos-meshcheck --nanite --asset-role <hero|prop|architecture|foliage>` (add `--json` for per-rule face and part IDs) on every virtualized asset before closing the stage:

- **7 Essential Rules:**
  1. **Density tier:** triangle density fits the declared `--asset-role` (`hero`, `prop`, `architecture`, or `foliage`) with no wasteful uniform over-subdivision.
  2. **No sliver triangles:** no long, thin high-aspect-ratio or acute-angle sliver triangles.
  3. **No hidden or overlapping internal geometry:** occluded interior faces, coplanar overlaps, and unneeded self-intersections are removed.
  4. **Real-world metre scale:** authored in true metres with uniform `1.0` instance scale (no non-uniform scale or `< 0.25x` / `> 4.0x` distortion).
  5. **Modular splitting:** large objects (for example, `> 16 m` bounding diagonal) are split into modular parts for culling and streaming.
  6. **Clean UVs for Lerp UV simplification:** clean chart seams and low distortion so cook-time simplification interpolates UVs cleanly across collapses.
  7. **Decoupled simple collision:** explicit simple collision shapes (box, sphere, capsule, convex hull, or `<= 256`-triangle proxy) exist in the `Sim` subset; the high-poly render mesh never enters physics or the headless server.
- **Nanite Foliage (UE 5.7 rules, `--asset-role foliage`):**
  - Author solid opaque leaf and needle assemblies (modular trunk, branch, spray, and leaf-cluster parts) rather than flat alpha-masked cards that cause pixel overdraw.
  - Drive motion with skeletal wind (bone weights and wood/leaf tags) instead of material World Position Offset (WPO).
  - Ship decoupled simple collision shapes for trunks and solid obstacles.

## 5. Report

- Write the fault list from `SKILL.md` (region, fault, severity, edit), worst first.
- Give the render paths and the numbers, and say which faults go to a later stage and why.
- Add each new fault you find to section 4 in the same PR.
