# Kestrel · Iraq, April 2003

Original Genos Engine character and movement study, 2026, under the
[repository licence](../../../LICENSE). The sculpt, packed maps, outfit and
motion curves were authored here. The only rig input is the project's
[humanoid skeleton](../../rigs/humanoid.skeleton). The previous Three.js
Kestrel supplies its authored motion and the decorative slung silhouette.
No mesh, clothing, texture or animation was taken from the other Genos soldier.

## Head source and calibration

[portrait.png](portrait.png) is an original, generated reference of a fictional
adult, made for this project with OpenAI ImageGen. The brief asked for front
and right profile views of one 30-year-old man, a short brown buzz cut,
hazel eyes, sun-tanned skin and light stubble under diffuse illumination.
The two views are the matched primary set. No real soldier's likeness was
used. The original 1536 × 1024 RGB image is stored unchanged under Git LFS.

The first human version used separate primitives around the eye and
analytic colour patches. The new head in `portrait.mjs` uses a single
continuous surface through the eyelids, brow, cheeks, nasal wings, mouth
and chin. Its contours are measured in pixels from that sheet. The front
pupils are near (263, 428) and (495, 428). At 3.8 pixels per millimetre
their separation is 61 mm. The profile nose tip is near (1519, 557).
The bridge, lips and chin follow the profile while the cheeks and eye
sockets fall away from the centre. These are character measurements,
not population averages. Both views contribute skin colour. The expression
and the eyes are fixed.

The build uses ImageMagick 7 (`magick`) to read the source RGB values.
The face's forward projection has a fixed density of 3,700 texels per
metre. `check.mjs` casts rays through the GLB in the rest pose and measures
the UV span between pupils, the projection of the nose ahead of the
eyes, and the mouth and chin depth. For this reference, allow 195–250
texels between the pupils. Check the local density across each pupil as
well. A distance between unrelated UV islands is meaningless. The first
portrait passed those checks but a crease ran across the cheeks at lip
height. The exported surface turned 29.75° in 2 mm. The revised cheek
turns 4.60° at most in the same samples, with a limit of 5° for this
character. Render the same head from the front, low three-quarter view
and true profile as a separate check of the result.

Forcing all visible cheeks onto the front island gave a 95th-percentile
UV stretch of 2.42 in the editor. The side projections now start earlier
at the temples and jaw. `build.mjs` checks stretch before baking and
rejects values above the editor's limit of 2.00. Inspect the actual maps
on a turning head to check colour continuity at the seams.

## Historical direction

This is a fictional adult U.S. Army soldier. The impression draws on two
period sources. Both U.S. government photographs are public domain in the
United States and served as visual references only. Neither historical photograph is part of the textures or the distributed model.

- [3rd Infantry Division in Baghdad, April 2003](https://commons.wikimedia.org/wiki/File:U.S._Army_soldiers_in_Baghdad,_Iraq,_in_April_2003.jpg), U.S. Air Force. The subject of the study is the combination of light clothing, dark web gear, covered helmets, raised goggles and bloused trousers.
- [U.S. Army group in Mosul, April 2003](https://commons.wikimedia.org/wiki/File:An_Information_Operations_(IO)_%E2%80%98Tiger_Team%E2%80%99_operating_in_Mosul,_Iraq,_in_April_2003.jpg), U.S. Army. The group shows differences in vest cut, pattern and pouch layout. Kestrel wears one possible combination.

| Item | Choice and evidence |
|---|---|
| Coat and trousers | Three-colour Desert Camouflage Uniform (DCU) with large lower coat pockets and pleated cargo pockets. See the [Army uniform survey](https://history.army.mil/html/museums/uniforms/survey_uwa.pdf#page=108) and [Army equipment FAQ](https://cpeground.army.mil/Resources/Frequently-Asked-Questions/). |
| Vest | Woodland Interceptor Body Armor Outer Tactical Vest (OTV) with collar, front closure and olive webbing. The [Army survey](https://history.army.mil/html/museums/uniforms/survey_uwa.pdf#page=116) documents the early woodland cover. The [Army equipment handbook](https://asc.army.mil/docs/wsh2/2005-wsh.pdf#page=69) describes the carrier and MOLLE pouches. |
| Helmet | PASGT with a three-colour desert cover, elastic band and two rear markers, following the [period helmet survey](https://history.army.mil/html/museums/uniforms/survey_uwa.pdf#page=115). |
| Goggles | The shape is based on the contemporary Sun, Wind and Dust Goggles (SWDG) in [Infantry, Spring 2002](https://www.moore.army.mil/infantry/magazine/issues/2002/SPRING/pdfs/SPR2002.pdf#page=8). The photographs do not establish a supplier. |
| Footwear | Tan desert combat boots with canvas uppers, leather overlays and rubber soles, informed by the [Army equipment FAQ](https://cpeground.army.mil/Resources/Frequently-Asked-Questions/) and the [Army's 2003 footwear illustration](https://history.army.mil/portals/143/Images/Publications/catalog/30-22.pdf#page=517). |

The face is invented. The camouflage repeats, shoulder insignia, pack,
pouches, goggles and boots are artistic approximations. Manufacturer,
contract number, exact unit issue and individual identity are unverified.
The slung prop has no operational parts or specific model designation.

The offline generator uses [Three.js r180](https://github.com/mrdoob/three.js/tree/r180)
by the three.js authors under the [MIT licence](https://github.com/mrdoob/three.js/blob/r180/LICENSE).
The lockfile records the npm archive URL and integrity hash. No JavaScript
or Three.js library runs inside Genos. The generated files live in
[the character folder](../../characters/kestrel). The asset registry
records their SHA-256 hashes. Keeping them built lets the editor open the
character without Node or a native authoring build.

## View

From the engine root, search Assets for `Kestrel` or launch the native file.

```sh
target/release/genos-editor --drive '{"do":"open_file","path":"assets/characters/kestrel/kestrel.gmesh"}' \
  --drive '{"do":"viewer_view","target":[0,0.88,0],"distance":2.35,"yaw":0.65,"pitch":0.04,"bones":false,"clip":"walk_f","play":true}'
```

In the clip picker try `idle`, `walk_f`, `walk_b`, `walk_l`, `walk_r`,
`walk_fl`, `walk_fr`, `run_f`, `sprint`, `crouch_idle`, `crouch_walk_f`,
`turn_l_90`, `turn_r_90`, `jump`, `look_around`, `wave` and `bow`.
The two turns are one-shots. Repeating them in the viewer resets the
heading each time. Translation for locomotion is in place. For example,
in a moving scene the forward walk expects 1.20 m/s and the run 2.98 m/s.
These are raw clips, without a gameplay animator or transitions.

## Rebuild and check

Run from the engine root with Node 24 or later and ImageMagick 7. Use the shared job helper
where available as described in AGENTS.md. The GLB check itself needs only Node and the pinned Three.js dependency. Keep npm's files outside the asset tree.

```sh
work=$(mktemp -d)
cp assets/source/kestrel/*.mjs assets/source/kestrel/package*.json "$work/"
npm ci --prefix "$work" --ignore-scripts --no-audit --no-fund
cargo build --release -p genos-meshkernel --example mesh_do
cargo build --release -p genos-assets
node "$work/build.mjs"
node "$work/check.mjs" genos-debug/kestrel/kestrel.glb assets/characters/kestrel/kestrel.glb
target/release/genos-assets check assets/characters/kestrel/kestrel.gmesh
```

`build.mjs` accepts `--out DIR` (default `genos-debug/kestrel`),
`--mesh-do PATH` (default `target/release/examples/mesh_do`),
`--genos-assets PATH` (default `target/release/genos-assets`) and `--help`.
Only use `--out assets/characters/kestrel` to replace the installed version.
Then run `genos-assets sync` and `genos-assets check`. Scratch copies
get their own asset key. `check.mjs FILE.glb [PREVIOUS.glb]` reads the exported animation
back into Three.js. `--help` prints usage.

## What to change

- `soldier.mjs`, `head.mjs` and `portrait.mjs` define the face, clothing, boots, hands and equipment in millimetres, including the binding of each panel to the shared rig. `forms.mjs` builds closed solids. The Genos and glTF coordinates are metres, +Y up and +Z forward.
- `bake.mjs` packs six projection directions per piece into a 2048² atlas. It estimates ambient occlusion from depth maps around the dressed character. `palette.mjs` paints both prints, skin, stitching, dust and fold relief. The native document and GLB share the albedo, packed occlusion/roughness/metallic and tangent-space normal maps.
- `gait.mjs` and `motion.mjs` retain the original Kestrel motion and rest hierarchy. The GLB uses quaternion tracks and the native document uses sampled Euler keys. To compare with an earlier Kestrel, run `node "$work/check.mjs" FILE.glb PREVIOUS.glb`. It compares bone names, parentage, inverse binds, track names, duration, interpolation, key times and values.
- `build.mjs` checks closed edges and winding, reports nearest-bone warnings by part, validates all rotations through a temporary Genos clip set and writes both formats. `check.mjs` checks the embedded images, weights and motion at 240 Hz. See the [editor capture instructions](../../../docs/systems/animation.md#record-and-inspect-a-viewer-clip) for the rendered check.

The character is a dressed mesh, with a fixed expression and equipment.
There is no separate bare body or wardrobe system. Nearby bones can be
closer to a piece of equipment than its actual attachment. Keep the editor's
nearest-bone warning visible and review the vest, collar, fingertips,
trousers and pouch clearance in animation. A passing stress test alone
cannot establish fit through a bend.
