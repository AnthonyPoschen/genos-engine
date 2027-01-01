# Weapon build: the AKM-pattern rifle and its options

Build the Rust tool with `cargo build --release -p genos-weapons-debug --example weapon_build`. Run `target/release/examples/weapon_build --help` for the full command list. The table gives the arguments after `weapon_build`. Picture tools and the M4 markings check use ImageMagick 7 (`magick`). Labelled pictures use `fc-match` to find the system sans font.

Each file under `models/` describes one body or attachment. Edit its dimensions in metres. A plain entry applies to both levels of detail. A `hi` or `lo` wrapper restricts it to one level. The M4 stock has separate `extended` and `photo` positions. The shared Rust code in `debug/weapons/examples/weapon_build/` expands the primitives, bevels, engravings and grip patterns, then adds UV projection and packing for the game mesh. Use `--out FILE` to override `genos-debug/weapons/NAME_LOD.json`.

| Command or file | Writes or does |
|---|---|
| `models/` | The frame (metres; +z forward, +y up, +x left; z 0 the receiver's rear face, y 0 the bore), the shared values (receiver, port, bolt face, the magazine seat, the grip sockets, the iron sight points, from the photo landmarks). |
| `ak ak_rifle LOD [--out FILE]` | The body: the hollow stamped receiver (right wall in pieces round the port, lined with `receiver_interior`), the dust cover, the trunnions and the chamber face, the barrel, the rear sight base, the gas tube and block, the front sight, the bolt carrier with its bolt and charging handle, the safety lever with its engraved detent ticks, the trigger, guard and magazine catch, the pistol grip, the cleaning rod, the left side rail. |
| `ak NAME LOD [--out FILE]` | One option: `stock_laminated`, `stock_plain`, `stock_underfolder`, `handguard_laminated`, `handguard_plain`, `rear_sight`, `mag_steel_30`, `mag_bakelite_30`, `mag_rpk_40`, `muzzle_brake`, `muzzle_thread_protector`, `optic_pso1`. |
| `bake-ak ROOT WORK [NAME...]` | Builds and bakes every document with `--finish-layers` and the `.weapon` `finish` as the bake's wear and dirt (the body 4096 with 15 mm AO rays; options 2048 or 1024). Holds the shared heavy-run lock through `bake.sh`. |
| `install ak ROOT WORK [NAME...]` | Copies the built meshes and maps (and the finish layers) into `assets/meshes/ak_rifle.json` and `assets/meshes/ak/`, with the keys in `keys.json`; sets the body's slots; runs `rig`. |
| `fit ak [--docs DIR] [--break WHAT]` | Proportions, controls, magazine seat, contact, clearance, sight lines (see the help). |
| `overlay DOC PREFIX` | The body from the right in the primary photograph's frame, its silhouette edge over the photograph. |
| `clay DOC OUT` | A sheet of clay views (`render_view`, hard edges). |
| `recipes ROOT` | Writes the AK recipes (`blued_steel`, `wood_laminate`, `wood_plain`, `bakelite`). |

## Rebuild

From the repository root, with release builds of `mesh_do`, `genos-mesh-build` and `genos-weapons` and `finish_compose`.

```sh
target/release/examples/weapon_build bake-ak . genos-debug/weapons/ak/w
target/release/examples/weapon_build install ak . genos-debug/weapons/ak/w
target/release/genos-weapons --weapon assets/weapons/ak_rifle.weapon --gates   # and --calibrate
target/release/examples/weapon_build fit ak                                   # and --break seat|contact|selector|sight
```

The defaults of each slot are the enemy loadout: laminated stock and handguard, the leaf, the steel 30-round magazine, the slant brake, no optic.

The game mesh budget is 10 000 faces for the body (as the M4) and 3 000 for each option (4 000 for the optic).

## Mount standards

`keys.json` names the interface each body slot accepts (`accepts`) and each option provides (`provides`), as plain strings for the mount-standard tooling: `ak_rear_trunnion_tang` (stock), `ak_handguard_retainers` (handguard), `ak_rear_sight_base` (rear sight), `ak_762x39_magazine_well` (magazine), `thread_14x1_lh` (muzzle), `ak_side_dovetail` (optic). `install` does not write them into the mesh document yet; nothing matches them.
