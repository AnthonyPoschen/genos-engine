# debug/mesh-kernel

`genos-mesh-scale` is the mesh kernel's scale benchmark. It is headless. It does not open a window.

It drives one native document through the `Documents` store, as an agent does over MCP:

1. Load a master (`--master`), or a sphere when no master is given.
2. Add a sphere beside the master when `--target-faces` needs more faces.
3. Add a sculpt level (`multires_add`, `--levels`).
4. Run seeded brush strokes (`--strokes`, `--kinds`, `--radius`).
5. Undo some of them (`--undo`). Check that the vertices are the same bits as after the stroke that the undos went back to.
6. Save a `.gmesh` and its history file.
7. Select by sphere on the sculpt level (`--selects`), set and add in turn, then `selection_save`.
8. Close the document. Open the master again, add the sphere, turn on a live mirror on x (keep +x), and add the sculpt level under it (`mirror_setup`, `mirror_multires`).
9. Run seeded strokes that start on the kept side (`--mirror-strokes`), and undo some (`--mirror-undo`). Check the bits as in step 5. A stroke whose reply says `live_mirror_rebuilt: true` kept the whole document; the first five are printed and `mirror_rebuilt` counts them.

Each phase reports its wall time and its peak resident memory (`VmHWM`). The benchmark resets the peak between phases. Each stroke reports its wall time, the CPU time of the thread that runs it (`/proc/thread-self/schedstat`; a large dab also uses helper threads, which this leaves out), and the vertices it moved over all its dabs (`stroke_touched`). A stroke's cost follows that count. On a shared machine the CPU time is the steadier figure. It writes `metrics.json` under `./genos-debug/mesh-scale/`. `--out <dir>` changes that directory. The saved file is removed unless `--keep` is given. `--gate` exits 1 when a stroke (plain or mirrored) is slower than `--gate-stroke-s`, a phase peaks over `--gate-peak-gb`, or an undo is not exact.

`--master` takes a `.gmesh`, a mesh document `.json`, or a mesh-workbench project. `--subdivide N` subdivides the master N levels (Catmull-Clark) before the sculpt level, so a light master is as dense as a sculpt master. The sphere that `--target-faces` adds lies with its poles along x, off the mirror plane, and has square quads.

The 5 million face check runs on the test mannequin (the soldier master it used before was removed with the first soldier):

```
cargo build --release -p genos-mesh-kernel-debug
systemd-run --user --wait -q -P -p MemoryMax=8G --working-directory="$PWD" -- \
  target/release/genos-mesh-scale --master assets/test/meshes/test_mannequin.json \
  --subdivide 1 --levels 2 --target-faces 5000000 --gate
```

Measured 8 Dec 2026 (low 313,184 faces, sculpt level 5,004,704): `multires_add` 24.0 s; 200 strokes mean 0.135 s (CPU mean 0.097 s), p95 0.22 s, mean 9,580 vertices moved; 50 undos exact; 21 selects mean 1.93 s; 200 mirrored strokes mean 0.073 s, p95 0.093 s, none rebuilt the derived half; 50 mirrored undos exact; peak 6.41 GiB. `--gate` fails on one stroke in each phase (5.6 s plain, 3.2 s mirrored): the first dab whose nearest-surface query walks more than `MAX_NEAREST_CELLS` builds the triangle BVH of the whole level (about 1.6 GiB). A stroke off a thin limb or finger does that; the soldier's master did not. Every other stroke is under 0.33 s.

`cargo run -p genos-mesh-kernel-debug -- --help` lists every argument.
