# Animation system (design)

Status: proposed, 27 Oct 2026. Updated 10 Nov 2026: the cook record and the Low table are [ADR 0038](../adr/0038-animation-adopts-design-and-fills-gaps.md). The replication bytes are not part of that update. Owner: Engine. Binds to [ADR 0012](../adr/0012-gi.md) (a moving mesh keeps an object-space proxy), [physics plan](physics/plan.md) (foot IK is the visual foot plant), [asset plan](assets/plan.md), [agent rubric](../agent-rubric.md).

The humanoid plan (layers, aim offset, 8-direction locomotion, finger bones, sockets, off-hand and foot IK) is [animation/plan.md](animation/plan.md). Stage 0 is in: `crates/scene-program/src/rig_bridge.rs` turns a mesh document's rig and Euler clips into the pose runtime (`Rig::from_mesh`, `Rig::clip_of`, `Rig::palette`), checked against the mesh kernel's sampler; the viewer plays a clip from the document's clip sets through it. The production characters, skeleton and clip sets are being rebuilt from a clean slate (a new soldier). The tests use the fixtures in `assets/test/`: the test mannequin (`assets/test/meshes/test_mannequin.json`) on `assets/test/rigs/test_humanoid.skeleton`, with the `test_humanoid_*` clip sets, `test_humanoid.anim`, and a test rifle and pistol. Stage 1 is in: `crates/scene/src/animator.rs` runs a base graph and layers (each its own graph, an override or additive mode, a bone group of the skeleton as its mask, and a weight from a parameter reached over sim-time blend-in and blend-out) on shared named parameters. The viewer plays a document's animator as the clip `animator`; `editor_anim_params` and `editor_anim_state` drive and read it. The viewer's Clips drawer has a slider per animator parameter. Stage 6 is in, in part: the animator's `feet` drop the pelvis and move each ankle onto a ground the host gives; the viewer's test ground is flat, a slope, a step or stairs (`editor_anim_params` `ground`), and `editor_anim_state` reports the pelvis drop and each ankle's miss. Each leg follows its clip's plant curve, a planted foot turns to the ground's normal, the pelvis drop and the legs' rises ease by real frame time (`Animator::set_frame_dt`), and the head and neck look toward the aim within per-bone limits (`look`). `editor_anim_state` reports each leg's plant share (`feet.plant`). Stage 5 is in: mesh documents carry sockets (a frame on a bone, or in the document's own frame), the animator runs two-bone IK after its layers (`ik.rs`), and a slot option that shows another mesh is held by its `grip_r` socket on the character's `weapon` socket (`attach.rs`; `genos_scene_program::held`). The viewer draws the held weapon skinned to that bone; the weapon's `foregrip_l` is the left hand's IK target at the `hold` weight; the weapon option's clip set brings its hand poses. The soldier holds `m4_rifle.json` or `pistol.json`. Probe: the viewer's `held` check names a weapon it could not place (no file, no `grip_r`, no `weapon` socket). Stage 4 is in: the soldier has the 30 finger and 2 toe bones of the standard rig, weighted hands, gloves, toes and boots, and hand poses that the `hand_r` and `hand_l` layers play at `grip`. The mesh kernel's `layer_check` judges the clips of a document's clip sets; its reply counts the poses it judged (`poses`), so a check that judged no clip shows 0. Stage 3 (directional) is in: the animator's base can be `directional`, samples at a movement angle and speed on one shared normalized phase; `move_angle` and `speed` drive the soldier's placeholder 8-direction walk and run. The samples at one angle are that direction's gaits in speed order, so each direction has its own speeds (the soldier's side-steps are slower than its forward walk), and each sample its own length (one normalized phase keeps them in step: the walk side-step is a 0.55 s cycle): at the angle each gait blends its two neighbouring directions and their speeds, then the two gaits around `speed` blend. Warping is not built. The animator starts the turns in place (`turn`, the host takes the yaw) and blends the crouch and aim stances (`directional.stances`); the soldier's production animator is `assets/anims/humanoid.anim` (A2). The engine does not read a clip's `velocity` (root motion) or `markers` (phase sync) yet (issue #530). Soldier A3 adds to the animator: a layer, stance or IK weight can ease in and out (`"ease": "smooth"`, `crates/scene/src/fade.rs`); an upper-body layer can hold a bone's turn in the root's frame (`"anchor": "chest"`); an IK can give way to layers (`"yield_to": ["reload"]`); a graph transition can wait for its state's time (`"after"` seconds, so a one-shot `regrip` hands over to `carry`); the look can give way to layers (`look.yield_to`: an aim holds the head on the stock); an anchor can give way to stances (`"anchor_yield": ["crouch"]`: a crouched carry's chest follows the crouch's lean). The off-hand IK passes a down hint to `ik::two_bone_toward`: a nearly straight arm keeps a steady bend plane, and past the pose's own reach (at most the last 6 cm) it straightens softly toward a target that leaves its reach. A worn weapon's clip sets come before the character's own, so the first clip of a name is the weapon's (the pistol's `carry` and `aim_c`); a held weapon's fitted attachment's option sets come before the weapon's own (the vertical foregrip's `support_l`), and its `foregrip_l` is the IK target. A weapon's `grip_r` socket can turn the weapon in the hand (the pistol's). The soldier's production clip sets are `humanoid_aim`, `humanoid_combat`, `humanoid_hands`, `humanoid_m4`, `humanoid_m4_vertical`, `humanoid_m4_angled` and `humanoid_pistol` in `assets/anims/` (`cargo run -q --release -p genos-character-animation -- upper`). A3 round 3 (the dressed soldier): the rifle stance turns the hips 32 degrees and the aim grid turns the hips on the root over planted feet, so the waist between the belt and the rigid plate carrier twists at most 20 degrees; a layer over a turned stance keys the stance's pelvis and spine as well (the masks leave them to the base); the carry layer cross-fades `carry` and `carry_crouch` when `crouch` passes 0.5; `a_production_animator_keeps_the_waist_and_the_sleeves_clear` (`crates/scene-program/src/mesh_snapshot_gates.rs`) gates the torso twist (12 degrees a joint, 20 at the waist) and the arms' clearance from the dressed kit (1 cm). A3 round 4: a slot option can give or override a character socket (`sockets`, beside `clip_sets`); `genos_meshkernel::layers::resolved_sockets` resolves them from the inside out, so the outermost worn layer that gives a socket wins (the soldier's `shoulder_pocket_r`: the skin, the coat's face or the plate carrier's), and the viewer's animator takes the resolved sockets. The worn slots' clip sets come outermost first (a weapon over a carrier over a coat, then the character's own). `editor_viewer` `wear` (and `held::view_wear`) takes `none` to take an optional slot off. Networking: the replicated state is each slot's chosen option; the server has authority over it; nothing is predicted or rolled back (a socket and a clip set are derived from the choice); the resolution is a pure function of the document and the choices, so every peer and a headless server get the same sockets. The aim stance walks on its own samples (`aim_walk_*`: the hips turned with the stance), and the gates also hold the waist walking aimed and carrying, the grid's hips at most 34 degrees over planted feet, the arms by the kit's "clear" and "contact" rules, and the butt on the worn pocket (`a_production_animator_puts_the_butt_on_the_worn_shoulder_pocket`). A3 round 5: the torso twist has one definition, the child's twist about its own rest bone direction (the waist: the chest on the pelvis about the chest bone), used by `a_production_animator_keeps_the_waist_and_the_sleeves_clear`, `upper` and the bake test, which prints the twist of every baked `aim_grid`, `fire` and `reload` key (`BAKED twist`); past 34 degrees of hip turn the grid's corners pivot the feet on their balls, at most 8 degrees, and the gate holds the hips over the feet. Probes: `editor_anim_state` reports each layer's weight and each graph's state (`regrip` or `carry`) and the IK's miss; an unknown `ease`, anchor bone, `yield_to` layer or `anchor_yield` stance is refused by name. Stage 2 is in: an animator layer with `aim` blends a 3 by 3 grid of pose clips by `aim_pitch` and `aim_yaw`, each as its difference from a reference pose, and adds it; the soldier's grid is `assets/anims/humanoid_aim.clips`. Failure probes: an unknown parameter, clip or bone group is refused by name at parse or bind; `editor_anim_state` reports each layer's weight and target and each graph's state.

The dressed soldier (`assets/source/soldier/dressed_cage.gmesh`) links the production animator and clip sets: `humanoid.anim`; `humanoid_hands`, `humanoid_locomotion`, `humanoid_combat`, `humanoid_aim` and `humanoid_directional`; the coat (`top/ocp_coat`) and the plate carrier (`armour/msv`) options give `humanoid_coat` and `humanoid_carrier` and their `shoulder_pocket_r`; the `weapon` slot (order 14) holds `m4_rifle` (`humanoid_m4`) or `pistol` (`humanoid_pistol`). In the editor's viewer the clip `animator` has no length: it plays on from time 0 (`genos_scene::ANIMATOR_CLIP`); before, the viewer held it at time 0, so the animator never ticked. A mesh with bone correctives is drawn from CPU-skinned positions on the GPU path too (the GPU skins only a mesh without correctives); the CPU pose adds the bone correctives after skinning (`MeshSnapshot::apply_bone_correctives`, the kernel's weight and parent frame), for a document clip, a shared clip and the animator alike. Before, the animator's and the shared clips' pose had no correctives, so a corrective sculpted for a pose never showed in play (test `the_viewers_cpu_pose_adds_the_bone_correctives_as_the_kernel_does`). The cooked game skin (`genos_load` gskin) has no correctives yet. `genos-editor` runs `editor_anim_params` and `editor_anim_state` (before, they were listed but not run there). Test: `editor/tests/dressed_soldier_viewer.rs`.

The rifle aim (soldier A7) is bladed and upright: at every aim grid pose and through a shot and a reload, the spine and the chest bend at most 3 degrees to the side (summed), the head rolls at most 10, the torso leans at most 10 forward on the grid's middle row, and the waist twists at most 20; the butt pad is within 1 cm of the worn `shoulder_pocket_r` and the eye within 1 cm of the sight line; at the centre the shoulder line is 20 to 35 degrees from square, the feet are staggered (the left 20 to 40 cm ahead and 25 to 40 cm left of the right, within 15 degrees of the target line, the right turned out 35 to 55) and planted, the knees bent 5 to 30. Test: `the_rifle_aim_is_bladed_upright_and_planted` (`crates/scene-program/src/aim_stance_gates.rs`, the dressed soldier on the editor's path); the authoring side is `cargo run -q --release -p genos-character-animation -- upper` and `tools/character/animation/src/upper/measure.rs` `stance` (one definition).

The body moves, not the neck (soldier A8). At every aim grid pose, through a shot and a reload, and in the two-handed carry (idle, walk, run, crouch walk): the head on the chest (and the neck bone on the chest) flexes at most 20 degrees, bends at most 10 to the side and twists at most 15; the neck skin and the collar edge stretch against 1.15 times rest is reported (`STRETCH` lines; it becomes a gate when the neck is split into two bones); each clavicle turns at most 15 degrees forward and 10 up. Aimed 45 down the torso leans at most 25 forward (the knees bend); aimed 45 up it leans at most 10 back. In the carry the chest turns 10 to 25 degrees right of the root, and the stock and the receiver lie on the worn armour and pouches (the least gap at most 0.5 cm, pressed in at most 3 mm, within 1 cm of it over at least 8 cm). Tests: `aim_stance_gates.rs` and `held_carry_gates.rs` with the shared measures in `body_rom_gates.rs`; the authoring side is `tools/character/animation/src/upper/measure.rs` `neck_rom` and `clavicles` and `upper` `solve_aim`, `Grid::row`, `carry_pose`.

## Matching a gait to movement

A client can call `Animator::set_base_rate` to vary playback of the
non-directional base graph between zero and four times normal speed.
Fractional simulation ticks carry over across speed changes. Weapon layers,
one-shots and turns keep simulation time. Directional locomotion already uses
the speed and stride of its blended samples. The rate is local presentation
state and adds no network traffic.

Native actor duplicates share `SharedPoses` for the same rig, rest transforms
and clips. Each actor selects an immutable local pose at its own simulation
tick before applying masks, aim, IK and attachment edits. The first actor to
reach a phase fills its entry. `SharedPoses::resident_samples` counts these
entries. The sample budget is 4 MiB per asset. Crossfades, blend trees,
directional motion, long or irregular periods and over-budget clips use the
ordinary sampler. The cache stores no actor state and adds no network data.

## Adjusting a pose before skinning

`AnimatedMesh::rest_positions` exposes the selected outfit's vertices in
model space. A game can use these positions for collision bounds before it
attaches the mesh. See [Suspended props](animation/suspended.md).

`AnimatedInstance::update_with_pose` calls the game's adjustment once after
the last simulation tick and before it writes the skin palette. The callback
also runs between ticks. Each call starts with the animator's original pose,
so partial IK weights do not accumulate. An ordinary `update` removes the
adjustment even when the clock stays still.

`Animator::playing` reports the active one-shot and its time in seconds.
`Animator::layer_pose` exposes an active override layer before masking or blending.
`Animator::pose_mut` returns the bound skeleton and its local transforms,
or `None` without a skeleton. The callback runs after the built-in joint
limits. The game controls the final reach and wrist rotation.
`ik::two_bone_toward` reports the target miss. `Animator::pose` exposes
the result that the renderer receives. These visual edits add no replicated
state. The `project_mesh` test below checks the palette after two partial
turns at the same time and after the game removes the adjustment.

## Sampling an actor on a worker

A client can call `AnimatedInstance::sample_group` on a worker for each
actor. Give the worker all the actor's mesh layers in attachment order.
The adjustment callback runs from the last layer to the first, so an
attachment can drive a pose correction on the body.

Call `AnimatedInstance::share_skeleton` once at assembly with the body
first and only clothing or equipment that should follow the same controls.
Keep independently animated weapons outside that slice. The engine checks
the rig, animation graph and clip data. A garment may omit trailing weapon
joints if the remaining joints and skin palette keep their original order.
Matching layers use the body's
final joint transforms after IK and apply their own vertex corrections.
Each keeps its sockets and visibility. Send controls only to layers where
`drives_pose()` is true. Sample the entire group, including independent
attachments. The callback skips followers and keeps the original reverse
layer indices. A mismatch keeps its own animator.

After the workers finish, call `AnimatedInstance::present_group` on the
world owner to swap in the prepared palettes and place the draws.
Presenting again moves the actor with the same pose. Each layer holds
one extra palette. `AnimatedInstance::update_group` runs both steps on
the world owner.
The project mesh test compares both the order and the final skin
transforms against the individual mesh updates, including frames
between simulation ticks. No animation data enters replication.

## Duplicating an animated mesh

`AnimatedInstance::duplicate` starts a hidden copy in the same world. A crowd
wearing one outfit can share its rig, clips, corrective bindings and material
surfaces. Each actor advances its own animator, bone palette and transform.
The renderer keys resident geometry by shape. Each copy shares the immutable
bind-pose arrays on the CPU through `Arc`. Remove actors in reverse creation
order to reclaim the appended draws.
Run `cargo test -p genos-scene-program --features mesh --test project_mesh`
to check independent poses, surface reuse and cleanup.

## Native GPU correctives and geometry detail

Use `AnimatedMesh::attach_gpu` for an animated native mesh in a raster
world. The mesh viewer and the CPU reference path still support inspection
of the deformed vertices. A shape driver supplies the parent rotation and
weight once per sampled pose. A compute pass blends the original skin
weights and adds sparse offsets in parent frames. The depth and colour
passes read the same rotation and translation from binding 9 and apply
each corner's bind position and normal. The cache holds corrected bindings
for one frame. Ordinary bones and uncached bindings use the vertex shader.
If the compute pipeline or allocation fails, or a job exceeds the available
space, the direct path evaluates the same transform.
A corrected joint index addresses a static binding shared by duplicates.
The upload stores that table at the end of each flight's bone buffer and
the moving palettes at the front. The storage range limit covers both.

Call `AnimatedInstance::share_correctives` once on a new outfit before
duplicating it. The first layer supplies the reference bindings. Each
eligible garment stores a remap for its complete set of bindings with the
same ordered weights, joints, drivers and offsets. The frame checks the
used bone transforms and driver records before reusing the result.
An independently posed layer or missing reference gets its own job.
Duplicates with equal palettes can share an upload and job.

Every 300 frames `skin_plan` reports requested jobs, bindings shared by
garments and bindings on duplicate poses. `skin_cache` reports scheduled
work and any fallback. Compare `gpu_shapes` indexed corner and vertex
counts for resident geometry. The Vulkan readback checks the direct
path, the cache, a reordered garment and an independent pose.

`AnimatedInstance::select_lod` selects full geometry or lazily builds
shared variants using 14, 28 and 56 mm cells. Only connected corners in a
cell can collapse. Each connected component centres its own grid.
A position carries its binding, while split corners retain their chart
attributes. Components that lose every triangle revert to the original
geometry. Tiny draws, dynamic masks and per-corner morphs use full geometry.
The caller controls distance and can disable offsets independently with
`set_correctives_enabled` before sampling. A bones-only palette still
resolves the original four weights. The display policy has no effect on
the simulated pose or network state.

Run `cargo test -p genos-render --test skinned_regions` for the Vulkan
readback with overlapping offsets and a rotated parent. Run
`cargo test -p genos-scene-program --features mesh --lib native_mesh::lod`
for corner bindings and `--test project_mesh` for pose and copy lifetimes.

## 1. Goal
Play glTF skinned characters with blended clips, a data-driven state machine, root motion and later IK, on the GPU, deterministic enough that a server and clients agree on poses that matter to gameplay.

## 2. Where it sits today
| Piece | State | Code |
|---|---|---|
| Text TRS clip, slerp sampling | removed | The CPU runtime replaced it. `sample_channel` in `crates/load/src/skin.rs` is the sampler. |
| Scripted motion | done | `crates/scene/src/codimation.rs`, `.rhai`. This is not a clip. |
| glTF skins, joints, clips | loaded | `crates/load/src/gltf.rs` reads skins, `JOINTS_0` through `JOINTS_3`, and linear/step clips. A non-joint ancestor stays on `Joint.ancestor` and is not baked into the rest TRS. A kept weight sum that is not 1 is divided by that sum. A channel aimed at a node that is not in `skin.joints` is still omitted. Morph targets stay unsupported. |
| glTF skins in the cook | written | `.gskin` (`GSK1`) beside `.gcook`. A bad trailer stays the rigid mesh. The ancestor matrix is in the joint record. |
| CPU sampling, blends, state machine, root motion | written | `AnimCharacter` in `crates/scene/src/animation.rs`. Conditions are a compiled predicate, not a per-frame Rhai call. |
| Skeleton, local pose, layers, joint palette | written | `crates/scene/src/pose.rs`. `JointIndex` names a slot. A parent that is not an earlier slot is refused. Sampling calls `sample_clip`. A layer is override or additive, with a per-joint mask. The palette is twelve `f32`s per joint: the upper three rows of `model * inverse_bind`. |
| GPU skin, foot IK | missing | Compute skin and the pelvis offset are the next stages. `pelvis_offset` stays 0 while `ik` is off. The palette stops at the CPU boundary. |

## 3. Prior art
- glTF 2.0 spec (Khronos): skins, `inverseBindMatrices`, `JOINTS_0/WEIGHTS_0`, linear/step/cubic-spline samplers, morph targets.
- Skinning: linear blend skinning; Kavan et al., "Geometric Skinning with Approximate Dual Quaternion Blending", TOG 2008.
- Runtime: ozz-animation (Guillaume Blanc) SoA sampling, local-to-model jobs; ACL (Nicholas Frechette) clip compression; Unreal AnimGraph/state machines; Unity Mecanim.
- Motion: Clavet, "Motion Matching", GDC 2016 (later option). Root motion: Unreal/Unity root-motion extraction.
- IK: FABRIK (Aristidou & Lasenby 2011), analytic two-bone IK (Unreal TwoBone).
- Networking: Overwatch GDC 2017 (Ford) server-side poses for hit-reg; Valve Source lag compensation.
- GPU skinning: compute pre-skin into a vertex buffer (Unreal GPU skin cache) vs vertex-shader skinning.

## 4. Options
| Area | Option A | Option B | Pick |
|---|---|---|---|
| Skinning | vertex-shader LBS each pass | **compute pre-skin into a buffer once/frame** | B: the G-buffer and the shadow pass read one skinned buffer |
| Blending | 1D/2D blend spaces + layered masks | full node graph | A (graph is data, small node set) |
| State machine | hard-coded | **data file (`.anim` RON/JSON) + Rhai conditions** | data |
| Clip storage | raw f32 keys | ACL-style quantized (later) | raw first, quantize when memory shows |
| Dual quaternion | yes | LBS only | LBS default, DQS per-skin flag later |

## 5. Recommendation
Stage 1: glTF skins and clips through the cook (ADR 0038 Addition A), CPU sampling (SoA, fixed 60 Hz sim tick), 1D/2D blend spaces, crossfade, compute linear-blend pre-skin. GI keeps the proxy for a skinned mesh. A BLAS refit is not part of this design. Stage 2: data state machine with Rhai conditions, root motion, anim events/notifies. Stage 3: two-bone IK + FABRIK for foot placement (physics hook), look-at. Later: morph targets, motion matching, compression.

**Deviation flags.** None from the papers. Sampling on the CPU (not GPU) is deliberate so the server, which has no device, runs the same code. The pose core stores one local transform per joint. ozz-animation's structure-of-arrays layout is not used. The sample math and the parent-before-child walk are the same.

## 6. Determinism for networking
- Sim tick fixed; pose time = tick × dt, never wall time. Fixed-point-free but order-stable f32 math, no SIMD reassociation in the gameplay pose path.
- Replicate state-machine state id, clip ids, normalized time and blend weights (quantized 16-bit), not bone transforms. The local pose and the joint palette are derived on the machine that samples. They are not replicated state.
- Replicated state: the anim state above. The pose core does not add bytes.
- Authority: server.
- Prediction / rollback: the owning client predicts the state, then reconciles. The palette is rebuilt from the reconciled state.
- Determinism: the same tick, clip, and weights produce the same locals. Two pose buffers filled from those inputs match.
- Headless server: gameplay joints only, on the same CPU path. The palette is not required for a headless step.
- Server evaluates only gameplay bones (root, hit-boxes) on `LoadProfile::Sim`; clients evaluate the full skeleton. Root motion is server-authoritative, predicted on the owning client, reconciled with rollback of state-machine time.
- Rubric lines: replicated = anim state; authority = server; prediction = owner client; determinism = tick-based; headless = gameplay bones only.

## 7. Data and settings

`AnimationSettings` implements `EngineSettings`. MCP `get_animation_settings` and `set_animation_settings`, and the debug menu, edit the same value. The table is [ADR 0038](../adr/0038-animation-adopts-design-and-fills-gaps.md) Addition C.

| Knob | Low | Medium | High |
|---|---|---|---|
| `animation.max_skinned` | 32 | 96 | 256 |
| `animation.update_rate_far_hz` | 15 | 60 | 60 |
| `animation.far_distance_m` | 25 | 25 | 25 |
| `animation.dqs` | off | off | off |
| `animation.ik` | off | on | on |

`.gskin` holds the skeleton, the clips, and the retarget map. `.anim` holds states, transitions, blend spaces, masks, and notifies. Clips in `.gskin` come from glTF. Locomotion inputs (speed, heading) are filled on the machine that draws the character. A later network layer sends discrete events only.

## 8. Per-frame stats and budget

`anim.sample_ms` (stage wall time), `anim.skin_ms` (GPU skin dispatch), `anim.skinned_count`, `anim.bones`, `anim.vram_mb`, `anim.clip_mb`. Low is the GTX 1060 6 GB at 1080p, inside the 16.6 ms frame: 32 characters × 60 joints, sampling ≤ 1.0 ms, skinning ≤ 0.5 ms, GPU skin buffers ≤ 64 MB. The byte split, the 25 m far distance, and the probes are ADR 0038 Addition C. `anim.clip_mb` is CPU and is not part of the 64 MB. Vulkan 1.3 compute only. Skinned meshes keep the GI proxy. The 0.5 ms measurement is an owner-PC command. Lavapipe timings are not a result.

## 9. Verification harness and mutation tests
`crates/load/tests/gltf_skin.rs`, `crates/cook/tests/skin.rs`, `crates/scene/tests/animation_settings.rs`, `crates/scene/tests/pose_core.rs`, `crates/render/tests/skinning.rs`, `scripts/anim-walk.rhai`. Gate A is the cook bytes. Gate C is the Low table and the 64 MB sum (ADR 0038). `pose_core` is the CPU palette oracle. The render test waits until the compute skin pass exists. The replicated record is not a gate in this revision.

**Pose-core probes.** A parent that is not before its child: `Skeleton::try_from_joints` returns `ParentNotBeforeChild`, and `genos-animation --pose` prints `rejected_parent_after_child=1`. A non-finite sample time or blend weight: the sample is refused, or the weight contributes 0, and the previous locals stay. A mask whose length is not the joint count: `apply_layers` returns false and does not write. Rest palette identity (`rest_identity=1` in that probe) is the cheap check that `model * inverse_bind` is the bind. `grew=0` is the check that the sample did not allocate. Layer weight and the mask are the tunables; the probe is the pose and the palette those calls write.
- **Reference oracle**: Khronos glTF-Sample-Assets (RiggedSimple, CesiumMan, Fox) — CPU reference skinning in f64 vs GPU buffer, max vertex error ≤ 1e-4 m.
- **Picture oracle**: rendered pose vs reference render, ≤ 2/255 mean.
- **Blend continuity**: crossfade has no joint jump > threshold between frames.
- **Determinism**: pose time is the sim tick. Two runs with the same inputs agree.
- **Root motion**: displacement matches clip root track integral.
Mutations (must fail): ignore `inverseBindMatrices`, drop the 4th weight, swap slerp for nlerp without sign fix, wall-clock time, count clip bytes inside the 64 MB, wrong joint parent order.

## 10. Agent control and verification
CLI `--anim-play <handle> <clip>`, `--anim-speed`, `--anim-freeze-tick N`. MCP `anim.set_param`, `anim.state` (returns state, clip times, weights for the selected scene handle), `anim.stats`, `view skin-weights|bones`. An agent changes a `.anim` file, hot-reloads it, plays a scripted sequence and compares bone dumps plus screenshots. The 0.5 ms skin measurement is `genos-animation --measure-skin` on the owner's PC. `genos-animation --settings` prints the Low row. `genos-animation --set key=value` edits one knob and prints the text. `genos-animation --replay` runs 60 ticks of root motion and prints the body displacement. `genos-animation --pose` prints the two-joint palette probe: rest identity, the child position halfway through a quarter-turn about Z, and the rejected parent order. `genos-animation <file.gltf>` prints the import dump: joints, parents, rest TRS, inverse bind, ancestor, clips, influence counts, and the skin notes (missing inverse bind, a reduced fifth weight, an omitted cubic-spline). `genos-animation <file.gskin>` prints the cooked record: joints, parents, clips, influence counts, notes, and `clip_bytes` (`anim.clip_mb` before the unit conversion). That dump is the probe for the import and the cook.

### Joint limits: debug draw and editing

After custom IK or a blend, call `Limits::validate_pose` on the local pose before publishing it. It rejects mismatched slot counts, invalid transforms and the first joint outside its range, with a 0.001° allowance for rounding. The error reports the bone, the swing and twist angles relative to rest, their ranges, the limit shape and excess in degrees. Keep the last valid pose on failure. For an unreachable target, project the candidate with `Limits::clamp` and validate again before accepting it. An unbound bone has no angular stops. A valid pose can still miss a grip or lift an elbow above its intended position, so measure those targets separately.

Run `cargo run -p genos-animation-debug --bin genos-animation -- --pose` to see a 45° sample rejected by a 30° stop and checked again after clamping. Run `cargo test -p genos-scene --test limits` for coupled shoulder-style cone bounds, twist stops, invalid transforms and unreachable IK targets.

The debug draw shows the range of motion of one or more bones. For each bone, it draws these lines at the bone's posed head, in the posed frame of the parent bone:

- The rim of the swing range (`JointLimit::rim`) and eight spokes from the head to the rim, in cyan.
- The twist range as an arc round the current bone axis, in magenta. An orange tick shows the current twist.
- The current bone direction, from head to tail, in white. The line is red when the pose is past the limit (excess more than 0.05 degrees).

The geometry is `genos_meshkernel::limit_draw` (`draw`, `draws`). The offline renderer and the editor's viewer use the same geometry.

- Offline render: the `render_view` mesh command takes `limits` (a list of bone names, or `"all"` or `true` for every bone that has a limit) and an optional `skeleton` (a skeleton path). Without `skeleton`, it reads the skeleton that the document links, from the working directory or a parent folder. `clip` and `time` pose the draw, as they pose `bones`. The reply adds `limit_pixels` and, for each bone, `flex`, `side`, `twist`, `excess` and `past`. Example: `target/release/examples/mesh_do assets/source/soldier/dressed_cage.gmesh '[{"command":"render_view","frame":"feature","center":[0,1.6,0],"radius":0.35,"yaw":0.6,"size":512,"bones":["neck_1","head"],"limits":["neck_1","head"],"png":"genos-debug/x.png"}]' --no-save`.
- Editor viewer: `editor_anim_limits {document, bones}` chooses the bones to draw (names, `["all"]`, or `[]` to stop). The reply gives each limit, and the turn and excess of each bone in the last drawn frame. The viewer draws the lines at rest and in a clip or animator pose (`SnapshotPose.limit_lines`, `MeshSnapshot.limit_lines`).
- Editing over MCP: `editor_anim_limit_edit {document or skeleton, bone, shape, roll, flex, side, twist, remove}` changes only the fields that you give. It checks the result with `JointLimit::check` (each range holds 0 and is within -180 to 180). If the check fails, the file does not change. Then it writes the skeleton file (the `key` stays), and the viewer reads the document again. Its animators start again, so the clamp uses the new ranges. The reply gives the new limit and the bone's excess in the last drawn frame.
- Editing from the debug menu: the editor's Limits tab (`editor_menu.txt`) has `limit_clamp` (`Scene.animation.limits`), `limit_bone` (the bone to show and edit; a bone without a limit gets a box of -30 to 30 degrees), `limit_shape` (box or cone), `limit_roll` and the six range ends (`limit_flex_lo`, `limit_flex_hi`, `limit_side_lo`, `limit_side_hi`, `limit_twist_lo`, `limit_twist_hi`). A slider change writes the skeleton file, as the MCP edit does. The tab acts on the document that the viewer shows last (or the document of `editor_anim_limits`).

Probes: a name that is not a bone, a bone without a limit and a missing skeleton are refused by name. Tests: `limit_draw::tests` (the rim is at the range ends round the head; a turn past the range is marked), `render_view_draws_the_limit_cone_and_marks_a_pose_past_it`, `limit_view::tests` (an MCP edit writes a skeleton that reads back; a range that does not hold 0 is refused and the file stays the same), and `a_limit_line_becomes_a_stroke_in_its_colour_through_the_picture`.

## 11. Decisions for Anthony
1. Graph format: RON/JSON data + Rhai conditions (recommended) vs pure Rhai?
2. Server evaluates gameplay bones only (recommended) vs full skeletons?
3. Priority of IK vs state machine (physics foot IK depends on IK).

## Record and inspect a viewer clip

Build with `cargo build --release -p genos-editor`. From the repository root on Linux, with Weston, lavapipe, curl, ImageMagick, fc-match and FFmpeg with libx264 installed, run

```sh
cargo run -q -p genos-character --bin clip-video -- assets/source/soldier/dressed_cage.gmesh \
  --clip walk_f --fps 24 --frames 48 --debug --view '{"hide_slots":["weapon"]}'
```

The tool launches one private headless editor on a private Weston socket. It uses the editor's MCP viewer and presented screenshots. It leaves the desktop editor alone. On a shared machine run it at low priority in a memory limited scope (the dressed model fits in 7 GiB here). The editor log, `clean.mp4` (544 × 560, viewer bars cropped), `frames.json` and optional `debug.mp4` go together under a new run directory. Intermediate PNGs are temporary.

| Argument | Meaning |
|---|---|
| `mesh` | Path to a document the viewer opens |
| `--clip NAME` | Required. A raw clip wraps at its duration. `animator` advances the graph from the initial state |
| `--params JSON` | Constant animator parameters, for example `'{"speed":1.5,"hold":0,"grip":0}'` for a free walk. Only with `--clip animator` |
| `--view JSON` | Viewer fields `target`, `distance`, `yaw`, `pitch` (radians for angles), `wear` and `hide_slots`. Defaults frame an upright humanoid |
| `--start S` | First requested time in seconds, default 0. For a stateful graph record from zero and inspect the later frames |
| `--fps N`, `--frames N` | Samples per second (1–60, default 24) and sample count (1–240, default 24) |
| `--debug` | Add a second video with bones, frame index and viewer time. No extra animation step |
| `--editor PATH` | Executable, default `target/release/genos-editor` |
| `--out DIR` | Parent of the new run, default `./genos-debug/animation` |

Read the first frame's texture probe in `frames.json`. The recorder waits for each atlas's shown mip to reach the wanted level before recording. If that takes over 120 seconds the error names the outstanding levels. A fixed number of warm-up shots gave black gloss on a dressed character. Inspect mid-clip changes separately if the camera sees new surfaces. A command rejected by the editor dispatch queue is retried up to three times. Check `editor.log` for launch failures and the JSON for time wrap, slot choices and per-frame animator state. Exercise the timing and overlay check with `cargo test -p genos-character --bin clip-video`.

### Head motion in a free walk

A stride contains two steps. [Hirasaki et al.](https://pubmed.ncbi.nlm.nih.gov/10442403/) observed changes in compensating head pitch with speed. [Moore et al.](https://pubmed.ncbi.nlm.nih.gov/11710456/) measured vertical head motion at step frequency, about 2 Hz at a brisk walk. These observations guide the timing. The distances and limits below are art choices for this character.

The maximum height at which the planted legs can reach the floor has small peaks as support changes. Following each peak produced a second bounce during a single step. Keep the stride and step components of that height curve, cap its excursion at 32 mm for a one-second cycle and scale it down for faster cycles. Lower the whole path until every plant is reachable, then solve the legs. The brisk forward walk adds about 1.3° of head pitch over the cycle, dipping slightly as the body rises.

Run from the repository root. See [Soldier animation tools](../../tools/character/animation/README.md) for all authoring commands and options.

```sh
cargo run -q --release -p genos-character-animation -- locomotion --walks-only --out target/walk
cargo run -q --release -p genos-character-animation -- check-locomotion target/walk/*.clips --out genos-debug/animation/walk.json
cargo run -q --release -p genos-character-animation -- check-locomotion --calibrate
```

`--walks-only` rebuilds the twelve free walk directions plus the forward alias, splits the spine and neck tracks and replaces those clips in copies of the installed sets. Omit `--out DIR` for `genos-debug/soldier/a1/clips`. `--skeleton PATH` selects the matching rig. After review, `--walks-only --write` installs the sets. A full generation without `--walks-only` produces intermediate tracks for the older multi-stage pipeline and can overwrite subsequent edits when used with `--write`.

The head check samples the joint in root space at 240 Hz, including the loop seam. It requires 22–42 mm of travel forward or 3–42 mm for other directions, peak vertical speed at most 0.31 m/s and at most 1.5 mm RMS remaining above step frequency. The old forward clip had 49.4 mm, 0.665 m/s and 7.53 mm RMS. Calibration includes a double rise with plausible range and speed and a stationary head. Compare matched clean renders and the animator separately. The test measures raw clips and leaves camera motion, layer weights and gear clearance to other checks.

### Pelvis motion in a free walk

Side travel and hip roll have different timing. In a [review of pelvic motion during walking](https://pmc.ncbi.nlm.nih.gov/articles/PMC5545133/), the hips were approximately level at contact and the opposite hip dipped within the first fifth of the stride. The character previously reached maximum roll and side travel together, 31% into the stride. The revised roll peaks at 18%, while the weight transfer continues to mid-stance. The forward walk keeps 10° of turning across the stride.

The [walk check above](#head-motion-in-a-free-walk) reports the range of pelvis travel along the mean left-right hip axis, even on diagonals. It measures roll from the elevation of that axis. For this character, the chosen bounds are 20–38 mm of total side travel, 4–7° of total roll, at most 1° of roll at contact and a dip 10–24% of a stride after each foot lands. They describe the intended animation style. The previous 44 mm of travel and 8° of late roll failed on all 13 free walks. Calibration also rejects a stationary pelvis.

### Free crouch walk

The forward sample covers 1.2 m in 1.5 s at 0.8 m/s. Each direction keeps its stride length and takes 25% longer than the earlier version. Elbows stay bent, the forearms sit higher and the hands move a little to balance each step. A host that requests a higher speed can still increase playback cadence.

```sh
cargo run -q --release -p genos-character-animation -- locomotion --crouch-only --out target/crouch-review
cp --remove-destination assets/anims/humanoid.anim target/crouch-review/
cargo run -q --release -p genos-character-animation -- animator --clips target/crouch-review --out target/crouch-review/humanoid.anim
cargo run -q --release -p genos-character-animation -- check-locomotion target/crouch-review/*.clips --out genos-debug/animation/crouch.json
```

`--crouch-only` replaces twelve directions and the forward alias in copies of the installed sets. It takes the same rig and output options as `--walks-only`. Seed the output animator with the existing key before regenerating its sample speeds. Review the three files together before installing them and syncing the registry.

The crouch check uses 60–100° of elbow bend, at least 220 mm of wrist height above the higher knee and at most 120 mm of fore-aft wrist travel in the root frame. These bounds target this character's free walk. Run the dressed glove check separately and inspect blends into and out of the crouch.

### Free hands

The locomotion generator blends the shared relaxed and fist poses at eight phases plus a closing key. The curl and swing depend on gait and the fingers have different delays. The hand override layers can replace these tracks. Hiding a slot changes visibility, leaving layer weights intact.

`cargo run -q --release -p genos-character-animation -- check-locomotion --fingers --out genos-debug/animation/fingers.json` checks just the ordinary free-hand clips at 32 phases. The other options are clip set paths (default locomotion and directional), `--skeleton PATH` for the shared rig, or `--calibrate` for the deliberately faulty cycles. The report measures the widest fingertip separation over time in each palm's frame. The art checks use 0.5–25 mm for thumbs and 1–25 mm for other digits. All 44 original clips failed with zero travel. Check glove and kit intersections in the dressed viewer separately.

### Glove clearance

Build `cargo build --release -p genos-meshkernel --example mesh_do` and run `cargo run -q --release -p genos-character-animation -- check-gloves`. The positional arguments are clip set paths (default locomotion and directional). Use `--only walk_bl walk_l112 walk_br walk_r112 --samples 48` for a closer look at the backward diagonals. The default is all free-hand clips at 24 phases each.

This check exports a temporary copy of the dressed soldier, skins the glove, trouser, belt, thigh and pouch triangles with the split skeleton and tests triangle edges against the opposite mesh in both directions. It reports the clip, phase, time and crossed part. On the original clips, the right glove crossed the thigh kit at 0.9167 s of `walk_bl` and 0.6708 s of `walk_l112`. The generator gives the trailing arm up to three more degrees of clearance on backward diagonals, fading to zero at cardinal directions. Earlier hip roll brought the hands into the trousers and thigh kit in three forward diagonals. Up to 2.5° more arm clearance on the forward diagonals keeps the hands clear. Check this at 120 phases, since a 24-phase sweep can miss it.

The check samples the raw cage with linear blending. It can miss a crossing between phases, coplanar contact, full containment, self-intersection, alternate outfits and changes from corrective shapes or animator layers. Compare a second camera angle and the regular viewer before closing a fault.

## Check reported joint speed changes

Run from the engine checkout. Keep the original exit status and log because the
test also checks contact, aim and other limits.

```sh
set -o pipefail
cargo test -p genos-scene-program --features mesh --lib -- held_weapon_gates --nocapture 2>&1 |
    scripts/check-joint-speed.sh
```

`scripts/check-joint-speed.sh [LOG]` reads one file or standard input.
Use `--help` for usage. It checks rounded speed changes against the maximum
printed on each held weapon gate line, including passes. Exit 0 means all
bounded samples were within range, 1 means at least one exceeded it and 2
means malformed input or no bounded samples. It counts peaks without a
printed bound separately. The AK reload cases at tick 110 printed a left
forearm change of 3.67 degrees per tick with a maximum of 2 and passed.
The checker flags both. It cannot detect events absent from the log.

## Keep the elbow and wrist steady through a grip change

For a hinted two-bone chain, project the elbow offset from the current
shoulder-to-wrist axis onto the plane perpendicular to the target direction.
The old projection included the upper arm's forward component. Changing the
target could spin the bend plane. Unhinted chains retain their previous
projection.

For a socket with an end rotation and clamping enabled, ease the wrist
through its stop. Average the clamped swing and twist at 94, 98, 102 and
106 percent of the requested turn. Symmetric samples leave free motion
unchanged. Clamp the result again and report the original requested excess.
A hard wrist stop showed up as simultaneous speed changes on the fingers.

Both AK reload branches now enforce the same 2°/tick peak change as the
M4. Use the held weapon command above with `HELD_GATE_JOINT=forearm_l`
for the AK or `HELD_GATE_JOINT=middle_2_l` for the M4. Compare the action
ticks around 110 and 181 respectively. Check grip distance, turn and
full-contact tick counts with the peak. A quiet hand that missed its grip
would also make a smooth trace.
