# Animation system (design)

Status: proposed, 27 Oct 2026. Updated 10 Nov 2026: the cook record and the Low table are [ADR 0038](../adr/0038-animation-adopts-design-and-fills-gaps.md). The replication bytes are not part of that update. Owner: Engine. Binds to [ADR 0012](../adr/0012-gi.md) (a moving mesh keeps an object-space proxy), [physics plan](physics/plan.md) (foot IK is the visual foot plant), [asset plan](assets/plan.md), [agent rubric](../agent-rubric.md).

The humanoid plan (layers, aim offset, 8-direction locomotion, finger bones, sockets, off-hand and foot IK) is [animation/plan.md](animation/plan.md). Stage 0 is in: `crates/scene-program/src/rig_bridge.rs` turns a mesh document's rig and Euler clips into the pose runtime (`Rig::from_mesh`, `Rig::clip_of`, `Rig::palette`), checked against the mesh kernel's sampler; the viewer plays a clip from the document's clip sets through it. The production characters, skeleton and clip sets are being rebuilt from a clean slate (a new soldier). The tests use the fixtures in `assets/test/`: the test mannequin (`assets/test/meshes/test_mannequin.json`) on `assets/test/rigs/test_humanoid.skeleton`, with the `test_humanoid_*` clip sets, `test_humanoid.anim`, and a test rifle and pistol. Stage 1 is in: `crates/scene/src/animator.rs` runs a base graph and layers (each its own graph, an override or additive mode, a bone group of the skeleton as its mask, and a weight from a parameter reached over sim-time blend-in and blend-out) on shared named parameters. The viewer plays a document's animator as the clip `animator`; `editor_anim_params` and `editor_anim_state` drive and read it. The viewer's Clips drawer has a slider per animator parameter. Stage 6 is in, in part: the animator's `feet` drop the pelvis and move each ankle onto a ground the host gives; the viewer's test ground is flat, a slope, a step or stairs (`editor_anim_params` `ground`), and `editor_anim_state` reports the pelvis drop and each ankle's miss. Each leg follows its clip's plant curve, a planted foot turns to the ground's normal, the pelvis drop and the legs' rises ease by real frame time (`Animator::set_frame_dt`), and the head and neck look toward the aim within per-bone limits (`look`). `editor_anim_state` reports each leg's plant share (`feet.plant`). Stage 5 is in: mesh documents carry sockets (a frame on a bone, or in the document's own frame), the animator runs two-bone IK after its layers (`ik.rs`), and a slot option that shows another mesh is held by its `grip_r` socket on the character's `weapon` socket (`attach.rs`; `genos_scene_program::held`). The viewer draws the held weapon skinned to that bone; the weapon's `foregrip_l` is the left hand's IK target at the `hold` weight; the weapon option's clip set brings its hand poses. The soldier holds `m4_rifle.json` or `pistol.json`. Probe: the viewer's `held` check names a weapon it could not place (no file, no `grip_r`, no `weapon` socket). Stage 4 is in: the soldier has the 30 finger and 2 toe bones of the standard rig, weighted hands, gloves, toes and boots, and hand poses that the `hand_r` and `hand_l` layers play at `grip`. The mesh kernel's `layer_check` judges the clips of a document's clip sets; its reply counts the poses it judged (`poses`), so a check that judged no clip shows 0. Stage 3 (directional) is in: the animator's base can be `directional`, samples at a movement angle and speed on one shared normalized phase; `move_angle` and `speed` drive the soldier's placeholder 8-direction walk and run. The samples at one angle are that direction's gaits in speed order, so each direction has its own speeds (the soldier's side-steps are slower than its forward walk), and each sample its own length (one normalized phase keeps them in step: the walk side-step is a 0.55 s cycle): at the angle each gait blends its two neighbouring directions and their speeds, then the two gaits around `speed` blend. Warping is not built. The animator starts the turns in place (`turn`, the host takes the yaw) and blends the crouch and aim stances (`directional.stances`); the soldier's production animator is `assets/anims/humanoid.anim` (A2). The engine does not read a clip's `velocity` (root motion) or `markers` (phase sync) yet (issue #530). Soldier A3 adds to the animator: a layer, stance or IK weight can ease in and out (`"ease": "smooth"`, `crates/scene/src/fade.rs`); an upper-body layer can hold a bone's turn in the root's frame (`"anchor": "chest"`); an IK can give way to layers (`"yield_to": ["reload"]`); a graph transition can wait for its state's time (`"after"` seconds, so a one-shot `regrip` hands over to `carry`); the look can give way to layers (`look.yield_to`: an aim holds the head on the stock); an anchor can give way to stances (`"anchor_yield": ["crouch"]`: a crouched carry's chest follows the crouch's lean). The off-hand IK passes a down hint to `ik::two_bone_toward`: a nearly straight arm keeps a steady bend plane, and past the pose's own reach (at most the last 6 cm) it straightens softly toward a target that leaves its reach. A worn weapon's clip sets come before the character's own, so the first clip of a name is the weapon's (the pistol's `carry` and `aim_c`); a held weapon's fitted attachment's option sets come before the weapon's own (the vertical foregrip's `support_l`), and its `foregrip_l` is the IK target. A weapon's `grip_r` socket can turn the weapon in the hand (the pistol's). The soldier's production clip sets are `humanoid_aim`, `humanoid_combat`, `humanoid_hands`, `humanoid_m4`, `humanoid_m4_vertical`, `humanoid_m4_angled` and `humanoid_pistol` in `assets/anims/` (`tools/character/soldier_a3/upper.py`). A3 round 3 (the dressed soldier): the rifle stance turns the hips 32 degrees and the aim grid turns the hips on the root over planted feet, so the waist between the belt and the rigid plate carrier twists at most 20 degrees; a layer over a turned stance keys the stance's pelvis and spine as well (the masks leave them to the base); the carry layer cross-fades `carry` and `carry_crouch` when `crouch` passes 0.5; `a_production_animator_keeps_the_waist_and_the_sleeves_clear` (`crates/scene-program/src/mesh_snapshot_gates.rs`) gates the torso twist (12 degrees a joint, 20 at the waist) and the arms' clearance from the dressed kit (1 cm). Probes: `editor_anim_state` reports each layer's weight and each graph's state (`regrip` or `carry`) and the IK's miss; an unknown `ease`, anchor bone, `yield_to` layer or `anchor_yield` stance is refused by name. Stage 2 is in: an animator layer with `aim` blends a 3 by 3 grid of pose clips by `aim_pitch` and `aim_yaw`, each as its difference from a reference pose, and adds it; the soldier's grid is `assets/anims/humanoid_aim.clips`. Failure probes: an unknown parameter, clip or bone group is refused by name at parse or bind; `editor_anim_state` reports each layer's weight and target and each graph's state.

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

## 11. Decisions for Anthony
1. Graph format: RON/JSON data + Rhai conditions (recommended) vs pure Rhai?
2. Server evaluates gameplay bones only (recommended) vs full skeletons?
3. Priority of IK vs state machine (physics foot IK depends on IK).
