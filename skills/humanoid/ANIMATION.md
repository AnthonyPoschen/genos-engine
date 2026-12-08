# Humanoid animation: clips that blend

A clip that plays well alone can still blend badly. These rules make clips that the engine can layer, sync and warp (the plan is [docs/systems/animation/plan.md](../../docs/systems/animation/plan.md)). Clips on the standard skeleton ([RIG.md](RIG.md)) go in a `.clips` clip set so every humanoid can use them; a character's own clips stay in its document.

## Names

`<action>_<direction>` for locomotion, `<action>` for the rest. Lower case, underscores.

| Kind | Names |
|---|---|
| Locomotion, 8 directions per gait | `walk_f`, `walk_fr`, `walk_r`, `walk_br`, `walk_b`, `walk_bl`, `walk_l`, `walk_fl`; the same for `run`, `crouch_walk` |
| Idles | `idle`, `aim_idle`, `crouch_idle` |
| Turns in place | `turn_l_90`, `turn_r_90`, `turn_l_180`, `turn_r_180` |
| Upper body | `fire`, `reload`, `throw`, `hit_react` |
| Aim offset poses | `aim_u`, `aim_d`, `aim_l`, `aim_r`, `aim_ul`, `aim_ur`, `aim_dl`, `aim_dr` |
| Hand poses | `relaxed_l`, `fist_r`; each weapon's `grip_r` and `support_l`, in its own clip set |
| Variants | an action's variants: `death_a`, `death_b` (ADR 0047) |

`f` is forward along +Z, `r` is the character's right. A direction is the way the body moves while the chest faces forward.

## Locomotion cycles

- **Phase 0 is the left foot's contact.** Every cycle starts at the frame the left heel touches the ground, and loops back to it. Mark it `foot_l_down` and the right contact `foot_r_down` (plan stage 3). The blend space syncs clips by these markers; clips that start at different phases tangle the legs mid-blend.
- **One cycle length per gait.** All 8 walk directions take the same time (a walk cycle of two steps is about 1.0 to 1.1 s; a run about 0.7 s), so normalized time lines up.
- **Speeds are real.** A walk moves about 1.4 m/s, a run 3.5 to 4 m/s, a sprint about 6 m/s. Stride length = speed × cycle time ÷ 2. A foot that slides on the ground is a stride that does not match the speed.
- **The loop is seamless.** The last key equals the first; check the velocity across the seam too (the key before the end and the key after the start move the same way).
- **Plant curves.** `foot_l_plant` and `foot_r_plant` are 1 while the foot is on the ground and 0 in the air, with a short ramp at contact and lift (plan stage 6). Foot IK only works where the curve is 1. A clip in a clip set carries them as `"curves": {"foot_l_plant": [[time, value], ...]}`. Make them from the ankle height: 1 within 4 cm of the ankle's lowest point in the cycle, 0 from 6 cm. A tighter threshold (1 cm) planted the soldier's walk for only 14 % of the cycle, because the heel lifts before the toe leaves the ground; a real walk is planted about 60 %.

## Directions

- **Diagonals can be a 50/50 blend of their neighbours** when every cycle starts at the left foot's contact: the soldier's `walk_fl` is `walk_f` and `walk_l` slerped per key.
- **The soldier side-steps at both gaits**: lead foot out about 12 degrees of thigh abduction (about +Z for the left leg), trail foot closes in, the planted foot's angle falls as the body moves over it, the swing knee lifts 30 degrees at a walk and 55 at a run, the feet stay flat. Check that the feet never cross over a cycle.
- **Strafes cross the legs, or side-step; pick one per gait and keep it.** A side-step (lead foot out, trail foot follows) reads better at a walk; a crossover suits a run.
- **The pelvis turns toward the movement; the chest stays forward.** About 20 to 30 degrees at the diagonals. This counter-rotation is what warping extends between samples.
- **Backward is the forward cycle reversed and re-phased, not just reversed.** Reversed, the foot lands toe first, which is right for walking backward; shift it so phase 0 is again the left foot's contact (the forward cycle's 0.5), shorten the steps and lean the body back.
- **Mirror only true mirrors.** `walk_fr` mirrored across X gives `walk_fl`; `walk_r` mirrored gives `walk_l`. Mirroring swaps `_l` and `_r` bones and negates the Y and Z Euler angles.

## Body mechanics a viewer reads

- Arms swing opposite to the legs; the swing is larger in a run.
- The pelvis drops on the passing leg and rises at the stride's end; the head stays steadier than the hips.
- The heel strikes first and the foot rolls to the toe; the knee is never locked straight in contact.
- Weight shifts over the planted foot. A turn starts in the eyes and head, then the chest, then the hips and feet.

## The animator

A humanoid `.anim` plays a humanoid (the production one is being rebuilt; the test fixture `assets/test/anims/test_humanoid.anim` shows the format and drives the engine tests): `speed` blends `idle`, `walk`, `run` and `sprint`; the `aim`, `reload` and `fire` layers play over the `upper_body` bone group. Set its parameters with `editor_anim_params {document, params}` and watch the clip `animator` in the mesh viewer; `editor_anim_state` shows each layer's weight. A new upper-body action is a new layer with its own parameter, not a new full-body clip.

## Upper-body clips

- **Key the upper body; leave the legs at rest.** `fire`, `reload` and `throw` play on the `upper_body` layer through its mask, so leg keys are ignored. A leg key in an upper-body clip is noise that confuses review.
- **Start and end at `aim_idle`.** A layer blends in from and out to the aim pose; a clip that starts elsewhere pops when the layer enters.
- **Keep the weapon on its line.** Fire is a short recoil and return. Big motions (reload) may leave the aim line, but return to it.

## Aim offset poses

- **Single-frame poses, made as differences from `aim_idle`.** `aim_u` is `aim_idle` with the aim raised by the grid step (for example 45 degrees); the engine stores the difference and adds it.
- **Spread the turn over the spine, and solve the last bone.** The soldier's poses turn `spine` 35 % of the aim and solve `chest` so the two give the whole aim: two partial pitch-and-yaw turns do not add up to the corner (the first try was 10 degrees off at 45 up and 45 left).
- **Aim in the root's frame, not the pelvis's.** A rifle stance turns the pelvis (the soldier's by 14 degrees); express the aim through the pelvis's rotation, or every pose misses by that much.
- **The reference is a pose clip too** (`aim_c`, the centre): the engine stores each pose minus it.
- **The weapon's forward axis points at the aim** in every pose. The stage 2 test checks this within 5 degrees.

## Hand poses

- One key, on the finger bones only. Curl each finger about the axis across its direction and the palm's normal (the palm part's flattest axis, signed toward the thumb); the first soldier's hand clips were made that way (now the test fixture `assets/test/anims/test_humanoid_hands.clips`).
- Play hand layers last. An upper-body layer whose mask includes the fingers sets them to its clip; a grip layer after it puts the grip back. A weapon's `grip_r` closes round the `weapon` socket; its `support_l` matches the weapon's `foregrip_l` socket's shape. Put them in a clip set for that weapon (the test fixtures are `test_humanoid_rifle.clips` and `test_humanoid_pistol.clips`) and list it on the weapon's slot option, so the hand layers play the grip of the weapon held now.
- The thumb opposes the fingers on a grip; the trigger finger lies straight along the guard until `fire`.
- A new weapon needs a hand pose only when its grip shape differs. Off-hand IK moves the hand; it does not shape the fingers.

## Turns in place

- When the aim leads the body by more than about 70 degrees, a turn clip plays. It ends with the feet under the hips, facing the new way, at `idle` or `aim_idle`.
- The upper body turns first; the feet step in two or three steps for 90 degrees.

## The head

The `.anim` `look` turns the neck and the head toward `aim_yaw` and `aim_pitch`, each a share of what is left and at most its limit (the soldier: neck 40 % up to 30 degrees, head the rest up to 50). Do not key a head turn into a locomotion clip to face the aim: the look does it for every clip, and a keyed turn adds to it.

## Check the feet on uneven ground

`editor_anim_params {document, ground: {kind: step, height: 0.15}}` (or `slope` with `degrees`, `stairs` with `height` and `run`) puts the viewer's animator on a test ground; the reply's `feet` gives the pelvis drop and each ankle's miss. A miss over 1 cm means a leg cannot reach: the stance is too wide or the step too high.

## Review every clip

- `render_view {clip, time}` at every key. Hands and weapon can be metres apart with no warning.
- `layer_check {poses: clips, summary: true}`: clothing must not cross the body at any key.
- Play the loop in the mesh viewer (`editor_viewer` with `clip`). Watch the seam and the feet.
- Switch the weapon with `editor_viewer {wear: {weapon: <option>}}` (on the test mannequin, `test_pistol`) while the clip `animator` plays. The grip and the off hand's target change in the same frame; the document does not change. A failing `held` line in the viewer's checks names a weapon it could not place.
- After stage 3, play the blend space through a full turn of `move_angle` and watch for crossed legs.
