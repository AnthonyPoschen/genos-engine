# Head template (base_head v2): references and credits

The head template is new work, built from photographs and published measurements, not from a 3D scan. Every image here is in the public domain. The measurements come from a U.S. Army survey that is approved for public release and from published papers (see `MEASUREMENTS.md`).

## Primary set

One subject, one session: a matched front and side photograph of a clean-shaven adult man with a neutral face and nothing across the features. The profile and the lower-face outline of the template are scored against it (`profile_side.csv`, `outline_front.csv`).

| File | Shows | Source | Licence | Author / credit |
|---|---|---|---|---|
| `references/side_front_tilghman_1919_nara_292119.jpg` | Adult man, about 30, side view (left half, facing right) and front view (right half), plain backdrop, 1919. | https://commons.wikimedia.org/wiki/File:Prisoner_at_Leavenworth_Federal_Penitentiary._William_Tilghman,_Jr._-_NARA_-_292119.jpg (U.S. National Archives, identifier 292119) | Public domain (U.S. federal government record, 1919) | U.S. Penitentiary, Leavenworth; National Archives and Records Administration. Original file, 3000x1932. |

## Secondary references (structure only)

The primary photograph shows the ear at about 230 px tall, in shadow: too small to trace its folds. The ear's shape comes from the side view below, scaled to the ANSUR II ear length and breadth (sizes come from the survey, not from this ear). The ear has no age-dependent detail, so a second subject does not mix ages here.

| File | Shows | Source | Licence | Author / credit |
|---|---|---|---|---|
| `references/ear_lateral_right_ccbysa.jpg` | A man's right ear seen from the side, close up, plain lighting. The ear's outline, concha rim, ridge lines and landmarks are traced from it (`ear_lateral.csv`). 1600 px copy. | https://commons.wikimedia.org/wiki/File:Human_right_ear_(cropped).jpg | CC BY-SA 4.0 | Genusfotografen (Tomas Gunnarsson) / Wikimedia Sverige |
| `references/ear_lateral_closeup_pd.jpg` | An adult's ear from the side and a little behind, close up. A second side view, to check the tracing. 1600 px copy. | https://commons.wikimedia.org/wiki/File:Closeup_of_a_human_ear.jpg | Public domain | Photographed by he:User:אנדר-ויק (Hebrew Wikipedia) |
| `references/ear_back_three_quarter_ccbysa.jpg` | A left ear from behind and to the side: the back of the helix and the concha's back wall standing off the head. | https://commons.wikimedia.org/wiki/File:Left_ear.JPG | CC BY-SA 1.0 | Shizhao (Wikimedia Commons uploader) |
| `references/ear_back_view_ccbysa.jpg` | The back of a man's head: both ears from behind (prominent ears; for how the ear stands off, not its angle). | https://commons.wikimedia.org/wiki/File:Male_with_protuberant_ears.jpg | CC BY-SA 4.0 | heptc |
| `references/anatomy_gray905_auricle_cranial.png` | The auricle's cranial (back) surface, labelled: eminentia conchae, eminentia scaphae, the helix seen from behind. Structure only. | https://commons.wikimedia.org/wiki/File:Gray905.png (Gray's *Anatomy*, 1918, figure 905) | Public domain | Henry Vandyke Carter, for Henry Gray. |
| `references/anatomy_gray904_auricle.png` | The auricle, lateral surface, labelled: helix, antihelix with its crura, fossa triangularis, scapha, concha, tragus, antitragus, lobule. Used for the ear's structure only. | https://commons.wikimedia.org/wiki/File:Gray904.png (Gray's *Anatomy of the Human Body*, 1918, figure 904) | Public domain | Henry Vandyke Carter, for Henry Gray. |

## Traced data

| File | What | How |
|---|---|---|
| `profile_side.csv` | The face profile of the primary photograph, glabella to chin, in photo pixels (row, col). | `target/release/character-fit trace-profile assets/source/head/references/side_front_tilghman_1919_nara_292119.jpg 950,560,1250,1215 200 assets/source/head/profile_side.csv` |
| `ear_lateral.csv` | The ear's side view: outline, concha rim, the crest lines of the antihelix (with its superior crus), the inferior crus and the helix crus, and Gray's fig. 904 landmarks (scapha, fossa, cymba, cavum, tragus, antitragus, intertragic notch, incisura anterior, lobe), in photo pixels. | Traced by hand on a 100 px grid over `references/ear_lateral_right_ccbysa.jpg`, checked by an overlay. `target/release/character-fit design` builds the ear from it; `target/release/ear-gate` scores the ear against it. |
| `outline_front.csv` | The cheek and jaw outline of the primary front photograph, as fractions of the pupil-to-chin height and the interpupillary breadth. | Traced by hand on an auto-contrast crop with a 25 px grid; see the file's header. |
