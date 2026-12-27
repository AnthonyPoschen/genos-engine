# Weapon build: the M4A1, its attachments and the pistol

Build the Rust tool with `cargo build --release -p genos-weapons-debug --example weapon_build`. Run `target/release/examples/weapon_build --help` for the full command list. The table gives the arguments after `weapon_build`. Picture tools and the M4 markings check use ImageMagick 7 (`magick`). Labelled pictures use `fc-match` to find the system sans font.

Each file under `models/` describes one body or attachment. Edit its dimensions in metres. A plain entry applies to both levels of detail. A `hi` or `lo` wrapper restricts it to one level. The M4 stock has separate `extended` and `photo` positions. The shared Rust code in `debug/weapons/examples/weapon_build/` expands the primitives, bevels, engravings and grip patterns, then adds UV projection and packing for the game mesh. Use `--out FILE` to override `genos-debug/weapons/NAME_LOD.json`.

| Command or file | Writes |
|---|---|
| `model.rs` | The kit: prisms, lathes, bevelled boxes, rail teeth arrays, knurling and stippling, stamped markings, screw heads, and the game-mesh UV commands. The photograph uses 1.256 px/mm. |
| `m4 m4_rifle LOD [--out FILE] [--photo]` | The rifle body. `photo` puts the stock one position in, as on the primary photograph, for the silhouette score. |
| `m4 NAME LOD [--out FILE]` | One attachment: `optic_acog`, `optic_red_dot`, `optic_holographic`, `optic_iron`, `muzzle_flash_hider`, `muzzle_suppressor`, `foregrip_vertical`, `foregrip_angled`, `rail_laser` (the full size laser, side rails), `rail_laser_compact` (the top rail laser), `rail_flashlight`, `sight_front`, `mag_stanag_30`, `mag_pmag_40`, `optic_mini_reflex` (a generic open-emitter micro reflex sight), `offset_mount` (the 45 degree offset mount). |
| `m4 pistol LOD [--out FILE]` | The M17-class pistol ([../../pistol/DIMENSIONS.md](../../pistol/DIMENSIONS.md)). |
| `build.sh DOC CMDS` | Runs a list into a fresh document, in chunks of 1000 (`mesh_do` takes at most 1024 commands a call). |
| `bake.sh NAME HI LO SIZE LEVELS OUT [MEM] [ARGS]` | Builds both documents, subdivides the master `LEVELS` times with `crease_angle: 30`, and runs `genos-mesh-build`. Holds the shared heavy-run lock. |
| `fit m4 [--docs DIR]` | The gates on the installed meshes and maps: trigger orientation, every option seated on its socket, collisions and sight lines across slots, recessed selector markings in the baked maps. `--docs` checks unbaked documents. |
| `mag-ref NAME MASTER` | The magazine side-panel detail (ribs, window, panels, bars) against the reference photographs. |
| `iou DOC PREFIX` | The silhouette score against the primary photograph, with real openings kept and with openings filled. |
| `assemble DOC LOD OPTION...` | Imports attachments at their sockets into a scratch document. |
| `install m4 ROOT WORK` | Copies the built meshes and maps to `assets/meshes/` with the keys and slot table in `keys.json` (each slot option with its clip sets: the foregrip options name their hand-pose set), then runs `rig` for each weapon that has a mechanism. It writes the offset mount twice (`offset_mount_reflex`, `offset_mount_red_dot`: the same build, each with its own slot `offset_optic` set to its sight) and the `sight_line` socket of each optic and mount. |
| `rig WEAPON DOC` | Gives DOC the weapon rig of the mechanism `assets/weapons/<name>.weapon`: a bone per role under `weapon`, each role's parts bound to it (`lock_part_bone`), and the mechanism sockets (ejection port, grabs, buttons) on their bones. |

`LOD` is `hi` (the master: bevels with segments, 96 to 128 lathe segments, teeth, vents, knurling, markings, screws) or `lo` (the game mesh: the same outlines, the master bevels of 0.8 mm or more in 2 or 3 steps, half the lathe segments, real vents, slots and flutes, and UVs from a box projection packed at one texel density).

## Rebuild

Run from the repository root with release builds of `mesh_do` and `genos-mesh-build`. Use each attachment name from the table in place of `optic_acog` to build other options.

```sh
tool=target/release/examples/weapon_build
work=genos-debug/weapons/m4
for lod in hi lo; do
    "$tool" m4 m4_rifle "$lod" --out "$work/body_$lod.json"
    "$tool" m4 optic_acog "$lod" --out "$work/acog_$lod.json"
done
bash assets/source/m4/build/bake.sh m4_rifle "$work/body_hi.json" "$work/body_lo.json" 4096 3 "$work/m4/built" 12 "--ao-radius 0.015"
bash assets/source/m4/build/bake.sh optic_acog "$work/acog_hi.json" "$work/acog_lo.json" 2048 3 "$work/att/built/optic_acog" 8
"$tool" install m4 . "$work" m4_rifle optic_acog
"$tool" fit m4
```

For the magazines use `--param polymer_tan.tint=0.85,0.74,0.55` for the follower. For the pistol use 4096, three levels and `--param painted_steel.tint=0.42,0.33,0.22`. The installer copies the PNGs without recompression.

The fit checks use seeded surface samples and measure the distance to the opposing triangles. The closest distance can be smaller than the distance between two sets of sampled points. Use `--break shared_rail`, `--break offset_roll` and `--break offset_pitch` to verify that each fault fails its gate.

The masters are not stored: a 1.9 M-face master is about 300 MB of JSON, and the command lists rebuild it in seconds.
