# Head template (base_head v2): measurements

The gates are `face_measure::NORMS` in `crates/meshkernel/src/face_measure.rs`. Run them with `cargo run -p genos-meshkernel --example face_measure -- --template --photos assets/source/head/profile_side.csv assets/source/head/outline_front.csv`. On a body, give the head's placement: `face_measure BODY --offset 0 1.535 0.0599`.

All sizes are in mm, angles in degrees, for an adult man of 1.78 m.

## Sources

- **ANSUR II** (2012 U.S. Army Anthropometric Survey, public release data, men): https://www.openlab.psu.edu/ansur2/ (file `ANSUR_II_MALE_Public.csv`). The values below are the means of the 913 men from 1.76 to 1.80 m tall (all 4,082 men in brackets). The ranges are about the mean plus or minus 1 to 1.5 standard deviations.
- **Farkas norms** (North American White men, from L. G. Farkas, *Anthropometry of the Head and Face*, 1994, and Farkas, Katic and Forrest, *J Craniofac Surg* 16:615-646, 2005), as tabled in H. Jagadish Chandra et al., "Standards of Facial Esthetics: An Anthropometric Study", *J Maxillofac Oral Surg* 11(4):384-389, 2012 (https://pmc.ncbi.nlm.nih.gov/articles/PMC3485457/).
- **Soft-tissue profile norms:** Ricketts E-line (upper lip 4 +-2 mm, lower lip 2 +-2 mm behind the line from the nose tip to the chin); Legan and Burstone 1980 (mentolabial sulcus 4 +-2 mm); Powell and Humphreys, *Proportions of the Aesthetic Face*, 1984 (nasofrontal angle 115 to 130); Jelks and Jelks 1993 (the "positive vector": the malar soft tissue is not behind the cornea); Hertel exophthalmometry (the cornea 16 +-2 mm in front of the lateral orbital rim). These were not read again for this work; their ranges are the common textbook values, and the gates are widened to include the primary photograph.
- **The primary photographs** (`CREDITS.md`): proportions and depths read from the side photograph after scaling its sellion-to-gnathion length to the ANSUR II menton-sellion length (about 4.35 px per mm).

## Sizes and proportions

| Measure | Target | Gate | Source |
|---|---|---|---|
| Face height n-gn | 121 to 123 | 114 to 130 | Farkas 121.3 +-6.8; ANSUR II menton-sellion 123.1 (122.6) |
| Upper face n-sto | 74 | 69 to 80 | Farkas 74.0 +-4.2 |
| Nose length n-sn | 53 | 48 to 58 | Farkas 53.0 +-3.5 |
| Upper lip sn-sto | 22 | 18.5 to 25 | Farkas 21.8 +-2.0 |
| Chin sto-gn | 50 | 44 to 57 | Farkas sn-gn 71.9 less sn-sto |
| Vertex to tragion | 132 | 125 to 139 | ANSUR II tragion-top of head 131.9 (131.1) +-6.2 |
| Head length | 200 | 192 to 208 | ANSUR II 200.4 (199.5) +-7.0 |
| Head breadth (above the ears) | 154.5 | 148 to 161 | ANSUR II 154.5 (154.3) +-5.5 |
| Bizygomatic breadth | 143 | 136 to 150 | ANSUR II 142.9 (142.6) +-6.2 |
| Interpupillary breadth | 64 | 60 to 68.5 | ANSUR II 64.3 (64.0) +-3.4 |
| Intercanthal en-en | 33 | 29 to 37 | Farkas 32.9 +-2.7 |
| Biocular ex-ex | 89 | 84 to 95 | Farkas 89.4 +-3.6 |
| Palpebral fissure height | 10 | 8 to 12.5 | Farkas (about 10); photo |
| Nose width al-al | 35 | 31 to 39 | Farkas 34.7 +-2.6 |
| Mouth width ch-ch | 53 | 48 to 59 | Farkas 53.3 +-3.3 |
| Upper vermilion ls-sto | 9 | 6 to 11.5 | Farkas 8.9 +-1.5 |
| Lower vermilion sto-li | 10 | 7 to 13.5 | Farkas 10.4 +-1.9 |
| Ear length | 64 | 58 to 70 | ANSUR II 64.4 (64.2) +-4.5 |
| Ear breadth | 36 | 31 to 41 | ANSUR II 36.2 (36.1) +-3.0 |
| Ear protrusion | 23 | 17 to 29 | ANSUR II 23.3 (23.2) +-3.0 |
| Eyeball radius | 12 | 11.3 to 12.7 | adult globe about 24 mm across |

## Depths and angles

| Measure | Gate | Source |
|---|---|---|
| Glabella ahead of the cornea | 13 to 24 | photo 18 to 20 |
| Sellion ahead of the cornea | 8 to 18 | photo 13 to 14 |
| Brow (over the pupil) ahead of the cornea | 5 to 15 | photo; the eye sits under the brow |
| Cheek vector (malar ahead of the cornea) | -3 to 8 | Jelks positive vector |
| Nasal tip protrusion sn-prn | 16 to 24 | Farkas about 20; photo 17 |
| Nasofrontal angle | 115 to 145 | Powell and Humphreys 115 to 130; photo 141 |
| Nasolabial angle | 88 to 120 | Farkas 98.9 +-8; photo about 115 |
| Upper lip behind the E-line | 1 to 8 | Ricketts 4 +-2; photo 6.6 |
| Lower lip behind the E-line | -1 to 6 | Ricketts 2 +-2 |
| Mentolabial sulcus depth | 2 to 8 | Legan and Burstone 4 +-2; photo 4.6 |
| Philtrum groove depth | 0.4 to 3 | a groove between two columns |
| Temple hollow | 0.8 to 6 | Asaro temple plane |
| Alar-facial groove (2.5 mm second difference) | 1.3 to 5 | the old nose with no ala gave 0.93 |
| Nostril normal facing down | 0.55 to 1 | the nostrils open down |
| Upper lid sulcus | 0.8 to 5 | an upper lid crease |
| Upper lid over the pupil | 3 to 6.5 | the lid covers 1 to 2 mm of the iris (radius 5.9) |
| Lower lid under the pupil | 4 to 7.5 | the lid at the bottom of the iris |

## Ear structure

| Measure | Gate | Meaning |
|---|---|---|
| Scapha ridges | 0.5 to 1 | share of the back and top directions (out from the concha floor, over the ear's own plane) that cross two ridges: the antihelix and the helix |
| Fork ridges | 1 or more | top directions that cross three ridges: the antihelix's inferior and superior crura, then the helix |
| Concha depth | 7 to 20 | the highest ridge over the concha floor |

`tools/character/head_template/ear_gate.py` scores the ear against the traced side view (`ear_lateral.csv`) and the lower lid against the eyeball:

| Check | Gate | 2026-12-09 ring ear | v2 ear |
|---|---|---|---|
| Outline IoU (same length, best breadth) | 0.90 or more | 0.87 | 0.97 |
| Outline mean distance | 1.2 mm or less | 1.61 | 0.36 |
| Incisura anterior under the tragus and crus root (the concha opens to the front) | 1.5 mm or more | -1.08 | 2.94 |
| Antitragus over the cavum | 3 mm or more | 0.81 | 12.9 |
| Cranioconchal angle (the concha's back wall off the skull, cavum section) | 65 to 115 deg | 42.2 | 93.6 |
| Scaphoconchal turn (the scapha turns back from the wall) | 35 deg or more | -4.4 | 51.9 |
| Front root groove, tragus to helix crus (the ear runs into the cheek with no ring) | 0.15 mm or less | 0.37 (first v2 ear 0.74) | 0.09 |
| Lid skin over the eyeball (no ball through the lower lid) | 0.05 mm or more | -0.77 | 0.13 |
| Lower lid margin gap over the eyeball | 0.5 mm or less | 0.43 | 0.44 |

The other checks (helix rim over the top and back, no rim on the lobe, scapha groove, antihelix and both crura, fossa, helix crus between cymba and cavum, concha depth and floor, tragus, intertragic notch) pass on both: concentric rings put a ridge everywhere, so those checks are guards, not the calibration.

## Outlines against the primary photographs

| Measure | Gate | How |
|---|---|---|
| Side outline, mean | 2 mm | the photo profile (glabella to gnathion), moved, turned and scaled so its sellion and gnathion land on the head's; mean distance to the head's midline profile |
| Front outline, mean / largest | 3 / 6 mm | the cheek and jaw half-width at six heights (fractions of pupil-to-chin), widths as fractions of the interpupillary breadth |

The side outline's largest gap is reported, not gated: 6.8 mm at the subnasale (the nose's underside meets the lip lower and further forward in the photo). The cage has one midline edge from the subnasale to the tip, so this goes to the S4 sculpt.

## Jaw, chin and neck (soldier face stage, 2026-12-11)

The gate is `tools/character/soldier_face2/jaw_gate.py DOC [--offset X Y Z]`. It reads the body skin after one subdivision, in the head template's frame. The user saw a "fat chin": the head looked soft and dull, not like a fit soldier. Every check below failed on that head (the 2026-12-11 asset) except the guards, which it already had right.

| Measure | Gate | 2026-12-11 head | After | Source |
|---|---|---|---|---|
| Submental fullness (the pad between the chin and the throat, out of the chord from gnathion to the cervical point, 25 to 90 % of the way) | 1.5 mm or less | 2.0 | 0.9 | Ellenbogen and Karlin 1980 (a straight submental line, no submental fat) |
| Submental drop (gnathion over the cervical point) | 0 to 12 mm | 19.6 | 7.7 | primary photo: 5.7 mm (25 px at 4.35 px/mm) |
| Lower border of the mandible, convex turn in 10 mm (radial section at 35 deg round a vertical axis 3 cm behind the head's origin) | 30 deg or more | 11.6 | 37.4 | Ellenbogen and Karlin 1980 (a distinct inferior mandibular border) |
| Mandibular angle, convex turn in 10 mm (radial section at 62 deg) | 20 deg or more | 4.5 (no border) | 26.2 | Ellenbogen and Karlin 1980 (the angle visible under the ear) |
| Mandibular plane (gnathion to the gonial turn, over the horizontal) | 12 to 35 deg | none (no gonial turn) | 18.6 | cephalometric FH to mandibular plane 25 +-5 deg (bone) |
| Neck breadth over bigonial breadth (the neck ring under; the jaw 3 cm over gnathion; guard) | 0.85 to 1.10 | 1.09 | 1.01 | primary photo front: 0.86; a muscular neck about as wide as the jaw |
| Cervicomental angle (guard) | 80 to 125 deg | 92.1 | 81.2 | Ellenbogen and Karlin 1980: 105 to 120 with the head level; the primary photo reads about 130 with the head bent down |
| Neck circumference square to the neck axis (tilted 15 deg), front at y -0.025 (guard) | 375 to 425 mm | 380 | 376 | ANSUR II neck circumference, men 1.76 to 1.80 m: 399.1 +-25.2 (913 men; `ANSUR_II_MALE_Public.csv`) |
| Hollow over the sternal notch between the sternocleidomastoid heads (guard) | 2 mm or more | 3.9 | 4.1 | Ellenbogen and Karlin 1980 (the anterior border of the sternocleidomastoid visible) |

- E. Ellenbogen and J. V. Karlin, "Visual criteria for success in restoring the youthful neck", *Plast Reconstr Surg* 66(6):826-837, 1980: a distinct inferior mandibular border, a subhyoid depression, a visible thyroid cartilage bulge, a visible anterior border of the sternocleidomastoid, and a cervicomental angle of 105 to 120 deg. Not read again for this work; these are the common textbook values.
- Farkas lower face width (go-go) 97.1 +-5.8 mm (North American White men, as tabled by Jagadish Chandra et al. 2012, above). The gate's bigonial box (3 cm over gnathion, z -2 to 1.5 cm) reads 119 before and 123 after: it takes the masseter and the ramus, so it is wider than the Farkas value. The broad jaw is kept on purpose.
- The neck/jaw ratio and the submental drop are read from the primary photograph (`references/side_front_tilghman_1919_nara_292119.jpg`): the side view's jaw border runs level from the chin to the throat (rows 1190 to 1215 at columns 1055 to 850), and in the front view the neck at row 1220 is 0.86 of the jaw's breadth at the angle.
- The cervicomental angle depends on the head's pitch. The soldier's neck leans forward and the photo's head is bent down, so the angle is a guard only.
