# Humanoid rig: the standard skeleton, weights and sockets

Use these bone names and this hierarchy for every humanoid. The shared humanoid `.skeleton`, its bone groups (the layer masks), the hand poses, and the IK chains all name these bones. A rig that keeps them needs no per-character data.

The production skeleton, clip sets and characters are being rebuilt from a clean slate (a new soldier). Until they land, the engine's test fixtures show every format: the skeleton `assets/test/rigs/test_humanoid.skeleton`, the clip sets and animator in `assets/test/anims/`, and the rigged test mannequin `assets/test/meshes/test_mannequin.json` (built by `crates/meshkernel/examples/test_fixtures.rs`). They are for tests, not game art.

## The standard skeleton

`_l` and `_r` are the character's own left and right. The character faces +Z, with +Y up.

| Bone | Parent | Head (the pivot) |
|---|---|---|
| `root` | none | On the floor, under the pelvis. It carries the whole body. |
| `pelvis` | `root` | On the centre line, above the hip joints and below the top of the sacrum (the soldier: 5 cm above the hip joints, 2 cm behind them). |
| `spine` | `pelvis` | At L3, the small of the back. |
| `chest` | `spine` | At T7, behind the sternum. |
| `neck` | `chest` | At C7, the base of the neck. |
| `head` | `neck` | At C1, under the skull, behind the ear line. |
| `clavicle_l` / `_r` | `chest` | At the sternoclavicular joint, beside the top of the sternum. |
| `upper_arm_l` / `_r` | `clavicle_*` | At the centre of the shoulder ball (glenohumeral joint), not at the top of the deltoid. |
| `upper_arm_twist_l` / `_r` | `upper_arm_*` | Halfway along the upper arm. |
| `forearm_l` / `_r` | `upper_arm_*` | At the centre of the elbow, slightly back of the crease. |
| `forearm_twist_l` / `_r` | `forearm_*` | Halfway along the forearm. |
| `hand_l` / `_r` | `forearm_*` | At the centre of the wrist. |
| `thumb_1_l` / `_r` | `hand_*` | At the thumb's base joint (carpometacarpal), low on the palm near the wrist. |
| `thumb_2_l`, `thumb_3_l` / `_r` | the previous thumb bone | At the next knuckle. |
| `index_1_l` / `_r` | `hand_*` | At the base knuckle (metacarpophalangeal). |
| `index_2_l`, `index_3_l` / `_r` | the previous finger bone | At the middle and the end knuckle. |
| `middle_*`, `ring_*`, `pinky_*` | as `index_*` | As `index_*`. |
| `thigh_l` / `_r` | `pelvis` | At the centre of the hip ball, inside the groin crease, not at the side of the hip. |
| `shin_l` / `_r` | `thigh_*` | At the knee's centre of rotation, through the femoral condyles: at half the knee's depth, not just behind the kneecap. |
| `foot_l` / `_r` | `shin_*` | At the centre of the ankle, between the two malleoli. |
| `toes_l` / `_r` | `foot_*` | At the ball of the foot. |

That is 24 body bones (with `root`), 30 finger bones (5 digits, 3 bones each, per hand) and 2 toe bones, plus the `weapon` bone: 57 in all. (Before 2026-12-08 this line said 25 body bones; the table has 24.) `assets/rigs/humanoid.skeleton` (the soldier v2 rig), the test skeleton and the test mannequin have all of them.
- **Place finger joints at the template's knuckle rings, not by length.** On a body built from the quad hand template (one subdivision), count rings out from each finger part's root ring by edge steps: PIP at ring 12 and DIP at ring 18 (the template's dorsal crease rings), the end bone's tail at ring 24. Put the MCP at ring 1, under the knuckle bump on the palm's last row (the metacarpal head); the template's MCP crease ring (4) is 1.5 cm out on the proximal phalanx. Thumb: MCP at ring 6, IP at ring 14, and the CMC 4.6 cm back from the MCP along the line from the thumb part's root ring (inside the thenar mass). The old rule (joints at 0, 45 and 75 % of the finger part's principal axis) fails on curled fingers: the axis of a curled finger is not the finger. `tools/character/soldier_s3a/fit_skeleton.py` does this.
- **Bones have no roll.** A genos bone is a head, a tail and a parent: its rest frame is the world's axes, and a clip key is world-axis Euler degrees (X, then Y, then Z) about the bone's head, composed down the hierarchy. There is no roll to set or keep consistent. What makes mirrored clips work is an exact mirror: each `_r` bone's head and tail are its `_l` twin's with x negated; then swapping `_l` and `_r` and negating the Y and Z angles ([ANIMATION.md](ANIMATION.md)) gives the mirrored pose. Fit one side and mirror it; do not fit both sides.
- **Look at the joints.** `render_view {bones: true}` (or a list of bone names) draws the bones over the render through the skin, posed by `clip` and `time` when given: `_l` blue, `_r` red, the rest yellow; a stretch behind the skin is half strength. Render front, side, the hands with `part: hand_l` (so the other hand does not hide the palm), the shoulder, the head, the hips and the feet.
- **Measure the joints against the body.** Every joint inside the skin with a few millimetres to spare across the bone (the soldier: 5.6 mm at the smallest, a pinky DIP), the elbow and knee bends, and the segment lengths against ANSUR II (`tools/character/soldier_s3a/check_skeleton.py`). A length far off the reference is a body proportion fault: fix the body, do not move the joint off the body's joint loops.

Give every bone a `tail` toward its child (or along the limb for an end bone). The tails make the bone directions that the IK pole rules and the viewer's bone overlay read.

A `.skeleton` holds bones and bone groups only. Sockets (`weapon`, `holster`, ...) are on the mesh document that references the skeleton (`set_socket`).

## The rest pose

- **A-pose.** Arms down about 45 degrees from horizontal, palms facing down and slightly forward. A T-pose stretches the shoulders and pinches the armpit when the arms come down.
- **A small bend at the elbows and knees** (5 to 10 degrees). Two-bone IK takes its bend direction (the pole) from the rest bend; a dead-straight limb has no preferred side.
- **Fingers slightly curled and spread**, the thumb about 45 degrees forward from the palm.
- **Feet flat, pointing forward**, under the hips.

## Bone groups (the layer masks)

The shared skeleton holds these groups (plan stage 1). A layer names a group as its mask.

| Group | Weights |
|---|---|
| `upper_body` | `spine` 0.3, `chest` 0.7, `neck`, `head`, both clavicles, arms, twists, hands and fingers 1.0 |
| `lower_body` | `root`, `pelvis`, legs, feet, toes 1.0; `spine` 0.7, `chest` 0.3 |
| `hand_l`, `hand_r` | that hand's 15 finger bones 1.0 (not `hand_*` itself) |
| `head` | `neck` 0.5, `head` 1.0 |

The weights fade up the spine so an upper-body layer does not crease the waist.

## Weights

- **Joint loops before weights.** Three edge loops at each elbow, knee, wrist, and finger knuckle; a ring of loops round the shoulder and the hip. The roadmap's `evaluate` joint-loop check reports them.
- **At most four influences a vertex, summing to 1.** The GPU skin reads four.
- **Hard kit is rigid.** A helmet shell to `head` alone; a pouch to the bone it sits on (`lock_part_bone`). Straps are not hard kit (below).
- **Weight along the chain, not by nearest bone.** Clavicle and chest blend into the upper arm over the first 10 cm; upper arm to forearm over ±5 cm at the elbow; the underarm keeps a chest share. Plain nearest-bone weighting gave the armpit 40 % forearm weight and the sleeve tore through the vest in aim.
- **Twist bones take the roll.** The forearm twist bone takes about half of the hand's roll and the upper-arm twist about half of the upper arm's, so the wrist and the shoulder do not candy-wrap. Dual-quaternion skinning keeps the volume; the twist bones still spread the roll.
- **Fingers.** Bone heat gives a finger up to 37 % of a neighbour finger's bones (the soldier body). Limiting `auto_weights` to the hand vertices does not stop it: heat still sees every bone. Keep each finger part's vertices on that finger's three bones and `hand_*` only, and renormalize; the palm keeps what heat gave it.
- **A mirrored body gets mirrored weights.** Bone heat used to fan each quad from its first corner; `symmetrize` starts every mirrored face at another corner, so the two sides were cut along different diagonals and the soldier's left elbow kept 95.2 % of its volume against the right's 97.3 %. Since 2026-12-09 bone heat cuts a quad along its shorter diagonal and drops bones tied at the 4-influence cut (a centre-line vertex between `arm_l` and `arm_r`): both sides now match within 1e-6 and keep 96.4 %. If the two sides of a rig ever measure differently, check the weights against their mirror before anything else.
- **Keep each limb on its side, and the arm off the waist.** Heat gave the inner thigh up to 20 % of the other thigh, and the upper arm and the clavicle weight on the torso down to the waist: a shoulder raise pulled the flanks up into wings. Drop the other side's bones from every arm, hand and leg vertex; on the torso, fade the arm chain out over 10 cm from the arm's root ring and the clavicle out over 10 cm below the armpit, giving the freed weight to the spine bones. `tools/character/soldier_s3a/weight_rules.py` applies these rules, the toe rule, rigid eyes and ears, and the skull rule after `auto_weights`; `weights_report.py` checks them, and that each vertex has the weights of its x-mirror within 1e-6.
- **The skull does not bend.** Put the ears on `head` alone, like the eyes, and fade `neck` out of the head part over 3 cm above C1 (up to the ear canal). Heat gave the ears 30 % `neck`. Find the ear canal at the deepest floor of the concha (the ear vertices nearest the skull), not at the mean of the ear: the helix pulls the mean 1 cm back.
- **Pose the extremes and measure.** `tools/character/soldier_s3a/pose_check.py` keys shoulder raise (arm horizontal), elbow 120, forearm twist 90 (hand 90, forearm twist bone 45), deep squat and fist on the left, mirrors them, and measures the closed volume of a band of skin rings round each joint and each ring's area, posed over rest (the old P3 gate: under 5 % loss). The soldier with the knee axis just behind the kneecap lost 12 to 14 % of the knee in a deep squat; at half the knee's depth it lost 1 to 3 %.
- **Toes.** Move part of each vertex's `foot_*` weight to `toes_*` by how far forward of the ball of the foot it is: none 2.5 cm behind the toe bone's head, all of it 2.5 cm in front, a smoothstep between. Do the same to the body and the boots, so the boot bends with the foot inside it. A boot sole that does not reach the ball of the foot stays on `foot_*`.
- **A bone corrective from a checkpoint.** `checkpoint {name: before_elbow_bend_l}`, sculpt the fix in the rest pose (in the rest frame of the driver bone's parent), then `add_corrective_shape {name, bone, axis, trigger_deg, falloff_deg, base: "before_elbow_bend_l"}`: the offsets are recorded and the rest pose goes back. Drop the recording checkpoints after (each holds the whole mesh: 20 grew the soldier document from 12 to 111 MB). Automatic correctives did not help the dressed soldier: delta mush on the skin, the cloth moved by its skin point's offset and the layers pushed out at the trigger pose (`tools/character/soldier_s3b/correctives.py`) raised the failing pairs from 16 to 20 and left lumps on the trousers in a deep squat. Fix the weights first (the rules above took the 10 range-of-motion poses from 20 failing pairs to 7), then sculpt each corrective by hand from a checkpoint.
- **Find weight tears before you sculpt.** A layer that fails by 3 to 5 cm in one pose is often torn, not bent: two neighbouring vertices on different bones (chest 1.0 beside spine 0.9). `tools/character/soldier_s3b/hand_fix.py probe DOC POSE --detail` prints each failing vertex with its bones and its largest weight jump to a neighbour; a jump above 1 is a tear. Fix the rule that made it (on the soldier: a hard 5 % arm-weight cut in the footprints, the waist band copying one nearest skin vertex, and armpit arm weights on the side panels), then sculpt. A corrective cannot close a tear.
- **Sculpt each corrective by hand, one fault at a time.** `hand_fix.py apply DOC SPEC` records one shape per entry: checkpoint, strokes (`select`, then `select_move` with proportional falloff, the delta given in the posed frame and turned into the rest frame of the driver's parent), `add_corrective_shape {base}`. `mirror: true` records the right side from the left strokes. Re-run the posed check after each stroke; keep a stroke only if it lowers the failures and adds none. Where pushing the inner layer in folds it (a hip side under a belt), move the outer layer out instead. The soldier's shapes are `tools/character/soldier_s3b/shapes/*.json` (`run.sh` records them): 0 failing pairs in the 12 normal and aim poses, from 8.
- **Check the weights in the poses the character plays.** After a weight change, run `layer_check {poses: clips, summary: true}` from the repository root (it reads the clip sets) and the bare-body `evaluate` ([MESH.md](MESH.md)). Compare each failing pair with the same pair at rest: a pair that fails at rest is a modelling fault, not a weight fault. Both hands are one `gloves` part, so where the clip puts the hands together the check reports one hand against the other glove.
- **The leg off the waist.** Heat gave the soldier's belly 50 % thigh weight at the belt line; a 90 degree hip flexion pushed the skin and the trousers 4 to 5 cm through the belt. On the torso, fade the thigh out over 10 cm above the hip joint (`weight_rules.py`, the freed weight to the spine bones).
- **Cloth takes the body's skin.** `transfer_weights {from: body, to: blouse}`, so a layer bends with the skin under it, then `smooth_weights` (2 steps, 0.5). Then put the body's rules back on the cloth: a glove vertex over a finger keeps that finger's bones and the hand; a vertex over an arm, a hand or a leg drops the other side's bones. `transfer_weights` is not mirror exact (up to 0.48 apart on twins): pair each left vertex with its mutual-nearest mirror of the same part (within 2.5 mm on the soldier's fitted cloth) and give the right one the left one's weights, sides swapped. `tools/character/soldier_s3b/bind.py` does all of this and reports it.
- **Rigid or riding the skin.** Lock to one bone what is hard and sits on one segment: plates, pouches, the helmet shell and its rails, the lens, the holster. What straps round a joint rides the skin: the chin strap (a rigid strap cut 24 mm into the neck at a 60 degree head turn), the eyewear arms (head and neck), the knee pads (thigh and shin of their side; a pad rigid on the shin let the trousers through it in a crouch), the belt (pelvis and spine), the shoulder straps (chest and clavicle).
- **Layers under rigid kit take its bone.** A coat on chest and spine came through the lower edge of a chest plate when the spine bent. Measure the share on the skin: the skin within 4.5 cm of a rigid part takes its bone, fading back to its own weights by 8.5 cm, and every lower layer takes the share of its nearest skin vertex, so all the layers over one patch move alike (a share measured per layer left the coat and the trousers on different bones where they overlap). Leave out skin that moves with an arm (the side pouches put the coat's underarm on chest, and a shoulder raise stretched it into a web) and, for a thigh-locked holster, the torso (`bind.py` footprints).
- **A footprint stops above the joint that bends.** The soldier's chest kit (plates, hydration carrier, pouches) reaches down to 1.10 m, and the spine joint is at 1.08 m. With no limit, the chest footprint put the whole lower back (skin, coat, the carrier's lower band, the top of the belt) on `chest` 1.0 down to the belt. Aiming down lifted the carrier's lower back with the chest: its edge became a saw-tooth and the hidden coat under it showed through a hole. Fade a `chest` footprint on the torso out from 1.16 m down to 1.06 m (`bind.py` `BEND`, `--bend`), and let the carrier's cloth take `pelvis` too, so its lower band and cummerbund bend with the skin under them (the waist band rule). The plates stay rigid on `chest`.
- **Check the surface, not only the layers.** `layer_check` passed (0 of 190) the aim-down tear above: a torn layer does not go through the layer under it, and a hidden region is not judged. `posed_check.py --sets surface` (`surface_check.py`) poses the normal poses, the aim clips and the extremes and reports two more faults: a tear (an edge of a drawn garment or kit face longer than 1.6 or shorter than 0.5 times its rest length, or a face turned over against the local rotation round it), and an exposed hidden region (a hidden face whose ray along its posed normal meets no other garment or kit within 5 cm). It reports 0 exposed faces at rest; run it after each weight change, with the layer check. A tear patch fails only when it is large enough to see: 2 cm² of posed face area, or 3 connected bad edges and turned faces. A smaller patch is info.
- **Check the poses the game plays.** Gate the posed checks on the production animator's poses, not on test clips. The soldier's old test aim folded the torso 52 degrees at the spine and chest; no plate wearer does that, and every weight fix failed on it. `posed_check.py` `--sets production` takes keys of the clips that the production animator bakes (carry walk, run and crouch, the aim grid, fire, reload, pistol carry and reload; `tools/character/soldier_a1/scene_tests.sh --anim assets/anims/humanoid.anim -- a_production_animator_bakes_the_render_clips` writes them). Keep the extreme poses and the one-bone sweep as reported limits.
- **A chest twist tears the layers under rigid chest kit.** The production aim turns the chest 37 degrees about the spine (44 degrees from the pelvis). The plates are rigid on `chest`, so the whole twist goes into the 10 cm between the carrier's lower edge and the belt: the carrier's side panels and lower band, the coat and the trousers stretch 40 mm there. Fades of the chest footprint (1.06-1.16 m, 1.10-1.24 m, 1.00-1.24 m, or 2-3 cm below each kit part's own lower edge) changed the tear count by 7 % or less. Weights alone do not close this; spread the twist over more of the torso in the clip, or add a twist bone.

## The root and the weapon

- **Clips turn bones, and a key's `offset` moves one** (metres in the parent's frame, after the turn). The locomotion clips key `offset` on `pelvis` for the bob and the side sway. Before keys could move a bone, the `root` of the test skeleton (copied from the first soldier) sat about 1 m behind the hips: a rotation about it, cancelled in the pelvis, moved the body. A new rig puts `root` on the floor. `assets/rigs/humanoid.skeleton` has its `root` on the floor; the test clip sets (which key `root`) still pass the mannequin animator, IK and held-weapon tests on it (`tools/character/soldier_s3a/scene_tests.sh`, 17 of 17).
- **A weapon is its own document, held by socket.** The character has a `weapon` bone under `hand_r` and a `weapon` socket on it. Build the weapon in its own frame (bore along +Z, +Y up, +X its left), give it `grip_r` and `foregrip_l` sockets, and add it to the character's `weapon` slot as a `mesh` option with its hand-pose clip set. Do not import it into the character.
- **One rule holds every mesh option: the holder's socket named for the slot.** The character's `weapon` slot uses its `weapon` socket; the weapon's `optic`, `foregrip`, `muzzle`, `rail_side` and `magazine` slots use the weapon's sockets of those names. The held mesh's `grip_r` goes on that socket, or its origin when it has no `grip_r` (an attachment is authored with its origin at its socket). A socket's position is in its document's rest pose, on a bone or not; the bone only says what it moves with.

## Sockets (plan stage 5)

A socket is a named frame: `set_socket {name, bone, position, rotation}` (rotation in Euler degrees, as clip keys). Leave `bone` out on a mesh with no rig: the socket is then in the document's own frame.

| On | Socket | Use |
|---|---|---|
| Weapon | `grip_r` | Where the right hand holds it. It sits on the character's `weapon` socket. |
| Weapon | `foregrip_l` | Where the left hand reaches. Off-hand IK targets it each frame. |
| Weapon | `sight`, `muzzle` | Aiming down the sight; effects. |
| Character | `weapon` | On the `weapon` bone, at the centre of the closed grip, turned to the weapon's axes in the hand. A weapon's `grip_r` lands here, its axes on the socket's. |
| Character | `holster`, `back` | Where a stowed weapon sits. |
| Character | `mag_pouch_l` | On `chest`, at the centre of the top (the opening) of the front-left magazine pouch, +Y out of the opening. The left hand reaches it to take a magazine in a reload. |

Put `grip_r` where the palm closes, not at the trigger, with no rotation: the character's `weapon` socket then sets how every weapon sits in the hand, and two weapons with level bores hold their bores the same way. A weapon held at another angle (a pistol, whose bore lies along the forearm) gives `grip_r` a turn; `held.rs` places the weapon by the socket then the grip's inverse. Make `foregrip_l` where the authored aim pose already puts the left wrist (map the posed wrist into the weapon bone's rest frame): IK then holds the grip you authored when layers move the arms, and changes nothing where the clip already holds it. An attachment's socket of an IK target's name wins over the weapon's: give a vertical grip its own `foregrip_l` and the left hand takes it when that grip is fitted. On a pistol, `foregrip_l` is the support wrist in a two-hand grip: left of and below the shooting wrist. A weapon whose foregrip is out of reach of the default pose needs its own clip set (a pistol is not a short rifle); IK only fixes small differences.

To move a weapon that was modelled as a part of the character into its own document, fit the weapon document to the part (the rigid transform of the part centroids; the soldier's rifle fitted within 0.65 mm). The character's `weapon` socket is that transform applied to the weapon's `grip_r`, with the transform's rotation.

## Moving a rig to the shared skeleton (plan stage 0)

1. Keep the standard names. Rename a bone with `rename_bone` (plan stage 0 adds it), never by deleting and adding it: a deleted bone loses its weights and every clip track on it.
2. Reference the shared `.skeleton` from the document (`set_skeleton`), and opt in to the shared clip sets (`set_clip_sets`). The test mannequin shows the links.
3. Run `editor_asset_check` on the document: `bone_not_in_skeleton` names a bone the skeleton lacks.
