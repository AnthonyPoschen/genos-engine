# Humanoid rig: the standard skeleton, weights and sockets

Use these bone names and this hierarchy for every humanoid. The shared humanoid `.skeleton`, its bone groups (the layer masks), the hand poses, and the IK chains all name these bones. A rig that keeps them needs no per-character data.

The production skeleton, clip sets and characters are being rebuilt from a clean slate (a new soldier). Until they land, the engine's test fixtures show every format: the skeleton `assets/test/rigs/test_humanoid.skeleton`, the clip sets and animator in `assets/test/anims/`, and the rigged test mannequin `assets/test/meshes/test_mannequin.json` (built by `crates/meshkernel/examples/test_fixtures.rs`). They are for tests, not game art.

## The standard skeleton

`_l` and `_r` are the character's own left and right. The character faces +Z, with +Y up.

| Bone | Parent | Head (the pivot) |
|---|---|---|
| `root` | none | On the floor, under the pelvis. It carries the whole body. |
| `pelvis` | `root` | Between the hip joints, at the top of the sacrum. |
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
| `shin_l` / `_r` | `thigh_*` | At the knee's centre of rotation, behind the kneecap. |
| `foot_l` / `_r` | `shin_*` | At the centre of the ankle, between the two malleoli. |
| `toes_l` / `_r` | `foot_*` | At the ball of the foot. |

That is 25 body bones, 30 finger bones (5 digits, 3 bones each, per hand), and 2 toe bones: 57 in all, with the `root` and the `weapon` bone. The test skeleton and the test mannequin have all of them.
- **Place finger joints from the finger parts.** Model each finger as its own part (`hand_r_index`, ...). Its principal axis is the finger; the base is the end nearest the palm part; the joints sit at 0, 45 and 75 % of its length. A guess from the hand bone alone misses the knuckles.

Give every bone a `tail` toward its child (or along the limb for an end bone). The tails make the bone directions that the IK pole rules and the viewer's bone overlay read.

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
- **Hard kit is rigid.** A helmet to `head` alone; a pouch to the bone it sits on (`lock_part_bone`).
- **Weight along the chain, not by nearest bone.** Clavicle and chest blend into the upper arm over the first 10 cm; upper arm to forearm over ±5 cm at the elbow; the underarm keeps a chest share. Plain nearest-bone weighting gave the armpit 40 % forearm weight and the sleeve tore through the vest in aim.
- **Twist bones take the roll.** The forearm twist bone takes about half of the hand's roll and the upper-arm twist about half of the upper arm's, so the wrist and the shoulder do not candy-wrap. Dual-quaternion skinning keeps the volume; the twist bones still spread the roll.
- **Fingers.** Limit `auto_weights` to the hand vertices, then `smooth_weights` along the edges. The palm stays on `hand_*`; each finger segment follows its bone, with a blend over the knuckle loops.
- **Toes.** Move part of each vertex's `foot_*` weight to `toes_*` by how far forward of the ball of the foot it is: none 2.5 cm behind the toe bone's head, all of it 2.5 cm in front, a smoothstep between. Do the same to the body and the boots, so the boot bends with the foot inside it. A boot sole that does not reach the ball of the foot stays on `foot_*`.
- **Check the weights in the poses the character plays.** After a weight change, run `layer_check {poses: clips, summary: true}` from the repository root (it reads the clip sets) and the bare-body `evaluate` ([MESH.md](MESH.md)). Compare each failing pair with the same pair at rest: a pair that fails at rest is a modelling fault, not a weight fault. Both hands are one `gloves` part, so where the clip puts the hands together the check reports one hand against the other glove.
- **Cloth takes the body's skin.** `transfer_weights {from: body, to: blouse}`, so a layer bends with the skin under it.

## The root and the weapon

- **Clips turn bones; they do not move them** (the mesh document's clips are rotations). Until clips can translate, the `root` of the test skeleton (copied from the first soldier) sits about 1 m behind the hips: a rotation about it, cancelled in the pelvis, moves the body. A new rig puts `root` on the floor and waits for translation keys.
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

Put `grip_r` where the palm closes, not at the trigger, with no rotation: the character's `weapon` socket then sets how every weapon sits in the hand, and two weapons with level bores hold their bores the same way. Make `foregrip_l` where the authored aim pose already puts the left wrist (map the posed wrist into the weapon bone's rest frame): IK then holds the grip you authored when layers move the arms, and changes nothing where the clip already holds it. An attachment's socket of an IK target's name wins over the weapon's: give a vertical grip its own `foregrip_l` and the left hand takes it when that grip is fitted. On a pistol, `foregrip_l` is the support wrist in a two-hand grip: left of and below the shooting wrist. A weapon whose foregrip is out of reach of the default pose needs its own clip set (a pistol is not a short rifle); IK only fixes small differences.

To move a weapon that was modelled as a part of the character into its own document, fit the weapon document to the part (the rigid transform of the part centroids; the soldier's rifle fitted within 0.65 mm). The character's `weapon` socket is that transform applied to the weapon's `grip_r`, with the transform's rotation.

## Moving a rig to the shared skeleton (plan stage 0)

1. Keep the standard names. Rename a bone with `rename_bone` (plan stage 0 adds it), never by deleting and adding it: a deleted bone loses its weights and every clip track on it.
2. Reference the shared `.skeleton` from the document (`set_skeleton`), and opt in to the shared clip sets (`set_clip_sets`). The test mannequin shows the links.
3. Run `editor_asset_check` on the document: `bone_not_in_skeleton` names a bone the skeleton lacks.
