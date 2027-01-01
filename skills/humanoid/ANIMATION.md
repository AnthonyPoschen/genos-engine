# Humanoid animation: clips that blend

A clip that plays well alone can still blend badly. These rules make clips that the engine can layer, sync and warp (the plan is [docs/systems/animation/plan.md](../../docs/systems/animation/plan.md)). Clips on the standard skeleton ([RIG.md](RIG.md)) go in a `.clips` clip set so every humanoid can use them; a character's own clips stay in its document.

## Release and regrip a moving object

[Check joint limits](RIG.md#check-the-clip-and-the-animator) throughout
the turn. For example, a rotating handle can carry a closed hand past
the forearm's twist limit even when the wrist position stays reachable.

1. Find the first impossible pose along the object's path. Start the
   release early enough to clear the grip before that pose.
2. Open the fingers and thumb as the hand's IK weight falls to zero.
   Stop following the old socket. Keep the object supported if necessary.
3. Move the open hand clear of the object. Unwind the forearm and
   approach a reachable grip on the object's new pose.
4. Ease the hand onto the new contact. Close the fingers around the grip.
   Restore full tracking for the hold.
5. Replay both transitions at and between keys. Inspect saved close views
   for clearance during release and stable contact during each hold.
   Check for sliding, penetration, sudden turns and limit violations.
   Rerun the clip check after each correction.

## Check skin motion when authoring a clip

Run the [soft-body review](../mesh-critique/GATES.md#soft-bodies-in-motion)
on each shared body after editing clips, masks, drivers or blends. Test
the endpoints, in-betweens, both sides of a cycle, transitions and the
release from contact. Sample the actual runtime blend separately from
its source clips. Keep the motion fixed while diagnosing a skin fault.

Use a temporary clip set with combinations absent from the fit. Include
a turned head with an open jaw, a wrist bend with thumb opposition,
mirrored high reaches with knee lift, and independent facial controls.
Test approach to the rig's limits separately from ordinary movement.
Compare the same triangle IDs, contact runs and clay profiles against the
previous export. Follow the [joint repair procedure](RIG.md#catch-compression-in-motion)
when several motions fail in the same place.

Check for distant collisions even when each joint stays inside its own
limits. A bent elbow on a high reach drove the hand into the face. An
index rotation crossed the middle finger while the web passed strain
checks. If the bone paths intersect, adjust the reach or finger arc.
Keep such poses as negative controls for collision detection. Skin
offsets are for local tissue compression around a plausible pose.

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

A sine-wave swing of the thigh and shin slides the feet: the soldier's gate measured 76 cm of slide per contact on one. Make the soldier's way instead (`cargo run -q --release -p genos-character-animation -- locomotion`):

- **A planted foot stays put on the ground, and the ground slides back under the in-place root at the clip's speed.** The foot rolls: heel (toe up, turning about the heel), flat, then heel-off (turning about the ball joint). The ball joint is the `toes` head, 2 cm over the sole: turn the foot about it and the toes stay flat with the toe tip fixed. Turned about the sole under the ball, the toe tip sank 7 mm and slid.
- **The hips must drop: key `offset` on `pelvis`.** A key's `offset` moves the bone's head by metres in the parent's frame after its turn. With the pelvis at a fixed height a 0.74 m step needs a 0.82 m leg to reach 0.44 m ahead: it cannot, and the feet slide. Let the planted legs set the height: the highest pelvis at which each planted knee is still bent 5 degrees (more at mid-stance in a run), smoothed. The soldier's walk bobs 4.8 cm (pelvis 2.6 to 7.4 cm under rest), the run 8.8 cm (3.8 to 12.6), the sprint 9.2 cm.
- **Place the stance behind the hip more than ahead, up to a limit.** The heel lifts behind, so the ankle there is higher and the leg reaches further back. Search the placement for the highest pelvis, with a cost for leg extension behind the hip over 26 degrees (20 in a run); without it the hips extended 35 to 55 degrees.
- **Lift before you move.** In the ground's frame the swing foot lands at rest (the velocity stays continuous at contact). At a walk the forward move waits until 3 % of the swing and ends at 90 %, so no sole point drifts while it is within 5 mm of the floor; with no wait the toe dragged 4 to 5 cm. A run's swing starts at the speed its heel-off ends with: the heel rises faster and faster to lift (the pitch eases in, as x squared), and the swing carries the ankle's speed on and lets it fade (a sig (1 - sig)^2 term). A swing that started from rest with a speed that rises as the square root of time changed a knee's velocity by 6.3 m/s (run) and 9.7 m/s (sprint) in one key; the kick takes the run to 2.2 and the sprint to 4.2. A run's forward move ends at 98 % of the swing (at 94 % the foot hung 11 cm ahead of its contact while the ground carried it back, out of reach), and the lift falls steeply at the end (skew 1.1, 1.2), so the sole comes within 5 mm of the floor only just before contact.
- **Let the late swing set the pelvis height; re-plan the rest.** The pelvis height is the highest at which the planted legs reach, and also the swing leg from 80 % of its swing (`reach_from`), where it reaches forward to its contact. Lowering the pelvis for the whole swing made the walk crouch (knees 28 degrees at contact) and the sprint drop 25 cm. Earlier in the swing a foot out of reach rises until the knee bends at least 5 degrees (`Leg.within_reach`: with q = straight-leg length^2 - distance^2, q eases to 0 as q1 exp(q / q1 - 1)); the IK's hard clamp snapped the knee straight and left the foot 14 cm (run) and 21 cm (sprint) short of its path. A backward run lets its early swing (to 25 %, `reach_until`) set the pelvis height too, where its foot reaches out in front of the movement. The soldier's swing feet now miss their path by at most 0.3 cm (the sprint).
- **Keep the swing foot inside the ankle's range of the shin** (-40 to 25 degrees): a world-space pitch blend bent the ankle 47 degrees in a backward run.
- **Key at 60 Hz or more.** The kernel interpolates each Euler angle linearly; at 30 keys a second a fast heel-off sank the sole 8 to 12 mm. The soldier keys the walk at 60 Hz, the run at 90 and the sprint at 120.
- **Plant curves.** `foot_l_plant` and `foot_r_plant` are 1 while the foot is on the ground and 0 in the air, with a short ramp at contact and lift (plan stage 6). Foot IK only works where the curve is 1. A clip in a clip set carries them as `"curves": {"foot_l_plant": [[time, value], ...]}`. Make them from the ankle height: 1 within 4 cm of the ankle's lowest point in the cycle, 0 from 6 cm. A tighter threshold (1 cm) planted the soldier's walk for only 14 % of the cycle, because the heel lifts before the toe leaves the ground; a real walk is planted about 60 % (the v2 soldier: walk 57 %, run 25 to 33 %, sprint 20 %).
- **The weapon bone holds one grip in every clip.** An upper-body layer's mask includes `weapon`; where a locomotion clip leaves it at rest, the weapon turns in the hand as the layer blends. The soldier's locomotion keys the grip that the upper-body clips key.

### Release the toes after push-off

Follow each foot from toe contact through flight, including the cycle
seam. Measure pad height on the posed skin and compare foot and toe
directions with their bind angle using [toe_bend](../../docs/systems/mesh-checks.md#humanoid-bends).
A steep ankle pitch can persist into flight. Release the toe extension
smoothly after the last loaded key so the toes follow the airborne
foot. In one sprint the toes were still extended 47° at 182 mm of
clearance. Verify both feet, the last push, the next plant, and the
lowest intervening sample. A low crawl needs its own support timing.
Use ball height during transitions where there is no gait phase.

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
- Review [hip roll and side travel](../../docs/systems/animation.md#pelvis-motion-in-a-free-walk) separately in a stationary front view. On the free walk, keep the belt level at heel contact, let the swing side dip early and let the weight transfer continue towards the planted foot. The old belt rolled late and travelled 44 mm despite passing foot and head checks. Watch the gloves past the hips on both diagonals after retiming the roll.
- The heel strikes first and the foot rolls to the toe; the knee is never locked straight in contact.
- Weight shifts over the planted foot. A turn starts in the eyes and head, then the chest, then the hips and feet.

### Check the hand in the palm frame

The bind may already curl the fingers. Adding a little rotation at
each joint once left a relaxed hand curled by 44° to 53°. Use the
wrist, middle knuckle and line across the palm as a frame. Set each
segment's desired direction in that frame. Rotate its bind direction
onto that target, then remove the accumulated parent rotation before
writing the local key. Keep the thumb web clear. Check the fingertip
arcs, stagger and spacing from the side and palm as the hand swings.

Use [`finger_bend`](../../docs/systems/mesh-checks.md#humanoid-bends)
on the exported proximal and distal bones of each finger on both sides.
This measures net bend. Inspect middle joints for a kink or a reversed
bend and check contact again where the hand supports the body.

### Keep roll out of the hinge

When the palm is planted, turning the whole forearm to aim the hand
can rotate the fold off the elbow. One crawl had 40° of residual roll
at peak flexion. Check the relative rotation against the hinge before
[fitting contact shapes](RIG.md#measure-the-inside-of-a-closing-joint).
For local unit quaternion `(v,w)` with nonnegative w and unit hinge
axis n, Genos drives the shape with `2 atan2(dot(v,n), w)` in degrees.

For a two-bone solution with a pole, let u and v be unit bind directions
down the upper and lower segments. Let a and b be the desired directions
after solving the elbow or knee position. For a positive bend, solve
the projected angle using radians.

```text
m = dot(u,n) * dot(v,n)
x = dot(u,v) - m
y = dot(u,cross(n,v))
theta = atan2(y,x) + acos(clamp((dot(a,b)-m) / hypot(x,y), -1, 1))
H = rotation(n, theta)
upper = frame(a,b) * transpose(frame(u,H*v))
lower = upper * H
```

Build each frame from its first unit vector, the second projected
perpendicular to the first and their cross product. Keep the pole or
previous frame near extension where the cross product vanishes.
Check reach and limits. Choose the continuous branch for the bind
direction. A vanishing projection needs a different hinge axis.

Transform these rotations into the hierarchy's local frames. Put
the residual wrist roll on the forearm twist bone, weighted toward
the wrist. Derive hand orientation relative to its actual parent.
Verify the palm target, forearm contour and thumb side. For a deep
knee, turn the thigh into the bend plane and preserve the world foot
orientation. Ease into the constraint. Forcing it during a shallow
sideways crawl once produced an 11.6° thigh jump in one key. Compare
adjacent frames at the planted end and through the loop seam.

### Low crawl

Pair the advancing forearm with the opposite knee. Swing that knee
outward, plant both contacts and shift weight onto them. Let the pelvis
rise slightly as the free pair clears the ground, then settle onto the
next pair. Offset the two sides by half a cycle. Keep the head low and
check the loop seam in position and velocity.

Render top and ground-level views at the same times. Measure palm, elbow,
knee and toe heights on the posed skin. Watch the loaded pair in the
ground frame after adding the clip's forward velocity. A stationary
wrist in model space slides in the world. One two-second cycle needed a
55 mm pelvis rise in place of a barely visible 6 mm. A knee corrective
then put the contact almost 4 mm below the floor. Refit the contact height
on the final mesh and check both handovers.

## The animator

A humanoid `.anim` plays a humanoid (the test fixture `assets/test/anims/test_humanoid.anim` shows the format and drives the engine tests): `speed` blends `idle`, `walk`, `run` and `sprint`; the `aim`, `reload` and `fire` layers play over the `upper_body` bone group. Set its parameters with `editor_anim_params {document, params}` and watch the clip `animator` in the mesh viewer; `editor_anim_state` shows each layer's weight. A new upper-body action is a new layer with its own parameter, not a new full-body clip.

Link each character that a person opens, not only the test mannequin. The dressed soldier had a skeleton and no animator, and the viewer showed no animation. A character needs: `set_anim`; `set_clip_sets` (its own sets); a `weapon` slot whose `mesh` options each list the weapon's clip set; the skin's `shoulder_pocket_r` socket; and on each worn layer that moves the butt (coat, plate carrier), an option with its own `sockets` and aim set. `set_slot` replaces the whole slot: send the option's `parts` and `hides` again. Then open it in the viewer, play `animator` and move the sliders (`editor/tests/dressed_soldier_viewer.rs` does this for the soldier).

## Upper-body clips

The soldier's upper-body clips come from `cargo run -q --release -p genos-character-animation -- upper`, which solves each pose from the body and the weapon and prints a gate per pose. Pose them from a licence-safe reference: the soldier's come from TC 3-22.9 (public release), figures 6-5 (low ready) and 6-7 (ready, the aim); `cargo run -q --release -p genos-character-animation -- ref-overlay` draws a render's outline on a figure at the same scale.

- **Look at what the editor shows before you fix a carry.** The user saw a cramped rifle carry in the editor while every clip gate passed: the gates measured clips, not the editor's animator with the worn weapon. `held_carry_gates` (crates/scene-program) opens the dressed soldier on the editor's path (the viewer document, the worn `weapon` option, the default parameters, the off-hand IK on), measures idle, walk, run and crouch walk, and writes the posed ticks to `genos-debug/soldier/a6/editor_carry.clips`; `cargo run -q --release -p genos-character-animation -- carry-sheet` draws them (the weapon imported on the `weapon` bone where the editor holds it).
- **A two-handed carry is the diagonal low ready across the body, not a lowered aim.** The first carry (the aim pose with the rifle turned down) read hunched. The second (TC 3-22.9's low ready: the butt in the shoulder pocket, the muzzle 40 down and 12 across) read cramped at the shoulder, the finger in the trigger guard and the left upper arm 2.4 cm into the plate. The user's references (A6): the rifle lies against the vest, the butt high on the right chest (`CARRY_BUTT_DROP` 9 cm under the pocket, `CARRY_BUTT_OUT` 2 cm outboard, `CARRY_OFF_VEST` 5.5 cm ahead of the worn layer's face so the receiver clears the front pouches), the muzzle 30 to 50 degrees down (36) and across to the left (`CARRY_ACROSS` 60), ending by the left hip; the right hand on the grip at the stomach, the left hand under the handguard or on the fitted foregrip, the chest near square (4 degrees). The index finger is indexed (`upper` `indexed_grip`: straight along the receiver, 22 degrees over the bore so the tip is over the trigger guard, off the trigger) in every `grip_r`. Gates: `upper` (muzzle, across, butt height and side) and `held_carry_gates` (both wrists within 1 cm of `grip_r` and the resolved `foregrip_l`, the muzzle bands, the butt at 0.95 to 1.42 m on the right and at most 8 cm off the carrier's plate, the finger, the arms out of the kit) in idle, walk, run and crouch walk.
- **The weapon picks its carry.** `hands.carry` in the `.weapon` file is `two_hands` (the default: a long gun) or `one_hand` (a handgun). When the animator is built, the held weapon's carry sets `hold` and `side_hold` (`genos_weapons::hands::Carry::params`): two hands weight the `carry` layer and the off hand's IK (the off hand's grip pose, `hand_l`, stays on `grip`: weighting it by `hold` stepped the left fingers 1 to 2 degrees a tick on a re-grip); one hand weights `side_carry` (mask `arm_r`, a skeleton group of the right arm and the `weapon` bone): the right arm holds the handgun at the side, the elbow a little bent, the muzzle 68 degrees down, over the shared idle, walk and run. A viewer's own parameters still win. The old pistol carry (compressed ready, both hands) stays in the pistol's set for `hold` 1.
- **The low ready's old notes.** The first carry (the aim pose with the rifle turned down) read hunched: the chest folded forward, the elbows high and out, the rifle near the face. The low ready: the chest upright with a 5 degree lean, the head up and looking forward, the butt in or just under the shoulder pocket (the soldier: 3 cm under, 5 cm out toward the shoulder, on the outermost worn layer's face: `CARRY_AHEAD`), the muzzle 30 to 45 degrees down (40), the elbows hanging by the body (`upper` `clear_pole`: the lowest elbow round the shoulder-wrist line that keeps the kit's rules). Round 3 kept the forearm 1 cm off the front pouches: the right elbow came up and 24 cm out (hugging a barrel); the lead rejected it. A soldier's sleeve rubs the front pouches: let it.
- **The aim brings the rifle up to the head, not the head down to the rifle** (TC 3-22.9: the butt sits high enough in the shoulder for an upright head). The sight line goes through the right eye, the butt sits in the shoulder pocket, the cheek rests on the stock. A least-squares solve finds the chest, the neck, the head's cant and tilt, the right clavicle, the cheek's place along the stock and the butt's height in the pocket, inside limits that are also gates: the neck at most 20 degrees forward of the chest, the right clavicle at most 12 forward or back and 10 up, and the right shoulder's skin top at least 6.5 cm under the eye (`upper/measure.rs` poses the bound body; a shoulder pushed up or back makes a hump behind the head that the bones do not show). The soldier (round 4): the chest over the hips' 32 degree blade (34), the butt on the worn layer's `shoulder_pocket_r`, the eye 15 to 21 cm behind the rifle's origin (the cheek goes back on the stock as the layer gets thicker), the stock 3.3 cm in (`STOCK_IN`). The first aim bent the neck 54 degrees and shrugged the clavicle 15 degrees: the head went down into the stock.
- **The rifle aim is bladed and upright** (A7, from the user's three reference photos). The torso does not lean toward the rifle: the spine's side bend on the pelvis and the chest's on the spine sum to at most 3 degrees, the head rolls at most 10, and the torso (the pelvis to the neck joint) leans at most 10 forward, from the hips (`HIP` and `SPINE_LEAN` 8: the spine is straight on the pelvis). The shoulders are bladed, the left forward, the shoulder line 20 to 35 degrees from square at the centre aim (the solve aims for `SHOULDER_AIM` 30). The butt sits on the worn layer's `shoulder_pocket_r` (inside the shoulder), the eye on the sight line; the neck stays in its range (A8, below) and the rifle may cant up to 8 degrees (`CANT_MAX`); A7 let the neck bend 45 to the side, and the user saw it stretched. The right elbow is out and a little down: 18 cm under the shoulder joint and 7 cm out (`AIM_POLE_R`; gate 3 to 20 cm under, at least 2 out; 10 cm under made the aiming step jerk the left forearm). The feet are staggered and planted (`locomotion` `AIM_FEET`, in the root's frame): the left foot 28 cm ahead and 30 cm left of the right, 8 degrees right of the target line (gate: within 15), the right turned out 45 (35 to 55), the knees bent 27 (5 to 30); the hips turn 26 (`AIM_STANCE_YAW`). The aim grid solves each pose by least squares (`Grid::row`): the hips' turn over the feet, the feet's pivot on their balls, the upper body's roll about the bore (the rifle and the head with it, so the eye stays on the sight line) and the spine's share, so the side bend stays 0 and the head roll at most 10 at every corner; the top row tilts the hips back 24 (`HIP_UP`; 16 arched the chest 37 back of the pelvis) and lowers the pelvis 2 cm (`KNEE_DROP_UP`: the planted balls stay). A rolled pelvis kept the torso straight in the authoring tool but turned the hips 5 degrees past the cap in the engine; the grid has none. One definition: `tools/character/animation/src/upper/measure.rs` `stance`, used by `upper` and the engine gate `the_rifle_aim_is_bladed_upright_and_planted` (`crates/scene-program/src/aim_stance_gates.rs`, the dressed soldier on the editor's path; it writes `genos-debug/soldier/a7/editor_aim.clips`, and `cargo run -q --release -p genos-character-animation -- aim-sheet` draws it). The round 5 aim passed every twist gate while it bent the torso 14.5 degrees toward the stock, rolled the head 18.5 and put the shoulder line at 42; its feet were 9.8 cm apart across the target line. The rifle reload keeps the round 5 workspace in the chest's frame (`RELOAD_WS`).

- **Move the body, not the neck** (A8, the user: "the neck is stretched wildly so the head is aligned"). Bring the rifle and the body to the head; do not pull the head to the rifle. The neck stays in its natural range: the head on the chest (and the neck bone on the chest, so an S-curve cannot hide) flexes at most 20°, bends at most 10° to the side and twists at most 15°, and the neck skin and collar edges should stretch at most 1.15 times rest (reported as `STRETCH` lines until the neck is split; `tools/character/animation/src/upper/measure.rs` `neck_rom` and the `ROM` dict, the one place for these limits; engine `crates/scene-program/src/body_rom_gates.rs`). The aim solve (`upper` `solve_aim`) keys the head's turn on the chest (`body::neck`: half on the neck bone, half on the head) and reaches the eye with the butt high in the pocket (`BUTT_UP` 5.5 cm: the pocket on the pad's lower edge), the rifle cant (at most 8°), the blade, the lean from the hips (at most 10°) and the head forward over the stock. The head does not face the target square: with the blade it looks about 20° right of the target, and the eyes look along the sight. The clavicles stay within 15° forward and 10° up in every aim and carry pose. The A7 aim bent the neck bone 45° to the side to keep the head level: the skin at the neck stretched 3.9 times. The A6 carry turned the left clavicle 55° forward; the carry now turns the chest 14° right (`CARRY_CHEST`, the spine about half), the left clavicle 8° (`CARRY_CLAV_L`), and the head looks ahead within the neck's twist.
- **Use the body for the steep aims, with a straight back** (skel3, the user: "move the body, not the neck or the back"). Aimed 45° down the hips hinge and the knees bend (the pelvis 10 cm lower and 4 cm back, `STEEP_KNEE_DROP`, `STEEP_SIT_BACK`), the torso leans at most 25° (`LEAN_DOWN_MAX`) and the chest stays at most 12° forward of the pelvis (`FOLD_STEEP`); aimed 45° up the torso leans back at most 10° and the chest arches at most 10° (`ARCH_STEEP`). `Grid::row` pulls the lean to the end of its band first, then the rifle turns in the shoulder for the rest (`STEEP_K_MIN` 0.2: the chest took 0.35 to 0.51 of the pitch): `solve_aim` with the chest fixed, the elbows' poles turned with the chest, the clavicles to 24° forward and 30° up, the cheek to 24.5 cm back on the stock, the eye at least 3 cm over the shoulder (`STEEP_*`). Skel3 result: the down rows look upright with the head up behind the sight, but the butt misses the pocket by 1.5 to 2.3 cm and the neck skin stretches 1.37 to 1.49; the up rows hold the pocket (0.5 cm) with the clavicle 0.1° past its limit. A8 and skel2 kept the upper body rigid on the chest (the back rounded 65° over a tucked pelvis, the head buried). The A7 grid bent 46° to 48° at the hips aimed down.
- **The hips take the blade, not the waist.** The plate carrier is rigid on the chest and the belt on the pelvis, so a twist between them goes into the 10 cm of cloth between and tears it. The rifle stance (TC 3-22.9) turns the feet and hips: A1's `aim_idle` has the hips 26 degrees to the right (`AIM_STANCE_YAW`; 32 before A7), and the spine and the chest share the rest of the blade. The grid's yaw turns the hips over the planted feet (the legs are solved again, the ankles stay), at most 34 degrees (`HIP_MAX`; round 3 turned them 49 at down-right; past it the feet must step: a turn in place), and the waist up to 17 degrees of twist; the top row tilts the hips back 16 (`HIP_UP`). Key the hips' turn on the root: a turn keyed on the pelvis is in the stance pelvis's frame, and a walking aim (another pelvis) missed by 2.2 degrees (1.2 on the root). The aim stance also bends the hips 8 degrees and leans the spine 14; the grid's low row bends the hips up to 25 more and the knees (the pelvis 4 cm lower and 3 cm back), so the chest stays at most 35 degrees forward of the pelvis. Gates (`upper` and the engine): the spine on the pelvis and the chest on the spine at most 12 degrees of twist, the chest on the pelvis at most 20, in the grid, the shot and the reload. The first aim twisted the chest 36 degrees on the spine (the waist 30 at the centre, 74 at the right). The pistol's isosceles stance is square (`aim_idle_square`, in the pistol's set as `aim_idle`). Round 5 (the S3b skeleton moved the neck joint to C7, which tilts the chest bone 17 degrees forward): the twist is measured about each child bone's rest direction, and the waist is the chest on the pelvis about the chest bone (the gates, `upper`, the bake's `BAKED twist` lines and `cargo run -q --release -p genos-character-animation -- twist-probe` all use this). Do not read a twist from a key's Euler y: a stale bake's chest key read 56 degrees there while the gate's twist on today's clips is 10. Past `HIP_MAX` the grid's corners pivot the feet on their balls (at most 8 degrees, `FOOT_PIVOT_MAX`: the start of a turn in place), so the waist stays at 17; the spine and the chest split the waist's twist evenly (a fixed half put 15 degrees on the spine at the cross corners). The chest's blade comes from the shoulder line (A7; 36 degrees before). The neck stays inside the A8 range (below).
- **Walk aimed with the hips turned.** The square walk under the aim twisted the waist 49 degrees. The aim stance has its own walk (`aim_walk_*` in `humanoid_directional.clips`, A1's `locomotion`): the hips 22 degrees to the right in every direction (`AIM_WALK_YAW`; with the wide A7 stance, at 26, 28 and 32 the engine's blend from `aim_idle` slid 1.6, 1.8 and 2.0 cm at -45 and 135), each direction's step from the walk sample nearest its angle to the hips, 0.8 of the walk's speed and cycle (at full length the pelvis dropped 17 cm; at other cycles a side-step slid more than 1 cm), samples at 22.5 and 157.5 degrees too (the blend at 22.5 slid 2.6 cm). The aim stance has only these moving samples: a run sample beside them dragged the cadence (3.3 cm slide). The upper body is the aim's, without the hip bend (the hinge slid the feet). The pistol's set has its own `aim_walk_*` on the square walk. Gate: waist at most 20 walking aimed in 7 directions (5).
- **The butt follows what is worn.** The character has a `shoulder_pocket_r` socket on the skin; a worn coat's and plate carrier's options each give their own on their face (`genos_meshkernel::layers::resolved_sockets`: the outermost worn layer that gives a socket wins; taking it off gives the one under it back). Each layer's option lists its own aim set (`humanoid_coat.clips`, `humanoid_carrier.clips`: `aim_idle`, `carry`, `carry_aim`, `carry_crouch`, `regrip`, the grid, `fire`, `reload`), and the outermost slot's sets come first, so the carrier's aim plays when it is worn and the body's (`humanoid_aim`, `humanoid_combat`, the locomotion set's carry) when nothing is. `upper --wear body|coat|carrier` solves each against its pocket (`Context::pocket` in `tools/character/animation/src/upper.rs`: the skin; the coat 3 cm in, 3.5 up, 3.5 out; the carrier 4 in, 4.5 up, 5 out). A pocket is where the pad's lower half sits: at the skin pocket itself the solve left the butt 1.2 cm short. Gate (`a_production_animator_puts_the_butt_on_the_worn_shoulder_pocket`): body, coat and carrier, the pocket within 1 cm of the pad's face (0.7 to 0.8), the eye within 0.5 cm of the sight line (0.1), with the carrier the arms by the kit's rules and the stock at most 1 cm into a box. Only the carrier stands out from the body: elsewhere the carry's elbows keep their poles.
- **The look gives way to the aim.** With the cheek on the stock the head cannot look elsewhere: the `look` has `"yield_to": ["aim"]`, and the aim offset turns the head with the rifle. A look that stays on turns a tilted head back to level and moves the eye off the sight line (1.9 cm).
- **Hold the chest in the root's frame.** The upper-body layers (`carry`, `aim`, `reload`, `fire`) have `"anchor": "chest"`: the chest's model-space turn is the clip's whatever the pelvis does, so a diagonal walk (pelvis 25 degrees) does not turn the rifle off the aim. Key the chest in such a clip as its model-space turn when the layer plays over a square stance (the carry). Over a turned stance (the aim, fire, reload), key the stance's pelvis and spine too (the masks leave them to the base) and the chest under them (`clip_from(spine=, pelvis=)`): with the chest keyed as its model turn over hips turned 32 degrees, the fire layer twisted the chest 9 degrees for a tick at each end of its blend.
- **Ease the layers.** `"ease": "smooth"` starts and stops a layer's weight at rest: a step of `aiming` raises the rifle in 0.25 s with no velocity step. A linear blend changes the bones' speed from 0 to full on the step's tick.
- **Re-grip, then carry.** The carry layer's graph plays `regrip` (0.45 s, from the relaxed arms to the carry: the rifle comes up and the left hand reaches the handguard by 80 % of the time) and then `carry` (a transition with `"after": 0.45`); `restart` plays the re-grip each time `hold` comes back from 0. The carry turns the chest 12 degrees (round 3: 22, the waist 27 walking) and keys the spine so it takes half (the layer blends the spine 30 % toward its key); under the aim the graph cross-fades to `carry_aim` (the same carry, the spine square), or the carry's spine stayed 21 % in the aim and twisted the grid's corners past 12.
- **Author the arm where the IK target is, with the elbow bent.** The off-hand IK snapped the left arm 10 to 14 degrees in two ticks on a `hold` step for two reasons: the clips held the hand 8.5 cm from the fitted foregrip's `foregrip_l` (the IK pulled it there), and the carry's left arm was almost straight (5 degrees: no steady bend plane; on a release the rifle leaves the arm's reach and the arm snapped straight). The soldier's clips put the left wrist on the default (vertical) foregrip's `foregrip_l`, the carry turns the chest 22 degrees so the left elbow bends 47 (gate: at least 20), and the IK's bend hint and soft reach (`two_bone_toward`) do the rest: re-grip 0.21, release 0.33 of the peak (gate 0.35). Gate the carry on the weapon the clips hold: `held_weapon_gates` measures the left wrist against the held M4's resolved `foregrip_l` (the fitted foregrip's wins), not the test rifle's (its foregrip sits 6 cm from the M4's vertical grip).
- **A crouch leans the carry; its own clip keeps the muzzle.** The carry's anchor has `"anchor_yield": ["crouch"]`: crouched, the chest follows the crouch's lean (18 degrees; the crouch alone 19) instead of staying upright over bent legs. With the standing carry the muzzle then pointed 52 degrees down. `carry_crouch` holds the rifle 35 degrees down in the world over the crouch's chest (its chest key is past the wanted turn, because the layer blends the chest only 70 % toward its key when the anchor gives way); the carry layer's graph cross-fades `carry` and `carry_crouch` over 0.6 s when `crouch` passes 0.5 (a `blend1d` on `crouch` follows the parameter's step in one tick: the arm jumped 63 degrees).
- **The off hand gives way to a reload.** The off-hand IK has `"yield_to": ["reload"]`: its weight drops as the reload layer's rises, so the left hand can go to the magazine pouch.
- **Compare reloads by bone and time.** Track order changes when a shared neck or spine splits. Comparing by index once reported a 179.99° error on a matching reload. Run `cargo run -q --release -p genos-character-animation -- actions --check` to reconstruct the neck curve, sample at the authored times and measure the rotation difference.
- **Fire is a short impulse.** The chest turns 3 degrees up and 1 to the right in 0.03 s and eases back to the aim by 0.25 s (the pistol: 5 degrees, 0.22 s). The aim offset layer comes after fire and reload, so a shot at any aim keeps the aim. Fire and reload mask with `upper_body_chest` (the upper body without the spine): two overrides that each pull the spine 30 % toward their clip stack up, and the first recoil missed the aim by 2 degrees at its end.
- **Reload goes to the pouch and back.** The rifle comes off the shoulder into the workspace (20 degrees down, canted 35 degrees right so the magazine well faces the left hand); the left hand strips the magazine, goes 3 cm over the carrier's `mag_pouch_l` socket (soldier-v2-s3b: chest, 0.0898, 1.2608, 0.2200, the pouch's opening), the elbow out so the arm clears the plate, brings a new magazine, seats it, hits the bolt catch and goes back to the handguard as the rifle returns (2.2 s).
- **Clear the kit, but let the sleeves rub.** The dressed soldier's carrier and pouches stand out 6 to 8 cm from the body; an arm posed on the bare body goes through them (the first carry's right sleeve went 43 mm into the side pouch). `tools/character/animation/src/upper/measure.rs` `KIT` holds them as boxes on the chest (from the dressed cage), each with a rule; `RADIUS` the coat's sleeve (3 cm thicker than the arm) and the arm along each bone. "clear": the sleeve at least 1 cm from the side pouches (where the arm swings), the arm 1 cm from the plates' edges and the back. "contact": the sleeve at most 5 mm into the front pouches and the cummerbund (a soldier's sleeve rubs them). The armhole, the top quarter of the upper arm, is not checked; the left forearm meets the front pouches in a reload. Gate (`upper` and the engine, carrying still, walking, running, crouched and through a reload, with the carrier worn): every margin at least 0. Round 2's carry fails it (the sleeve 8.4 cm past the side pouch's rule), round 3's too (the forearm 9 mm into the front pouch). The side pouch keeps the right elbow about 15 cm out from the shoulder joint: that is the sleeve's 1 cm over a pouch 7 cm wider than the shoulder.
- **Keep arm keys off 90 degrees about y.** The mesh kernel blends Euler keys and the engine turns; an upper arm passing within a degree of 90 about y blended 0.6 mm apart between keys (`rig_bridge`). `upper` `fix_gimbal` rolls the upper arm about its own length round those times and the forearm back (the elbow and the hand stay).
- **A pistol is not a short rifle.** The pistol's clip set brings its own `carry` (compressed ready: at the chest, both hands, the muzzle 15 degrees down), `regrip`, `aim_idle`, `aim_c` and grid (isosceles: the chest square, both arms out, the sight line through the right eye 39 cm behind the rear sight), `fire`, `reload` (1.76 s: the pistol comes back to the chest, canted, the left hand to the pouch and back), `grip_r` and `support_l`. A worn weapon's set comes first, so these replace the rifle's clips of the same name (before, the pistol played the rifle's aim). The pistol sits in the hand at its own angle: its `grip_r` socket has a turn (`upper --fit-pistol-grip`); the weapon build (`assets/source/m4/build/sockets.json`, `pistol`) sets it, so a rebuild keeps it, so the right wrist bends 17 degrees in the aim and 15 in the carry (67 and 74 with the rifle's; gate 45). The support hand wraps the firing hand: the pistol's `foregrip_l` is the support wrist beside and under the grip (0.055, -0.095, -0.045; it was 10.5 cm out at the bore's height and the hand showed open beside the pistol), its turn `PISTOL_SUPPORT` (`--fit-pistol-support`: the left wrist bends 17 degrees in the aim, 14 in the carry), and the support arm keeps a bend (at most 0.92 of its reach) so the off-hand IK reaches it while walking. Gate: the support wrist at most 14 cm from the firing wrist (13).

- **One human clip per hand action, not per weapon.** The `action` layer (`"one_shot": true`, mask `upper_body_chest`, anchor `chest`) plays `rack_handle`, `charge_handle_r` (the AK: a right-hand charge; the clip keys the `weapon` bone so the weapon stays in the left hand, and gives the right hand's window in `reach_right`), `rack_slide`, `bolt_catch_press`, `slide_release`, `mag_change_tactical` or `mag_change_empty` once when the held weapon starts it (`Animator::play`); every animator must find all six states, so the body set (`humanoid_combat.clips`) has all six and the pistol's set its own four. Each clip has an `action` object: markers (`grab`, `pull`, `release`, `seat`, `press`; a change also `stow`, the hand at the pouch, and the empty change `drop`), reach windows (a grip purpose, `start`/`on`/`off`/`end`, the wrist and the hand's turn `hand` in the grip socket's frame), the magazine's `carry` and the pouch (`stow`: the magazine's frame on the chest bone). The IK places the wrist and turns the hand to the socket's frame times `hand` by its weight (`Animator::set_socket_turn`), so a grip turned on another weapon turns the hand; the turn stays while the IK lets go (removing it at the window's end popped the fingers 4.4 degrees a tick). The left hand's `action_hand` IK reaches the weapon's moving grab socket by the `reach` parameter, so the clip's arm only has to come near it: on the M4 the IK moves the wrist 0.03 cm, on the side-handle fixture 24 cm. `cargo run -q --release -p genos-character-animation -- actions --write` makes them from each worn layer's `aim_idle` (run it after `upper --write`, which writes the sets whole). What made the pops (the gate: no joint's turn speed changes more than 2 degrees a tick): a reach ramp under 0.3 s when the grip is far from the clip's wrist (one-tick ramps: 60 degrees a tick); the target following the part after the hand let go (the handle springs home in 54 ms: freeze the target at `off`); two windows that switch instead of crossing (cross them over the same time so the weights sum to 1); a magazine strip at the mechanism's free-fall ease (its speed is highest when the next move starts from rest: strip with the hand's ease); a hand turn of 130 to 170 degrees between grips in a short reach (the overhand pistol rack turns the palm about 170 degrees: it takes a 0.86 s reach, one eased move on a curved path outside the slide, the elbow's pole swung out and a little down, and the forearm's roll unwrapped and eased into its 110 degree limit: `solve_arm(..., twists=)`; with the roll clipped hard at the limit the forearm stopped in one tick, 7.8 degrees a tick, and a via turn between two slerps stepped the hand's speed, 8.3) or a big move in under 0.35 s; an IK let-go while the layer blends out (end the last reach window before the clip's blend out: the empty change ends 0.75 s after the press); a clock between ticks that read the state before its event (the hand's target flicked to the seated magazine for one tick: `motion` reads an action's start for a clock just before it).
- **Key the upper body; leave the legs at rest.** `fire`, `reload` and `throw` play on the `upper_body` layer through its mask, so leg keys are ignored. A leg key in an upper-body clip is noise that confuses review.
- **Start and end at `aim_idle`.** A layer blends in from and out to the aim pose; a clip that starts elsewhere pops when the layer enters.
- **Keep the weapon on its line.** Fire is a short recoil and return. Big motions (reload) may leave the aim line, but return to it.

## Aim offset poses

Check the dressed character after IK at the centre and all eight extremes.
Record sight error, clavicle and trunk rotation, wrist miss, and maximum
rest-to-posed edge length ratios on neck skin and collar separately. A centred
sight can coexist with stretched skin. Compare the same pose with different
weights, then the same weights with different torso and neck turns. A skin
edge ratio alone cannot establish that a bone elongated.

For elbows, calibrate the positive bend direction from a known flexed pose
in the upper arm frame. Test an intentionally reversed bend. A symmetric
local rotation limit accepted a 63° backward bend in isolation. Check the
signed hinge angle after solving and measure forearm twist separately.
Check printed joint speed changes against their limits even on passing lines.

- **Single-frame poses, made as differences from `aim_idle`.** `aim_u` is `aim_idle` with the aim raised by the grid step (for example 45 degrees); the engine stores the difference and adds it.
- **Spread the turn over the spine, and solve the last bone.** The soldier's poses turn `spine` half of the aim and solve `chest` so the two give the whole aim; everything above the chest keeps its aim pose, so the sight line stays on the eye and the butt in the pocket at every corner. Two partial pitch-and-yaw turns do not add up to the corner (the first try was 10 degrees off at 45 up and 45 left).
- **Aim in the root's frame, not the pelvis's.** A rifle stance turns the pelvis (the soldier's by 32 degrees); express the aim through the pelvis's rotation, or every pose misses by that much.
- **The reference is a pose clip too** (`aim_c`, the centre): the engine stores each pose minus it.
- **The weapon's forward axis points at the aim** in every pose. The stage 2 test checks this within 5 degrees.

## Hand poses

- The soldier's sets: `humanoid_hands.clips` (`relaxed_l`, `relaxed_r`, `fist_l`, `fist_r`), `humanoid_m4.clips` (`grip_r`, `support_l` for the handguard), `humanoid_m4_vertical.clips` and `humanoid_m4_angled.clips` (each a `support_l`, listed on the M4's foregrip options: the fitted foregrip's set comes first, so its hand pose plays) and `humanoid_pistol.clips`. A foregrip's `foregrip_l` is the support wrist in the support pose, not the grip's middle.
- One key, on the finger bones only. Curl each finger about the axis across its direction and the palm's normal (the palm part's flattest axis, signed toward the thumb); the first soldier's hand clips were made that way (now the test fixture `assets/test/anims/test_humanoid_hands.clips`).
- Play hand layers last. An upper-body layer whose mask includes the fingers sets them to its clip; a grip layer after it puts the grip back. A weapon's `grip_r` closes round the `weapon` socket; its `support_l` matches the weapon's `foregrip_l` socket's shape. Put them in a clip set for that weapon (the test fixtures are `test_humanoid_rifle.clips` and `test_humanoid_pistol.clips`) and list it on the weapon's slot option, so the hand layers play the grip of the weapon held now.
- The thumb opposes the fingers on a grip; the trigger finger lies straight along the guard until `fire`.
- A new weapon needs a hand pose only when its grip shape differs. Off-hand IK moves the hand; it does not shape the fingers.

## Turns in place

The animator plays a turn clip once when the body's yaw error (`turn`) passes the threshold while the character is still, and gives the yaw to the host at the end (`Animator::take_turn`). Make each turn end in the stance turned by its `yaw`, so the pose does not jump when the host turns the body. Start a turn slowly: its blend-in adds the clip's own speed to the blend's.

- When the aim leads the body by more than about 70 degrees, a turn clip plays. It ends with the feet under the hips, facing the new way, at `idle` or `aim_idle`.
- The upper body turns first; the feet step in two or three steps for 90 degrees. The soldier's `turn_l_90` and `turn_r_90` (1.1 s, in `humanoid_locomotion.clips`): the head leads, then the chest, then the hips; the foot on the side of the turn opens half way, the other foot comes round, the first settles; one foot in the air at a time, the hips shift over the planted foot, and each step leaves and lands at rest and lifts 7 cm (the plant curve releases a foot only above 6 cm). The clip ends at `idle` turned 90 degrees about the root. A turn is not a loop: it has no seam gate, and the engine does not take the turn from the clip as root motion yet (issue #530).

## The head

The `.anim` `look` turns the neck and the head toward `aim_yaw` and `aim_pitch`. With `"chain": "head_turn"` it spreads the turn over `neck_1`, `neck_2` and `head` by the skeleton's share rule, and each bone stays inside its skeleton limit; the head takes what a bone at its limit leaves ([RIG.md](RIG.md), "Joint limits and share rules"). The older form (`bones`, each a share and a limit in the `.anim`) still loads.

The clip generators key one `spine` and one `neck` (`tools/character/animation/src/rig.rs` `Chain`): the skeleton's share rule splits each key into the two bones, and `cargo run -q --release -p genos-character-animation -- clipsets` turns the clip sets from one form to the other (`regen.sh` merges first and splits after). `tools/character/animation/src/upper/measure.rs` reads the joint limits and share rules from the skeleton; do not keep a range in a script. A head turn on the chest is split by `head_turn` (`upper` `body::neck`). Do not key a head turn into a locomotion clip to face the aim: the look does it for every clip, and a keyed turn adds to it.

Keep blink and speech tracks on separate masked layers. Put the lids in
one group and the jaw, lips, mouth corners and tongue in another. Leave
head rotation to the base or look controller. Try a looping blink and
a speech weight that defaults to zero. Use `editor.anim_params` and
`editor.anim_state` to check the two layers during locomotion, then
turn speech off. Test the clips alone as well. A keyed sequence shows
the available mouth poses. Driving them from speech requires timing data.

## Check gaze and blink

Rotate each globe around its own centre. Attach iris coordinates to
the moving surface and track a forward vertex to verify real rotation.
Hold the head still for the first test. Cross gaze directions with
partial and full blinks, then repeat the test with the head moving.

On the cage and evaluated surface, measure margin clearance and test
nonadjacent faces for intersections at each frame. Cast a grid through
each eye. Require globe hits at rest and none during full closure.
Record pitch, extent and view. Test oblique views separately. Check edge
lengths relative to rest even when collision and coverage checks pass.
Dunlin B6 hid the globe but compressed an inner corner edge to 11% of
its length. Keep this kind of study separate from a validated game rig.

Drive the upper and lower lids separately from eye pitch in head space.
In Dunlin B7 the upper margin moved up to 1.8 mm up or 2.15 mm down.
The lower margin followed about half as far. Taper travel at both corners
and fade the follow contribution as the blink takes over. These keyed
offsets were tuned for one head. Check the downward view for exposed
white above the iris and the upward view for a buried pupil.

Run `tools/mesh/edge-strain.sh REST POSED --part face` from the engine
root on matching native documents. Save the extreme edge IDs. Compare
each topology with its own rest state. B6's shortest relative edge fell
to 0.112 and its longest reached 1.980. B7 measured 0.508 and 1.540.
Use `--min` and `--max` only for a calibrated fixture. Check more than
closure. The smallest B7 lid clearance came between keys during a gaze
change. Sample native poses halfway between keys, verify against the
authoring coordinates at matching ticks, then inspect rendered frames.
A sampled corrective clip establishes playback for that sequence only.

## Check the feet on uneven ground

`editor_anim_params {document, ground: {kind: step, height: 0.15}}` (or `slope` with `degrees`, `stairs` with `height` and `run`) puts the viewer's animator on a test ground; the reply's `feet` gives the pelvis drop and each ankle's miss. A miss over 1 cm means a leg cannot reach: the stance is too wide or the step too high.

## Precision and independent fingers

Stage a reach in order. Let the gaze settle on the target as the arm
lifts, turn the forearm about its own axis, open the web and then oppose
the thumb. Stagger the remaining fingers through contact and release.
Anchor the measurement in the hand so wrist travel cannot pass a finger
test. Compare an open pose to the hold, then check the release.

For a second test, keep the palm visible while unfolding the fingers
one by one. Verify the first four plateaus by fingertip height relative
to the proximal segment. For five, measure the thumb spreading away from
the index. Review [both surfaces](../mesh-critique/GATES.md#poses-and-animation)
with each clothing option. A wider glove changes contact even with
identical joint rotations.

## Review every clip

For a motion review, capture a clean loop and the same loop with bones. In the engine repository, use [the editor video harness](../../docs/systems/animation.md#record-and-inspect-a-viewer-clip). First play the raw clip. Then record the animator, read its layer weights and compare the same phases. A hidden slot can still leave its pose override active. Inspect a gloved close-up at both arm reversals and where the hand passes the hip. Use a second angle before diagnosing penetration from a silhouette.

For an engine A/B comparison, changing the working directory can still load the same shared clips. The editor resolves them from the compiled `genos_scene_lib::repo_root()`. Point a scratch document's clip references at the saved baseline explicitly. Verify clip hashes and compare the pixels at a phase where the pose changed before labelling any image.

- `render_view {clip, time}` at every key. Hands and weapon can be metres apart with no warning.
- `layer_check {poses: clips, summary: true}`: clothing must not cross the body at any key.
- Play the loop in the mesh viewer (`editor_viewer` with `clip`). Watch the seam and the feet.
- Switch the weapon with `editor_viewer {wear: {weapon: <option>}}` (on the test mannequin, `test_pistol`) while the clip `animator` plays. The grip and the off hand's target change in the same frame; the document does not change. A failing `held` line in the viewer's checks names a weapon it could not place.
- After stage 3, play the blend space through a full turn of `move_angle` and watch for crossed legs. The mannequin test `a_turn_and_a_half_of_the_movement_angle_through_the_seam_jerks_no_foot_more_than_a_straight_cycle` checks the jump.

## Locomotion gates

When changing stride duration, [update the animator speeds](../../docs/systems/animation.md#free-crouch-walk) with the clips. Compare the same elapsed time to see pace and the same gait phase to see pose changes. In a crouch, measure both wrists against the higher knee before testing glove contact. Sample upright and idle blends too. A clear wrist can still leave fingers crossing the clothing.

For a free walk, [regenerate just the walks](../../docs/systems/animation.md#head-motion-in-a-free-walk) with `--walks-only`. Inspect a full stride from a fixed camera with the floor in frame. Compare a close crop of the crown in the same view before and after. A fixed head angle can hide abrupt changes in height. Check the head in root space and the helmet in the rendered frames, including the transition back to frame zero. Recheck dressed hands and foot contact whenever pelvis height changes.

`cargo run -q --release -p genos-character-animation -- check-locomotion` samples the clips as the kernel does and prints PASS or FAIL per clip: slide (each sole point within 5 mm of the floor moves under 1 cm in the ground's frame per contact), speed (the planted sweep matches `velocity` within 5 %), seam (pose and velocity), phase (markers, cycle lengths, real contacts within 3 %), limits (knee, hip, ankle, toes, spine twist, elbow, arm), legs (thigh, shin and foot capsules apart), smooth (a knee, ankle or toe tip changes velocity by at most 6 m/s at a key), cross (the feet stay 6 cm apart across the hips) and, for `turn_*` clips, turn (starts at idle, ends with the hips and feet turned by the name's angle). `--calibrate` runs five naive clips (a sine walk, an open loop, crossed thighs with the knees bent backward, the walk with one key that bends the knees 40 degrees more, and a turn that spins the hips 80 degrees with the feet riding along); every gate must fail on one. The first A1 clips fail `smooth` (sprint 9.7 m/s, run 6.3) and `cross` (walk_l -14.6 cm). **Two kinds of motion, two gates.** A locomotion sweep (the movement angle, the speed, the crouch, the aim's pitch and yaw, a turn) must not jump: each joint changes by at most 2 degrees a tick from the same tick with the parameters of the tick before. A layer transition (a step of `aiming`, `hold` or `reloading`) moves bones fast on purpose, so the 2 degree limit does not apply; it must not have a velocity discontinuity: against the run without the step, the largest change of a joint's velocity in one tick is at most 0.35 of the largest velocity (a linear blend has 1.0, a smooth one over n ticks about 4/n). `crates/scene-program/src/mesh_snapshot_gates.rs` runs both, the sight line (the eye within 1 cm of the rifle's sight line while aiming, standing and walking), the reload's pouch (1 cm) and the recoil's return (0.5 degrees at the clip's end).

`tools/character/soldier_a1/scene_tests.sh` runs the engine's mannequin tests with the clip sets swapped in and the test animator's sample speeds set from each clip's `velocity`; `render-sheets` draws contact sheets of the bound body (`--only` and `--group` put chosen clips on one sheet).

## Diagnose a grip change at a joint stop

Trace wrist, elbow and finger rotations at the same tick. Compare the
requested turn with the retained turn before editing the clip. The M4
reload showed a finger spike when the wrist reached its stop. Easing
the wrist reduced the peak across the hand. For an elbow that spins as
the target crosses it, inspect the current bend perpendicular to the
shoulder-to-wrist line before projecting it into the target plane.

Check peak change across the whole action as well as the original bad
tick. Keep the full-contact tick count, grip miss, turn error and object
travel in the comparison. Exercise both ends of a reload or regrip.

## Fit a neck correction to more than the static poses

Include an action that drives the same joints. A1 passed the nine aim
poses but reached 1.170× stretch on reload. Include the peak action pose
in the fit, then recheck the full action and a separate carry pose.
Measure skin and garment maxima independently. Show the head position
beside the strain plot. Reduced strain cannot establish improved posture.
