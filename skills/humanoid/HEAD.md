# Humanoid head: build it from photographs and measurements

Use this file when you build or change a human head (the `base_head` template or a character's head). The v2 template (2026-12-09) is the worked example: `tools/character/head_template/design.py` writes its cage, `assets/source/head/` holds its references and numbers.

## 1. Get the references and the numbers first

- **One primary set**: a matched front and side photograph of one adult, one session, neutral face, clean-shaven, nothing across the features (`mesh-references`). Government identification photographs (a National Archives inmate card, for example) are public domain and give this. Record the licence in `CREDITS.md`.
- **Structure-only references**: an anatomy plate (Gray's figure 904 for the ear). Use them for how a part is built, not for its size.
- **Published sizes**: ANSUR II (the public CSV; take the men near the character's stature) and the Farkas norms. Write each target with its source in `MEASUREMENTS.md`.
- **Trace the photographs**: the side profile with `tools/character/head_template/trace_profile.py` (the threshold must include the lit nose bridge: 200 on a 217 backdrop, 175 lost the bridge), the lower-face outline by hand on a gridded, auto-contrast crop. Store sizes as fractions (pupil-to-chin height, interpupillary breadth), so the photo's scale does not matter.

## 2. Write the checks, and make them fail on the head you have

- `face_measure` (`crates/meshkernel/src/face_measure.rs`, example `face_measure`) reads the surface (one more subdivision): the midline profile and its landmarks (g, n, prn, sn, ls, sto, li, sm, pg, gn), the depths from rays cast from the front and the side, the eyeball, the lid margin, the alar groove, the philtrum, the temple hollow, the ear's ridges over its own plane, and the outline scores against the photographs.
- The test `every_face_check_fails_on_the_old_head_except_the_guards` (`crates/meshkernel/tests/head_proportions.rs`) keeps the calibration: every gate failed on the 2026-12-08 head; the guards (sizes it already had right) are listed.
- The old head looked wrong because of numbers you can see: face height 99 mm (norm 121), interpupillary 52 mm (64), glabella only 9.5 mm ahead of the cornea (13 to 24), no eyeball, no alar groove, no philtrum, a nasofrontal angle of 154 (115 to 145). A short face under a full cranium reads as a child or a mask.
- A check can pass for the wrong reason. The first alar-groove probe gave 0.93 mm on a nose with no ala; the probe that gates now (a 2.5 mm second difference, 1.3 mm or more) fails it. The first fissure probe read the visible eyeball and missed the canthi; it now reads the lid margin part.

## 3. Build the cage from the targets

- Put the targets in the design script as surface points, then the cage points. A convex cage point sits 3 to 5 mm outside its surface target (the nose tip, the chin), because the subdivision pulls it in. Run `face_measure`, read the misses, move the cage, run again.
- **Eyes**: a real eyeball sphere (radius 12 mm, a 1 mm cornea dome) in its own part; five lid rings: crease, lid fold, lid front, lid margin, and a tuck that turns back into the socket behind the eyeball. The upper lid sits 3.4 mm off the ball, the lower lid 1.2 mm. Keep the rings in order at the canthi (crease outside fold outside front outside margin); crossed rings fold the faces and flip their UVs. Cut the eye's UV island along the crease ring: in the head's island the socket stretched faces 130 times.
- **Nose**: a straight dorsum from a sellion 7 to 8 mm behind the glabella; the tip 4 mm proud in the cage; the nostril rim and cavity on the underside so the nostrils face down; the alar-facial groove at the c1 column.
- **Mouth**: philtral columns 4.5 mm off the midline, with creases on the columns and down the groove (without them the subdivision fills the groove); the vermilion border is the upper lip's most forward point; the lower lip's fullest point near its border; the corners 20 mm behind the midline.
- **Ear**: build it from a traced side view of a real ear, not from rings. Concentric rings round the concha (helix, scapha, antihelix, fossa, all closed round the front) measured every ridge and still read as rings round a funnel: the user called it "really really bad".
  - Trace one clean side photograph (`assets/source/head/ear_lateral.csv`): the outline, the concha rim, the crest lines of the antihelix with its superior crus, the inferior crus and the helix crus, and the landmarks of Gray's fig. 904 (add the incisura anterior between the tragus and the crus root). Check the tracing with an overlay before you use it.
  - Topology (`design.py` `ear_cage`, `head.rs` `add_ear`): 24 spokes from the cavum to the outline; loops cross them. Behind the ear: the attachment (12, on the skull under the concha's back wall), the back of the concha wall, the back of the scapha, the back of the helix. Round the rim: edge, crest, inner lip. On the front: nine loops evenly down to a 12-vertex floor. The 12-to-24 steps are pentagons. The relief is a height field per vertex (ridge lines, bowl, bumps), so features do not follow the rings.
  - Point each even spoke part of the way (0.3) toward its head-grid hole vertex. With spokes picked by arc length only, the skin rings between the hole and the ear twisted.
  - On the attached front, make the ear's edge a ramp of the back loops just inside the outline. Back loops laid on the cheek (or a raised skin fillet there) stood up as a fin along the whole front and folded faces past 170 degrees.
  - Keep every back loop at least 2 mm under the front surface above it, and the skin fillet behind the ear at 1 mm (it was 3 mm, over an attachment at 0.8 mm): a back loop over the front made a spike at the helix root.
  - The front of the ear has no root edge: the tragus and the helix crus run into the cheek. Keep the attached front edge's loops level with the cheek and out of the head smoothing's lock (`ear_skin_l`); clamp a back loop under the front surface only where the ear stands free (on the attached edge that clamp dug a 0.7 mm groove, a ring round the root); cap the front band at the edge's height except at the tragus and the crus root. Gate: `front root: no groove` (0.15 mm or less, rows tragus to helix crus).
  - Make the canal's mouth the deepest point (a dimple behind the tragus): the concha checks look for the floor there.
  - Gate: `tools/character/head_template/ear_gate.py DOC.json [--offset X Y Z] --png OUT.png` (outline IoU and distance against the tracing; ridges and grooves at the landmarks; horizontal sections behind the ear for the cranioconchal angle and the scaphoconchal turn; the lower lid against the eyeball). Concentric rings pass the ridge checks (rings put a ridge everywhere); the ring ear failed the outline, the open incisura, the antitragus, both back angles and the lid.
- **Lower lid**: keep the lid's fold ring off the eyeball at the inner corner too (at most 1.5 mm behind the margin, not 4 mm): the subdivided lower lid went 0.8 mm into the eyeball and the ball showed through under the lid. Gate: lid skin 0.05 mm or more over the eyeball, margin within 0.5 mm of it.
- Keep the topology contract: 8 cage columns a side, the 28-vertex neck ring, the eye and mouth loops and the ear root ring. A body then takes a new head with `tools/character/soldier_s1/head_v2_swap.py`: delete the old head, its eyeballs and the top row of the neck bridge, place the template at the old offset, and bridge the rings.

## 4. Look, and record what is not fixed

- Render front, 3/4, side and a low side, flat-shaded, curvature and wire, as one contact sheet per round, and a before/after pair on the body (`genos-debug/head/scripts/pair.py`).
- Not fixed at cage density on the v2 head (S4 sculpt): the lips read as two bars; the subnasale is 6.8 mm off the photo profile; the ear's front edge still shows a soft highlight band in the curvature render (no groove); the concha floor shows the spokes' pole as a faint spiral; the medial canthus has no caruncle, so a dark wedge shows at the inner corner of the eye.
- Ear renders: side straight at ear height, 3/4 front, 3/4 back and back, clay, flat and curvature, on one sheet per round (`tools/character/head_template/ear_views.py DOC.json OUTDIR LABEL`).

## Torso outline (found on the same body)

- A "slight step" in a plan becomes a hard step at cage density (rows 3 to 5 cm apart). The S1 torso's side profile was a polyline: a point on the pectoral, a dent under it, a step at the rib edge, lumps down the belly. Its landmark widths and depths all passed.
- The gate `tools/character/torso_profile.py` reads the outline: the kink along the side outlines and the front midline (12 degrees), bumps on the front (3 or fewer), and the face-normal band across rows on the chest and belly (20 degrees). It failed the S1 body at 35.4 and 75.7 degrees.
- `tools/character/soldier_s1/torso_smooth.py` lays the front and back into smooth masses (Gaussian depth, sigma 2 cm across and 2.5 cm down, faded at the region edges and at the turn onto the sides). Two passes took the S1 torso to 8.6 and 15.0 degrees. The pectoral is now a broad soft plane; add a rounded lower border in the S4 sculpt, not with cage steps.
