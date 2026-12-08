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

The soldier check (5 million faces):

```
cargo build --release -p genos-mesh-kernel-debug
systemd-run --user --wait -q -P -p MemoryMax=16G --working-directory="$PWD" -- \
  target/release/genos-mesh-scale --master assets/source/soldier/master.gmesh \
  --levels 2 --target-faces 5000000 --gate
```

`cargo run -p genos-mesh-kernel-debug -- --help` lists every argument.
