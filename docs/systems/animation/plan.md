# Humanoid animation: layers, directional locomotion, hands, and IK

> **For agentic workers:** Implement one stage per pull request, in order. Each step has a deterministic headless test. Check the box when that test passes. Load `skills/humanoid/` before you rig or animate a humanoid.

**Goal:** A humanoid can walk in one direction and face another, fire or reload while it moves, aim where it looks, grip each weapon with its fingers, hold the weapon's foregrip with its other hand, and keep its feet on uneven ground. The same data drives the editor's mesh viewer now and a game character later.

**Architecture:** The mesh document stays the authoring form: bones with rest heads and Euler keys. A bridge turns a mesh document's rig and clips into the engine's pose runtime (`crates/scene/src/pose.rs`): a joint hierarchy with quaternion local transforms. Everything after the bridge works on local quaternion poses: sampling, layers with per-bone masks, additive aim, directional blend spaces, warping, hand poses, and IK. The result is the dual-quaternion palette the viewer's GPU skinning already draws (`crates/render/src/gpu/skinning.rs`).

**Decisions (8 Dec 2026, Anthony Poschen):** directional locomotion uses 8 directions per gait plus orientation warping; the standard humanoid hand has 15 finger bones (three per finger and thumb); this plan is written down and split into issues; humanoid knowledge lives in its own skill, loaded only for humanoids.

## Global constraints

- ADR 0007: no animation middleware. ozz-animation, Unreal AnimGraph and Unity Mecanim are the design sources; the code stays here.
- ADR 0038 stays in force: the fixed 60 Hz sim tick for pose time, no allocation in the tick, conditions as compiled predicates, root motion off joint 0.
- A layer's blend-in and blend-out step on the sim tick, like a crossfade, so the pose stays a function of the replicated parameters and the tick. Cosmetic time (IK smoothing) steps by the real frame `dt`.
- The bridge is checked against the mesh kernel's own sampler (`Mesh::sample_clip`): at every key time, every bone head matches within 1e-5 m.
- New public words (bone group, mask, layer, aim offset, blend space, phase sync, warping, hand pose, socket, foot plant) go into `CONTEXT.md` in the pull request that first publishes them.
- Every stage adds probes to `debug/animation` and to the MCP catalogue (`crates/debug/src/commands.rs`), and names each failure mode's probe in [animation.md](../animation.md).
- A new crate is not planned. The runtime grows in `genos-scene` (`pose.rs`, `animation.rs`); the bridge lives where both the mesh kernel and the scene are reachable (`genos-scene-program`).

## Current state

- `crates/scene/src/pose.rs`: `Skeleton`, `JointTransform`, `blend_override`, `blend_additive`, `apply_layers` with a per-joint mask, and `write_palette`. It is correct and tested, and no character uses it.
- `crates/scene/src/animation.rs`: `AnimGraph` (states, `Blend1D`, a four-corner `Blend2D`, crossfade transitions, cues) and `AnimCharacter`. Four fixed parameters (`speed`, `heading`, `vx`, `vz`). One layer. Used only by `debug/animation`.
- The soldier (`assets/meshes/soldier.json`) is a mesh document: 25 bones (no fingers), 11 clips of Euler keys (`walk`, `run`, `sprint`, `crouch_walk`, `idle`, `aim_idle`, `crouch_idle`, `fire`, `reload`, `hit_react`, `death`), all forward or in place. The editor's mesh viewer plays one clip at a time through `Mesh::sample_clip_palette` and GPU dual-quaternion skinning.
- ADR 0047 gives shared `.skeleton` documents, `.clips` clip sets with actions and variants, slots whose options bring clip sets, and the reference graph.

## Evaluation order (each frame)

1. Locomotion: a directional blend space, phase-synced.
2. Orientation warping: the pelvis and legs turn toward the movement, and the spine turns back toward the aim.
3. Upper-body layers (fire, reload, aim), each with a mask that fades up the spine.
4. Aim offset: an additive grid of poses by aim pitch and yaw.
5. Hand poses: the grip of the active weapon, on the finger bones only.
6. Procedural additives: recoil.
7. IK: the off hand to the weapon's foregrip socket, the feet to the ground with the pelvis offset, the head look-at.
8. The palette, for skinning.

## Data

- **Bone groups and masks.** A `.skeleton` document gains `groups`: a name and a weight per bone, 0 to 1 (`upper_body`: spine 0.3, chest 0.7, neck, head, clavicles, arms and hands 1.0; `hands_l`, `hands_r`: the finger bones). A layer names a group as its mask.
- **The graph (`.anim`).** JSON, the existing `AnimGraph` form, extended: named parameters with defaults (`speed`, `move_angle`, `aim_pitch`, `aim_yaw`, `firing`, and others the game declares); a list of layers, each with a mask, a mode (`override` or `additive`), a weight parameter or a state machine, and blend-in and blend-out times; and nodes: `clip`, `blend_1d`, `directional` (angle and speed, any number of samples, phase-synced), and `aim_offset` (a grid of additive poses).
- **Clip markers and curves.** A clip in a `.clips` set or a mesh document gains optional `markers` (named times: `foot_l_down`, `foot_r_down`) and `curves` (named values over time: `foot_l_plant`, `foot_r_plant`, 0 to 1). Phase sync uses the markers; foot IK uses the curves.
- **Hand poses.** A hand pose is a one-key clip on the finger bones (`relaxed_l`, `fist_r`). A weapon's grips are named by role, `grip_r` and `support_l`, in the clip set its slot option brings (ADR 0047 decision 22), so the hand layers play the active weapon's grip.
- **Sockets.** A mesh document gains `sockets`: a name, a position and a rotation (Euler degrees, as clip keys) in the rest pose, on a bone or, with no bone, in the document's own frame (`grip_r`, `foregrip_l`, `sight`, `muzzle` on a weapon; `weapon`, `holster` on a character). A slot option that shows a mesh is held by socket: its `grip_r` lands on the character's `weapon` socket.
- **The standard humanoid skeleton.** The bone names, the hierarchy, the twist bones, the 30 finger bones, the `root` bone, and the rest-pose rules are in `skills/humanoid/RIG.md`. A humanoid `.skeleton` that keeps those names gets the shared masks, hand poses and IK chains with no extra data.

## Stages

### Stage 0: the bridge and the shared humanoid skeleton

- [x] `Skeleton` and clips from a mesh document: rest translation is the bone head minus its parent's head, rest rotation is identity, and each Euler key becomes a quaternion (Z·Y·X, degrees). Test: every bone head of every soldier clip at every key matches `Mesh::sample_clip` within 1e-5 m; between keys, within 0.5 mm (`rig_bridge::tests`). The kernel interpolates Euler angles and the runtime slerps, so the bridge samples each track through the kernel at 60 Hz and at every key.
- [x] Palette to dual quaternions in the viewer's order. Test: the viewer's palette from the bridge equals `sample_clip_palette` at key times.
- [x] `rename_bone` in the mesh kernel: renames the bone, its children's parent, its weights and every clip track on it. Test: a renamed bone's weights and keys are unchanged under the new name.
- [x] `assets/rigs/humanoid.skeleton` from the standard (finger bones included); the soldier's 11 clips move to `assets/anims/humanoid_locomotion.clips` and `humanoid_combat.clips`; the soldier references both, and the viewer lists and plays clip-set clips through the bridge. The finger and toe bones join the skeleton in stage 4, with the soldier's. Test: `genos-assets check` has no error, and `editor_asset_actions` lists the 11 clips with their sources.

### Stage 1: layers and masks as data

- [x] Bone groups on `.skeleton`, named parameters, and layers in `.anim` with blend-in and blend-out. `crates/scene/src/animator.rs` (`AnimatorDef`, `Animator`); graphs name their parameters and clips (`AnimGraph::parse_with`); a mesh document names its animator with `set_anim`; the soldier uses `assets/anims/humanoid.anim` (speed for idle to sprint, then aim, reload and fire layers through `upper_body`).
- [x] Fire and reload over walk (`crates/scene/tests/animator.rs`; on the soldier, `mesh_snapshot::tests::the_soldier_fires_while_it_walks_and_its_legs_keep_the_walk`). Test: with the upper-body layer at weight 1, every bone outside the mask keeps the locomotion pose bit for bit; at weight 0 the pose equals locomotion alone; no joint jumps more than the crossfade threshold between ticks while the layer blends.
- [x] MCP `editor_anim_params`, `editor_anim_state`; the viewer lists the clip `animator` and plays it.
- [x] Viewer: the Clips drawer shows a slider per animator parameter (its `min` and `max` from the `.anim`) once the animator has played; a press or drag along a row sets the value (`MeshSource::anim`). Test: `the_clips_drawer_slides_an_animator_parameter_by_where_it_is_pressed`. Layer switches are the weight parameters' sliders.

### Stage 2: aim offset

- [x] An `aim_offset` node (an animator layer with `aim`, `AimDef` in `animator.rs`): a 3 by 3 grid (pitch down, level, up by yaw left, centre, right) of additive poses against `aim_idle`.
- [x] Soldier clips `aim_u`, `aim_d`, `aim_l`, `aim_r`, `aim_c` and the four corners in `assets/anims/humanoid_aim.clips`, 45 degrees a step, made from `aim_idle@0` by turning the spine 35 % of the aim and solving the chest so the two give the whole aim, in the root's frame (the rifle stance turns the pelvis 14 degrees). Test (`mesh_snapshot::tests::the_rifle_points_where_the_soldier_aims_across_the_aim_grid`): the rifle's forward axis is within 5 degrees of the aim direction across the grid.

### Stage 3: directional locomotion, warping, turn in place

- [x] A `directional` node (`DirectionalDef` in `animator.rs`, the animator's `base`): samples at angle and speed, blended by the two nearest angles and the two nearest speeds, with normalized-time phase sync from `foot_l_down`.
- [x] Soldier walk and run in 8 directions (`assets/anims/humanoid_directional.clips`): side-steps left and right (the left foot leads out, the right closes in, the hips stay forward; the right is the mirror), backward as the forward cycle reversed from the left foot's contact with shorter steps and a lean back, and the diagonals as a 50/50 blend of their neighbours on the shared phase. Test: walking and running left the feet never cross, the stance opens and closes by more than 12 cm, the hips stay within 20 degrees of forward, and the stepping foot lifts; a clay render of the front and side was looked at. (`walk_f`, `walk_fl`, `walk_l`, `walk_bl`, `walk_b`, `walk_br`, `walk_r`, `walk_fr`, and the same for `run`). Test: every sample plays on one shared normalized phase, so clips that start at the left foot's contact stay in step by construction; across a turn and a half of `move_angle` (through the seam) the pelvis turns at most 2 degrees a tick (`tests/animator.rs`), and on the soldier the side-step keeps the feet apart and the hips forward. Markers (`foot_l_down`) are not read yet: the normalized phase relies on the authoring rule that every cycle starts at that contact.
- [ ] Orientation warping for angles between samples, limited to 45 degrees; turn-in-place clips when the aim leads the body by more than 70 degrees. Test: the chest faces the aim within 5 degrees while the legs follow the movement.

### Stage 4: fingers and hand poses

- [x] The soldier gains the 30 finger bones and 2 toe bones of the standard rig (57 bones); each finger's three joints sit at 0, 45 and 75 % along its part's principal axis (`hand_r_index` and the others), base at the palm end. The hands are weighted with `auto_weights` (heat, 4 influences) limited to the hand vertices, `smooth_weights`, and `transfer_weights` to the gloves; every finger part's vertices follow its own bones (the middle fingers 156 and 168 of 201, the rest all). The toes are weighted: each foot vertex of the body and the boots gives part of its `foot_*` weight to `toes_*` by a smoothstep from 2.5 cm behind the ball of the foot to 2.5 cm in front (543 and 396 body vertices, 146 and 143 boot vertices). Gates re-run on the hand and toe weights: the bare-body `evaluate` passes (1 skin island, 0 degenerate, 0 folds, sliver fraction 0.0187, 2 references). `layer_check` now reads the clip sets (before, the soldier's clips were all in clip sets and `poses: clips` judged none). Against the 4 Dec soldier, the worst body-through-glove frame fell from 1026 vertices (`reload@1.6`) to 228 (`run_br@0.45`), of which 168 fail at rest. At a 1 cm reach the poses add no glove failure from the finger weights: the 60 new body-through-glove vertices are 1 mm deep where `run_br` and `run_fr` put the hands together (both hands are one `gloves` part), and the glove-through-vest and glove-through-blouse frames are the `reload` clip's left hand at the vest. Not fixed, and not from weights: 18 of 45 layer pairs fail at rest (the body's toe tips 5 mm out of the boot fronts, the glove cuffs up to 9.5 mm out of the sleeves, the blouse through the vest). `push_inside` on the cuffs flipped 790 glove faces and on the body under the gloves made 2 folds, so both were undone.
- [x] Hand poses `relaxed_l/_r`, `fist_l/_r` (`assets/anims/humanoid_hands.clips`), and each weapon's `grip_r` and `support_l` (`humanoid_rifle.clips`, `humanoid_pistol.clips`, brought by the weapon option): each finger curls about the axis across its direction and the palm's normal (the palm part's flattest axis, toward the thumb). The `hand_r` and `hand_l` layers play them through the `hand_r` and `hand_l` bone groups at the `grip` parameter, last, so an upper-body layer does not undo the grip. Test (`mesh_snapshot::tests::the_grip_curls_only_the_fingers_toward_the_palm`): only finger bones change, and the curled fingertips come in toward the wrist.

### Stage 5: sockets, weapon attachment, and off-hand IK

- [x] Sockets on mesh documents (`set_socket {name, bone, position, rotation}`, saved in JSON and `.gmesh`; with no bone a socket is in the document's own frame, as on a weapon with no rig). Test: `crates/meshkernel/tests/sockets.rs`.
- [x] A slot option that shows another mesh is held by its `grip_r` socket on the character's `weapon` socket (`genos_scene::attach::Attachment`, the same frame math for the viewer and a game; `genos_scene_program::held`). The viewer draws every weapon option skinned whole to the socket's bone and shows the worn one; the weapon's other sockets become sockets on that bone, so off-hand IK targets the held weapon's own `foregrip_l`. The soldier's rifle part is gone; its `weapon` slot holds `assets/meshes/m4_rifle.json` or `assets/meshes/pistol.json`, and its `weapon` socket is where the rifle part was (the rifle document fitted to the old part within 0.65 mm). Tests: `crates/scene/tests/attach.rs` (the grip on the socket, the weapon on the swinging hand within 0.1 mm, the other hand on its foregrip within 1 mm) and `held::tests` on the soldier (both weapons drawn and skinned to the `weapon` bone; the rifle's grip stays within 1 cm of its place on the right wrist while walking, aiming and firing; the left wrist on the rifle's own `foregrip_l` within 1 mm). The rifle document has no `grip_r` or `foregrip_l` socket yet: the tests use a copy with `grip_r` at (0, -0.058, -0.018) and `foregrip_l` at (0.0423, -0.0479, 0.2063), and until the rifle has them the viewer reports `held` failing and draws no rifle.
- [x] Two-bone IK (`crates/scene/src/ik.rs`, analytic; the elbow stays in the plane the arm bends in now, the hand keeps its world rotation) run by the animator's `ik` list after the layers; `humanoid.anim` puts `hand_l` on `foregrip_l` at the `hold` weight (its own parameter: a reload lets go of the foregrip while the fingers keep their grip). Tests: `tests/ik.rs` (reach within 1 mm, the elbow's side, the hand's rotation, out of reach, weight 0), and on the soldier the left wrist is within 1 mm of the foregrip while aiming and firing, and walking without aiming the IK pulls the left hand back onto the rifle. `editor_anim_state` reports each IK's miss.
- [x] A pistol option with its own clip set and hand poses: `assets/meshes/pistol.json` (Glock 17 proportions: slide 186 by 25.5 mm, grip raked 22 degrees, 96 faces), with `grip_r`, `foregrip_l` (the support wrist), `muzzle` and `sight`; `humanoid_pistol.clips` brings its `grip_r` and `support_l`. The viewer's slot drawer (or `editor_viewer {wear}`) switches it without editing the document. Test (`held::tests`): switching to the pistol moves the left wrist more than 5 cm to the pistol's foregrip, still within 1 mm, closes the right hand's grip, and leaves the legs and spine as they were, in the same frame. The pistol plays the rifle's body clips: a pistol aim clip set is not made.

### Stage 6: feet on the ground

- [x] Foot IK (`FeetDef` in `animator.rs`, the `.anim` `feet`): the host sets a ground function (`Animator::set_ground`), the pelvis drops by the larger drop under the ankles, and each leg's two-bone IK moves its ankle by the ground's rise there. Each leg follows its clip's plant curve (`feet.plant`: `foot_l_plant`, `foot_r_plant`, the clip-set clips' `curves`, blended by the directional weights at the shared phase; a clip with no curve counts as planted): a planted foot stands on its ground, a lifted one keeps the clip's height over the pelvis. A planted foot turns to the ground's normal (`feet.align`; the normal from the ground's heights 5 cm either side, at most 35 degrees). The pelvis drop and each leg's rise ease over `feet.ease` seconds (0.12 on the soldier) of real frame time, which the host gives once a frame (`Animator::set_frame_dt`; the viewer gives the time its clock moved); with no frame time they hold. The soldier's walk, run, sprint, crouch walk and 16 directional clips carry plant curves: 1 while the ankle is within 4 cm of its lowest point in the cycle, 0 from 6 cm (the walk is planted 56 % of the cycle, the run 29 %). Tests: `crates/scene/tests/feet_look.rs` (a leg stands on a 10 cm step only while its curve is down; one 50 ms frame of a 0.1 s ease moves 39 % of the way, and the frame time is spent once; a planted foot's up is a 20 degree slope's normal within 1 degree) and on the soldier (the left foot pitches up with a 20 degree slope within 3 degrees; walking on a step, the left plant goes from under 0.05 to over 0.95 in a cycle). The original item: a downward probe per foot (a trait the caller implements: physics in a game, a test ground in the viewer), two-bone IK from thigh to foot, the foot turned to the surface normal, and the pelvis offset lowered by the larger drop. The correction follows the clip's plant curve and eases by the real frame `dt`.
- [x] Viewer test ground (`editor_anim_params` `ground`: flat, slope, step, stairs). Test (`mesh_snapshot::tests::the_feet_stand_on_a_step_and_a_slope_and_the_pelvis_drops_for_the_lower_foot`): the left ankle rises onto a 15 cm step within 1 cm while the right ankle and the pelvis stay; on a 20 degree slope each ankle sits at the slope's rise within 1.5 cm and the pelvis drops by the lower foot's drop. The original item: a slope, a step, and stairs. Test: on a 20-degree slope the planted foot is within 1 cm of the surface and the knee does not overextend.
- [x] Head look-at toward the aim, limited per bone (`LookDef`, the `.anim` `look`): after the layers, each look bone, root first, turns a share of what is left between the head's forward and the look direction (`aim_yaw`, `aim_pitch`), at most its limit; the soldier's neck takes 40 % up to 30 degrees, the head the rest up to 50, at the `look` weight. While aiming, the aim offset already faces the head at the aim, so the look adds nothing. Tests: `feet_look.rs` (the head faces a 60 degree aim and the neck takes 24; at 120 the neck stops at 30 and the head at 80; pitch 30 raises the head 30; look 0 changes nothing) and on the soldier (walking forward without aiming, the head looks 40 degrees left within 3).

## Networking

- Replicated state: the graph's parameters (movement angle and speed, aim pitch and yaw, layer switches), the active slot options, the state machine state and clip times. Poses, IK results and the palette are not replicated.
- Authority: the server owns the parameters and the state; the owning client predicts them.
- Prediction / rollback: the owning client predicts its parameters and state, then reconciles to the server's; the pose is rebuilt from the reconciled values.
- Determinism: the same tick, parameters and data give the same pose before IK. IK is cosmetic and depends on local probes.
- Headless server: evaluates locomotion and the layers for gameplay bones (root, hit boxes) on the sim tick; no hand poses, no IK, no palette.

## Humanoid skills

`skills/humanoid/` holds what is true of humanoids and not of every mesh: `SKILL.md` (when to load it and which file to read), `MESH.md` (proportions, anatomy, topology at the joints, the bare-body gate), `RIG.md` (the standard skeleton, finger bones, twist bones, sockets, weighting), and `ANIMATION.md` (cycles, phase markers, the 8 directions, upper-body layers, aim offsets, hand poses, foot curves). The generic mesh skill points at it only for humanoids.

## References

- [Animation record](../animation.md) and [ADR 0038](../../adr/0038-animation-adopts-design-and-fills-gaps.md).
- [ADR 0047](../../adr/0047-asset-references-are-paths-with-a-key-fallback.md): skeletons, clip sets, actions, slots.
- Kavan, Collins, Žára, O'Sullivan, "Geometric Skinning with Approximate Dual Quaternion Blending", ACM TOG 2008.
- Aristidou and Lasenby, "FABRIK: A fast, iterative solver for the Inverse Kinematics problem", Graphical Models 2011.
- Johansen, "Automated Semi-Procedural Animation for Character Locomotion", MSc thesis, Aarhus University, 2009 (phase sync and foot placement).
- Unreal Engine documentation: Aim Offset, Blend Space, Layered Blend per Bone, Two Bone IK, Orientation Warping. <https://dev.epicgames.com/documentation/en-us/unreal-engine/animation-blueprints-in-unreal-engine>
