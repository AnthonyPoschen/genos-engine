# Dunlin B3 eye and nose study

[Editable files](../../assets/source/dunlin-b3/CREDITS.md) and
[matched clay comparison](../../assets/source/dunlin-b3/comparison.jpg).

## Visual study before the build

I scanned adjacent reduced grayscale frames across three Andrew Joseph
Keith demonstrations. I inspected overview sheets and ten 12-frame
sequences at consecutive source frames. That is 120 frames in close
study from 46,246 scanned. The start times are in seconds.

| Lesson | Frames scanned | Close study | Decision |
|---|---:|---|---|
| [Large Eye Sculpture in Clay](https://www.youtube.com/watch?v=Rki5ZNYMZjI&t=675s) | 21,884 | 216, 405, 675 | The upper fold sits above a distinct raised margin. Build two curves and inspect the lower rim from an angle. |
| [The Nose in 10 Minutes](https://www.youtube.com/watch?v=EsZs2mY3mJM&t=378s) | 15,539 | 243, 378, 567 | Establish the long bridge and lateral masses together. The hands and cutaway obscure some steps. |
| [Sculpting the Nose, excerpt](https://www.youtube.com/watch?v=46k0aT_IBoY&t=192s) | 8,823 | 112, 144, 192, 240 | Rotate to inspect the underside. Keep a rolled wing and a central column around the openings. |

## What changed

I replaced four patches of the B2 grid. The eyelids turn around separate
12.15 mm radius globes with a shallow corneal dome. Each margin continues
into a closed socket. The nasal openings have rolled rims and blind
recesses. The dimensions are modelling choices for this character.
The mouth, ear and rig were outside this pass.

![Native sections](../../assets/source/dunlin-b3/sections.jpg)

The [gaze sheet](../../assets/source/dunlin-b3/gaze.jpg) adds a diagnostic
iris on each globe in Blender. The matched comparison uses plain clay
at 0, 40 and 90 degrees with a 296 mm orthographic field. The middle
reference is generated from the original pair. No independent oblique
or rear photograph was available. The separate soldier comparison stays
in genos-debug/dunlin-b3/revisions.jpg.

## Findings

| Fixed check | B2 | B3 |
|---|---:|---:|
| Globe hits at six exposed positions | 0 | 6 |
| Skin hits above and below eyes | 4 | 4 |
| Left and right recess from the rim, mm | −1.53 each | 6.88 each |
| Front mean absolute error, mm | 1.50 | 1.50 |
| Profile mean absolute error, mm | 0.81 | 0.79 |
| Nasal wing depth error, mm | +3.57 | +3.66 |
| Nasal wing lateral error, mm | +1.62 | +1.24 |
| Estimated outer socket depth error, mm | +5.16 | +6.72 |

The openings improved. The [outlines](../../assets/source/dunlin-b3/registration.jpg)
are effectively unchanged. The outer socket still projects too far
forward. The eye corners look narrow and the lower lid crease is too
straight. The nostrils read clearly from below but the wing blends
abruptly into the cheek. See the [close views](../../assets/source/dunlin-b3/details.jpg).

The native head has 55,060 quads and three closed components. Native
checks found zero slivers, folds, open edges or inconsistent winding.
A Blender BVH test excluding pairs with shared vertices found zero
intersections before and after one subdivision. At 92 vertices per
margin the nearest globe distance was 0.19–0.23 mm in the cage and
0.33–0.42 mm after subdivision. The clearance is real. This static
study does not demonstrate a sealed blink or moving eye contact.

[Engine inspection](../../assets/source/dunlin-b3/engine.jpg) shows front,
oblique, profile, rear, low, flat, curvature, wire, nose and eye detail,
then live Genos and the Blender iris guide. The native wire shows
continuous loops around the openings. A visible ridge remains below
the outer corner. The clay still falls short of the portrait.

## Recheck

```sh
set -e
cargo build --release -p genos-meshkernel --example mesh_do
cargo build -p genos-tools --bin portrait-depth
m=target/release/examples/mesh_do
src=assets/source/dunlin-b3
out=genos-debug/dunlin-b3
mkdir -p "$out"
tools/mesh/test-aperture.sh
for n in b2 b3; do
  head=assets/built/dunlin-$n/head.json
  status=0
  tools/mesh/aperture.sh "$head" "$src/samples.json" >"$out/$n.check" || status=$?
  if [ "$n" = b2 ]; then test "$status" = 1; else test "$status" = 0; fi
  target/debug/portrait-depth "$head" assets/source/dunlin-b1/registration.json \
    --mesh-do "$m" --json > "$out/$n.depth"
  tools/mesh/profile-error.sh "$head" assets/source/dunlin-b1/front.json --view front --part face
  tools/mesh/profile-error.sh "$head" assets/source/humanoid-h1/profile.json --part face
done
tools/mesh/compare-portrait.sh "$out/b2.depth" "$out/b3.depth" --after-part 'eye centre=eye_l'
"$m" "$head" '{"command":"check","triangle_budget":150000}' --no-save --full
"$m" "$head" '{"command":"junk_report","all":true,"top":2,"sliver_deg":10,"fold_deg":160}' --no-save --full
```

## Session retro

- The first pass had 107 slivers. Redistributing corner samples,
  smoothing the transitions and correcting local triangle angles
  reduced that to zero with the same one-call check.
- An intermediate nose passed that check with two intersecting pairs.
  Test both surfaces. Subdivision alone concealed those intersections.
- The old eye depth check accepted skin. One batch now tests 14 rays
  per head. B2 passed six and B3 passed all 14. The sample at X = 15.8
  mm missed the rim. A 1 mm section scan located the peak at X = 14 mm.
  The 5–13 mm acceptance interval is specific to this study.
- One extra build tightened the maximum smoothed lid clearance from
  0.73 to 0.42 mm. Inspect both sampled clearance and the iris guide.
