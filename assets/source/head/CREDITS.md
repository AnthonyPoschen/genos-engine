# Head template (base_head v2): references and credits

The head template is new work, built from photographs and published measurements, not from a 3D scan. Every image here is in the public domain. The measurements come from a U.S. Army survey that is approved for public release and from published papers (see `MEASUREMENTS.md`).

## Primary set

One subject, one session: a matched front and side photograph of a clean-shaven adult man with a neutral face and nothing across the features. The profile and the lower-face outline of the template are scored against it (`profile_side.csv`, `outline_front.csv`).

| File | Shows | Source | Licence | Author / credit |
|---|---|---|---|---|
| `references/side_front_tilghman_1919_nara_292119.jpg` | Adult man, about 30, side view (left half, facing right) and front view (right half), plain backdrop, 1919. | https://commons.wikimedia.org/wiki/File:Prisoner_at_Leavenworth_Federal_Penitentiary._William_Tilghman,_Jr._-_NARA_-_292119.jpg (U.S. National Archives, identifier 292119) | Public domain (U.S. federal government record, 1919) | U.S. Penitentiary, Leavenworth; National Archives and Records Administration. Original file, 3000x1932. |

## Secondary references (structure only)

| File | Shows | Source | Licence | Author / credit |
|---|---|---|---|---|
| `references/anatomy_gray904_auricle.png` | The auricle, lateral surface, labelled: helix, antihelix with its crura, fossa triangularis, scapha, concha, tragus, antitragus, lobule. Used for the ear's structure only. | https://commons.wikimedia.org/wiki/File:Gray904.png (Gray's *Anatomy of the Human Body*, 1918, figure 904) | Public domain | Henry Vandyke Carter, for Henry Gray. |

## Traced data

| File | What | How |
|---|---|---|
| `profile_side.csv` | The face profile of the primary photograph, glabella to chin, in photo pixels (row, col). | `tools/character/head_template/trace_profile.py references/side_front_tilghman_1919_nara_292119.jpg 950,560,1250,1215 200 profile_side.csv` |
| `outline_front.csv` | The cheek and jaw outline of the primary front photograph, as fractions of the pupil-to-chin height and the interpupillary breadth. | Traced by hand on an auto-contrast crop with a 25 px grid; see the file's header. |
