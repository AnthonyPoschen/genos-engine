# debug/mesh-kernel

`genos-mesh-scale` is the mesh kernel's scale benchmark. It is headless. It does not open a window.

It drives one native document through the `Documents` store, as an agent does over MCP:

1. Load a master (`--master`), or a sphere when no master is given.
2. Add a sphere beside the master when `--target-faces` needs more faces.
3. Add a sculpt level (`multires_add`, `--levels`).
4. Run seeded brush strokes (`--strokes`, `--kinds`, `--radius`).
5. Undo some of them (`--undo`). Check that the vertices are the same bits as after the stroke that the undos went back to.
6. Save a `.gmesh` and its history file.

Each phase reports its wall time and its peak resident memory (`VmHWM`). The benchmark resets the peak between phases. Each stroke reports its wall time, the CPU time of the thread that runs it (`/proc/thread-self/schedstat`; a large dab also uses helper threads, which this leaves out), and the vertices it moved over all its dabs (`stroke_touched`). A stroke's cost follows that count. On a shared machine the CPU time is the steadier figure. It writes `metrics.json` under `./genos-debug/mesh-scale/`. `--out <dir>` changes that directory. The saved file is removed unless `--keep` is given. `--gate` exits 1 when a stroke is slower than `--gate-stroke-s`, a phase peaks over `--gate-peak-gb`, or the undo is not exact.

The soldier check (5 million faces):

```
cargo build --release -p genos-mesh-kernel-debug
systemd-run --user --wait -q -P -p MemoryMax=16G --working-directory="$PWD" -- \
  target/release/genos-mesh-scale --master assets/source/soldier/master.gmesh \
  --levels 2 --target-faces 5000000 --gate
```

`cargo run -p genos-mesh-kernel-debug -- --help` lists every argument.
