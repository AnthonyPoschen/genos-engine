# The humanoid skeleton: joints, limits and share rules

This is the record of `assets/rigs/humanoid.skeleton` (the soldier v2 rig). The bone table, the weights and the sockets are in [skills/humanoid/RIG.md](../../../skills/humanoid/RIG.md). The format is in [animation.md](../animation.md), "Joint limits".

## Goal

A joint moves as far as a real joint, and no further. One file holds the range of every joint. The engine, the clip generators, the gates and the asset check read that file.

## The split neck and spine (2026-12-11)

One neck bone warped the neck skin 3.9 times its rest length in a real head turn (soldier A8). Two spine bones gave the aim's torso twist nowhere to go but the waist band (rig round 6). The skeleton now has:

| Bone | Joint | Spans |
|---|---|---|
| `spine_1` | L3 (1.080 m) | the lumbar spine, L3 to L1 |
| `spine_2` | the T12/L1 disc (1.166 m) | the lower thoracic spine, T12 to T8 |
| `chest` | T7 (1.290 m) | the upper thoracic spine and the rib cage |
| `neck_1` | C7 (1.530 m) | C7 to C4 |
| `neck_2` | the C3/C4 disc (1.587 m) | C3 to C1 |
| `head` | C1 (1.622 m) | the skull |

The T12/L1 joint is on the line from L3 to T7: 2.5 lumbar levels of 4.0 cm above L3 and 5.5 thoracic levels of 2.6 cm below T7. The C3/C4 joint is 4 of the 6.5 cervical levels from C7 to C1. The skeleton key (`d1f9da7d3c1c4db2`) did not change: it is the same asset, with two more bones.

## Limits

Each range is degrees, `[least, most]`, with rest at 0. `tools/character/soldier_skel2/skeleton.py` holds the table below (left side and centre; the right side is the mirror) and writes the skeleton.

| Bone | Shape | Flex (- ext / + flex) | Side | Twist | Basis |
|---|---|---|---|---|---|
| `spine_1` | box | -15 / 40 | ±8 | ±5 | lumbar: flexion 60, extension 25, lateral 25 (AMA Guides 5th ed., secondary); rotation about 2 a level (White & Panjabi, via Sahrmann) |
| `spine_2` | box | -10 / 20 | ±10 | ±10 | T10-L1: flexion+extension 9-12 a level, rotation about 2 (White & Panjabi, via Sahrmann) |
| `chest` | box | -10 / 25 | ±12 | ±25 | thoracic rotation 30 (French texts, secondary); thoracolumbar total 90 / 30 / 30 / 30 (AMA Guides 2nd ed. as in 38 CFR 4.71a) |
| `neck_1` | box | -36 / 30 | ±22 | ±22 | C4-T1 segments (White & Panjabi) |
| `neck_2` | box | -14 / 12 | ±15 | ±30 | C2-C4 segments, plus half of C1-C2's rotation (40 a side) |
| `head` | box | -25 / 20 | ±8 | ±25 | O-C1 flexion+extension 25 and C1-C2 20 (White & Panjabi via Bergmann), the other half of C1-C2's rotation |
| `clavicle_l` | box | -10 / 45 (depression / elevation) | -25 / 30 (protraction / retraction) | ±30 | sternoclavicular joint (Neumann, ch. 5) |
| `upper_arm_l` | cone | -60 / 160 | ±140 out, 60 in | open | shoulder flexion 180, extension 60, abduction 180 (AAOS 1965), from the 36 degree A-pose |
| `forearm_l`, `forearm_twist_l`, `upper_arm_twist_l` | cone | swing at most 145 (forearm), 15 (twist bones) | | open | elbow flexion 144.6 (Soucie 2011, men 20-44) |
| `hand_l` | cone | swing at most 80 | | ±90 | wrist flexion 80, extension 70, deviation 20/30 (AAOS) |
| fingers | cone | swing at most 90 (MCP, DIP), 110 (PIP) | | ±20 | AAOS |
| thumb | cone | 70 (CMC), 55 (MCP), 85 (IP) | | ±20-30 | McGraw-Hill goniometry tables (secondary) |
| `thigh_l` | cone | -30 / 125 | 45 abduction, 30 adduction | ±45 | hip flexion 130 and extension 17 (Soucie 2011); AAOS 120 / 30 / 45 / 30 / 45 / 45 |
| `shin_l` | cone | swing at most 140 | | ±45 | knee flexion 137.7 (Soucie 2011) |
| `foot_l` | cone | swing at most 55 | | ±35 | plantar flexion 54.6, dorsiflexion 12.7 (Soucie 2011); inversion 35, eversion 15 (AAOS) |
| `toes_l` | cone | swing at most 70 | | ±10 | first MTP extension 70, flexion 45 |

Limits that are not anatomical, and why:

- The forearm, hand, finger, thumb, shin, foot and toe bones are cones as wide as the joint's largest range in any direction, not hinges. A genos bone has no roll and the clip generators' IK turns each bone the least way, so a limb bone's swing is not in one anatomical plane, and the arm's roll rides on the bones (a forearm key carries up to 180 degrees of twist). A hinge box clamped correct poses. A roll-aware limb rig is needed for anatomical hinges.
- The cervical sums are a little wider than the clinical totals for side bend (45 a side) so that the head can take the rest of a turn when a lower bone is at its limit.

Sources: Youdas et al. 1992, Phys Ther 72(11):770-780 (method; the age table was not checked); 38 CFR 4.71a, Note 2 (AMA Guides 2nd ed. normals); White & Panjabi, Clinical Biomechanics of the Spine (1st ed. 1978 and 2nd ed. 1990, through Bergmann and Sahrmann, musculoskeletalkey.com); Soucie et al. 2011, Haemophilia 17(3):500-507; AAOS 1965, Joint Motion (through goniometer.io); Neumann, Kinesiology of the Musculoskeletal System, ch. 5; Ludewig et al. 2009, JBJS Am 91(2):378-389; Inman et al. 1944. The Youdas age table, the White & Panjabi 2nd edition per-level table, the AMA 5th edition tables and Greene & Heckman 1994 are still to be checked in print.

## Share rules

| Rule | Bones | Flex | Side | Twist |
|---|---|---|---|---|
| `head_turn` | `neck_1`, `neck_2`, `head` | 0.45, 0.20, 0.35 | 0.49, 0.33, 0.18 | 0.30, 0.40, 0.30 |
| `torso_turn` | `spine_1`, `spine_2`, `chest` | 0.45, 0.25, 0.30 | 0.27, 0.33, 0.40 | 0.12, 0.25, 0.63 |

Each part is about the bone's share of the chain's range, so the bones meet their limits together. The head turn's twist is close to the 40 / 35 / 25 asked for the upper neck, the lower neck and the head; C1-C2 (half the neck's rotation) is shared by `neck_2` and `head`. The chain then turns at most: head 70 back, 57 forward, 44 to the side, 73 each way; torso 33 back, 80 forward, 30 to the side, 40 each way.

## Networking

- Replicated state: none new. The limits are asset data on every peer.
- Authority: the asset.
- Prediction or rollback: the clamp is a pure function of the pose and the skeleton.
- Determinism: the clamp runs on the sim tick after the layers, the look and the IK, on f32, the same on every peer.
- Headless server: the server's animator clamps too, so a hit box moves as the client's body does.
