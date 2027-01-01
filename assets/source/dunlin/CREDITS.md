# Dunlin source

Genos Engine project, 2026. An original fictional adult U.S. Army soldier
in Iraq in 2003. Project code, meshes, maps and review images use the
[project licence](../../../LICENSE). No game assets or earlier soldier
geometry went into the build.

## References

OpenAI ImageGen generated both original sheets for this project in 2026.
The subject is fictional. The source files are unmodified.

| File | Use | SHA-256 |
|---|---|---|
| [uniform.png](uniform.png) | Front, right-facing profile and rear proportions. Only the masks enter the native document. | `52b383fdec5e21d43bf883863986522b1a640753e18d85e5aaf60e0f11466632` |
| [portrait.png](portrait.png) | Face shape and projected skin colour. The frontal eye centres are about 210 pixels apart. | `cffb3a2942eedc39b57d49371ea2b12197c0899b51d429712a3ace4871308556` |

Keep the 1536 × 1024 portrait intact in Git LFS. The [head workflow](../../../skills/humanoid/HEAD.md#a-head-built-from-cross-sections)
uses both views and `finishes.rs` samples the original pixel coordinates.
If a checkout contains only the pointer, run the following from the
repository root to restore the image from the local LFS cache and verify it.

```sh
git lfs checkout assets/source/dunlin/portrait.png
sha256sum assets/source/dunlin/portrait.png
```

On a fresh clone with an empty cache, once the LFS object is available
on the remote, use `git lfs pull --include="assets/source/dunlin/portrait.png" --exclude=""`
and compare the checksum with the table above.

The [U.S. Air Force photograph of Baghdad in April 2003](https://commons.wikimedia.org/wiki/File:U.S._Army_soldiers_in_Baghdad,_Iraq,_in_April_2003.jpg)
informed the period and uniform colours. No photo pixels are included.
Arma 3 informed the desired level of detail. [Bohemia's setting](https://arma3.com/tanoa)
places the game in 2035. This is an interpretation of the period, with no
claim to reproduce one unit's issue list.

The [AS Colour T-shirt photographs](https://ascolour.com/staple-stone-wash-tee-5040/)
provided front, side and back views of the shoulder slope, collar and
sleeve join. They informed the shape only. The portrait above remains
the source for the character's features and skin.

## Rebuild from the repository root

Use the LFS originals and build both Rust tools.

```sh
cargo build --release -p genos-meshkernel --example mesh_do
cargo build --release -p genos-tools --bin dunlin
target/release/dunlin --clay
target/release/dunlin
```

Review `genos-debug/dunlin/dunlin.gmesh` with [the saved character checks](../../../docs/plans/dunlin-review.md#repeat-the-checks).
To replace the installed files run the builder with
`--out assets/characters/dunlin` from the repository root. It reads the
native key from the manifest. Run `genos-assets sync` and
`genos-assets check assets/characters/dunlin/dunlin.manifest` afterwards.
A rebuild replaces manual mesh edits in the target directory.

After installing, run the following tests. The motion tests open the
installed native file and sample its vertices with Genos. Tests that
build their own clay mesh also need the LFS originals.

```sh
cargo test --release -p genos-tools --bin dunlin -- --include-ignored
```

## Edit the source

The [patterns](patterns/assembly.json) list the pieces in construction order.
Lengths are in millimetres. A piece can be a loft, pad, pipe, fitted panel,
series of cross sections or triangle cage. The head, hands and tailored
garments use measured control points in place of their original shaping
formulas. Keep point order when editing a cage. The hand and glove loop
indices locate finger joints and blend weights along their shared edges.

- Adjust several pieces together in [controls.json](patterns/controls.json).
  Each control scales points about its center and adds an offset. A positive
  radius fades that effect along the axis. A zero radius leaves the effect
  constant there. Controls run in name order.
- Fit the chest before editing the vest. When Top is off, the builder
  computes shoulder pad offsets from the difference between the blouse
  and T-shirt surfaces. Edit slot choices, mounts and hides in
  [wardrobe.json](patterns/wardrobe.json).
- The [Rust builder](../../../scripts/rust-tools/src/bin/dunlin) joins rings,
  fits panels and converts the native document to metres. Edit the standing
  pose in [skeleton.json](patterns/skeleton.json), weight fields in
  `rig.rs` and the four procedural loops in `motion.rs`. The motion uses
  the character's own dimensions without motion capture or external rigs.
- Edit projection and fabric patterns in `finishes.rs`. The baker computes
  occlusion per layer and packs all choices onto one atlas. Chart boundaries
  and grain differ slightly from the historical bake. The GLB includes the
  default outfit, skeleton and motion. See the [system record](../../../docs/systems/mesh-kernel.md#rebuild-dunlin)
  for arguments and the [review](../../../docs/plans/dunlin-review.md) for
  the captures in `review/`.
