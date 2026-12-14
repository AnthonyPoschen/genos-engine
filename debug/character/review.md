# What the Kestrel comparison caught

Keep the portrait colour workflow and the modeled boot details. Build connected hands, independent eyeballs and lids, and a flexible ankle on the untextured model first. Test them again on the dressed export. These decisions are independent of whether the source was made with Three.js or the native mesh tools.

## What was compared

Both characters were drawn in the Genos editor with matching cameras per view. The colour and normal maps were at the requested mip 0. The reference for this review was the existing dressed cage. Its eyewear obscured its eyes, so the eye comparison uses isolated geometry. The clay views use the same extent per feature and each eye's own centre. The two meshes have different art, clothes and motion. This comparison cannot rank renderers or authors.

The [review batch](README.md#local-character-review) targets the December 2026 Kestrel mesh (SHA-256 prefix `dfe12818288b`). The other mesh was `assets/source/soldier/dressed_cage.gmesh` (`c4600b13cee6`). Preserve the framing, poses and bounds when retesting the same mesh. These measurements describe this pair.

## Where the detail came from

- **Skin.** The matched front and profile portrait gives Kestrel brows, skin variation, stubble and lip colour. The bake allocates more UV area to the face. Across one iris the median was 3.36 texels/mm, against 0.41 on a boot toe, both on the same 2048-pixel source map. Preserve that local budget and compare the colour, normals and lit result during a turn. Check for shading baked into the colour where folds open or the light changes.
- **Eye.** Kestrel's fixed iris spans a continuous face surface. Clay exposes a ridged opening and a stair-step on the upper lid. At 0.5 mm intervals the peak turn was 1.35° across the eye. Three vertical traces 3 mm apart turned 16.02°, 14.99° and 14.64° at the same height (y = 1.6665 m). The opposite vertical trace reached 15.12°. The other soldier has an independent globe and lid margin. Its faceted globe alone reached 18.22° at the centre on both axes and 17.76° on the neighbouring verticals. Its clay view still reads as a round eye. A single limit on raw triangle angles would penalize both. Check the location, direction and shaded crop before changing the mesh.
- **Hand.** Each Kestrel hand has 3,724 faces in 26 disconnected pieces, with 56 folded edges flagged. The pieces are a palm, five pads, three shells per finger and five nails. Their joins show as abrupt rings and raised patches. Each hand on the existing soldier has 1,284 faces, one connected surface and zero flagged folds. Its webbing is more continuous. Check the palm and each curled finger before shading. A separate nail can be intentional. A separate finger root on bare skin needs a join.
- **Boot.** The laces, eyelets, layered sole and tread remain visible in clay. These shapes carry the difference even at the lower local texture density. Keep them and make their attachment part of the ankle test.

## A planted sole missed the boot fault

The batch samples `walk_f` every 0.01 s including both endpoints. Each upper boot selection contains 278 vertices at or above 190 mm. A rigid foot binding preserved edge lengths while taking the boot rim away from the shin. The trouser cuff stayed with the shin.

| Measurement | Installed Kestrel | Rejected trial |
|---|---|---|
| Left and right shaft peak distance from rigid shin attachment | 80.78 mm at 0.49 s and 0.99 s | 0 mm |
| Sole distance from foot, cuff distance from shin | Both 0 mm per side | Both 0 mm per side |
| Left bend region, shortest and longest edge ratios | 1.00 to 1.00 | 0.19 at 0.55 s to 1.56 at 0.49 s |
| Right bend region, shortest and longest edge ratios | 1.00 to 1.00 | 0.20 at 0.05 s to 1.56 at 0.99 s |

The distance measures departure from the intended attachment. It does not measure penetration depth. View the shaft and trousers together from the side and rear at those times. The separate trouser and sole controls isolate the problem at the upper boot. Ground contact needs its own test.

On a scratch copy the shin influence followed a smoothstep from 66 to 172 mm in rest height, rounded to 0.02 increments. The foot took the rest. The rim lined up but the rear panel folded and a dark patch appeared. Reject that result. In a future art pass, give the ankle bend enough loops and transfer local shell weights to each overlay. Check both edge extrema, clearance and contact in motion before rebaking. Neither installed character was edited in this review.
