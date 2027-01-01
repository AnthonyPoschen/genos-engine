# Building an ear from a paired portrait

Use the same head scale and light for each revision. Register the eye and
jaw first. In profile mark the top, rear rim, front root and lobe. In front
view record projection from the temple and how the lower edge meets the
jaw. A photograph from only one angle leaves the stand-off uncertain.

## Shape the attachment and cartilage

1. Cut a patch at the root. Keep the approach from the cheek level and
   leave space behind the rim. Give the back its own return into the skull.
2. Draw an uneven outer contour. Carry the helix around the top and rear.
   Roll its edge back into the groove. Fade its lower end into the fleshy
   lobe. Vary the roll width along its path.
3. Draw the antihelix as a ridge that branches above the bowl. Leave a
   depression between the branches and a separate groove between the ridge
   and the rim. Concentric insets gave H1 a uniform nested oval.
4. Shape the bowl and a short recess facing the front flap. Put the tragus
   in front of the recess. Set the antitragus lower and behind it. Cut the
   notch between them by moving the surface back. Preserve the lower lobe.
5. Inspect the floor after smoothing. A planar cap produced a visible disc
   in H2. Relax the floor with the surrounding ridges pinned. Check for
   intersections between the return and the cheek after every depth edit.

## Verify the result

Compare the cheek width at ear height before and after blending the
root. A broad outward bulge can hide the seam from the front. Dunlin B2
had 1.89 mm mean front error after blending. Reducing the outward lift
and retaining local smoothing brought that to 1.50 mm. Look behind the
rim as well. Preserve a distinct return and the shadow below the lobe.
Check folds and non-adjacent intersections after moving the root inward.

Measure the lateral depths of the two branches, the fossa between them,
the tragus, notch and bowl. Check that both branches stand above their
local depression and that the notch falls behind the adjacent flaps.
Inspect where each ray lands. Transfer the method to other characters
with fresh landmark positions. The [H2 study](../../docs/plans/humanoid-h2-a1.md)
gives one example. Its depths are design measurements for one subject.

Review an uncovered profile, front, oblique, back and low side view, then
a wireframe and curvature view. Check the shadow under the lobe in soft
light and grazing light. A continuous mesh can still look pasted on.
Repeat in jaw-open and smile poses to check the attachment.

## Shape the return before the detail

Register the top, lobe tip, front root and backmost point against the eye
line in profile. Check projection from the front. In a rear view, draw a
second, smaller footprint for the attachment. Bridge from skull to footprint
to the underside of the rim. Roll the rim inward, easing it out at the
front root and lobe. Check below for a thin edge or a crease that crosses
the cheek. Fill out the lobe before adding the notch.

In the bowl, split a single variable-width stem into two branches around
the triangular fossa. Follow the helix root into the bowl separately.
Light from high in front, then low behind. Look for separate shadows under
the rolled rim and the inner shelf. A groove painted around a uniform
ridge cannot create that change of silhouette.

For compatible unrigged quad heads, use the
[paired ear builder](../../docs/systems/mesh-kernel.md#rebuild-both-ears-on-a-portrait).
Check the cage and one subdivision level for intersections before binding.
Report the default 100° fold count alongside any study threshold. B8
passed at 160° while eight turns on the roll exceeded 100°.
Run ear-relief.sh with `--part ear_mass` on both sides to verify ray coverage.
An unfiltered ray near the rim can return the skull. Recheck the full
portrait and exercise jaw, cheek and combined motion. A sealed-mouth load
only proves local attachment behaviour. See [B8](../../docs/plans/dunlin-b8.md).

## Check transfer to another sitter

Measure the lower edge from the lowest point of each lobe. In B8 the
outer span in a 1 mm band centred 1 mm up was only 5.1 mm despite passing
all relief checks. B9 reached 7.8 mm by separating the surfaces and
tapering the cheek blend. Watch for the skull entering the band. Treat
these figures as subject-specific. Use the [local ear controls](../../docs/systems/mesh-kernel.md#fit-the-roll-and-lobe-independently)
to vary rim width along its arc. Soften the branch junction in isolation
and verify that grazing light still separates the fork.

Register a second sitter once. Measure the unchanged first design and
the second fit at identical rays. Compare front and rear views even when
the mean error falls. The [B9 comparison](../../docs/plans/dunlin-b9.md)
misses the posterior return and parts of the inner shelf in the depth
score. Keep scalp adaptation, asymmetry and a mirrored test distinct.

## Fit a scan from several angles

Register the ear once using the rim apex, lobe and front root. Sample
position and outward normal from the side, front, rear and above. Reserve
oblique and underside views for comparison. Keep the same transform for
the baseline and candidate. Compare both capped distance and misses.
[The B10 study](../../docs/plans/dunlin-b10.md) gives sample files and
commands for the [multi-view fitter](../../docs/systems/mesh-kernel.md#fit-registered-ear-surfaces).

Let nearby surfaces share displacement in physical space. Smoothing along
edges alone let the two sides of a thin fold cross. Protect the outline
when the donor is another person. Check the fork, tragus and lobe again
after fitting. Light the rear directly and then turn the light away.
A dark band can hide both a flat bridge and an excessively wide gap.
Check the surrounding skull because the posterior correction moves it.
