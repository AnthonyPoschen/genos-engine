# U.S. Army soldier (v2): specification

This sheet sets the size, the parts, the budgets, the materials, the slots and the layer order of the new soldier. The build plan is [docs/plans/soldier-v2.md](../../../docs/plans/soldier-v2.md). The references are in [CREDITS.md](CREDITS.md).

The subject is one adult male U.S. Army infantry soldier, about 25 years old, athletic build, in the Operational Camouflage Pattern (OCP) Army Combat Uniform, with a Modular Scalable Vest (MSV) or a plate carrier, an Integrated Head Protection System (IHPS) helmet with a cover and a night-vision mount, combat boots, gloves and ballistic eyewear.

All geometry is new work. Do not import the old soldier (`assets/meshes/soldier.json`, `assets/source/soldier/cage.gmesh`, `master.gmesh`). A parallel change deletes them.

## Frame

- Units are metres. +Y is up. The character faces +Z. +X is the character's left. The floor is Y = 0.
- `_l` and `_r` are the character's own left and right. Left is +X.
- The rest pose is the A-pose of `skills/humanoid/RIG.md`: arms down about 45 degrees, elbows and knees bent 3 to 8 degrees, palms down and to the body, fingers a little curled, feet flat and forward.

## Size and proportion

The joint heights come from the old `assets/rigs/humanoid.skeleton` (measured on 2026-12-08, before its deletion), so that the existing clips and tests keep a similar body. The new skeleton (plan stage S3) is fitted to the new body and keeps these values within 1 cm, except where a value below says "changed".

| Landmark | Value | Note |
|---|---|---|
| Stature (floor to crown) | 1.780 m | Old skeleton `head` tail. U.S. Army male (ANSUR II) mean is about 1.76 m. |
| Head height (chin to crown) | 0.235 m | 7.5 heads in the stature. Quad head template at scale 1.0. |
| Neck ring (head to body seam) | 28 vertices | The quad head template has 8 columns a side since 2026-12-08 (a temple column), so its neck ring has 28 vertices; the body's neck opening is an 8 x 6 patch of the torso top grid. Collars, the coat neck and the helmet chin strap (S2) are built on this 28 ring. |
| Eye line | 1.667 m | |
| Chin | 1.545 m | |
| C7/T1 (the `neck` bone head) | 1.53 m (changed 2026-12-10) | ANSUR II: the cervicale 0.231 m and the tragion about 0.13 m under the vertex, so C7/T1 is about 9 cm under the atlanto-occipital joint (C1, 3 cm under the ear canal). Neck bone C7/T1 to C1 0.094 m (reference 0.102 m, within 15 %; `soldier-s3a-check-skeleton`). It was 1.475 m (the acromion height) and 0.155 m. |
| Acromion (shoulder top) | 1.44 to 1.46 m | Biacromial breadth 0.415 m (ANSUR II); front outline at 1.43 m about 0.41 m (Richer pl. 74). |
| Shoulder joint centre | (±0.207, 1.431, 0.084) (changed 2026-12-08) | 3 cm under and 1.8 cm inside the acromion tip, on the upper-arm axis (`cargo run -q -p genos-character --bin body-landmarks --`, the S3a fit rule). The girdle moved 5.6 cm forward after the S3a fit: the joint sat 11 cm behind the sternal notch (clavicle 0.213 m, now 0.190 m). Accepted at 0.190 m: with the joint 0.1975 m out on the 0.431 m acromion line and the sternoclavicular joint 0.025 m out, 0.183 m is the floor; 0.15 to 0.17 m would need narrower shoulders. |
| Bideltoid breadth | 0.50 to 0.51 m | ANSUR II 50.9 cm. Measure in S3 with the arms rotated down. |
| Chest (nipple) height | 1.28 m | Chest breadth 0.33 m, depth 0.25 m. |
| Elbow centre | (±0.382, 1.193, 0.079) (changed 2026-12-08) | Where the upper-arm and forearm axes meet. Moved 4.7 cm down the arm after the S3a fit: upper arm 0.252 to 0.296 m, forearm 0.295 to 0.246 m (ANSUR II 0.31 and 0.26). |
| Waist (narrowest) | 1.08 m | Breadth 0.30 m, depth 0.22 m. |
| Wrist centre | (±0.553, 1.019, 0.111) | The hand template's wrist ring centre; unchanged by the elbow fix. |
| Hip joint centre | (±0.103, 0.90, 0.012) (changed in S3a) | x is the leg's section centre (the legs stand at x = 0.10); z is the centre of the body's depth at 0.90 m. |
| Hip breadth (trochanters) | 0.35 m at 0.92 m | Buttock depth 0.25 m. |
| Crotch | 0.84 to 0.85 m | 0.47 to 0.48 of stature. |
| Knee centre | (±0.103, 0.49, 0.019) (changed in S3a) | At half the knee's depth (the femoral condyles); rest bend 3.2 deg. Knee breadth 0.10 to 0.11 m. The knee rings sit 1 cm forward of the hip-ankle line (2026-12-08) for a small rest bend; the side outline still lies on Richer pl. 76. |
| Calf (widest) | 0.34 to 0.36 m | Calf breadth 0.11 to 0.12 m. |
| Ankle centre | (±0.100, 0.080, 0.004) (changed in S3a) | Between the malleoli (the widest ankle section). Ankle breadth 0.07 m. |
| Ball of foot | (±0.100, 0.021, 0.145) (changed in S3a) | The widest forefoot section, at half the foot's thickness. |
| Foot | heel z = -0.065, toe z = 0.20 to 0.21 m | Foot length 0.265 to 0.275 m, breadth 0.10 m. |
| Hand length (wrist crease to middle fingertip) | 0.19 m (changed) | The old skeleton's hand was 0.15 m, too short. The quad hand template at scale 1.04. The new skeleton moves the finger joints to the new hand. |
| Fingertips (arms down at the side) | mid-thigh | Check in S3 with a posed render, arms rotated to the side. |

## Parts and face budgets

Faces are mesh faces (mostly quads), not triangles. The HIGH master is for baking only. The LOW mesh is the game mesh.

HIGH memory: about 1.3 to 1.5 GiB for each million faces. Do not sculpt the whole master in one document. Each part (or part group) is its own sculpt document, at most 1.5 million faces. The master for the bake is built from them only for the bake run.

| Part | Slot | HIGH faces | LOW faces | Notes |
|---|---|---:|---:|---|
| Head and neck skin | body | 600,000 | 2,800 | Quad head template; pores, lips, lids, ears. |
| Hands (two) | body | 300,000 | 2,600 | Quad hand template; knuckles, nails, creases. |
| Body skin (torso, arms, legs, feet) | body | 400,000 | 3,600 | Complete under removable slots. |
| Eyes (two: sclera, iris, cornea) | body | 20,000 | 400 | Separate parts. |
| Mouth bag and teeth | body | 30,000 | 300 | Closed mouth; for close-ups only. |
| Hair (short, tapered sides) | hair | 150,000 | 1,200 | Shell over the scalp. |
| OCP coat (blouse) | top | 900,000 | 7,500 | Collar, sleeve pockets, chest zip, cuffs, seams. |
| OCP trousers | bottom | 700,000 | 6,000 | Cargo pockets, knee pad pockets, waistband. |
| Combat boots (pair) | boots | 500,000 | 4,400 | Tread, laces, eyelets, stitching. |
| Combat gloves (pair) | gloves | 300,000 | 2,800 | Knuckle pads, palm panel. Optional slot. |
| Body armour: MSV (default) | armour | 700,000 | 6,000 | Front and back carrier, cummerbund, shoulder pads, MOLLE rows. |
| Pouches (default set: 3 rifle magazine, IFAK, radio, admin, dump) | pouch_* | 400,000 | 4,500 | One document per pouch type. |
| IHPS helmet, cover, NVG shroud, rails, chin strap | helmet | 350,000 | 4,000 | |
| Eyewear (APEL, clear) | eyewear | 50,000 | 600 | |
| Knee pads (pair) | knee_pads | 100,000 | 800 | Optional slot. |
| Belt and holster | belt, holster | 150,000 | 1,500 | Holster takes the pistol by socket. |
| Hydration carrier | back | 100,000 | 1,000 | Optional slot. |
| **Default loadout total** | | **5,750,000** | **50,000** | |
| Reserve (collar tabs, name tapes, cables) | | 150,000 | 4,000 | |
| **Total** | | **5,900,000** | **54,000** | |
| Option: ACH helmet with cover | helmet | 150,000 | 2,000 | Not in the default total. |
| Option: patrol cap | helmet | 60,000 | 800 | Not in the default total. |
| Option: plate carrier (SPCS-like) | armour | 600,000 | 5,000 | Not in the default total. |
| Option: tinted eyewear | eyewear | 0 (same mesh) | 0 | A material option only. |

The weapons (rifle, pistol) are separate documents with their own budgets. They are not in this table.

## UV and texel density

One 4096 × 4096 atlas for the character: albedo, normal, ORM, material ID and tint mask (from `genos-mesh-build --materials assets/materials --size 4096`). Pack with weighted density (`pack_uvs` part weights).

| Region | Target density | Weight | Area (approx.) |
|---|---|---:|---|
| Face, head and neck | 20 px/cm | 4.0 | 0.13 m² |
| Hands | 15 px/cm | 2.2 | 0.09 m² |
| Visible clothing and gear | 13 px/cm | 1.7 | 4.5 m² |
| Skin under clothing (torso, arms, legs, feet) | 5 px/cm | 0.25 | 1.7 m² |

These targets use about 53 % of the atlas. Packing at 70 % leaves room. If a part gets less than 90 % of its target, the S5 gate fails.

- Seams go where the clothing has real seams, and on the inside of the limbs and the back of the head (`head_back` preset).
- Mirror nothing in UV space. The OCP pattern and the wear must not repeat left to right.
- Each slot option keeps its own UV island set in the shared atlas, so a slot change needs no rebake.
- Review pass (2026-12-11, before the sculpt): the low cages carry UVs and five 2048 atlases baked from the recipes, one per part group (`skin`, `uniform`, `tops`, `kit`, `gear`; `set_texture` with `part` on each root part), in `assets/built/soldier/tex/`. The bare `body_cage.gmesh` has its own skin atlas. `tools/character/soldier_tex/run.sh` makes them again; the S5 bake replaces them.

## Materials

Each part names one material recipe (`set_part_material`). The material stream makes the recipes in `assets/materials/`. These are the names this character uses. The recipe stream reads this table. Do not rename a recipe without a change to this table.

| Recipe | Use on | Tintable | Notes |
|---|---|---|---|
| `skin` | Body, head, hands | yes | Tone by `tint`. Pores and creases come from the sculpt. |
| `eye_sclera` | Eye whites | no | Wet, low roughness. |
| `eye_iris` | Iris | yes | Colour by `tint`. |
| `eye_cornea` | Cornea shell | no | Clear, very low roughness (opaque in the renderer now). |
| `teeth` | Teeth | no | |
| `hair_short` | Hair shell | yes | Strand-direction noise. |
| `ocp_fabric` | Coat, trousers, helmet cover | yes | OCP (Scorpion W2) pattern on 50/50 nylon-cotton ripstop. Pattern scale about 0.3 m. |
| `ocp_cordura` | MSV carrier, pouches, cummerbund | yes | OCP print on 500D Cordura (coarser weave, more sheen). |
| `coyote_cordura` | Solid-colour pouches, holster, belt panels | yes | Coyote brown 498. |
| `nylon_webbing` | MOLLE rows, straps, belt, chin strap | yes | Tan 499. |
| `hook_loop` | Velcro panels, name tape and flag fields | yes | Short pile, rough. |
| `mesh_fabric` | Vent and liner panels | yes | Open mesh. |
| `suede_coyote` | Boot uppers | yes | Rough-out leather. |
| `boot_nylon` | Boot side panels | yes | |
| `rubber` | Eye-pro nose pad | no | Black-brown. |
| `boot_sole` | Boot soles | no | `rubber` with moulded lugs and side ribs (`features: lug_tread`). |
| `glove_leather` | Glove palms | yes | Goatskin. |
| `glove_fabric` | Glove backs, knuckle pads | yes | Stretch nylon. |
| `polymer_tan` | Buckles, NVG mount base, side rails | yes | Flat dark earth. |
| `polymer_black` | Eyewear frame, clips | yes | |
| `anodized_aluminium` | NVG shroud | yes | Black anodized. |
| `parkerized_steel` | Small hardware (snaps, rivets) | no | |
| `lens_clear` | Eyewear lens | no | Opaque in the renderer now; a tint option uses `lens_smoke`. |
| `lens_smoke` | Tinted eyewear option | no | |
| `elastic_cord` | Boot laces, bungees | yes | |

New recipes, not in the old library: `eye_sclera`, `eye_iris`, `eye_cornea`, `teeth`, `hair_short`, `ocp_fabric`, `ocp_cordura`, `coyote_cordura`, `hook_loop`, `mesh_fabric`, `suede_coyote`, `boot_nylon`, `glove_leather`, `glove_fabric`, `lens_clear`, `lens_smoke`, `elastic_cord`. Old names that this character still uses: `skin`, `nylon_webbing`, `rubber`, `polymer_tan`, `polymer_black`, `anodized_aluminium`, `parkerized_steel`.

## Slots and options

`set_slot` once for each slot, with a distinct `order` (inside to outside, the layer order below).

| Slot | Order | Options (default first) | Optional |
|---|---:|---|---|
| `body` | 0 | skin, head, hands, eyes, mouth | no |
| `hair` | 1 | short | yes |
| `gloves` | 2 | combat_gloves | yes |
| `bottom` | 3 | ocp_trousers | no |
| `boots` | 4 | combat_boots | no |
| `knee_pads` | 5 | knee_pads | yes |
| `top` | 6 | ocp_coat | no |
| `belt` | 7 | rigger_belt | yes |
| `armour` | 8 | msv, plate_carrier | yes |
| `pouch_front_l`, `pouch_front_c`, `pouch_front_r` | 9 | rifle_mag_pouch, none | yes |
| `pouch_side_l` | 9 | ifak, none | yes |
| `pouch_side_r` | 9 | radio_pouch, none | yes |
| `pouch_admin` | 9 | admin_pouch, none | yes |
| `pouch_dump` | 9 | dump_pouch, none | yes |
| `back` | 10 | hydration_carrier, none | yes |
| `eyewear` | 11 | apel_clear, apel_smoke, none | yes |
| `helmet` | 12 | ihps_cover, ach_cover, patrol_cap, none | yes |
| `holster` | 13 | drop_holster, none | yes |
| `weapon` | 14 | m4 (rifle), pistol, none | yes |

- A pouch is its own document. It sits on a socket of the armour document with its slot's name (the socket rule in `skills/humanoid/RIG.md`).
- A pouch slot, `helmet` and the hard kit are rigid on one bone (`lock_part_bone`): pouches and armour plates on `chest`, the helmet on `head`.

## Sockets

| On | Socket | Bone | Where |
|---|---|---|---|
| Character | `weapon` | `weapon` (under `hand_r`) | Centre of the closed right grip, turned to the weapon axes: (-0.609728, 0.940439, 0.131846), Euler (27.458, 31.422, -3.877) degrees (the S3a skeleton's `weapon` bone head; the test fixture's turn carried into this hand). Set on `dressed_cage.gmesh` in S3b. |
| Character | `holster` | `thigh_r` | Outside of the right thigh, 0.08 m below the belt: (-0.205, 0.786, 0.030). |
| Character | `back` | `chest` | Centre of the upper back, on the armour surface: (0, 1.248, -0.148). |
| Character | `helmet` | `head` | The helmet origin, the centre of the shell's box: (0, 1.729, 0.064). |
| Character | `eyewear` | `head` | The bridge of the nose, the centre of the nose pads: (0, 1.665, 0.160). |
| Armour | `pouch_front_l`, `pouch_front_c`, `pouch_front_r` | (armour document) | Front MOLLE rows 2 to 4, columns at -0.075, 0, +0.075 m. |
| Armour | `pouch_side_l`, `pouch_side_r` | (armour document) | Cummerbund, over the side plates. |
| Armour | `pouch_admin` | (armour document) | Front top row, above the magazine pouches. |
| Armour | `pouch_dump` | (armour document) | Back of the cummerbund, left. |
| Helmet | `nvg` | (helmet document) | The front shroud, for a later NVG device. |

Until the pouches are their own documents, `dressed_cage.gmesh` also holds the pouch sockets: `pouch_front_l`, `pouch_front_c`, `pouch_front_r`, `pouch_admin`, `pouch_side_l` and `pouch_side_r` on `chest`, `pouch_dump` on `pelvis` (each on the bone its pouch is locked to).

The weapon side (`grip_r`, `foregrip_l`, `sight`, `muzzle`) belongs to the weapon documents.

S2 (2026-12-09): the low cages are dressed on the body in `assets/source/soldier/dressed_cage.gmesh` (one document, every slot, so `layer_check` judges every pair). The pouches, the hydration carrier, the holster, the helmet and the eyewear are also their own documents in `assets/source/soldier/kit/`; the dressed document imports each at its socket. The sockets have positions and no bone yet (`set_socket` refuses a bone the document does not have); S3b binds `holster`, `back`, `helmet`, `eyewear` and the pouch sockets. Measured placement: magazine pouches at x -0.080, 0, +0.080 m (the pouch is 0.080 m wide; -0.075 left no gap), y 1.150 m; admin pouch y 1.270 m; IFAK y 1.105 m and radio y 1.115 m (lower than the plate centre: the arm hangs beside the cummerbund above that); dump pouch y 1.070 m under the hydration carrier; holster y 0.790 m, under the coat hem, not 0.08 m under the belt. The boot sole bottom is at y -0.045 m: S3 puts the dressed root there.

## Layer order and clearances

Inside to outside. A clearance is the smallest gap along the inner layer's normal, at rest, where the outer layer covers the inner one. `layer_check` must report 0 failing pairs at rest (the old soldier failed 18 of 45) and 0 at every clip key (`layer_check {poses: clips, summary: true}`).

| Layer | Over | Minimum clearance | Target | Notes |
|---|---|---:|---:|---|
| Hair | Scalp | 1.5 mm | 2 to 5 mm | Tapered sides and nape. |
| Gloves | Hand skin | 2.5 mm | 3 to 4 mm | Fingers fully covered. |
| Trousers | Leg and hip skin | 6 mm | 8 to 11 mm | Wider at the knee (pad pocket) and the cargo pockets. |
| Boots | Trouser bottom (bloused into the boot top) | 4 mm | 6 mm | The trouser bottom goes inside the boot. Boot inside ≥ 10 mm from the ankle skin. |
| Knee pads | Trousers | 3 mm | 5 mm | |
| Coat | Trousers (at the waist overlap) and torso skin | 6 mm over trousers; 12 mm over skin | 15 to 18 mm | The coat is worn outside the trousers; its hem is tucked under the belt (S2 round 5: a hem 8 cm under the belt flared out under the carrier). |
| Coat cuff | Glove cuff | 4 mm | 6 mm | The sleeve goes over the glove cuff. |
| Belt | Coat | 2 mm | 3 mm | Worn over the coat. |
| Armour (inner face) | Coat | 8 mm | 10 to 12 mm | The carrier shell is 12 mm thick; with the plate pockets it is 24 mm at the front and back. At the sides (the cummerbund) it wraps the ribs: `soldier-s2-contact` row `armour` (inner face 8 to 12 mm over the coat). A 25 mm shell read as wings in the side view. |
| Pouches | Armour outer face | 1.5 mm | 2 mm | Soft goods: each back face follows the carrier, steps and edges included (a loop is added where it crosses a step), 1.5 to 2 mm over it. `soldier-s2-contact`: 90 % of the back within 2 mm. |
| Hydration carrier | Armour back | 2 mm | 3 mm | |
| Eyewear | Face skin and lashes | 6 mm (lens to lashes) | 8 mm | Generic wrap ballistic eyewear: one 2.5 mm shield lens wrapped about 72 degrees round the face, a nose piece with two pads on the nose (inner face about 1 mm off), temple arms 4 mm tall and 2 mm thick, 1 mm over skin or hair, under the helmet. Gate: `soldier-s2-eyewear-gate`. |
| Helmet shell (inner) | Scalp or hair | 12 mm | 15 to 19 mm | Pads fill the gap. Chin strap: ACH/IHPS four-point retention, 20 mm webbing 2 mm thick, front and rear straps to a buckle under each ear, a strap along the jaw to a chin cup; inner face 1 to 1.5 mm over skin or hair, over the eyewear arms where they cross. |

## Straps

In the low cage, only straps that change the silhouette are geometry: the belt, the holster's drop strap and leg strap, and the helmet's chin strap. MOLLE webbing rows, pouch straps and belt loops go to the S4 sculpt and the bake (normal map and material), decided 2026-12-09: at the low cage they were 2 to 7 mm off the webbing they wrap, and a strap under the carrier's webbing cannot pass `layer_check`.

`push_inside` and `select_shrink_fatten` crumple thin parts (cuffs, fingers). After any push, run the bare-body gate again (`evaluate {body: body}`), and look at the hands and the cuffs.
