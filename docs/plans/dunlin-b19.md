# B19 • Evan, a textured portrait

![Clay, colour and groom](../../assets/source/dunlin-b19/review.jpg)

[Studio render](../../assets/source/dunlin-b19/hero.png) ·
[Editable Blender file](../../assets/source/dunlin-b19/Evan.blend) ·
[Portable GLB](../../assets/built/dunlin-b19/Evan.glb) ·
[Genos mesh](../../assets/built/dunlin-b19/Evan.gmesh) ·
[Credits](../../assets/source/dunlin-b19/CREDITS.md)

I chose a fictional man in his thirties with brown hair, a trimmed
beard and hazel eyes. No individual or population supplied a likeness
target. I used [B16](dunlin-b16.md) for the ear fit and separate globes,
widened the jaw, softened the brow and adjusted the nose and resting
lips. This is a static head and neck. The study did not transfer the
B16 rig, test animation or retain the B18 polygon budget.

## Visual review

1. **Eyes and mouth, high.** The iris and upper lashes help the gaze.
   The inner corners still look cut out and the lower lids need
   thickness. The upper lip almost disappears behind the moustache.
   Judge the next changes in clay first. Give the lip a clearer roll
   and inspect the seam under the nose with the beard hidden.
2. **Hair, high.** [Reducing the lock width and gloss](../../assets/source/dunlin-b19/refine.jpg)
   removed a bright band at the temple. The direction remains too uniform
   at the hairline and the nape tapers to a point. In the
   [Genos captures](../../assets/source/dunlin-b19/native.jpg), the upper
   rear silhouette breaks into separate strips. Vary root direction at
   the hairline and add a shorter overlapping layer across the crown.
3. **Skin, medium.** The [surface inspection](../../assets/source/dunlin-b19/surface.jpg)
   shows subtle grain, redder cheek and nose regions and a darker orbital
   area. The procedural mottling cannot supply the anatomical folds or
   asymmetry of a scanned face. Hiding hair geometry leaves a painted
   hair base. The clay views remove both.

## What each file contains

The Blender scene has 204,336 quads. Its eight meshes separate the head,
three primary hair groups, three fine layers and upper lashes. The
3,072-square base colour, tangent normal and roughness maps are packed.
A cylindrical guide placed the features. I transferred the maps to
packed charts and gave the strips a colour ramp from root to tip.
The normal texture supplies fine grain only. The uncompressed GLB
reimported with eight meshes and 408,672 triangles. Both materials
reference colour, normal and roughness. Blender skin scattering and
studio lighting do not transfer to this GLB.

The native mesh uses the colour atlas, the subdivided head including
eyeballs and 10,170 primary strips. It has 125,660 triangles. The fine
layers, lashes and Blender shader settings are absent. I opened the
saved document in the Genos GPU viewer on lavapipe and inspected five
views after texture streaming settled. This verifies appearance on that
path. It provides no frame-rate estimate.

## Repeat the checks

Run `tools/mesh/test-portrait.sh` from the engine root with Blender,
jq, LFS assets and the release mesh_do example. The test converts the
saved native file back to JSON, checks the maps in the saved Blender
file and compares the shared coordinates, quads and UVs.

The generic closed-mesh check remains red for exactly 10,170 open
loops. The portrait test proves that each comes from an individual
three-quad strip. The 32,320 head and eye quads share all edges in
opposite directions and have zero nonadjacent intersections. The
test allows hair to overlap skin and other hair. It does not measure
root contact or detect individual floating strands.

## Session retro

- First pass, 20,310 zero-area UV faces. Giving the ribbons constant
  UV width fixed missing area but left p95 stretch at 31.10. Matching
  width and centreline length brought it to 1.53 with zero degenerate,
  mirrored or out-of-range UV faces.
- A single invocation now runs the native check, conversion and Blender
  comparison. The check distinguishes holes in skin from open ribbons.
- The studio view disguised the sparse crown. Keep a rear native view
  in every groom review and record exactly which layers reached it.
