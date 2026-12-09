# Humanoid animation: clips that blend

A clip that plays well alone can still blend badly. These rules make clips that the engine can layer, sync and warp (the plan is [docs/systems/animation/plan.md](../../docs/systems/animation/plan.md)). Clips on the standard skeleton ([RIG.md](RIG.md)) go in a `.clips` clip set so every humanoid can use them; a character's own clips stay in its document.

## Names

`<action>_<direction>` for locomotion, `<action>` for the rest. Lower case, underscores.

| Kind | Names |
|---|---|
| Locomotion, 8 directions per gait | `walk_f`, `walk_fr`, `walk_r`, `walk_br`, `walk_b`, `walk_bl`, `walk_l`, `walk_fl`; the same for `run`, `crouch_walk` |
| Locomotion, samples between a diagonal and a side-step | `walk_l67`, `walk_l112`, `walk_r112`, `walk_r67` (67.5 and 112.5 degrees); the same for `run`, `crouch_walk` |
| Idles | `idle`, `aim_idle`, `crouch_idle` |
| Turns in place | `turn_l_90`, `turn_r_90`, `turn_l_180`, `turn_r_180` |
| Upper body | `carry`, `regrip`, `fire`, `reload`, `throw`, `hit_react` |
| Aim offset poses | `aim_u`, `aim_d`, `aim_l`, `aim_r`, `aim_ul`, `aim_ur`, `aim_dl`, `aim_dr` |
| Hand poses | `relaxed_l`, `fist_r`; each weapon's `grip_r` and `support_l`, in its own clip set; a foregrip's `support_l_vertical`, `support_l_angled` |
| Variants | an action's variants: `death_a`, `death_b` (ADR 0047) |

`f` is forward along +Z, `r` is the character's right. A direction is the way the body moves while the chest faces forward.

## Locomotion cycles

- **Phase 0 is the left foot's contact.** Every cycle starts at the frame the left heel touches the ground, and loops back to it. Mark it `foot_l_down` and the right contact `foot_r_down` (plan stage 3): `"markers": {"foot_l_down": [0.0], "foot_r_down": [0.5]}` (seconds). The blend space syncs clips by these markers; clips that start at different phases tangle the legs mid-blend. Backward, the first contact is the ball, not the heel.
- **One normalized phase, not one cycle length.** The animator plays every directional sample on one shared normalized phase (a sync group), so clips of different lengths blend in step: the markers must sit at the same shares of the cycle (`foot_l_down` 0, `foot_r_down` 0.5), not at the same seconds. The soldier: walk 1.0 s, run 0.7 s, sprint 0.56 s, crouch walk 1.2 s, and the walk side-step 0.55 s (short quick steps). The `phase` gate checks the normalized markers.
- **Speeds are real.** A walk moves about 1.4 m/s, a run 3.5 to 4 m/s, a sprint about 6 m/s. Stride length = speed × cycle time ÷ 2. A foot that slides on the ground is a stride that does not match the speed. Write the speed on the clip as `"velocity": [x, 0, z]` (m/s, in the character's frame); the root stays in place.
- **The loop is seamless.** The last key equals the first; check the velocity across the seam too (the key before the end and the key after the start move the same way).

## Build a cycle from the feet, not from swinging angles

A sine-wave swing of the thigh and shin slides the feet: the soldier's gate measured 76 cm of slide per contact on one. Make the soldier's way instead (`tools/character/soldier_a1/locomotion.py`):

- **A planted foot stays put on the ground, and the ground slides back under the in-place root at the clip's speed.** The foot rolls: heel (toe up, turning about the heel), flat, then heel-off (turning about the ball joint). The ball joint is the `toes` head, 2 cm over the sole: turn the foot about it and the toes stay flat with the toe tip fixed. Turned about the sole under the ball, the toe tip sank 7 mm and slid.
- **The hips must drop: key `offset` on `pelvis`.** A key's `offset` moves the bone's head by metres in the parent's frame after its turn. With the pelvis at a fixed height a 0.74 m step needs a 0.82 m leg to reach 0.44 m ahead: it cannot, and the feet slide. Let the planted legs set the height: the highest pelvis at which each planted knee is still bent 5 degrees (more at mid-stance in a run), smoothed. The soldier's walk bobs 4.8 cm (pelvis 2.6 to 7.4 cm under rest), the run 8.8 cm (3.8 to 12.6), the sprint 9.2 cm.
- **Place the stance behind the hip more than ahead, up to a limit.** The heel lifts behind, so the ankle there is higher and the leg reaches further back. Search the placement for the highest pelvis, with a cost for leg extension behind the hip over 26 degrees (20 in a run); without it the hips extended 35 to 55 degrees.
- **Lift before you move.** In the ground's frame the swing foot lands at rest (the velocity stays continuous at contact). At a walk the forward move waits until 3 % of the swing and ends at 90 %, so no sole point drifts while it is within 5 mm of the floor; with no wait the toe dragged 4 to 5 cm. A run's swing starts at the speed its heel-off ends with: the heel rises faster and faster to lift (the pitch eases in, as x squared), and the swing carries the ankle's speed on and lets it fade (a sig (1 - sig)^2 term). A swing that started from rest with a speed that rises as the square root of time changed a knee's velocity by 6.3 m/s (run) and 9.7 m/s (sprint) in one key; the kick takes the run to 2.2 and the sprint to 4.2. A run's forward move ends at 98 % of the swing (at 94 % the foot hung 11 cm ahead of its contact while the ground carried it back, out of reach), and the lift falls steeply at the end (skew 1.1, 1.2), so the sole comes within 5 mm of the floor only just before contact.
- **Let the late swing set the pelvis height; re-plan the rest.** The pelvis height is the highest at which the planted legs reach, and also the swing leg from 80 % of its swing (`reach_from`), where it reaches forward to its contact. Lowering the pelvis for the whole swing made the walk crouch (knees 28 degrees at contact) and the sprint drop 25 cm. Earlier in the swing a foot out of reach rises until the knee bends at least 5 degrees (`Leg.within_reach`: with q = straight-leg length^2 - distance^2, q eases to 0 as q1 exp(q / q1 - 1)); the IK's hard clamp snapped the knee straight and left the foot 14 cm (run) and 21 cm (sprint) short of its path. A backward run lets its early swing (to 25 %, `reach_until`) set the pelvis height too, where its foot reaches out in front of the movement. The soldier's swing feet now miss their path by at most 0.3 cm (the sprint).
- **Keep the swing foot inside the ankle's range of the shin** (-40 to 25 degrees): a world-space pitch blend bent the ankle 47 degrees in a backward run.
- **Key at 60 Hz or more.** The kernel interpolates each Euler angle linearly; at 30 keys a second a fast heel-off sank the sole 8 to 12 mm. The soldier keys the walk at 60 Hz, the run at 90 and the sprint at 120.
- **Plant curves.** `foot_l_plant` and `foot_r_plant` are 1 while the foot is on the ground and 0 in the air, with a short ramp at contact and lift (plan stage 6). Foot IK only works where the curve is 1. A clip in a clip set carries them as `"curves": {"foot_l_plant": [[time, value], ...]}`. Make them from the ankle height: 1 within 4 cm of the ankle's lowest point in the cycle, 0 from 6 cm. A tighter threshold (1 cm) planted the soldier's walk for only 14 % of the cycle, because the heel lifts before the toe leaves the ground; a real walk is planted about 60 % (the v2 soldier: walk 57 %, run 25 to 33 %, sprint 20 %).
- **The weapon bone holds one grip in every clip.** An upper-body layer's mask includes `weapon`; where a locomotion clip leaves it at rest, the weapon turns in the hand as the layer blends. The soldier's locomotion keys the grip that the upper-body clips key.

## Directions

- **A soldier side-steps; the feet never cross.** The hips and the rifle face forward and the feet stay apart, so the weapon platform is stable. Each foot moves speed × cycle in its one swing. In a walk (no flight) the gap between the feet opens and closes by speed × cycle × the sideways share, so a side-step is slower or quicker than the forward walk: the soldier's `walk_l` takes short quick steps, 0.8 m/s at a 0.55 s cycle (the feet 12 to 58 cm apart; at the walk's 1.0 s cycle the same feet allow only 0.5 m/s). A run has flights: across the hips the airborne foot keeps pace with the planted one and both move together in the flights (`pair` 0.85), so the gap changes by 0.15 of a free swing's and `run_l` moves 2.4 m/s (the feet 19 to 41 cm apart). The crouch side-step moves 0.45 m/s. The generator widens the stance until the feet are 12 cm apart at the narrowest. Each direction's speed goes in the animator's `[angle, speed, clip]` samples: the animator blends each direction at its own speeds. The gate `cross` holds every clip to 6 cm across the hips; the first A1 strafes crossed over (walk_l -14.6 cm, run_l -19.3) and fail it.
- **Turn the feet part of the way.** In a forward or backward diagonal the soldier's feet turn half the movement's angle in the hips' frame; in a side-step 15 % (0 in the crouch, where more turned the hip 49 degrees); feet pointing along the hips collided in passing.
- **Author each diagonal from its own direction.** A 50/50 blend of neighbours on one phase averages two foot paths and slides. The soldier's diagonals turn the pelvis 25 degrees (walk), 30 (run) and 20 (crouch) toward the movement, the backward diagonals 25, 30 and 25 away from it, and move slower than forward (walk 1.1 m/s, run 3.0, crouch 0.8), so the feet stay 12 cm apart.
- **The pelvis turns toward the movement; the chest stays forward** where the spine allows. This counter-rotation is what warping extends between samples.
- **Backward is the forward roll reversed, at the same phase.** The foot lands on the ball (heel up), goes flat, and lifts the toe last; the rolls are 60 % of the forward ones. Phase 0 is still the left foot's contact.
- **Put a sample between a diagonal and a quick side-step.** Two blend partners with different cycles slide: the walk at 67.5 degrees mixed the diagonal's 1.0 s cycle with the side-step's 0.55 s and slid 4.8 cm a contact. The soldier has samples at 67.5 and 112.5 degrees in every gait (walk cycles 0.9 and 0.7 s, crouch walk 0.9 and 1.0 s); at those angles the walk slides 0.6 to 0.8 cm and the run 0.2 cm, and half crouched at 67.5 degrees 1.6 cm (was 5.6). Each gait needs the same angles: the animator blends the gaits at one angle, and an angle with a walk sample and no run sample played the walk at run speed (47 cm of slide). Halfway between the new samples and their neighbours (56.25, 78.75, 101.25, 123.75 degrees) the walk still slides 2.2 to 3.4 cm, and a sweep of the movement angle jumps 2.1 (walk) and 2.8 (run) degrees a tick next to 112.5 degrees: the cycles there still differ by a third. Not fixed.
- **Mirror only true mirrors.** `walk_fr` mirrored across X gives `walk_fl`; `walk_r` mirrored gives `walk_l`. Mirroring swaps `_l` and `_r` bones and negates the Y and Z Euler angles.

## Body mechanics a viewer reads

- Arms swing opposite to the legs; the swing is larger in a run.
- The pelvis drops on the passing leg and rises at the stride's end; the head stays steadier than the hips.
- The heel strikes first and the foot rolls to the toe; the knee is never locked straight in contact.
- Weight shifts over the planted foot. A turn starts in the eyes and head, then the chest, then the hips and feet.

## The animator

A humanoid `.anim` plays a humanoid (the production one is being rebuilt; the test fixture `assets/test/anims/test_humanoid.anim` shows the format and drives the engine tests): `speed` blends `idle`, `walk`, `run` and `sprint`; the `aim`, `reload` and `fire` layers play over the `upper_body` bone group. Set its parameters with `editor_anim_params {document, params}` and watch the clip `animator` in the mesh viewer; `editor_anim_state` shows each layer's weight. A new upper-body action is a new layer with its own parameter, not a new full-body clip.

## Upper-body clips

The soldier's upper-body clips come from `tools/character/soldier_a3/upper.py`, which solves each pose from the body and the weapon and prints a gate per pose. Pose them from a licence-safe reference: the soldier's come from TC 3-22.9 (public release), figures 6-5 (low ready) and 6-7 (ready, the aim); `tools/character/soldier_a3/ref_overlay.py` draws a render's outline on a figure at the same scale.

- **The carry is the low ready, not a lowered aim.** The first carry (the aim pose with the rifle turned down) read hunched: the chest folded forward, the elbows high and out, the rifle near the face. The low ready: the chest upright with a 5 degree lean, the head up and looking forward, the butt in or just under the shoulder pocket (the soldier: 3 cm under), the muzzle 30 to 45 degrees down (35), the elbows down and in (right elbow at the shoulder's line, left elbow under the handguard).
- **The aim brings the rifle to the head.** The sight line goes through the right eye (9 cm behind the grip), the butt's middle sits in the shoulder pocket, the cheek rests on the stock, and the head stays upright: its forward axis is the aim, so the animator's `look` leaves it alone. A least-squares solve finds the chest, the neck, the head's cant and the right clavicle; the soldier's chest turns 42 degrees to the right (the bladed stance) and its neck bends 50 degrees forward, because the M4's eye relief puts the eye 21 cm ahead of the butt.
- **Hold the chest in the root's frame.** The upper-body layers (`carry`, `aim`, `reload`, `fire`) have `"anchor": "chest"`: the chest's model-space turn is the clip's whatever the pelvis does, so a diagonal walk (pelvis 25 degrees) does not turn the rifle off the aim. Key the chest in such a clip as its model-space turn (no pelvis or spine keys).
- **Ease the layers.** `"ease": "smooth"` starts and stops a layer's weight at rest: a step of `aiming` raises the rifle in 0.25 s with no velocity step. A linear blend changes the bones' speed from 0 to full on the step's tick.
- **Re-grip, then carry.** The carry layer's graph plays `regrip` (0.45 s, from the relaxed arms to the carry: the rifle comes up and the left hand reaches the handguard by 80 % of the time) and then `carry` (a transition with `"after": 0.45`); `restart` plays the re-grip each time `hold` comes back from 0.
- **Not fixed: the off-hand IK on a `hold` step.** On a release (`hold` 1 to 0) and at the end of a re-grip the IK turns the left arm 10 to 14 degrees in two ticks; without the IK the same steps change the velocity by 0.25 of its peak. The A2 jump on a `hold` step was 13.4 degrees a tick; it is now 0.4 (re-grip) and 3.1 (release).
- **The off hand gives way to a reload.** The off-hand IK has `"yield_to": ["reload"]`: its weight drops as the reload layer's rises, so the left hand can go to the magazine pouch.
- **Fire is a short impulse.** The chest turns 3 degrees up and 1 to the right in 0.03 s and eases back to the aim by 0.25 s (the pistol: 5 degrees, 0.22 s). The aim offset layer comes after fire and reload, so a shot at any aim keeps the aim. Fire and reload mask with `upper_body_chest` (the upper body without the spine): two overrides that each pull the spine 30 % toward their clip stack up, and the first recoil missed the aim by 2 degrees at its end.
- **Reload goes to the pouch and back.** The rifle comes off the shoulder into the workspace (20 degrees down, canted 35 degrees right so the magazine well faces the left hand); the left hand strips the magazine, goes to the pouch point on the chest (`mag_pouch_l`; the carrier's own socket is the kit stream's), brings a new magazine, seats it, hits the bolt catch and goes back to the handguard as the rifle returns (2.2 s).
- **A pistol is not a short rifle.** The pistol's clip set brings its own `carry` (compressed ready: at the chest, both hands, the muzzle 15 degrees down), `regrip`, `aim_idle`, `aim_c` and grid (isosceles: the chest square, both arms out, the sight line through the right eye 39 cm behind the rear sight), `fire`, `grip_r` and `support_l`.

- **Key the upper body; leave the legs at rest.** `fire`, `reload` and `throw` play on the `upper_body` layer through its mask, so leg keys are ignored. A leg key in an upper-body clip is noise that confuses review.
- **Start and end at `aim_idle`.** A layer blends in from and out to the aim pose; a clip that starts elsewhere pops when the layer enters.
- **Keep the weapon on its line.** Fire is a short recoil and return. Big motions (reload) may leave the aim line, but return to it.

## Aim offset poses

- **Single-frame poses, made as differences from `aim_idle`.** `aim_u` is `aim_idle` with the aim raised by the grid step (for example 45 degrees); the engine stores the difference and adds it.
- **Spread the turn over the spine, and solve the last bone.** The soldier's poses turn `spine` half of the aim and solve `chest` so the two give the whole aim; everything above the chest keeps its aim pose, so the sight line stays on the eye and the butt in the pocket at every corner. Two partial pitch-and-yaw turns do not add up to the corner (the first try was 10 degrees off at 45 up and 45 left).
- **Aim in the root's frame, not the pelvis's.** A rifle stance turns the pelvis (the soldier's by 14 degrees); express the aim through the pelvis's rotation, or every pose misses by that much.
- **The reference is a pose clip too** (`aim_c`, the centre): the engine stores each pose minus it.
- **The weapon's forward axis points at the aim** in every pose. The stage 2 test checks this within 5 degrees.

## Hand poses

- The soldier's sets: `humanoid_hands.clips` (`relaxed_l`, `relaxed_r`, `fist_l`, `fist_r`), `humanoid_m4.clips` (`grip_r`, `support_l` for the handguard, `support_l_vertical` and `support_l_angled` for the foregrip options) and `humanoid_pistol.clips`. The engine does not read a held weapon's attachment clip sets yet, so a foregrip's hand pose is not chosen by the fitted foregrip.
- One key, on the finger bones only. Curl each finger about the axis across its direction and the palm's normal (the palm part's flattest axis, signed toward the thumb); the first soldier's hand clips were made that way (now the test fixture `assets/test/anims/test_humanoid_hands.clips`).
- Play hand layers last. An upper-body layer whose mask includes the fingers sets them to its clip; a grip layer after it puts the grip back. A weapon's `grip_r` closes round the `weapon` socket; its `support_l` matches the weapon's `foregrip_l` socket's shape. Put them in a clip set for that weapon (the test fixtures are `test_humanoid_rifle.clips` and `test_humanoid_pistol.clips`) and list it on the weapon's slot option, so the hand layers play the grip of the weapon held now.
- The thumb opposes the fingers on a grip; the trigger finger lies straight along the guard until `fire`.
- A new weapon needs a hand pose only when its grip shape differs. Off-hand IK moves the hand; it does not shape the fingers.

## Turns in place

The animator plays a turn clip once when the body's yaw error (`turn`) passes the threshold while the character is still, and gives the yaw to the host at the end (`Animator::take_turn`). Make each turn end in the stance turned by its `yaw`, so the pose does not jump when the host turns the body. Start a turn slowly: its blend-in adds the clip's own speed to the blend's.

- When the aim leads the body by more than about 70 degrees, a turn clip plays. It ends with the feet under the hips, facing the new way, at `idle` or `aim_idle`.
- The upper body turns first; the feet step in two or three steps for 90 degrees. The soldier's `turn_l_90` and `turn_r_90` (1.1 s, in `humanoid_locomotion.clips`): the head leads, then the chest, then the hips; the foot on the side of the turn opens half way, the other foot comes round, the first settles; one foot in the air at a time, the hips shift over the planted foot, and each step leaves and lands at rest and lifts 7 cm (the plant curve releases a foot only above 6 cm). The clip ends at `idle` turned 90 degrees about the root. A turn is not a loop: it has no seam gate, and the engine does not take the turn from the clip as root motion yet (issue #530).

## The head

The `.anim` `look` turns the neck and the head toward `aim_yaw` and `aim_pitch`, each a share of what is left and at most its limit (the soldier: neck 40 % up to 30 degrees, head the rest up to 50). Do not key a head turn into a locomotion clip to face the aim: the look does it for every clip, and a keyed turn adds to it.

## Check the feet on uneven ground

`editor_anim_params {document, ground: {kind: step, height: 0.15}}` (or `slope` with `degrees`, `stairs` with `height` and `run`) puts the viewer's animator on a test ground; the reply's `feet` gives the pelvis drop and each ankle's miss. A miss over 1 cm means a leg cannot reach: the stance is too wide or the step too high.

## Review every clip

- `render_view {clip, time}` at every key. Hands and weapon can be metres apart with no warning.
- `layer_check {poses: clips, summary: true}`: clothing must not cross the body at any key.
- Play the loop in the mesh viewer (`editor_viewer` with `clip`). Watch the seam and the feet.
- Switch the weapon with `editor_viewer {wear: {weapon: <option>}}` (on the test mannequin, `test_pistol`) while the clip `animator` plays. The grip and the off hand's target change in the same frame; the document does not change. A failing `held` line in the viewer's checks names a weapon it could not place.
- After stage 3, play the blend space through a full turn of `move_angle` and watch for crossed legs. The mannequin test `a_turn_and_a_half_of_the_movement_angle_through_the_seam_jerks_no_foot_more_than_a_straight_cycle` checks the jump.

## Locomotion gates

`tools/character/soldier_a1/check_locomotion.py` samples the clips as the kernel does and prints PASS or FAIL per clip: slide (each sole point within 5 mm of the floor moves under 1 cm in the ground's frame per contact), speed (the planted sweep matches `velocity` within 5 %), seam (pose and velocity), phase (markers, cycle lengths, real contacts within 3 %), limits (knee, hip, ankle, toes, spine twist, elbow, arm), legs (thigh, shin and foot capsules apart), smooth (a knee, ankle or toe tip changes velocity by at most 6 m/s at a key), cross (the feet stay 6 cm apart across the hips) and, for `turn_*` clips, turn (starts at idle, ends with the hips and feet turned by the name's angle). `--calibrate` runs five naive clips (a sine walk, an open loop, crossed thighs with the knees bent backward, the walk with one key that bends the knees 40 degrees more, and a turn that spins the hips 80 degrees with the feet riding along); every gate must fail on one. The first A1 clips fail `smooth` (sprint 9.7 m/s, run 6.3) and `cross` (walk_l -14.6 cm). **Two kinds of motion, two gates.** A locomotion sweep (the movement angle, the speed, the crouch, the aim's pitch and yaw, a turn) must not jump: each joint changes by at most 2 degrees a tick from the same tick with the parameters of the tick before. A layer transition (a step of `aiming`, `hold` or `reloading`) moves bones fast on purpose, so the 2 degree limit does not apply; it must not have a velocity discontinuity: against the run without the step, the largest change of a joint's velocity in one tick is at most 0.35 of the largest velocity (a linear blend has 1.0, a smooth one over n ticks about 4/n). `crates/scene-program/src/mesh_snapshot_gates.rs` runs both, the sight line (the eye within 1 cm of the rifle's sight line while aiming, standing and walking), the reload's pouch (1 cm) and the recoil's return (0.5 degrees at the clip's end).

`tools/character/soldier_a1/scene_tests.sh` runs the engine's mannequin tests with the clip sets swapped in and the test animator's sample speeds set from each clip's `velocity`; `render_sheets.py` draws contact sheets of the bound body (`--only` and `--group` put chosen clips on one sheet).
