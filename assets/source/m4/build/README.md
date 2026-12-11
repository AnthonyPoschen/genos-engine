# Weapon build: the M4A1, its attachments and the pistol

These scripts are the replayable record of the weapon meshes. Each one writes a `mesh_do` command list for one document at two levels of detail from one description, so the high master and the game mesh share every outline and placement.

| File | Writes |
|---|---|
| `wkit.py` | The kit: prisms, lathes, bevelled boxes, rail teeth arrays, knurling and stippling, stamped markings, screw heads, and the game-mesh UV commands. It also holds the photograph-to-rifle frame (1.256 px/mm). |
| `m4_body.py LOD OUT [photo]` | The rifle body. `photo` puts the stock one position in, as on the primary photograph, for the silhouette score. |
| `m4_attach.py NAME LOD OUT` | One attachment: `optic_acog`, `optic_red_dot`, `optic_holographic`, `optic_iron`, `muzzle_flash_hider`, `muzzle_suppressor`, `foregrip_vertical`, `foregrip_angled`, `rail_laser` (the full size laser, side rails), `rail_laser_compact` (the top rail laser), `rail_flashlight`, `sight_front`, `mag_stanag_30`, `mag_pmag_40`, `optic_mini_reflex` (a generic open-emitter micro reflex sight), `offset_mount` (the 45 degree offset mount). |
| `pistol.py LOD OUT` | The M17-class pistol ([../../pistol/DIMENSIONS.md](../../pistol/DIMENSIONS.md)). |
| `build.sh DOC CMDS` | Runs a list into a fresh document, in chunks of 1000 (`mesh_do` takes at most 1024 commands a call). |
| `bake.sh NAME HI LO SIZE LEVELS OUT [MEM] [ARGS]` | Builds both documents, subdivides the master `LEVELS` times with `crease_angle: 30`, and runs `genos-mesh-build`. Holds the shared heavy-run lock. |
| `fit_check.py [--docs DIR]` | The gates on the installed meshes and maps: trigger orientation, every option seated on its socket, collisions and sight lines across slots, recessed selector markings in the baked maps. `--docs` checks unbaked documents. |
| `mag_ref_check.py NAME MASTER` | The magazine side-panel detail (ribs, window, panels, bars) against the reference photographs. |
| `iou.py DOC PREFIX` | The silhouette score against the primary photograph, with real openings kept and with openings filled. |
| `assemble.py DOC LOD OPTION...` | Imports attachments at their sockets into a scratch document. |
| `install.py ROOT` | Copies the built meshes and maps to `assets/meshes/` with the keys and slot table in `keys.json` (each slot option with its clip sets: the foregrip options name their hand-pose set), then runs `rig.py` for each weapon that has a mechanism. It writes the offset mount twice (`offset_mount_reflex`, `offset_mount_red_dot`: the same build, each with its own slot `offset_optic` set to its sight) and the `sight_line` socket of each optic and mount. |
| `rig.py WEAPON DOC` | Gives DOC the weapon rig of the mechanism `assets/weapons/<name>.weapon`: a bone per role under `weapon`, each role's parts bound to it (`lock_part_bone`), and the mechanism sockets (ejection port, grabs, buttons) on their bones. |

`LOD` is `hi` (the master: bevels with segments, 96 to 128 lathe segments, teeth, vents, knurling, markings, screws) or `lo` (the game mesh: the same outlines, the master bevels of 0.8 mm or more in 2 or 3 steps, half the lathe segments, real vents, slots and flutes, and UVs from a box projection packed at one texel density).

## Rebuild

From a work folder under `genos-debug/` (the scripts write relative paths), with release builds of `mesh_do` and `genos-mesh-build`:

```sh
python3 assets/source/m4/build/m4_body.py hi body_hi.json
python3 assets/source/m4/build/m4_body.py lo body_lo.json
# the rifle: AO rays 15 mm long, so the inside of the receiver is dark grey, not black
bash assets/source/m4/build/bake.sh m4_rifle body_hi.json body_lo.json 4096 3 m4/built 12 "--ao-radius 0.015"
# the magazines: a light tan follower (their only polymer_tan part), seen through the port
bash assets/source/m4/build/bake.sh mag_stanag_30 stanag_hi.json stanag_lo.json 2048 3 att/built/mag_stanag_30 8 "--param polymer_tan.tint=0.85,0.74,0.55"
# each attachment: 2048, three levels
bash assets/source/m4/build/bake.sh optic_acog acog_hi.json acog_lo.json 2048 3 att/built/optic_acog 8
# the pistol: 4096, the slide tinted coyote
bash assets/source/m4/build/bake.sh pistol pistol_hi.json pistol_lo.json 4096 3 pistol/built 12 "--param painted_steel.tint=0.42,0.33,0.22"
python3 assets/source/m4/build/install.py .
```

The masters are not stored: a 1.9 M-face master is about 300 MB of JSON, and the command lists rebuild it in seconds.
