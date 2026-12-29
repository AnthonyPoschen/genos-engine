# B20 • William Tilghman Jr.

The nose and chin now sit much closer to the [1919 photographs](../../assets/source/dunlin-b20/CREDITS.md).
The eyes and expression still give the face a different character.
This is a static portrait study. It retains [B19](dunlin-b19.md) connectivity.

[Blender comparison](../../assets/source/dunlin-b20/match.jpg) ·
[Genos comparison](../../assets/source/dunlin-b20/native.jpg) ·
[Overlays](../../assets/source/dunlin-b20/overlay.jpg) ·
[Studio portrait](../../assets/source/dunlin-b20/hero.png)

## Frame study

I inspected six successive frames in each of ten selected passages.
The samples cover 60 frames across five videos. They cover short moments
within each lesson.

- [Alex Lashko at 395 s](https://www.youtube.com/watch?v=EV0TZqbSO5o&t=395s)
  shows sparse guides. [At 762 s](https://www.youtube.com/watch?v=EV0TZqbSO5o&t=762s)
  the dense side cut makes the taper legible. I split the direction
  around a high part and shortened the sideburns and nape independently.
  [Adeline3d at 703 s](https://www.youtube.com/watch?v=gYHI1ZVvaoA&t=703s)
  shows the side fringe in groups. I kept fine strands separate to
  judge coverage with the primary strips alone.
- PixelicaCG shows the [globe wireframe](https://www.youtube.com/watch?v=9tU9da6r3pk&t=219s),
  [inner corner reference](https://www.youtube.com/watch?v=9tU9da6r3pk&t=685s)
  and [lower lid selection](https://www.youtube.com/watch?v=9tU9da6r3pk&t=960s).
  I retained the globes, revised iris colour and reviewed the exposed
  whites and lid contact from below. The lid opening still needs work.
- PixelicaCG's [lip close-up and full head](https://www.youtube.com/watch?v=mWM1DxXFjvs&t=496s)
  and [normal pass](https://www.youtube.com/watch?v=mWM1DxXFjvs&t=635s)
  prompted separate [surface checks](../../assets/source/dunlin-b20/surface.jpg).
  The 260 s sample showed a file browser. [Kenny Praise at 668 s](https://www.youtube.com/watch?v=mkj1o0IvZtw&t=668s)
  showed a stylised skin result. I used the photographs for the target values.

## What changed

I aligned the photos at the eyes assuming 63 mm between pupils, reshaped
the nose, philtrum, lips, jaw and ears and relaxed the lateral jaw into
the neck. The skin combines procedural colour and pore variation with
masked mid-frequency detail from the frontal photo. The eye and mouth
regions have separate controls. The three 3072² maps cover base colour,
roughness and tangent normals. Colour is speculative.

| Mean absolute contour error in assumed mm | B19 | B20 |
|---|---:|---:|
| Profile, 152 heights | 9.41 | 0.85 |
| Front half-width, six heights | 7.84 | 0.69 |
| Lip region of profile | 3.00 | 1.90 |

These are residuals on the fitting data. Scale, perspective and pose
remain uncertain. The camera pair in Blender is orthographic. Genos uses
the same perspective camera settings for both assets. The photos supply
no rear view. Hair is excluded from the numerical comparison.

## Visual review in priority order

1. **High, eyes.** The whites look too bright and the gaze too open,
   especially in the [30 cm Genos views](../../assets/source/dunlin-b20/closeup.jpg).
   Fit upper lid overlap to the photo and test a blink before changing iris size.
2. **High, mouth.** The [first texture pass](../../assets/source/dunlin-b20/studio.jpg)
   exposed black blocks at the corners. Moving the mask with the lips removed
   them. The mouth still curves down too far and a pale seam appears in Genos.
   Check inner lip closure and normals before adding more shadow.
3. **Medium, groom.** The part is visible, but the front edge looks cut
   into teeth. The [rear and low views](../../assets/source/dunlin-b20/views.jpg)
   show thin crown coverage in Genos. Vary root spacing and check the primary
   layer alone. The low cameras differ in pitch.
4. **Medium, planes.** The [jaw and neck](../../assets/source/dunlin-b20/structure.jpg)
   blend more smoothly after relaxation. The cheek is hollow, the ear
   still looks angular and the upper forehead is too prominent in profile.
   A third reference angle would help constrain depth.

## Verification and retro

Run `tools/mesh/test-portrait.sh` and `tools/mesh/test-portrait.sh --b20`
with the [mesh prerequisites](../systems/mesh-kernel.md). Both passed.
The paired option replaces two manual native round trips with one command.
It rejects B19 against the B20 contour limits and reproduces the fitted
head to within 0.00007 mm per coordinate. That measures repeatability.
The grooming checklist now requires a bare mouth colour check because
the silhouette gate missed both black patches.

The native mesh has 104,286 vertices and 59,305 quads. The 32,320 head
and eye quads have closed directed edges and no detected nonadjacent
self-intersections. The only mesh check warning is 8,995 open loops,
one per independent strip (8,700 scalp and 295 brow). UV stretch p95
is 1.49 with zero mirrored or degenerate faces. The GLB reimported as six
meshes, 316,842 triangles and three images.

The GPU viewer showed colour mip 0. It uses the colour atlas and primary
strips. Blender includes fine hair, lashes, normal and roughness maps.
Full material parity, environment specular response, deformation and
animation remain unverified.
