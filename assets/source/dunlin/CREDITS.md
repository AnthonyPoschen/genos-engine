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
uses both views and `finishes.py` samples the original pixel coordinates.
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

Use the LFS originals. The offline builder ran on Python 3.14.10 with
NumPy 2.5.5, SciPy 1.18.1, Pillow 13.0.0 and trimesh 4.11.5.
Genos needs none of these Python packages to display the result.

```sh
cargo build --release -p genos-meshkernel --example mesh_do
python3 assets/source/dunlin/build.py --clay
python3 assets/source/dunlin/build.py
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
python3 -m unittest discover -s assets/source/dunlin -p 'test_*.py'
```

## Edit the source

- `portrait.py` shapes the head, eyes, helmet and goggles. `uniform.py`
  shapes the garments and equipment. `extremities.py` builds the boots.
- `hands.py` constructs the palms, thumbs, fingers and exposed arms.
  The same rings locate the joints, nail beds and glove seams.
- `rig.py` binds both outfits and all the removable gear in the original
  standing pose. `motion.py` authors four loops. Both start from this
  character's dimensions. No motion capture, project rig or animation
  data feeds the build. `glb_skin.py` converts the resulting tracks and
  weights to glTF for the default outfit.
- `shoulders.py` sets the neck opening, shoulder slope and underarm
  seams shared by the T-shirt and blouse. Fit the chest before editing
  the vest. Its open armholes, front, back and shoulder pads depend on
  the blouse. The base character wears a T-shirt under removable kit.
  When Top is off, `build.py` supplies the pad offsets from the difference
  between the blouse and T-shirt surfaces at each pad vertex.
- `layers.py` builds blouse details, limbs, the patrol cap and sunglasses.
  `wardrobe.py` groups the parts and sets native defaults and hides.
  Add an alternative there and test both the equipped and empty mount.
- `forms.py` joins cross sections and fits panels to the underlying
  triangles. Dimensions are in millimetres. `build.py` converts to metres
  and passes the native document through Genos for references and saving.
- `finishes.py` shades surfaces and draws the fabric patterns.
  `atlas.py` computes occlusion separately on each layer and packs
  all options onto one atlas. `preview.py` checks that atlas, exports
  the default visible faces and verifies the GLB. See the [system record](../../../docs/systems/mesh-kernel.md#rebuild-dunlin)
  for arguments and the [review](../../../docs/plans/dunlin-review.md) for
  the captures in `review/`.
