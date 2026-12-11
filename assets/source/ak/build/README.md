# Weapon build: the AKM-pattern rifle and its options

These scripts are the replayable record of the AK meshes. They reuse the M4 kit (`../../m4/build/wkit.py`: `Doc`, prisms, lathes, engravings, the game-mesh UVs), its `build.sh`, `bake.sh` and `rig.py`. Each script writes a `mesh_do` command list at two levels of detail (`hi` the master, `lo` the game mesh) from one description.

| File | Writes or does |
|---|---|
| `akkit.py` | The frame (metres; +z forward, +y up, +x left; z 0 the receiver's rear face, y 0 the bore), the shared values (receiver, port, bolt face, the magazine seat, the grip sockets, the iron sight points, in mm from the photo landmarks) and helpers. |
| `ak_body.py LOD OUT` | The body: the hollow stamped receiver (right wall in pieces round the port, lined with `receiver_interior`), the dust cover, the trunnions and the chamber face, the barrel, the rear sight base, the gas tube and block, the front sight, the bolt carrier with its bolt and charging handle, the safety lever with its engraved detent ticks, the trigger, guard and magazine catch, the pistol grip, the cleaning rod, the left side rail. |
| `ak_attach.py NAME LOD OUT` | One option: `stock_laminated`, `stock_plain`, `stock_underfolder`, `handguard_laminated`, `handguard_plain`, `rear_sight`, `mag_steel_30`, `mag_bakelite_30`, `mag_rpk_40`, `muzzle_brake`, `muzzle_thread_protector`, `optic_pso1`. |
| `bake_all.py ROOT WORK [NAME...]` | Builds and bakes every document with `--finish-layers` and the `.weapon` `finish` as the bake's wear and dirt (the body 4096 with 15 mm AO rays; options 2048 or 1024). Holds the shared heavy-run lock through `bake.sh`. |
| `install.py ROOT WORK [NAME...]` | Copies the built meshes and maps (and the finish layers) into `assets/meshes/ak_rifle.json` and `assets/meshes/ak/`, with the keys in `keys.json`; sets the body's slots; runs `rig.py`. |
| `fit_check.py [--docs DIR] [--break WHAT]` | Proportions, controls, magazine seat, contact, clearance, sight lines (see its help). |
| `overlay.py DOC PREFIX` | The body from the right in the primary photograph's frame, its silhouette edge over the photograph. |
| `clay.py DOC OUT` | A sheet of clay views (`render_view`, hard edges). |
| `recipes.py ROOT` | Writes the AK recipes (`blued_steel`, `wood_laminate`, `wood_plain`, `bakelite`). |

## Rebuild

From the repository root, with release builds of `mesh_do`, `genos-mesh-build` and `genos-weapons`:

```sh
python3 -I assets/source/ak/build/bake_all.py . genos-debug/weapons/ak/w
python3 -I assets/source/ak/build/install.py . genos-debug/weapons/ak/w
target/release/genos-weapons --weapon assets/weapons/ak_rifle.weapon --gates   # and --calibrate
python3 -I assets/source/ak/build/fit_check.py                                   # and --break seat|contact|selector|sight
```

The defaults of each slot are the enemy loadout: laminated stock and handguard, the leaf, the steel 30-round magazine, the slant brake, no optic.

The game mesh budget is 10 000 faces for the body (as the M4) and 3 000 for each option (4 000 for the optic).

## Mount standards

`keys.json` names the interface each body slot accepts (`accepts`) and each option provides (`provides`), as plain strings for the mount-standard tooling: `ak_rear_trunnion_tang` (stock), `ak_handguard_retainers` (handguard), `ak_rear_sight_base` (rear sight), `ak_762x39_magazine_well` (magazine), `thread_14x1_lh` (muzzle), `ak_side_dovetail` (optic). `install.py` does not write them into the mesh document yet; nothing matches them.
