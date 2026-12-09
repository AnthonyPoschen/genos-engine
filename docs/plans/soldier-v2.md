# Soldier v2: a new U.S. Army soldier from a clean slate

Date: 2026-12-08.
Status: S0 done. S1 closed (2026-12-08). S2 done on `soldier-v2-s2` (#549). S3a done on `soldier-v2-s3a` (#550). S3b on `soldier-v2-s3b` (weights, sockets, kit bind, correctives). Left to S4 sculpt: the fine cheek planes (a faint shading from the nose wing toward the ear in the low side view), the toes and the face detail.
Spec: [assets/source/soldier/SPEC.md](../../assets/source/soldier/SPEC.md). References: [assets/source/soldier/CREDITS.md](../../assets/source/soldier/CREDITS.md).

## Goal

Build a new U.S. Army soldier character from nothing: a 5 to 6 million face sculpt master, baked to a game mesh of about 54,000 faces with 4096 PBR maps, on a new humanoid skeleton, with a new animation set and animator. The old soldier, the old skeleton, the old clips, the weapons and the material recipes are deleted in a parallel change. Two other streams rebuild the weapons and the material recipes. This stream owns the character: body, clothing and gear, the skeleton, and the animations.

A second goal is to test the skills (`skills/`) end to end. Each stage records where a skill was wrong, missing or misleading, and fixes the skill in the same pull request (`skills/session-retro/SKILL.md`).

## Interfaces with the other streams

| Stream | What this stream gives | What this stream takes |
|---|---|---|
| Materials | The recipe names in SPEC "Materials" | The recipes in `assets/materials/` under those names. Until they exist, S5 uses the part colours only. |
| Weapons | The `weapon` socket on the `weapon` bone; the `grip_r` and `foregrip_l` rule of `skills/humanoid/RIG.md`; the hand pose clip names `grip_r`, `support_l` | Rifle and pistol documents with `grip_r` and `foregrip_l` sockets, each with its own hand-pose clip set. Until they exist, S3 and A1 to A4 use a stand-in box "weapon" document with the same sockets. |

## Memory and run rules

- This machine has 30 GB. A 5 million face document takes about 6.5 GiB. Run each heavy job alone, under `systemd-run --user --wait -q -P -p MemoryMax=<N>G`. Never run two 5 million face jobs at once.
- Sculpt each part in its own document (at most 1.5 million faces, about 2.2 GiB). Two part sculpts can run at once (2 × 2.2 GiB). The bake run builds the master from the part documents and runs alone (MemoryMax 12G).
- Outputs go to `./genos-debug/soldier/<stage>/`, never `/tmp`.
- Pictures are headless: `render_view` in `mesh_do` (CPU), or a private Weston with lavapipe for the GPU viewer. Never open a window on the desktop.

## Where parallel work is safe

```
S0 refs+spec ─ S1 body ─┬─ S2a clothing cages (top, bottom, boots, gloves) ─┐
                        ├─ S2b hard kit cages (armour, helmet, eyewear, pouches, belt)
                        ├─ S3a skeleton fit ── S3b weights, sockets, slots ──┼─ A1..A4 animations
                        └─ S4 body detail sculpt (after S2a fixes the body form)
                                                                             └─ S4 kit sculpt (per part, 2 at once) ─ S5 bake ─ S6 review
```

- Before S1 passes, nothing else starts: every later part takes its form from the body.
- After S1: the clothing cages (S2a), the hard kit cages (S2b) and the skeleton fit (S3a) can run in parallel. They touch different documents.
- The S4 sculpts run per part. At most two at once (memory).
- The animations (A1 to A4) need S3b only. They do not wait for S4 or S5.

## Stages and gates

Each gate has picture checks (headless renders that a person or an agent looks at, with the paths in the log) and number checks (command replies). A stage is done only when every check passes. Record the numbers in the progress log.

### S0: references and specification (done in this change)

- Licence-safe references in `assets/source/soldier/references/`, each recorded in `CREDITS.md` (source URL, licence, author, change).
- `SPEC.md`: size, parts, budgets, UV plan, materials, slots, sockets, layer order.
- Gate: every reference file has a CREDITS row; budgets sum to 5 to 6 million (HIGH) and about 54,000 (LOW).

### S1: bare body base (game topology)

Build the bare body as one quad skin (replay lists: `tools/character/soldier_s1/`, run from `genos-debug/s1/` with `mesh_do body_cage.json <list>`): torso, neck, arms and legs from lathe tubes and grid-filled caps, the quad head template on the neck, the quad hand templates on the wrists (`add_template`), joined with `loop_bridge`, built on the +X side and mirrored with `symmetrize`. Save as `assets/source/soldier/body_cage.gmesh`.

Gate (all of `skills/humanoid/MESH.md` section 3):

| Check | Command | Pass |
|---|---|---|
| One skin island | `evaluate {body: "body", separate: [eye parts]}` | `skin_islands == 1` |
| No degenerate or folded faces | same | `degenerate == 0`, `folds == 0` |
| Few slivers | same | `sliver_fraction <= 0.02` |
| Closed and manifold | `describe` | no failures, 0 boundary loops |
| Joint loops | `evaluate` joint-loop check | 3 loops at each elbow, knee and wrist; rings at shoulders and hips |
| Height | bounds | 1.78 m ± 0.01 |
| Proportions and silhouette | `python3 tools/character/body_landmarks.py DOC.json` | every landmark width and depth within its tolerance (6 to 12 %) of the Richer plates 74 and 76 scaled to 1.78 m, cross-checked with ANSUR II |
| Silhouette IoU | `reference_score` | Recorded only. The threshold cut of the engraved Richer plates fills 67 % of the crop (the paper texture is as dark as the shading), so the IoU is not a valid gate on them. A clean mask image would make it one. |
| LOW budget | `describe` | body skin about 9,000 faces |
| Pictures | `render_view` front, 3/4, side, back, plus wire close-ups of the head, shoulders, hips, hands and feet; same-scale overlays on the front, side and back plates (`tools/character/plate_overlay.py`) | Read each PNG and judge by eye against the plates; write the fault list (`mesh-critique`); no `high` fault left |

### S2: clothing and gear cages (low)

For each slot of the default loadout: a low cage at its LOW budget, as an offset shell of the body (`select_duplicate`, `select_separate`, `select_shrink_fatten`) or a modelled hard part (lathe, prism, extrude) for the helmet, the eyewear, the buckles and the pouches. Each pouch type, the armour, the helmet and the eyewear are their own documents with their own sockets.

Gate:

| Check | Pass |
|---|---|
| `layer_check` at rest (body, all default slots) | 0 failing pairs |
| Clearances | every row of SPEC "Layer order" at or above its minimum, measured with `tools/character/layer_gaps.py` (the gap along each inner normal; `layer_check` with a short `reach` only finds the outer layer behind a vertex, it does not measure the gap) |
| Bare body after dressing | S1 `evaluate` still passes, with all slots hidden |
| Budget | each part within ±10 % of its LOW budget |
| Silhouette | front and side renders against the primary soldier references; IoU ≥ 0.80 dressed |
| Pictures | front, 3/4, side, back dressed; each slot alone; the helmet and pouch options |

### S3: skeleton, weights, sockets and slots

S3a: a new `assets/rigs/humanoid.skeleton` (new key) fitted to the body: the 57 bones of `skills/humanoid/RIG.md` (25 body bones, 30 finger bones, 2 toe bones) plus `weapon`, with tails, the bone groups `upper_body`, `lower_body`, `head`, `hand_l`, `hand_r`, and the joints at the SPEC heights. The `root` is on the floor under the pelvis.

S3b: bone heat weights (`auto_weights`), finger and toe rules, twist bones, `transfer_weights` to the cloth, rigid kit with `lock_part_bone`, DQS, the sockets and the slots of SPEC.

Gate:

| Check | Pass |
|---|---|
| `editor_asset_check` (or `genos-assets check`) | 0 findings; no `bone_not_in_skeleton` |
| Rig tests | the DQS volume test (≤ 5 % loss at 90 degrees forearm twist and 120 degrees elbow bend) on this body; no cross-finger or inner-thigh weight bleed |
| Range of motion | `render_view {clip, time}` of a test clip set (shoulder raise 90 degrees, elbow 140, knee 140, hip flexion 100, crouch): no candy-wrap, no collapse, no tear |
| Layers in poses | `layer_check {poses: sweep}`: 0 failing pairs that do not also fail at rest |
| Sockets | a stand-in weapon on `weapon`; `foregrip_l` within reach of the left hand in `aim_idle` |

### A1 to A4: animations (after S3)

The clips follow `skills/humanoid/ANIMATION.md` and the engine stages in `docs/systems/animation/plan.md`. They go in clip sets beside the new skeleton (`assets/anims/humanoid_*.clips`). The animator is `assets/anims/humanoid.anim`. The tests that show what the systems need are the fixtures of the parallel change (they replace `crates/scene/tests/feet_look.rs`, `crates/scene-program/src/rig_bridge.rs` and `crates/scene-program/src/held.rs` uses of the old files).

| Stage | Clips and data | Gate |
|---|---|---|
| A1 locomotion | `idle`, `aim_idle`, `crouch_idle`; `walk_*`, `run_*`, `crouch_walk_*` in 8 directions; `sprint`; turns `turn_l_90`, `turn_r_90`, `turn_l_180`, `turn_r_180` | Phase 0 is the left contact in every cycle; one cycle length per gait; speeds 1.4, 3.8, 6.0 m/s and stride = speed × cycle ÷ 2 (foot slide under 2 cm per step); seamless loops; feet never cross |
| A1 status (10 Dec) | Done: `idle`, `crouch_idle`, `walk`, `run`, `sprint`, `crouch_walk`, and `walk_*`, `run_*` in 8 directions (`tools/character/soldier_a1/`). Not yet: `aim_idle`, `crouch_walk_*` directions, the turns. | All 22 clips pass slide (under 1 cm per contact), speed (5 %), seam, phase, joint limits and leg capsules; the gates fail naive clips. "Feet never cross" is replaced by "leg capsules apart": at 1.4 and 3.8 m/s a strafe must cross over (see `skills/humanoid/ANIMATION.md`). |
| A2 status (10 Dec) | Done: `assets/anims/humanoid.anim` (base walk, run, sprint in 8 directions; `aim` and `crouch` stances; the turn in place; `carry` over the upper body at `hold`, under the aim, aim offset, reload and fire layers; hand layers; off-hand IK, feet, look) and the `carry` clip (`tools/character/soldier_a2/`). | 19 of 19 mannequin tests with the production animator. Gates (`mesh_snapshot_gates.rs`): carry keeps the left wrist on the rifle's `foregrip_l` with no IK (0.00 cm) walking, running, crouching; slide in blends 0.7 to 1.3 cm except next to the quick walk side-step (walk at 67.5 degrees 4.8 cm, at 112.5 degrees 3.5 cm, half crouched at 67.5 degrees 5.6 cm: not fixed); one-tick jumps under 2 degrees in every sweep except a `hold` step (13 degrees, the re-grip: not fixed). |
| A3 status (10 Dec) | Done: production clip sets `humanoid_aim`, `humanoid_combat` (`fire`, `reload`), `humanoid_hands`, `humanoid_m4` (`grip_r`, `support_l` and the vertical and angled foregrip poses), `humanoid_pistol` (carry, re-grip, aim and grid, fire, hand poses), and a new `aim_idle`, `carry` (the TC 3-22.9 low ready) and `regrip` in `humanoid_locomotion.clips` (`tools/character/soldier_a3/upper.py`); walk, run and crouch samples at 67.5 and 112.5 degrees; the animator's smooth fades, chest anchor, IK `yield_to` and transition `after`. | 21 of 21 mannequin tests with the production animator and clip sets. Eye within 0.4 cm of the sight line standing and walking, at the grid's corners; bore within 2 degrees; reload's left wrist 0.0 cm from the pouch point; recoil back within 0.06 degrees at 0.25 s; slide at 67.5 and 112.5 degrees 0.2 to 0.8 cm. Not fixed: half crouched at 67.5 degrees 1.6 cm; move_angle jumps 2.1 (walk) and 2.8 (run) degrees a tick; the off-hand IK on a `hold` step; the carrier's pouch socket, the pistol reload and the foregrip hand pose chosen by the fitted foregrip do not exist yet. |
| A3 round 2 (10 Dec) | The aim: head nearly upright (neck 19.5 deg forward, limit 20), right clavicle 11.5 back and 9.5 up (limits 12, 10), shoulder skin 6.8 cm under the eye (at least 6.5; r1 3.8), the butt 5.5 cm high in the pocket; the hips take 8 deg of the stance and up to 25 more at the low row (chest at most 32.5 deg forward of the pelvis; r1 58). The look yields to the aim; the carry's anchor yields to the crouch; off-hand IK bend hint and soft reach; the clips put the left wrist on the fitted (vertical) foregrip, whose set and socket choose the hand pose and IK target; a worn weapon's clip sets come first (the pistol plays its own aim); the pistol's `grip_r` turn and reload; the 112.5 deg samples and the half crouch at 67.5 blend within the gates. | 22 of 22 mannequin tests. Eye 0.08 cm from the sight line; smooth: aiming 0.27, re-grip 0.21, release 0.33 (gate 0.35); move_angle walk 1.45 deg a tick; half crouch 67.5 slide 1.47 cm; pistol wrist 17 (aim), 15 (carry). Not fixed: move_angle run 2.50 deg a tick at 83 deg (the 67.5 run swings the foot toe down, the side run does not); the pistol's support hand is open beside the face in the aim; the carrier's `mag_pouch_l` socket is not on soldier-v2-s3b (chest stand-in kept). |
| A2 upper body | aim grid (`aim_c` and 8 poses, 45 degree steps), `fire`, `reload`, `throw`, `hit_react`, `death_a`, `death_b` | Each starts and ends at `aim_idle`; the weapon forward axis is within 5 degrees of each aim; no leg keys |
| A3 hands, feet, animator | `relaxed_l`, `relaxed_r`, `fist_l`, `fist_r`; per-weapon `grip_r` and `support_l` (with the weapons stream); `foot_l_plant`, `foot_r_plant` curves and `foot_*_down` markers; `humanoid.anim` with `speed`, `move_angle`, `aiming`, `firing`, `reloading`, `aim_pitch`, `aim_yaw`, `grip`, `hold`, `feet`, `look`, the directional base, the aim, aim offset, reload, fire and hand layers, off-hand IK, foot IK and look | Plant curves 1 for about 60 % of a walk; `editor_anim_params` on a 0.15 m step: each ankle miss under 1 cm; `editor_anim_state` layer weights as set |
| A4 review | every clip on the dressed soldier | `render_view {clip, time}` at every key; `layer_check {poses: clips, summary: true}` 0 failing pairs; a full turn of `move_angle` with no crossed legs |

### S4: multires and detail sculpt (5 to 6 million faces in all)

Per part, in its own document: `multires_add` to the part's HIGH budget (SPEC), live mirror on until the asymmetry pass. Detail in this order: primary forms, secondary forms (muscle planes, cloth folds from the A-pose and gravity), tertiary (seams, stitching, MOLLE slots, boot tread, laces, pores, lips, lids). Wear and age detail last, from the primary references only.

Gate, per part:

| Check | Pass |
|---|---|
| Faces | within ±10 % of the HIGH budget; under the `max_faces` ceiling |
| Surface | `surface_quality` and `junk_report`: 0 folds, 0 degenerate |
| Projection | `project_all` of the LOW cage onto the sculpt: p95 distance under 3 mm, 0 folds, 0 boundary loops |
| Pictures | matcap and curvature close-ups of each named detail against its reference crop |
| Memory | peak under 1.5 GiB per million faces (`genos-mesh-scale` numbers) |

### S5: materials, bake and build at 4096

`set_part_material` on every master part (SPEC names), UVs and packing by the SPEC weights, then `genos-mesh-build soldier --materials assets/materials --size 4096` (alone, MemoryMax 12G).

Gate: every material has texels above 0; `default` has 0 texels; ORM blue only on metal parts; ray misses under 0.1 %; texel density of each region at 90 % of its target or more; `genos-assets check` 0 findings; a live GPU capture (headless lavapipe) of the textured character, dressed and bare, with Vulkan validation clean.

### S6: final review

- Against the references: front, side, back and 3/4 renders next to the primary references, cropped to the same scale.
- Against the old soldier: no screenshots of the old soldier are in git history (only its texture maps). Render the old document from commit `86ec4d9b` (`assets/meshes/soldier.json`) with `render_view` at the same views, and put the pairs side by side.
- All earlier gates run again on the final files.
- `session-retro`: skill fixes in the same pull request.

## Progress log

| Date | Stage | Summary | Numbers |
|---|---|---|---|
| 2026-12-08 | S0 | References (24 files, CREDITS.md), SPEC.md, this plan. | HIGH 5.9 M, LOW 54 k faces. |
| 2026-12-08 | S1 | Body cage `assets/source/soldier/body_cage.gmesh`: lathe torso and limbs, quad head and hand templates, mirrored, then shaped against the Richer plates with same-scale overlays (`tools/character/plate_overlay.py`, `tools/character/soldier_s1/overlay_views.sh`). Arms by ring profile (`tools/character/ring_profile.py`): deltoid cap, biceps, forearm taper. Head and neck lean forward 6 cm and the torso forward 2.8 cm (the side plate put the chest 5 cm ahead of the cage). Masses with `select_shrink_fatten`: pectorals, clavicles, sternocleidomastoid, obliques, rectus, glutes, scapulae, vastus, calves, malleoli, thenar and hypothenar pads; fingers curled at all three joints. Parts: `body` (root, all skin), `head`, `arm_l/r`, `hand_l/r` with finger parts, `leg_l/r`, `eyeball_l/r`. Renders and overlays: `genos-debug/soldier/s1/`. | 7,568 faces (7,184 skin + 384 eyes), all quads; `evaluate`: 1 skin island, 0 degenerate, 0 folds, slivers 1.59 % (in the head template), 0 boundary loops; height 1.779 m; 12 of 12 landmarks in range; foot 0.265 × 0.100 m. |

| 2026-12-08 | S1 (closed) | Third pass after user review. Shared templates fixed in `crates/meshkernel/src/templates/`: `base_head` cheekbone rows and the nose-base row strip evened, the side-of-face lock replaced by an ear-only lock, 30 Taubin passes on broad skin, a lighter jawline crease (cheek ridge 0.84 to 0.35 mm, test `base_head_cheeks_have_no_smear_ridge`); `base_hand` thumb rebuilt to adult proportions (metacarpal inside the thenar mass, tip beside the index proximal phalanx; test `base_hand_thumb_has_adult_proportions`). The body took the template change with `tools/character/refit_template.py`. Pot belly pulled back, pectoral line leading, lumbar hollow, sternal notch cut; arm root raised 2.8 cm and moved 6 mm in, deltoid cap rounded. | 7,568 faces, all quads; 1 skin island, 0 degenerate, 0 folds, slivers 1.61 %; 16 of 16 landmarks in range, now with acromion height 1.450 m, bideltoid breadth 0.526 m (A-pose), neck front length 0.108 m, head breadth 0.158 m. |

| 2026-12-08 | S1 (review) | Shoulder girdle rebuilt: the shoulder top lifted onto the plate's Epaule line (outline overlay along the shoulder line), a near-flat acromion shelf after a short trapezius, the neck base 7 % narrower, a clavicle ridge with a hollow under it, a lower pectoral border and an anterior armpit fold. Thumb measured on the body: tip +0.22 index lengths past the index base (before +0.44, past the PIP). Face: the umbrella-curvature probe passed (0.35 mm) on a head whose band was plain to see; replaced by a face-normal second-difference probe (`base_head_cheeks_have_no_band`), which fails the current head at 31.4 degrees (target under 20). Locks, crease weights, row spacing and feature-weighted smoothing did not remove the band; it follows the eye inset's lateral corner and needs a rework of the eye and temple rows of the cage. The test is ignored until then. | Shoulder breadth at the acromion line 0.431 m (plate 0.41; before 0.526 because the section cut the arms); acromion 1.472 m; 16 of 16 landmarks in range; 0 folds. |

| 2026-12-08 | S1 (review 2) | Head template: the outer orbital ring's lower lateral point turned a row of faces downward under the eye corner (the band's start); raised it, evened the cheekbone column slopes, softened the jawline row and dropped the jaw crease. Band probe 31.4 to 19.8 deg; `base_head_cheeks_have_no_band` is on. By eye the eye-corner fold is gone, but a soft streak from the nose wing and the eye toward the ear remains in the low side view: the rows fan from the face to the ear in one column of faces. Hand template: a transverse dorsal arch rounded down to the thumb side, and one bump over each metacarpal head on the knuckle rows. Shoulders: kinks at the deltoid front, the clavicle end and the pectoral box edge relaxed. | 7,568 faces; 0 folds; 16 of 16 landmarks; thumb tip +0.22 index lengths. |

| 2026-12-08 | S1 (review 3) | Option A: `base_head` gets a temple column between the lateral-orbit column and the ear column (8 columns a side, 28-vertex neck ring). The line detector `base_head_side_has_no_streak_line` (mesh-line kinks on the twice-subdivided head) failed the 7-column head at 22.7 deg and passes at 17.1; `base_head_cheeks_have_no_band` 18.9 deg. Body: the old head, the neck bridge rows and one torso top column a side removed (selections checked: 4 rows of 24 faces, 12 side cells, 28/28 bridge chains), the new head placed by the fitted placement (x 1.06, +0.06 z; 3.4 mm worst fit), bridged in 4 rows, the neck relaxed; the pectoral bulge flattened into a chest plane. | 7,692 faces (7,308 skin + 384 eyes), all quads; 1 skin island, 0 folds, 0 boundary loops; 16 of 16 landmarks; thumb +0.22 index lengths. |

| 2026-12-08 | S1 (closed) | Final bounded pass. Probes on the head as placed in the body (inverse placement x / 1.06, y - 1.535, z - 0.0599), before this pass: band 18.9 deg, line 17.1 deg, mouth corner to jaw 12.3 deg. Cheek planes: a probe-scored search on the template moved the mouth-corner column points of rows 4 and 5 by 2 to 4 mm (`base_head`); the body took the change with `tools/character/template_delta.py` (step `74_cheek_planes.json`). Neck: sternocleidomastoid ridges from the mastoid to the clavicle head and the sternal notch put back (step `75_scm_notch.json`), with the upper end kept low so the neck outline has no step. A faint low-side cheek shading from the nose wing toward the ear remains; S4 sculpt takes the fine planes. | Body head: band 17.9 deg (limit 20), line 17.1 deg (limit 18), mouth corner to jaw under 9.5 deg (not in the top list; was 12.3). 7,692 faces (7,308 skin + 384 eyes), all quads; 1 skin island, 0 degenerate, 0 folds, 0 boundary loops; 16 of 16 landmarks; thumb +0.22 index lengths. Pairs: `genos-debug/soldier/s1/pair_final_{face_35,face_flat,face_side,neck}.png`. |

| 2026-12-08 | S2 (started) | Branch `soldier-v2-s2` off the S1 body (`soldier-v2-s0-s1`). Order: the base layer (combat shirt, trousers) as offset shells of `body_cage.gmesh`, then the boots, the plate carrier, the helmet and the eyewear as modelled hard parts, then the belt and the pouches; each in its own document with the SPEC sockets. Gate: `layer_check` at rest and at the SPEC clearances, LOW budget per part within 10 %, dressed silhouette IoU at least 0.80. | Not started: no cage yet. |

| 2026-12-08 | S3a (started) | Branch `soldier-v2-s3a` off the S1 body (`soldier-v2-s0-s1`). A new `assets/rigs/humanoid.skeleton` with a new key: the 57 bones of `skills/humanoid/RIG.md` plus `weapon`, with tails and the bone groups, joints at the SPEC heights (shoulder ±0.184, 1.418; elbow ±0.374, 1.218; wrist ±0.554, 1.018), fitted inside `body_cage.gmesh` (`evaluate` fit: outside fraction under 5 %). It runs in parallel with S2: different documents. | Not started: no skeleton yet. |
| 2026-12-08 | S3a (done) | `assets/rigs/humanoid.skeleton` (key d1f9da7d3c1c4db2), 57 bones with tails and the five bone groups, fitted by `tools/character/soldier_s3a/fit_skeleton.py` from measurements of the body: limb joints from the lathe ring axes and sections, the spine on the S-curve at anatomical depths in front of the back skin (L3 6.5 cm, T7 7.5 cm, C7 6 cm), C1 under the ear canal, the fingers at the hand template's knuckle rings, the right side an exact mirror. `run.sh` fits, checks, binds (bone heat, then the RIG.md weight rules), renders the skeleton over the body and the poses, and measures. New `render_view {bones}` draws the skeleton. The mannequin animator, IK and held-weapon tests pass on a test mannequin built on this skeleton (`scene_tests.sh`). Renders: `genos-debug/soldier/s3a/skel_*.png`, `genos-debug/soldier/s3a/poses/`. | Joints inside the skin: 55 of 55, smallest clearance across the bone 5.6 mm (pinky DIP); mirror exact; body left/right clearance within 0.9 mm. Weights: 4 influences at most, 0 cross-finger and 0 cross-side vertices over 1 %. DQS, closed volume of the joint band posed over rest (each ring's area within): elbow 120 96.3 % (98.4 to 101.0 %), forearm twist 90 99.6 to 100.2 % (100 %), deep squat knee 97.2 / 99.2 %, shoulder raise to horizontal 107 % (bulge), fist 101 to 103 % (97 to 102 %). Fails, body proportion: upper arm 0.252 m (80 % of ANSUR II), forearm 0.295 m (111 %), clavicle 0.213 m (124 %, the chest leads the shoulders by 11 cm); rest bends elbow 11.2 deg, knee 0.6 deg. |

| 2026-12-08 | S1 (fix after S3a) | The S3a skeleton fit measured the elbow 5 to 6 cm too high and the shoulder joints 11 cm behind the sternal notch. `tools/character/soldier_s1/arm_fix.py` (step `76_arm_fix.json`): the upper-arm lathe rings slide along the upper-arm axis and the forearm rings are re-laid from the new elbow to the unchanged wrist, so the elbow loops move as a set; the girdle moves 5.6 cm forward at the shoulder joint, fading to 0 at the wrist, with the torso around the arm root following over 12 cm. Knee rings 1 cm forward (step `77_knee_forward.json`): the side outline moved onto the plate's knee. `body_landmarks.py` now checks segment lengths. The clavicle (sternoclavicular joint to glenohumeral centre) cannot reach 0.15 to 0.17 m while the joint sits 0.1975 m out (the acromion line of the 0.431 m shoulder breadth): 0.183 m is the floor at zero depth offset. | Upper arm 0.252 to 0.296 m, forearm 0.295 to 0.246 m, clavicle 0.213 to 0.190 m, thigh 0.425 m, shin 0.400 m; 16 of 16 landmarks and 5 of 5 segments in range; 1 skin island, 0 folds. Pairs: `genos-debug/soldier/s1/pair_arm_{front,side,35}.png`, `pair_shoulder_top.png`. |

| 2026-12-09 | S2 | Low cages on the S1 body in `assets/source/soldier/dressed_cage.gmesh`, built by `tools/character/soldier_s2/run/build.sh`. Cloth (trousers, coat, boots, hair, knee pads, belt, cargo pockets) as offset shells of the body faces (`kit.py`: duplicate, separate, subdivide, shrinkwrap at the offset, taubin, straightened rims, solidify where it has thickness), pushed out to each clearance with `layer_gaps.py --fix`. Hard kit as generated documents: the helmet a quad-sphere dome fitted over the hair with a high-cut rim, chin strap, NVG shroud and rails (`helmet.py`); the eyewear a wrapped lens and temple arms (`eyewear.py`); pouches, hydration carrier and holster as rounded boxes with lids (`pouches.py`), placed on sockets measured on the armour; sleeve pockets, shoulder pads, side panels and boot soles laid on the surface by rays (`patches.py`). Gloves by `glove_fit.py` (a plain normal offset folded in the finger webs). `layer_check` changed: a vertex is through only when no surface of its own part lies between it and the outer layer; the old rule failed 14 pairs, all self-occlusion (table in #549). | `layer_check` at rest: 0 of 190 pairs fail. Every part within 10 % of its LOW budget (kit 38,840 faces + body 7,692). Clearances: every SPEC row at or above its minimum except the glove finger webs (68 vertices under 2.5 mm, fingers closer than two glove thicknesses) and 2 chin-strap vertices at 0.9 mm. Bare body `evaluate`: 1 skin island, 0 folds. Not done: the silhouette IoU against the references, and the helmet and pouch option cages. |

| 2026-12-09 | S2 (contact pass) | User review: kit hovering, glasses wrong, helmet items hovering. Rebuilt every cage on the S1 body with the question-mark ears (c8425686, then 914f7564). New gate `tools/character/soldier_s2/contact.py` (share of each mounting face within 2 mm, largest and smallest gap); it fails the rejected kit (0 of 15 items). Pouches, carrier and holster seated flat at 1.8 mm (`conform.py`, `contact.py --fix`); MOLLE webbing rows and straps, belt loops, a holster leg strap (`straps.py`); helmet items bent onto the shell and a counterweight, a ring-cut rim, the chin strap in front of the ears (`helmet.py`); eyewear on the nose bridge, lens along the brow, arms over the ear root and behind the ear (`eyewear.py`). Regions `feet`, `hands`, `forearm_l`, `forearm_r`, `hair_top`, slot shape `ear_tuck` and the option effects (`regions.py`, #552). Head-dependent fits (helmet round the ears, eyewear, hair) are provisional until the new head template lands; they re-run with `build.sh`. | Contact: 13 of 23 rows pass; all 9 pouch/carrier/holster items at 1.4 to 1.8 mm median except `pouch_side_r` (97 %, min 0.2 mm); helmet items 100 %, max 1.8 mm; nose pads 1.6 mm. NOT passing: 7 strap rows (50 to 70 %), temple arms (median 2.2 mm). layer_check rest: 12 of 190 pairs fail (was 0). Budget: every part within ±10 %. |
| 2026-12-08 | S3a (re-fit) | The S1 fix (#543 at 1ac9900e: elbow rings 4.7 cm down, girdle 5.6 cm forward, knee rings 1 cm forward) merged; `tools/character/soldier_s3a/run.sh --write-skeleton` refitted the skeleton (same key). The clavicle check takes 15 % (0.19 m accepted: with the shoulder joint 0.1975 m out and the sternoclavicular joint 0.025 m out, about 0.183 m is the least it can be). Renders: `genos-debug/soldier/s3a/skel_*.png`, `genos-debug/soldier/s3a/poses/`. | Lengths against ANSUR II: upper arm 0.296 m (94 %), forearm 0.246 m (93 %), hand 0.198 m (101 %), thigh 0.410 m (94 %), shin 0.410 m (99 %), foot 0.274 m (100 %), clavicle 0.190 m (110 %): all pass. Rest bends: elbow 11.8 deg (over the 5 to 10 deg rule), knee 3.2 deg (11 mm ahead of the hip-ankle line). Joints 55 of 55 inside, smallest 5.6 mm; mirror exact. DQS joint volume, left / right: elbow 120 95.2 / 97.3 %, forearm twist 90 100.2 / 99.6 %, deep squat knee 95.4 / 97.5 %, shoulder raise 107.2 %, fist 101 to 103 %. Mannequin tests on the rig: 17 of 17. |

| 2026-12-09 | S3a (symmetric bind) | Bone heat on the mirrored body gave the left side 2 % less elbow and knee volume than the right: quads were fanned from their first corner, and `symmetrize` starts every mirrored face at another corner; a centre-line vertex tied between `_l` and `_r` bones at the 4-influence cut went to `_l` by name. The kernel now cuts a quad along its shorter diagonal and drops tied bones at the cut; `pose_check.py` measures a quad's volume over both diagonals. | Weights match their mirror within 1e-6 (`humanoid_rig.rs`, `bone_heat_mirror.rs`). DQS joint volume, left = right: elbow 120 96.4 %, forearm twist 90 99.9 %, deep squat knee 96.4 %, thigh 103.9 %, shoulder raise 106.6 %, fist 101.2 to 103.2 %. |

| 2026-12-09 | S1 (fingers) | Fingers spread for the glove (decision on #549): `tools/character/soldier_s1/finger_spread.py` (step `78_finger_spread.json`) turns each finger away from the middle of the hand, 2.5 mm a neighbour, from 2 cm past the knuckle (the palm does not move). | Smallest finger gaps 7.0/7.3/8.3 mm to 9.5/9.8/10.2 mm (index-middle, middle-ring, ring-pinky); 16 of 16 landmarks, 5 of 5 segments; 1 skin island, 0 folds. Pair: `genos-debug/soldier/s1/pair_finger_spread.png`. |

| 2026-12-09 | S1 (ears) | User review: the ears were flat discs, then an oval dish. `base_head` ear rebuilt on the grid's ear hole from a question-mark outline: front edge joined along its height, helix over the top and back only, scapha, antihelix ridge, crus, tragus, antitragus, a concha low and forward; each ear its own UV island. Tests `base_head_ear_reads_as_an_ear` and `base_head_ear_is_shaped_like_an_ear` (the dish fails at upper/lower width 1.01). The body took the ears in place (`tools/character/soldier_s1/ear_swap.py`, step `79_ear_swap.json`). NOT FIXED: a faint band across the back of the head at ear height, from the template rows (back line probe 18.1 before the ears, 16.3 now); a corner fix that brought it to 12.1 folded the front of the ear and flipped UV faces, so it goes to S4. | 1 skin island, 0 boundary loops, 0 folds past 155 degrees (all folds past 100 are in the grooves behind the ears); 16 of 16 landmarks, 5 of 5 segments. Pair: `genos-debug/soldier/s1/pair_ear.png`. |
| 2026-12-10 | S2 (round 4, final head) | Merged the final head v2 (ec55b197) and rebuilt every cage. Chin strap cup under the front of the chin, each ribbon edge on its own ray (6 neck vertices 30 mm through: fixed). Hair at the ear root: `ear_tuck` fades in over 10 mm from the ear vertices that stay (the fold beside them tilted their normals). Leg strap: an open band over the trousers from the holster's back edge to its front edge, over the cargo pocket's top. `contact.py --fix` moves toward the nearest mount point (twice for the cummerbund). Nose pads 2.7 mm. Result: `layer_check` 0 of 190, contact 19 of 20 (`strap_holster` 44 % within 2 mm, max 5.3 mm: NOT FIXED), budgets within ±10 %. |

| 2026-12-10 | S3a (re-fit on the final body) | The final S1 body (`soldier-v2-s0-s1` at ec55b197: head v2 at real size with eyeballs and new ears, smoothed torso, elbow, shoulder and knee fixes, finger spread) merged; `run.sh --write-skeleton` refitted the skeleton (same key). The head is now its own part beside `body`: `meshgeom.Skin` takes every vertex but the eyeballs (the head joint was measured outside a skin with no head). The ear canal is the deepest floor of the concha (the old side-band mean now falls on the helix, 1 cm back). New weight rules: the ears on `head` alone, the neck fades out of the head part over 3 cm above C1. `weights_report.py` checks the ears and the weight mirror. Renders: `genos-debug/soldier/s3a/sheet_rest_v2.png`, `sheet_pose_v2.png`. | C1 at y 1.622, z 0.029 (canal 1.652, 0.039); neck 0.155 m, head (C1 to crown) 0.165 m. Lengths unchanged: upper arm 0.296 m (94 %), forearm 0.246 m (92 %), hand 0.198 m (101 %), thigh 0.410 m (94 %), shin 0.410 m (98 %), foot 0.274 m (100 %), clavicle 0.190 m (110 %). Joints 55 of 55 inside, smallest 5.6 mm (pinky DIP), head 47.9 mm; mirror exact. Eyeballs 772 of 772 and ears 2,842 of 2,842 on head alone; weights match their mirror within 6.3e-15. DQS joint volume, left = right: elbow 120 96.4 %, forearm twist 90 99.9 %, deep squat knee 96.4 %, thigh 103.9 %, shoulder raise 106.7 %, fist 101.2 to 103.0 %. `humanoid_rig` 2 of 2 (its mirror-twin lookup now falls back to the nearest vertex when a coordinate sits on a rounding boundary); mannequin tests on the rig 17 of 17 (weapon socket -0.609728, 0.940439, 0.131846; 27.458, 31.422, -3.877). NOT FIXED: rest bends elbow 11.8 deg (over 5 to 10), knee 3.2 deg. |

| 2026-12-10 | S3b | Branch `soldier-v2-s3b` (S2 cages merged with the S3a skeleton). Neck: the neck bone (C7 to C1) was 0.155 m with C7 at the acromion height; ANSUR II (cervicale 0.231 m and tragion about 0.13 m under the vertex) puts C7/T1 about 9 cm under the atlanto-occipital joint, so C7 moved from 1.475 to 1.530 m and `check_skeleton.py` checks the neck (the old fit fails at 152 %). Body weights: new rule, the thigh off the waist (heat gave the belly 50 % thigh at the belt line). `dressed_cage.gmesh` bound by `tools/character/soldier_s3b/run.sh` (`bind.py`): the skeleton linked, the S3a body weights, `transfer_weights` from the body to every cloth and strap part, `smooth_weights` (2 steps), `lock_part_bone` for 18 rigid parts (helmet shell, rails, counterweight, NVG shroud, lens, nose pads, plates, pouches, hydration carrier, holster), straps on their anchor bones (belt, shoulder straps, cummerbund panels, knee pads, eyewear arms; the chin strap rides the skin), glove fingers and limb sides as on the body, the x-mirror on twins, and layers under rigid kit on its bone (footprints measured on the skin). Sockets on bones: `weapon` (`weapon`; -0.609728, 0.940439, 0.131846; 27.458, 31.422, -3.877), `holster` (`thigh_r`), `back` (`chest`), `helmet` and `eyewear` (`head`), the pouch sockets. Kernel: `add_corrective_shape {base}` records a bone corrective from a checkpoint. Correctives (`correctives.py`: delta mush, cloth on its skin point, layer push, 24 shapes) raised the failing pairs 16 to 20 and left lumps; not in the document (NOT FIXED). Renders: `genos-debug/soldier/s3b/renders/s3b_dressed_poses.png`, `s3b_before_after.png`, `ba2_correctives.png`. | Neck 0.094 m (92 % of 0.102 m); 55 of 55 joints inside; body pose volumes unchanged (elbow 120 96.4 %, knee 96.4 %, shoulder 106.5 %). Bind report: 50,457 of 50,457 vertices weighted, at most 4 influences, 18 rigid parts on one bone, 0 glove cross-finger, 0 limb cross-side, 14,709 twin pairs mirrored within 1.8e-4. Layer check (worn: hides and ear_tuck): rest 0 of 190; the 10 range-of-motion poses 7 pairs (first bind 20); with aiming down and up 19; extreme 18; test clip keys 26; one-bone sweep 39. Contact 23 of 23 at rest. `genos-assets check` 0. Mannequin tests on the rig 18 of 18. |

| 2026-12-10 | S3b (round 2) | Decisions on #560. Covered skin and covered cloth are slot hides (`bind.py` `COVER`): a vertex is covered when a ray along its normal meets the garment within 5 cm, less one ring at the edge (collar, cuffs, boot tops stay drawn); skin regions `torso_cover`, `arm_cover_l/r`, `leg_cover_l/r` (coat, trousers, boots), cloth regions such as `trousers_under_coat`, `coat_under_armour`, `belt_under_armour`, `armour_under_<pouch>`. The carrier's arm opening (the closed shell where it passes the arm root) takes 60 % of the skin's clavicle and upper-arm weights, falling off over 5 cm; the coat under it near the opening goes to chest. The waist band (y 0.95 to 1.25) gives every soft layer its skin's weights. Hand-scripted waist tuck correctives (spine and chest driven) and the automatic ones made the layer check worse and are not in the document. | 10 range-of-motion poses: 6 failing pairs (first push 7; first bind 20): helmet over the neck skin at a 60 degree head turn 5.8 mm, coat under the carrier's shoulder opening at a 90 degree raise 34.8 mm, side pouches over the carrier 5 to 6 mm, trousers under the belt in a crouch 38 mm (5 vertices), trousers under the holster 0.7 mm. Normal with aiming down and up: 8 (first push 19). Extreme 6 (was 18), test clip keys 15 (26), sweep 23 (39). Rest 0, contact 23 of 23, bind report PASS, `genos-assets check` 0. Renders: `genos-debug/soldier/s3b/renders/s3b2_dressed_poses.png`, `s3b2_before_after.png`. NOT FIXED: shoulder opening, the waist when aiming down (belt over trousers 48 mm, side pouches over the carrier 35 to 46 mm), head turn under the helmet; a crease in a sleeve shows its inside over hidden skin. |

Sign-off (2026-12-08): separate toes and the face detail move to S4. The feet are inside boots in the default loadout.

S1 open items (`mesh-critique`):

| Region | Fault | Severity | Decision or edit |
|---|---|---|---|
| Toes | One toe mass with a big-toe groove; no separate digits. A cage at 1.5 cm spacing cannot hold toes: separate extrusions made 28 folded edges, a loop cut ran round the whole body, a local subdivide left 80 triangles. | medium | Sculpt the toes in S4 on the multires level (4× density). The bare feet are inside boots in every default slot. |
| Face | The head template is generic: open lip slit, stub ears, a flat brow. | medium (cage), high for S4 | S4 face sculpt; ears by the ear recipe in `mesh-editing`. |
| Chest | The lower pectoral border is a soft shelf, not a crease. | low | S4 detail pass. |
| Armpit, crotch | 3- and 5-poles where the bridges meet the grid corners. | low | Slide them in S4 if they pinch in the S3 range-of-motion renders. |

S3a open items:

| Region | Fault | Severity | Decision or edit |
|---|---|---|---|
| Arm | The body's elbow loops are 5 to 6 cm high: upper arm 0.25 m, forearm 0.30 m (ANSUR II 0.31 and 0.26 m). The rig follows the loops. | high | Done: elbow rings 4.7 cm down (#543 1ac9900e); re-fit upper arm 0.296 m, forearm 0.246 m. |
| Shoulder | The sternoclavicular joint is 11 cm in front of the shoulder joint (clavicle bone 0.21 m). | medium | Done: girdle 5.6 cm forward; clavicle bone 0.190 m, accepted (0.15 to 0.17 m cannot be reached with the joints 0.1725 m apart in x). |
| Knee | The body's legs are straight: with the knee axis at half the knee depth the rest bend is 0.6 deg (knee 1.6 mm ahead of the hip-ankle line). Two-bone IK still gets a forward bend plane. | low | Done: knee rings 1 cm forward; rest bend 3.2 deg. |
| Shoulder | Arms raised overhead (about 127 deg from the side) pull the flanks into a lat wing; to horizontal it reads well. | medium | Decided: S3b corrective shapes, or S4. |
| Weapon | The `weapon` bone head (the closed-grip centre) is 9.5 cm along the hand from the wrist, 1.2 cm to the little-finger side, 2.5 cm palmar; the turn is the test fixture's. | low | Decided: S3b sets the `weapon` socket on the body document from these values, (-0.610, 0.940, 0.131), Euler (27.8, 31.2, -3.75); confirm with the weapons stream in A3. |
| Tests | The engine's mannequin animator, IK and held-weapon tests (17) run on the test skeleton in CI. | low | Decided: no second mannequin in CI. `tools/character/soldier_s3a/scene_tests.sh` is the local check on the new rig: it builds a test mannequin on `assets/rigs/humanoid.skeleton`, swaps it in for the run, and puts the fixture back. Run it after a skeleton change. |

S3b open items:

| Region | Fault | Severity | Decision or edit |
|---|---|---|---|
| Elbow | At 120 degrees the biceps skin came 19 mm through the sleeve (30 mm at 140). | medium | Done (round 2): the covered skin is hidden. A deep crease shows the sleeve's inside. |
| Shoulder | At a 90 degree raise the coat comes 35 mm through the plate carrier's shoulder opening (49 mm overhead), after the opening took arm weight and the covered coat was hidden. | medium | NOT FIXED: a corrective sculpted by hand in a modelling session. |
| Waist | Aiming down and up (spine 22 and chest 32 degrees) folds the trousers, the coat, the belt and the carrier's lower edge into one another (up to 48 mm). | medium | NOT FIXED: spine-driven correctives sculpted by hand, or a carrier lower edge that floats over the belt. |
| Groin, knee | Deep squat: skin 26 mm through the trousers; crouch 11 mm at the lower belly. | low (extreme) | NOT FIXED. |
| Correctives | The automatic correctives made the layer check worse (16 to 20 pairs). | medium | `correctives.py` stays as a tool (`run.sh --correctives`); next stage sculpts each shape by hand. |
| Arms overhead | The lat wing of S3a is now the shoulder layering above. | medium | As Shoulder. |
