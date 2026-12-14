# debug/character

`genos-character-gate` is the slot-combination gate of a dressed character ([character fit](../../docs/systems/character-fit.md)). It is headless. It does not open a window.

It enumerates the slot-option combinations that you give (`--slot top=none,tshirt,shirt,blouse --slot vest=vest,none` gives eight). `--follow vest:pouch_l,pouch_r` takes those slots off too in each combination where the vest wears `none`, so pouches do not float where the vest was. For each combination it makes a copy of the document that wears them, and runs:

1. `layer_check` at rest and in the posed set of `--poses` (`rest`, `clips`: every clip key of the document's and the worn options' clip sets, or `all`: the stress poses too), as the MCP command does.
2. `contact` of each `--contact` gear on the parts under it, at the worn rest. An under part that the combination does not wear is left out. The gear fails when a vertex is inside the layer under it, when the 95th-percentile gap is over `--gap-max`, or when no layer is under it within `--contact-reach`. `--except` names parts that are not judged (rigid pouches).
3. Tears on the drawn garment faces (slots of order above 0): an edge stretched past 0.5 to 1.6 times its rest length, or a face turned over against the rotation of the surface round it. Patches of 2 cm² or 3 elements fail. Hidden faces left exposed: a face a worn option hides that a ray along its normal does not find under that option's parts within 5 cm. Both run in every pose (`wear_checks.rs`, ported from `tools/character/soldier_s3b/surface_check.py`).
4. The pocket check: the `--pocket` socket (default `shoulder_pocket_r`) lies on the outermost drawn surface. It fails when it is more than 1 mm inside a drawn face, more than `--pocket-max` over it, or under another drawn face within 5 cm. A surface socket is checked in every pose; a bone socket at rest.

It prints one table, one line per combination, and writes `summary.json` under `./genos-debug/character-gate/`. `--out <dir>` changes that directory. `--gate` exits 1 when a combination fails.

```
cargo build --release -p genos-character-debug
systemd-run --user --wait -q -P -p MemoryMax=8G --working-directory="$PWD" -- \
  target/release/genos-character-gate --doc assets/source/soldier/soldier.gmesh \
  --slot top=none,tshirt,shirt,blouse --slot vest=vest,none \
  --contact vest:tshirt,shirt,blouse,body --except pouch_l,pouch_r --gate
```

`cargo run -p genos-character-debug -- --help` lists every argument. The test (`tests/gate.rs`) runs the gate on a small kit: a body, a thick shell top and a vest with a rigid pouch, with and without the vest's fit shape for top = none.

## Local character review

Use [kestrel-review.json](kestrel-review.json) with a checkout containing the Kestrel study. The file is a batch of [native inspection commands](../../docs/systems/mesh-kernel.md#local-inspection-of-character-meshes). From the repository root, use the shared job wrapper in AGENTS.md where available.

```sh
cargo build -p genos-meshkernel --example mesh_do
target/debug/examples/mesh_do assets/characters/kestrel/kestrel.gmesh \
    debug/character/kestrel-review.json --no-save --full
```

The same array goes in `command` on `mesh_doc_command` for an open native mesh. The process reports measurements even on bad art. Inspect each reply, including `skin_check.ok`. A zero process exit means the queries ran.

1. Compare the two upper shafts with their shins, soles with feet and trouser cuffs with shins. The next two boxes cover the bending region. Read their edge ratios and render the worst times with both layers present.
2. Compare the horizontal eye trace with the three vertical traces across the iris and the opposite eye. Confirm the feature in clay and curvature. Check local texture allocation on the face and boot separately.
3. Check each hand for connected skin. Count any independent detail shells separately before deciding which joins are missing.

For another mesh choose its part names, bones, clip, rest bounds, eye landmarks and square source map size. Keep the anatomical location and sample spacing fixed across revisions. See the [measured example and its limitations](review.md).
