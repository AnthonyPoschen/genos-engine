# Humanoid rig: the standard skeleton, weights and sockets

Use these bone names and this hierarchy for every humanoid. The shared humanoid `.skeleton`, its bone groups (the layer masks), the hand poses, and the IK chains all name these bones. A rig that keeps them needs no per-character data.

The production skeleton, clip sets and characters are being rebuilt from a clean slate (a new soldier). Until they land, the engine's test fixtures show every format: the skeleton `assets/test/rigs/test_humanoid.skeleton`, the clip sets and animator in `assets/test/anims/`, and the rigged test mannequin `assets/test/meshes/test_mannequin.json` (built by `crates/meshkernel/examples/test_fixtures.rs`). They are for tests, not game art.

## The standard skeleton

`_l` and `_r` are the character's own left and right. The character faces +Z, with +Y up.

| Bone | Parent | Head (the pivot) |
|---|---|---|
| `root` | none | On the floor, under the pelvis. It carries the whole body. |
| `pelvis` | `root` | On the centre line, above the hip joints and below the top of the sacrum (the soldier: 5 cm above the hip joints, 2 cm behind them). |
| `spine_1` | `pelvis` | At L3, the small of the back (the lumbar spine). |
| `spine_2` | `spine_1` | At the T12/L1 disc (the lower thoracic spine): on the line from L3 to T7, 2.5 lumbar levels of 4.0 cm above L3 and 5.5 thoracic levels of 2.6 cm below T7 (the soldier: 1.166 m). |
| `chest` | `spine_2` | At T7, behind the sternum. |
| `neck_1` | `chest` | At C7, the base of the neck (C7 to C4). |
| `neck_2` | `neck_1` | At the C3/C4 disc (C3 to C1): 4 of the 6.5 cervical levels from C7 to C1 (the soldier: 1.587 m). |
| `head` | `neck_2` | At C1, under the skull, behind the ear line. |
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

That is 26 body bones (with `root`), 30 finger bones (5 digits, 3 bones each, per hand) and 2 toe bones, plus the `weapon` bone: 59 in all. (Before 2026-12-11 the spine and the neck were one bone each, 57 in all: one neck bone warped the neck skin 3.9 times in a real head turn, and the aim's torso twist had nowhere to go but the waist.) The test skeleton keeps one `spine` and one `neck`. `assets/rigs/humanoid.skeleton` (the soldier v2 rig), the test skeleton and the test mannequin have all of them.
- **Place finger joints at the template's knuckle rings, not by length.** On a body built from the quad hand template (one subdivision), count rings out from each finger part's root ring by edge steps: PIP at ring 12 and DIP at ring 18 (the template's dorsal crease rings), the end bone's tail at ring 24. Put the MCP at ring 1, under the knuckle bump on the palm's last row (the metacarpal head); the template's MCP crease ring (4) is 1.5 cm out on the proximal phalanx. Thumb: MCP at ring 6, IP at ring 14, and the CMC 4.6 cm back from the MCP along the line from the thumb part's root ring (inside the thenar mass). The old rule (joints at 0, 45 and 75 % of the finger part's principal axis) fails on curled fingers: the axis of a curled finger is not the finger. `soldier-s3a-fit-skeleton` does this.
- **Bones have no roll.** A genos bone is a head, a tail and a parent: its rest frame is the world's axes, and a clip key is world-axis Euler degrees (X, then Y, then Z) about the bone's head, composed down the hierarchy. There is no roll to set or keep consistent. What makes mirrored clips work is an exact mirror: each `_r` bone's head and tail are its `_l` twin's with x negated; then swapping `_l` and `_r` and negating the Y and Z angles ([ANIMATION.md](ANIMATION.md)) gives the mirrored pose. Fit one side and mirror it; do not fit both sides.
- **Look at the joints.** `render_view {bones: true}` (or a list of bone names) draws the bones over the render through the skin, posed by `clip` and `time` when given: `_l` blue, `_r` red, the rest yellow; a stretch behind the skin is half strength. Render front, side, the hands with `part: hand_l` (so the other hand does not hide the palm), the shoulder, the head, the hips and the feet.
- **Measure the joints against the body.** Every joint inside the skin with a few millimetres to spare across the bone (the soldier: 5.6 mm at the smallest, a pinky DIP), the elbow and knee bends, and the segment lengths against ANSUR II (`soldier-s3a-check-skeleton`). A length far off the reference is a body proportion fault: fix the body, do not move the joint off the body's joint loops.

Give every bone a `tail` toward its child (or along the limb for an end bone). The tails make the bone directions that the IK pole rules and the viewer's bone overlay read.

A `.skeleton` holds bones and bone groups only. Sockets (`weapon`, `holster`, ...) are on the mesh document that references the skeleton (`set_socket`).

## Fitting a new rig to an existing mesh

Measure the actual wrist, elbow, ankle and knuckle sections on both
sides. Keep the existing rest pose when rebinding a layered character.
Place the pivots before making the clips. A tailored sleeve can put its
largest fold above the elbow. Remove the outer layers to locate the bend.

Keep each base pivot under its knuckle when sculpting the skin between
the fingers. The web extends beyond the joint, so averaging its vertices
can move the pivot. Blend the shared vertices across the palm and both
neighbouring fingers. Fade to the individual finger along its own rings.
Test with one finger straight and its neighbour curled, then reverse them.
For [Dunlin](../../docs/plans/dunlin-review.md#finger-roots) the shared
edge carries 45% palm and 27.5% from each finger. Check the bend on the
actual hand before reusing these weights.

Fit both the glove and the skin to one set of pivots. A thumb starts
low in a wide opening on the palm. Carry the fleshy base across that
opening, turn the nail away from the index and leave a broad pad facing
the fingers. Test opposition at the base before increasing the bend of
the tip.

Use the [posed hand checks](../mesh-critique/GATES.md#poses-and-animation)
before judging the rig. On Dunlin a narrow blend let the first thumb
ring fold across its root. Spreading the base turn through the web
preserved the rounded transition. The inside of the elbow also needed
a longer blend than the point at the back.

## The rest pose

- **A-pose.** Arms down about 45 degrees from horizontal, palms facing down and slightly forward. A T-pose stretches the shoulders and pinches the armpit when the arms come down.
- **A small bend at the elbows and knees** (5 to 10 degrees). Two-bone IK takes its bend direction (the pole) from the rest bend; a dead-straight limb has no preferred side.
- **Fingers slightly curled and spread**, the thumb about 45 degrees forward from the palm.
- **Feet flat, pointing forward**, under the hips.

## Bone groups (the layer masks)

The shared skeleton holds these groups (plan stage 1). A layer names a group as its mask.

| Group | Weights |
|---|---|
| `upper_body` | `spine_1` and `spine_2` 0.3, `chest` 0.7, `neck_1`, `neck_2`, `head`, both clavicles, arms, twists, hands and fingers 1.0 |
| `lower_body` | `root`, `pelvis`, legs, feet, toes 1.0; `spine_1` and `spine_2` 0.7, `chest` 0.3 |
| `hand_l`, `hand_r` | that hand's 15 finger bones 1.0 (not `hand_*` itself) |
| `head` | `neck_1` and `neck_2` 0.5, `head` 1.0 |

The weights fade up the spine so an upper-body layer does not crease the waist. Each split bone keeps the one bone's weight, so a layer blends `spine_1` and `spine_2` as the clip generators blend the one `spine` they key.

## Joint limits and share rules

Every bone of `assets/rigs/humanoid.skeleton` has a `limit`, and the skeleton has `shares`. The engine reads them (`genos_math::joint_limit`, the animator's clamp, `genos-assets check`), and so do the clip generators (`tools/character/src/joint_limits.rs`) and the engine gates (`body_rom_gates.rs`). Do not keep a copy of a range in a script or a gate.

- **The angles.** A bone has no roll, so a joint's turn is split about the bone's rest direction (head to tail) into a twist and a swing. The swing is read on the flex axis (the world X axis made square to the bone) and the side axis (flex x bone). For the spine, the neck and the head: + flex is forward, + side takes the top to the character's right, + twist turns the face to the left (the signs of a clip key's X, Z and Y). A limb joint's `roll` turns the flex axis onto its anatomical flexion: + flex is then flexion (the leg forward at the hip, the heel back at the knee, the toes down at the ankle, the fingers to the palm). The right side is the mirror of the left.
- **Box or cone.** A `box` limits flex, side and twist each on its own range (the spine, the neck, the head, the clavicle). A `cone` limits the swing inside the ellipse whose four half-axes are the range ends, and the twist on its own (the shoulder, the hip). The hand, finger, shin, foot and toe bones are cones as wide as the joint's largest clinical range, with the arm bones' twist open: the clip generators' IK turns each bone the least way and the roll rides on the bone, so a hinge box clamps poses that look right (a forearm key carries up to 180 degrees of twist).
- **Calibrate the elbow in its bind plane.** Use the cross product of the upper arm and forearm directions for the positive bend axis. A straight bind needs an explicit bend direction. Subtract the rest bend from both extension and flexion targets. In the shared rig the arm starts at 11.77°, so 145° total leaves 133.23° more. Check each side with a backward request, a valid reach and excess flexion at several twists. Preserve roll and confirm the wrist still reaches its grip after the clamp. Review off-plane poses separately because the shared cone still allows lateral swing.
- **The values** come from clinical norms (docs/systems/animation.md, "Joint limits", has the table and the sources). Edit `tools/character/soldier_skel2/limits.json` and run `cargo run -q -p genos-character --bin soldier-skel2-skeleton -- --write`, or edit one bone with the viewer's limit editor or MCP.
- **Share rules.** `head_turn` (`neck_1`, `neck_2`, `head`) and `torso_turn` (`spine_1`, `spine_2`, `chest`) give each bone's part of a turn asked of the chain, per axis. The look (`"look": {"chain": "head_turn"}`) spreads the head's turn by it, each bone inside its limit. A clip generator that keys one `spine` and one `neck` solves the whole chain (the one bone's key times `chest` or `head`) by the rule, each bone inside its limit, and a part a bone cannot take goes to the next bone of the chain; what the chain cannot take goes to the hips, the knees or the feet (`tools/character/animation/src/rig.rs` `Chain::solve`, [docs/systems/animation/skeleton.md](../../docs/systems/animation/skeleton.md)). Do not split one bone by a fixed ratio: skel2 did, put half of a torso turn on the spine, and 70 clip keys went past a limit.

### Calibrate the joint frame

Check each driven joint for a `limit` on the clip set's actual skeleton.
Test a small bend, side movement and twist on each side of the body.
Set `roll` so the flex axis matches the observed bend. Measure the offset
from anatomical neutral to the bind pose. For a joint already bent at
rest, subtract that bend from both anatomical flex bounds. Keep zero
inside the resulting range. For a compound offset, transform the pose
into the anatomical frame before measuring each component.

Check palm rotation about the forearm separately from wrist flexion
and deviation. A broad cone or unrestricted twist can admit a backward
elbow or a palm that spins at the wrist. Test a deliberately impossible
pose on a scratch copy. If it passes, correct the frame or check the
anatomical motion separately. Never widen the limits to preserve a grip.

### Check the clip and the animator

From the project root, run `genos-assets check path/to/set.clips` with
the actual clip set path. The checker reports the worst key beyond
tolerance per bone per clip as `clip_past_limit`, including
`model_space` anchors. Use the clip, bone, time and excess angle to
locate the fault. A bone without a limit gets no range check.

Sample between keys and through blends. With the animator playing,
inspect the `editor_anim_state` command’s `past_limits` after layers, look and IK.
Compare `asked_deg` with `kept_deg`. Treat a clamp as a failed pose.
For an unreachable grip, [release and regrip](ANIMATION.md#release-and-regrip-a-moving-object).

## Weights

- **Joint loops before weights.** Three edge loops at each elbow, knee, wrist, and finger knuckle; a ring of loops round the shoulder and the hip. The roadmap's `evaluate` joint-loop check reports them.
- **At most four influences a vertex, summing to 1.** The GPU skin reads four.
- **Hard kit is rigid.** A helmet shell to `head` alone; a pouch to the bone it sits on (`lock_part_bone`). Straps are not hard kit (below).
- **Weight along the chain, not by nearest bone.** Clavicle and chest blend into the upper arm over the first 10 cm; upper arm to forearm over ±5 cm at the elbow; the underarm keeps a chest share. Plain nearest-bone weighting gave the armpit 40 % forearm weight and the sleeve tore through the vest in aim.
- **Twist bones take the roll.** The forearm twist bone takes about half of the hand's roll and the upper-arm twist about half of the upper arm's, so the wrist and the shoulder do not candy-wrap. Dual-quaternion skinning keeps the volume; the twist bones still spread the roll.
- **Fingers.** Bone heat gives a finger up to 37 % of a neighbour finger's bones (the soldier body). Limiting `auto_weights` to the hand vertices does not stop it: heat still sees every bone. Keep each finger part's vertices on that finger's three bones and `hand_*` only, and renormalize; the palm keeps what heat gave it.
- **A mirrored body gets mirrored weights.** Bone heat used to fan each quad from its first corner; `symmetrize` starts every mirrored face at another corner, so the two sides were cut along different diagonals and the soldier's left elbow kept 95.2 % of its volume against the right's 97.3 %. Since 2026-12-09 bone heat cuts a quad along its shorter diagonal and drops bones tied at the 4-influence cut (a centre-line vertex between `arm_l` and `arm_r`): both sides now match within 1e-6 and keep 96.4 %. If the two sides of a rig ever measure differently, check the weights against their mirror before anything else.
- **Keep each limb on its side, and the arm off the waist.** Heat gave the inner thigh up to 20 % of the other thigh, and the upper arm and the clavicle weight on the torso down to the waist: a shoulder raise pulled the flanks up into wings. Drop the other side's bones from every arm, hand and leg vertex; on the torso, fade the arm chain out over 10 cm from the arm's root ring and the clavicle out over 10 cm below the armpit, giving the freed weight to the spine bones. `soldier-s3a-weight-rules` applies these rules, the toe rule, rigid eyes and ears, and the skull rule after `auto_weights`; `soldier-s3a-weights-report` checks them, and that each vertex has the weights of its x-mirror within 1e-6.
- **Keep a chain's weights in order.** A vertex on a chain (chest, `neck_1`, `neck_2`, `head`) takes neighbouring bones only, by its place. Skel2's smoothed neck field left skin under the jaw on `head` 0.55 and `neck_1` 0.28 with no `neck_2`: a turn of `neck_2` pulled it between two bones that are not neighbours, and the edge stretched 1.32 times (reload). `soldier-skel3-neck-weights` gives each soft neck vertex's chain weight to two neighbouring bones by its height on a plane that leans forward 0.5 m per m (the skin under the jaw counts higher), with a wide blend: all chest at 1.46 m, all `neck_1` at 1.55, all `neck_2` at 1.65, all head at 1.78. A blend over 5 cm per bone left the jaw skin at 1.33; over 9 to 13 cm the neck stays at 1.10 to 1.19.
- **Split a bone by its place along it.** When one bone becomes two (the neck into `neck_1` and `neck_2`, the spine into `spine_1` and `spine_2`), give each vertex's old weight to the upper bone by a smoothstep of its place along the old bone across the new joint (1.5 cm each side at the neck, 4 cm at the spine) and the rest to the lower bone. That keeps every other weight, shape and socket, and it is mirror exact. Move each bone corrective to the bone that takes most of its axis in the share rule, its trigger and falloff scaled by that bone's part (`soldier-skel2-reweight`).
- **The skull does not bend.** Put the ears on `head` alone, like the eyes, and fade `neck` out of the head part over 3 cm above C1 (up to the ear canal). Heat gave the ears 30 % `neck`. Find the ear canal at the deepest floor of the concha (the ear vertices nearest the skull), not at the mean of the ear: the helix pulls the mean 1 cm back. When the head template changes after the bind (the ear-root fold fix, #567), swap it in the bound document too and put back what the swap loses: `target/release/character-fit head-refit` bridges only the new neck ring (a dressed document has every garment edge open), gives each new vertex the nearest old head vertex's weights with this rule, and records `ear_tuck` again. Sockets on the `head` bone stay.
- **Pose the extremes and measure.** `soldier-s3a-pose-check` keys shoulder raise (arm horizontal), elbow 120, forearm twist 90 (hand 90, forearm twist bone 45), deep squat and fist on the left, mirrors them, and measures the closed volume of a band of skin rings round each joint and each ring's area, posed over rest (the old P3 gate: under 5 % loss). The soldier with the knee axis just behind the kneecap lost 12 to 14 % of the knee in a deep squat; at half the knee's depth it lost 1 to 3 %.
- **Toes.** Move part of each vertex's `foot_*` weight to `toes_*` by how far forward of the ball of the foot it is: none 2.5 cm behind the toe bone's head, all of it 2.5 cm in front, a smoothstep between. Do the same to the body and the boots, so the boot bends with the foot inside it. A boot sole that does not reach the ball of the foot stays on `foot_*`.
- **A bone corrective from a checkpoint.** `checkpoint {name: before_elbow_bend_l}`, sculpt the fix in the rest pose (in the rest frame of the driver bone's parent), then `add_corrective_shape {name, bone, axis, trigger_deg, falloff_deg, base: "before_elbow_bend_l"}`: the offsets are recorded and the rest pose goes back. Drop the recording checkpoints after (each holds the whole mesh: 20 grew the soldier document from 12 to 111 MB). Automatic correctives did not help the dressed soldier: delta mush on the skin, the cloth moved by its skin point's offset and the layers pushed out at the trigger pose (`soldier-s3b correctives`) raised the failing pairs from 16 to 20 and left lumps on the trousers in a deep squat. Fix the weights first (the rules above took the 10 range-of-motion poses from 20 failing pairs to 7), then sculpt each corrective by hand from a checkpoint.
- **Find weight tears before you sculpt.** A layer that fails by 3 to 5 cm in one pose is often torn, not bent: two neighbouring vertices on different bones (chest 1.0 beside spine 0.9). `soldier-s3b hand-fix probe DOC POSE --detail` prints each failing vertex with its bones and its largest weight jump to a neighbour; a jump above 1 is a tear. Fix the rule that made it (on the soldier: a hard 5 % arm-weight cut in the footprints, the waist band copying one nearest skin vertex, and armpit arm weights on the side panels), then sculpt. A corrective cannot close a tear.
- **Sculpt each corrective by hand, one fault at a time.** `soldier-s3b hand-fix apply DOC SPEC` records one shape per entry: checkpoint, strokes (`select`, then `select_move` with proportional falloff, the delta given in the posed frame and turned into the rest frame of the driver's parent), `add_corrective_shape {base}`. `mirror: true` records the right side from the left strokes. Re-run the posed check after each stroke; keep a stroke only if it lowers the failures and adds none. Where pushing the inner layer in folds it (a hip side under a belt), move the outer layer out instead. The soldier's shapes are `tools/character/soldier_s3b/shapes/*.json` (`run.sh` records them): 0 failing pairs in the 12 normal and aim poses, from 8. The viewer adds bone correctives to the animator's and the shared clips' pose since 2026-12-11; before, only `sample_clip` and the gate had them, so a corrective never showed in play. The cooked game skin has none yet.
- **Check the weights in the poses the character plays.** After a weight change, run `layer_check {poses: clips, summary: true}` from the repository root (it reads the clip sets) and the bare-body `evaluate` ([MESH.md](MESH.md)). Compare each failing pair with the same pair at rest: a pair that fails at rest is a modelling fault, not a weight fault. Both hands are one `gloves` part, so where the clip puts the hands together the check reports one hand against the other glove.
- **The leg off the waist.** Heat gave the soldier's belly 50 % thigh weight at the belt line; a 90 degree hip flexion pushed the skin and the trousers 4 to 5 cm through the belt. On the torso, fade the thigh out over 10 cm above the hip joint (`soldier-s3a-weight-rules`, the freed weight to the spine bones).
- **Cloth takes the body's skin.** `transfer_weights {from: body, to: blouse}`, so a layer bends with the skin under it, then `smooth_weights` (2 steps, 0.5). Then put the body's rules back on the cloth: a glove vertex over a finger keeps that finger's bones and the hand; a vertex over an arm, a hand or a leg drops the other side's bones. `transfer_weights` is not mirror exact (up to 0.48 apart on twins): pair each left vertex with its mutual-nearest mirror of the same part (within 2.5 mm on the soldier's fitted cloth) and give the right one the left one's weights, sides swapped. `soldier-s3b bind` does all of this and reports it.
- **Rigid or riding the skin.** Lock to one bone what is hard and sits on one segment: plates, pouches, the helmet shell and its rails, the lens, the holster. What straps round a joint rides the skin: the chin strap (a rigid strap cut 24 mm into the neck at a 60 degree head turn), the eyewear arms (head and neck), the knee pads (thigh and shin of their side; a pad rigid on the shin let the trousers through it in a crouch), the belt (pelvis and spine), the shoulder straps (chest and clavicle).
- **Layers under rigid kit take its bone.** A coat on chest and spine came through the lower edge of a chest plate when the spine bent. Measure the share on the skin: the skin within 4.5 cm of a rigid part takes its bone, fading back to its own weights by 8.5 cm, and every lower layer takes the share of its nearest skin vertex, so all the layers over one patch move alike (a share measured per layer left the coat and the trousers on different bones where they overlap). Leave out skin that moves with an arm (the side pouches put the coat's underarm on chest, and a shoulder raise stretched it into a web) and, for a thigh-locked holster, the torso (`soldier-s3b bind` footprints).
- **A footprint stops above the joint that bends.** The soldier's chest kit (plates, hydration carrier, pouches) reaches down to 1.10 m, and the spine joint is at 1.08 m. With no limit, the chest footprint put the whole lower back (skin, coat, the carrier's lower band, the top of the belt) on `chest` 1.0 down to the belt. Aiming down lifted the carrier's lower back with the chest: its edge became a saw-tooth and the hidden coat under it showed through a hole. Fade a `chest` footprint on the torso out from 1.16 m down to 1.06 m (`soldier-s3b bind` `BEND`, `--bend`), and let the carrier's cloth take `pelvis` too, so its lower band and cummerbund bend with the skin under them (the waist band rule). The plates stay rigid on `chest`.
- **Check the surface, not only the layers.** `layer_check` passed (0 of 190) the aim-down tear above: a torn layer does not go through the layer under it, and a hidden region is not judged. `target/release/posed-check DOC --sets surface` (`tools/character/src/surface_check.rs`) poses the normal poses, the aim clips and the extremes and reports two more faults: a tear (an edge of a drawn garment or kit face longer than 1.6 or shorter than 0.5 times its rest length, or a face turned over against the local rotation round it), and an exposed hidden region (a hidden face whose ray along its posed normal meets no other garment or kit within 5 cm). It reports 0 exposed faces at rest; run it after each weight change, with the layer check. A tear patch fails only when it is large enough to see: 2 cm² of posed face area, or 3 connected bad edges and turned faces. A smaller patch is info.
- **Check the poses the game plays.** Gate the posed checks on the production animator's poses, not on test clips. The soldier's old test aim folded the torso 52 degrees at the spine and chest; no plate wearer does that, and every weight fix failed on it. `target/release/posed-check DOC --sets production` takes keys of the clips that the production animator bakes (carry walk, run and crouch, the aim grid, fire, reload, pistol carry and reload; `tools/character/soldier_a1/scene_tests.sh --anim assets/anims/humanoid.anim -- a_production_animator_bakes_the_render_clips` writes them). Keep the extreme poses and the one-bone sweep as reported limits.
- **A chest twist tears the layers under rigid chest kit.** The production aim turns the chest 37 degrees about the spine (44 degrees from the pelvis). The plates are rigid on `chest`, so the whole twist goes into the 10 cm between the carrier's lower edge and the belt: the carrier's side panels and lower band, the coat and the trousers stretch 40 mm there. Fades of the chest footprint (1.06-1.16 m, 1.10-1.24 m, 1.00-1.24 m, or 2-3 cm below each kit part's own lower edge) changed the tear count by 7 % or less. Weights alone do not close this; spread the twist over more of the torso in the clip, or add a twist bone.
- **Judge only what the combination wears, and only the poses you gate.** `tools/character/src/surface_check.rs` judges every part of the document, so the options not worn (the T-shirt and the blouse under the default combat shirt) gave most of its tear patches. `target/release/character-fit wear-probe DOC --wear top=combat_shirt` judges the worn parts as the gate does and splits tears and exposed faces by pose and part; `target/release/character-fit layer-probe` runs `layer_check` on the chosen pose clips only. `layer_check {poses: clips}` and the gate also judge every key of the worn options' clip sets (the carrier's), so the gate's layer column counts poses that are not the normal or production set, and one pose took minutes instead of seconds.
- **Spread weight steps over a field, every layer alike.** Most production tears were weight steps: two neighbour vertices on different bones. `target/release/character-fit smooth-field` gives every soft vertex (skin and cloth, not the rigid kit) in the waist band (0.80 to 1.22 m) the skin's weights averaged with a Gaussian of 4 cm round it, so the layers over one patch move alike; the 8 test poses went from 2,660 to 2,130 tear patches with no new deep pokes. A 6 cm Gaussian run after the carrier smoothing undid it (the carrier cloth took the skin's field again): smooth the skin field first. `target/release/character-fit smooth-parts` then smooths the carrier's cloth over its own mesh (15 passes, the plates held, arm bones dropped): the shoulder pads (bone heat gave them 0.5 to 0.9 `clavicle` in steps) and the cloth beside the plate bags stopped tearing, 2,130 to 1,357. Putting the plate bags on the plates' bone (`chest` 1) moved the step to the cloth beside them and pushed the shirt 17 to 46 mm through the carrier in the aim; giving the layers under the carrier the carrier's weights moved the tears to the belt. Neither is in the asset.
- **Gate on a fresh bake.** A posed check reads the baked clips in `genos-debug/soldier/a3/baked/`. An old bake there gave rig round 5 a 56 degree chest turn (the Euler y of a key, not a twist); the production clips keep the waist at 17.2 degrees. Bake again before each posed check (`tools/character/soldier_a1/scene_tests.sh --anim assets/anims/humanoid.anim -- a_production_animator_bakes_the_render_clips`), then write the pose clips (`target/release/posed-check DOC --clips-only`) and read the twist with `cargo run -q --release -p genos-character-animation -- twist-probe` (each joint about its own rest bone; the waist is the chest on the pelvis about the chest bone).
- **No limb-side cut on the centre line.** The waist field dropped the other thigh from every vertex more than 1 cm off the centre: a centre vertex (thigh_l 0.45, thigh_r 0.45) sat 5 mm from one with thigh_l 0.88, and a walk or a crouch stretched those edges 9 times (56 mm). Fade the other side's thigh out over 5 cm from the centre line instead (`target/release/character-fit joint-field`, zone `crotch`); with the 6 cm seat field the worst trouser change went from 56 to 31 mm and the trouser patches over 2 cm2 from 2,740 to 2,228 (85 poses).
- **The seat stretch is geometry, and a lift corrective does not pay.** Hip flexion stretches the back of the trousers between the pelvis and the thigh rows by about the hip's radius times the angle (2.5 times over 2 cm rows at 90 degrees); a weight field cannot spread that. `target/release/character-fit seat-spec` writes a `soldier-s3b hand-fix` shape on each thigh's flexion (axis -x, full at 90 degrees) that lifts the lower seat rows towards the waist. 12 mm gave the gate's worst pose 12 more tear patches (more, smaller ones above the lifted rows) and 4 more exposed faces; with the crotch fade at 5 cm the fields alone already took the worst seat change to 31 mm; 20 mm bared 36 more hidden faces. It is not in the asset (`run.sh --seat` adds it). Count the gate, not only the worst change, before you keep a corrective.
- **Tried, not kept (rig round 6).** The carrier's cummerbund on the waist field (the shirt stops coming through it) moved the twist into the carrier: its tear patches went up 7 times. The tops and the skin under the carrier on the carrier's weights lifted the shirt off the hidden trousers waist (gate exposed 109 -> 213); stopped above the hem, it changed nothing. The shoulder pads' outer edge on the arm under them tore the pads (to 181 mm); half of it, smoothed, still doubled their patches. A 3 cm field at the armpit moved the worst shirt patch, it did not lower it: the shirt's side and its sleeve root meet across one 4 cm edge, which needs more edge rings.

### Catch compression in motion

Run the [soft-body review](../mesh-critique/GATES.md#soft-bodies-in-motion)
across the whole character first. Include the facial layers and transitions.

Use `--group-by bone` to localise secondary peaks, then inspect the
connected skin beyond the named bone. Check the following failure modes
on the saved rig before changing a clip.

- **Jaw and throat.** A diagonal ridge that follows a row of weights
  can come from a fifth influence. In one crawl the fourth slot switched
  between chest and jaw. Fade chest into the first neck bone before jaw
  influence grows, then blend along the throat, clear of the lip loops.
  Compare a head turn with the jaw open and a look up from prone.
- **Shoulder and ribs.** Isolate forward lift, lateral lift and a diagonal
  reach. Fit their overlapping contributions together in clavicle space.
  Test inward swing separately. Compress the two facing surfaces with
  a smooth inward-angle driver. Check crossings on both sides and
  remeasure the biceps contour. A low stretch score missed the arm
  entering the ribs.
- **Elbow and knee.** Pin the centre seam and outer landmark. Fit the
  ends of the crease over both quad splits through the entire hinge range.
  Let the skin slide and round the sides. Check intermediate angles,
  joint volume, the left and right contact runs and minimum signed gap
  as well as the [centre contact](#measure-the-inside-of-a-closing-joint).
- **Hands and feet.** Inspect the thumb base, spaces between digits and
  forefoot under load and on release. Round tight bind rows locally.
  Penalise large changes in weight per unit edge length in the web.
  Ease the smallest retained influence towards zero where bones trade
  rank, then normalise. Keep the distal digits independent. Verify a
  partial grip, wrist roll and open palm as well as a free swing.
- **Passing thighs.** Check both halves of the stride when the knees
  pass at similar heights. Good strain and a clean high step can hide
  inner-thigh crossings here. Use [crossing_quads](../../docs/systems/mesh-checks.md#animated-surface-deformation)
  on opposing patches. Compress the moving side as the leg angles
  inward. Fade the offset before the knee and the centre seam. Check
  the wider stance again with the offset released.
- **Face.** Inspect the [inner returns](HEAD.md#moving-eyes-and-lips)
  during partial closure. Check detached parts for relative slip,
  exposure and crossings even when their own deformation is zero.

Start with a [bind and clip heat map](../../docs/systems/mesh-checks.md#animated-surface-deformation).
Sweep the keys and a regular grid, then replay the reported time and
its neighbours with the same faces and colours. Rotate underneath for
a hidden inner seam. Record the peak **and** how many faces cross the
limit. Check both halves of a stride. One lift fit lowered the visible
fold while moving the worst stretch to the opposite inner thigh.

1. If elongated quads cluster at rest, redistribute the rows around
   the poles before tuning weights. Check the other diagonal as well
   when fitting the surface. Keep IDs stable for comparison.
2. If they narrow only in motion, check bone lengths and roll, then
   inspect weight gradients. Compare principal stretch and compression,
   area, corner angles, internal bend and neighbourhood crowding.
   A sprint quad kept 97% of its area while bending 84° across itself.
3. Trace the bare contour above and below a garment edge from the
   knee towards the hip at three quarters and in profile. A high spot
   can be a hollow on its pelvis side. Check the signed widths either
   side of the peak before shaving down the muscle. Compare with a
   photo at a matching stride phase and inspect the skin in clay.
4. For a high step, carry the front of the thigh towards the pelvis.
   Fit broad offsets with a fixed boundary, penalising both principal
   stretches and their reciprocals as well as normal changes. Check
   when both drivers act together in crouch, then release the support
   as the trunk closes over the leg. Keep the back of the lower thigh
   clear of the hip correction. Rerun the [knee contact check](#measure-the-inside-of-a-closing-joint).
5. Under the pelvis, trace a diagonal across the inner thigh from the
   pelvis through the hollow to the projecting ridge. Include faces
   crossing the midline. Track those same face centres in 3D on both
   lifts. A deep pocket here can pass the upper contour check. Ease the
   projecting rows back as you bring the trough out. Fit both unilateral
   poses and their summed displacement in a squat together. Review the
   release into deep flexion, the trailing leg and the abducted crawl.
   Trace a second section underneath the join. Start on the opposite
   side of the pelvis and cross the midline towards the adductor. A
   22 mm diagonal hollow hid a 41 mm pocket on this second trace.
   Model both thigh pivots, inward swing and axial rotation. Pure
   flexion missed the bunching just after the knee reached its peak.
   Find the bind rows that touch the calf during descent and keep them
   out of the hip adjustment. Check the return from prone as well.

Sample the saved skin with `sample_clip` at foot plants, full reach, deep
flexion and **during** stance changes. Use the same vertex IDs and face
edges at rest and in pose. Reject zero-length edges. For each joint report
both the largest posed/rest length and the largest rest/posed length.
Keep the clip, time and edge IDs so you can replay the worst frame in clay.
Use the four normalized influences that survive export. A small change in
weight can displace the fourth bone and produce a sharp seam.

- Follow the skin around the arm socket when blending into the chest.
  Straight-line distance crosses the armpit. Preserve each leg's ownership
  across the inner thigh where the surfaces nearly touch.
- Inspect the shoulder from the side, above the collarbone and below
  the armpit. Follow the deltoid from the shoulder blade into the arm
  through forward reach, lateral lift, their combination and backward
  swing. A smooth strain map can hide a hooked hollow under the crest.
  Fit these motions together in clavicle space. Carry the pectoral
  insertion up with the arm. Roll the rear and outer deltoid into
  the cap and taper towards the upper arm. Check the neck silhouette
  for a new bump and the inner arm for contact against the ribs.
- Check the front of the armpit as the arm drops. If adjacent rows
  reverse direction, even at idle, bring their upper-arm weights toward
  a common value while keeping the relative shares of the remaining
  influences. Taper this adjustment into the existing socket. Check the
  inner thigh the same way when the legs pass each other. Smooth the
  weights along the direction of skin travel and preserve a stable
  strip under the pelvis. Recheck both legs at full stride.
  Sweep both passes of the thighs in walk, run and sprint for
  [crossings between samples](../mesh-critique/GATES.md#soft-bodies-in-motion).
  If the leg path and foot plant are sound, let the inward swing
  compress the moving adductor. Spread this pressure around the back
  of the thigh and fade it before the centre seam. A narrow correction
  can trade contact for high shear or a groove. Check the opposite
  contact at the calf in a squat and during release.
- Measure the relaxed biceps in a frame attached to the upper arm.
  Compare matched elbow angles at opposite ends of the shoulder swing.
  If the peak jumps along the shaft, inspect chest and clavicle weights
  there. Let elbow flexion lift the muscle belly gradually. Fade the
  lift before the skin touches the forearm and recheck the signed gap.
- At a reported bump, sample the projected outline up the bone with
  [`limb_profile`](../../docs/systems/mesh-checks.md#humanoid-bends).
  Compare the middle sample with the line joining two flanking samples.
  Save the angle, side, pose, sample spacing and adjacent frames.
  One walking thigh protruded 4.9 mm over a 60 mm span even though the
  edge lengths passed. After correction the same span measured 1.9 mm.
  Use a separate span across the dip above the kneecap.
- Run the isolated joint stress poses as well. Record their warnings
  separately from the motion results. Inspect silhouette, volume and
  contact even if no single edge exceeds the chosen bounds.

### Measure the inside of a closing joint

A bent knee retained 98.3% of its band volume with no adjacent face
turn over 100°. In profile it had two apparent pivots. A slice showed
a cavity at the hinge and 16.8 mm of penetration farther up the thigh.
Adding width around the whole band made the outside look like a ball.
Keep the failed pose, camera, mesh and clip to test the repair.

1. **Find one pivot.** Mark the shoulder, elbow and wrist or the hip,
   knee and ankle in the same rest and bent views. Aim the camera down
   the bend axis. Hold the upper segment upright. Match the angle
   between the actual segments in the reference. The local rotation
   key omits the bend already present in the bind. Inspect the outer
   point, inner crease and both shafts in clay and in section. Repeat
   from the other side and at an oblique angle.
2. **Separate flexion and roll.** Follow the [hinge solve](ANIMATION.md#keep-roll-out-of-the-hinge)
   before fitting skin. Keep enough rings to turn into the fold, lie
   alongside the opposing surface for several rows and turn back out.
   Blend the outside over more rows. Inspect the four normalized
   influences that survive export. Correct distant shoulder and pelvis
   influences before sculpting a muscle to compensate.
3. **Shape both surfaces together.** Centre the rest coordinates on
   the pivot. Use a unit rotation axis, a perpendicular direction down
   the limb and their cross product pointing into the closing side.
   Let `s` be signed distance down the limb, `d` depth into that side,
   and `h` half the positive local bend in radians. In the frame turned
   by `h`, a rigid half has these coordinates.

   ```text
   g = abs(s) * cos(h) - d * sin(h)
   along = sign(s) * g
   depth = abs(s) * sin(h) + d * cos(h)
   ```

   Where `g` becomes negative the halves would cross. Flatten the
   opposing rows onto either side of a common slightly curved surface.
   Keep the depth progression along each half. Put a short rounded
   return between the nearest two rows and ease out the crease at
   its lateral ends. For example, in units of local radius one fit
   used `tanh(s / 0.155) * (rim + 0.083 * softplus(g / 0.083))` for
   the inner along coordinate, with `rim = 0.009 + 0.142 * exp(-(s / 0.26)^2)`.
   Here `softplus(x) = log(1 + exp(x))`. Round the absolute depth term
   near zero and tune the rim to the ring spacing. Shift both faces
   together to curve the seam. Check for a pocket at its root. Blend
   into a separate outer contour. Taper the arm to one elbow point.
   Support a broader patellar face and a flatter shin. Limit sideways
   displacement to the compressed tissue.
   A hooked highlight at either end of a knee crease can survive
   correct centre contact. Turn the short return towards the hamstring,
   spread the displaced volume along the flanks and keep the centre
   strip in place. Measure local area loss as well as the maximum
   normal turn. A tighter return alone crowded the polygons.
4. **Fit offsets to actual skinning.** Turn the target out of the
   half-angle frame into parent space. Subtract the uncorrected posed
   positions in that same frame. Genos adds the deltas after skinning.
   For each sampled angle and positive driver, build a column with
   `u = clamp((angle - trigger + falloff) / falloff, 0, 1)` and
   `weight = u*u*(3 - 2*u)`. Solve the sampled weights against the
   residuals by least squares per coordinate. These shapes accumulate.
   Storing the entire residual at every trigger overcorrects the bend.
   One fit sampled every 2° from 36° to 140° and overlapped windows
   from knot i to i+2 at 36, 53, 67, 78, 88, 98, 108, 118, 128, 138
   and 148°. Calibrate to the actor and verify between knots. Use
   metres for saved deltas. For a reflection M, mirror displacements
   with M and the rotation axis with −M.
5. **Measure the saved result.** Run the [Genos bend probe](../../docs/systems/mesh-checks.md#humanoid-bends)
   at both sides of the deepest movement and during entry and release.
   Look for a continuous strip of near contact across the width of a
   closed fold. Negative gaps indicate penetration. At a partial bend
   allow the surfaces to open. Check the outer contour, strain and
   normal turns independently. Repeat in motion with the hand or foot
   planted. A clean centre slice can hide a lateral intersection.
   Repeat with hip and knee drivers active together. In one descent
   the isolated knee cleared the calf by 1.5 mm. A neighbouring hip
   correction pushed the thigh 2.3 mm into the calf at peak bend and
   4.7 mm during release. Check the [combined surface](../mesh-critique/GATES.md#soft-bodies-in-motion)
   before accepting the fix.

In the measured example the longest centre run within 3 mm grew from
4 to 68 mm at a 126° elbow and from 20 to 137 mm at a 132° knee.
The minimum signed gaps changed from −4.7 to +0.7 mm and from −16.8
to +1.5 mm. Those distances describe one adult. Set expectations
from the character's reference, body size and pose.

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
