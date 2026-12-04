# Mesh grading: validation snapshot

Generated on 2026-12-05 with `GENOS_EVAL_OUT=<dir> cargo test -p genos-meshkernel --release --test grade --test mutate --test details --test profile --test drawing --test lines --test form`, with the saved head sessions and hd-g5-pruned under `GENOS_EVAL_CORPUS` (default `/workspace/ge-eval`). Controls are our own meshes, line renders of them and synthetic shapes only. A check is trusted only with no misses, no false alarms, nothing it failed to answer, and at least one fault and one control. n/a = the mesh lacked what the check measures (not evidence). What the tables mean for agents: [mesh-grading.md](mesh-grading.md).

## Saved sessions and synthetic shapes

The b11 and c3 eyes are labelled clean of `lid_missing` (their lid shells cover the ball). b11 is labelled an `eye_line` fault (eyes at 0.566 against its Fairbanks reference 0.5) and a `mouth_line` fault (mouth at 0.732 against its reference 0.64). `lips_attached` asks whether the part is face-connected to the host surface; c3's and b11's lips are one floating piece joined only to each other. g5's mouth, named `lip_upper` from the mouth region, is the head control. `mouth_form` and `panel_form` are opt-in `outline_fit` checks; they have no labelled cases on this generic corpus (not evidence) and are validated on built outlines in the gross-form sections below.

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| silhouette_front_as_quality | silhouette | feature_shape, banding, stroke_marks, silhouette | **all** | 13 | 3 | 0 | 0 | 0 | 18 | misses 3, no controls |
| silhouette_front_as_quality | silhouette | feature_shape, banding, stroke_marks, silhouette | hard_surface | 0 | 0 | 0 | 0 | 0 | 2 | no positives, no controls |
| silhouette_front_as_quality | silhouette | feature_shape, banding, stroke_marks, silhouette | head | 12 | 3 | 0 | 0 | 0 | 14 | misses 3, no controls |
| silhouette_front_as_quality | silhouette | feature_shape, banding, stroke_marks, silhouette | primitive | 1 | 0 | 0 | 0 | 0 | 2 | no controls |
| silhouette_side_as_quality | silhouette | feature_shape, banding, stroke_marks, chin_recessed, silhouette | **all** | 13 | 3 | 0 | 0 | 0 | 18 | misses 3, no controls |
| silhouette_side_as_quality | silhouette | feature_shape, banding, stroke_marks, chin_recessed, silhouette | hard_surface | 0 | 0 | 0 | 0 | 0 | 2 | no positives, no controls |
| silhouette_side_as_quality | silhouette | feature_shape, banding, stroke_marks, chin_recessed, silhouette | head | 12 | 3 | 0 | 0 | 0 | 14 | misses 3, no controls |
| silhouette_side_as_quality | silhouette | feature_shape, banding, stroke_marks, chin_recessed, silhouette | primitive | 1 | 0 | 0 | 0 | 0 | 2 | no controls |
| detail_front_as_quality | detail | feature_shape, banding, stroke_marks | **all** | 15 | 0 | 0 | 0 | 0 | 18 | no controls |
| detail_front_as_quality | detail | feature_shape, banding, stroke_marks | hard_surface | 0 | 0 | 0 | 0 | 0 | 2 | no positives, no controls |
| detail_front_as_quality | detail | feature_shape, banding, stroke_marks | head | 15 | 0 | 0 | 0 | 0 | 14 | no controls |
| detail_front_as_quality | detail | feature_shape, banding, stroke_marks | primitive | 0 | 0 | 0 | 0 | 0 | 2 | no positives, no controls |
| surface_organic_as_quality | surface_quality | stroke_marks, banding, lumps | **all** | 9 | 7 | 0 | 8 | 0 | 0 | misses 7 |
| surface_organic_as_quality | surface_quality | stroke_marks, banding, lumps | hard_surface | 0 | 3 | 0 | 1 | 0 | 0 | misses 3 |
| surface_organic_as_quality | surface_quality | stroke_marks, banding, lumps | head | 8 | 3 | 0 | 6 | 0 | 0 | misses 3 |
| surface_organic_as_quality | surface_quality | stroke_marks, banding, lumps | primitive | 1 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| silhouette_front | silhouette | silhouette | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| silhouette_side | silhouette | silhouette | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| relief_organic | surface_quality | stroke_marks, lumps | **all** | 9 | 1 | 0 | 8 | 0 | 0 | misses 1 |
| relief_organic | surface_quality | stroke_marks, lumps | hard_surface | 0 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| relief_organic | surface_quality | stroke_marks, lumps | head | 8 | 0 | 0 | 6 | 0 | 0 | trusted |
| relief_organic | surface_quality | stroke_marks, lumps | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| relief_organic_slow | surface_quality | banding | **all** | 6 | 1 | 1 | 8 | 0 | 0 | misses 1, 1 false alarms |
| relief_organic_slow | surface_quality | banding | hard_surface | 2 | 0 | 1 | 1 | 0 | 0 | 1 false alarms |
| relief_organic_slow | surface_quality | banding | head | 3 | 1 | 0 | 6 | 0 | 0 | misses 1 |
| relief_organic_slow | surface_quality | banding | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| relief_band | surface_quality | stroke_marks, lumps | **all** | 9 | 1 | 0 | 8 | 0 | 0 | misses 1 |
| relief_band | surface_quality | stroke_marks, lumps | hard_surface | 0 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| relief_band | surface_quality | stroke_marks, lumps | head | 8 | 0 | 0 | 6 | 0 | 0 | trusted |
| relief_band | surface_quality | stroke_marks, lumps | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| relief_band_slow | surface_quality | banding | **all** | 6 | 1 | 1 | 8 | 0 | 0 | misses 1, 1 false alarms |
| relief_band_slow | surface_quality | banding | hard_surface | 2 | 0 | 1 | 1 | 0 | 0 | 1 false alarms |
| relief_band_slow | surface_quality | banding | head | 3 | 1 | 0 | 6 | 0 | 0 | misses 1 |
| relief_band_slow | surface_quality | banding | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| hard_surface_clean | details | hard_surface_flaws | **all** | 2 | 0 | 0 | 1 | 0 | 0 | trusted |
| panel_form | outline_fit | form_off | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| lid_coverage | coverage | lid_missing | **all** | 1 | 0 | 0 | 5 | 0 | 0 | trusted |
| lid_coverage | coverage | lid_missing | head | 0 | 0 | 0 | 4 | 0 | 0 | no positives |
| lid_coverage | coverage | lid_missing | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | **all** | 7 | 0 | 0 | 3 | 0 | 0 | trusted |
| lips_attached | attachment | detached | hard_surface | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | head | 5 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| mouth_form | outline_fit | form_off | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_loops | edge_loops | no_edge_loops | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| eye_line | proportion | eye_line | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| eye_spacing | proportion | eye_spacing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| nose_base_line | proportion | nose_base | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| mouth_line | proportion | mouth_line | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| chin_projection | proportion | chin_recessed | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |

Wrong or unanswered:

- silhouette_front_as_quality on h2-r3-6/whole (a fault): passed: IoU 0.933 against front (min 0.9)
- silhouette_front_as_quality on h2-r5-2/whole (a fault): passed: IoU 0.942 against front (min 0.9)
- silhouette_front_as_quality on h2-r7-5/whole (a fault): passed: IoU 0.942 against front (min 0.9)
- silhouette_side_as_quality on h2-r3-6/whole (a fault): passed: IoU 0.927 against side (min 0.9)
- silhouette_side_as_quality on h2-r5-2/whole (a fault): passed: IoU 0.927 against side (min 0.9)
- silhouette_side_as_quality on h2-r7-5/whole (a fault): passed: IoU 0.931 against side (min 0.9)
- surface_organic_as_quality on ball-banded/whole (a fault): passed: organic profile: p95 1.07°, 0 faults
- surface_organic_as_quality on block-dented/whole (a fault): passed: organic profile: p95 0.07°, 0 faults
- surface_organic_as_quality on block-banded/whole (a fault): passed: organic profile: p95 0.74°, 0 faults
- surface_organic_as_quality on block-banded/front (a fault): passed: organic profile: p95 1.48°, 0 faults
- surface_organic_as_quality on h2-r5-2/temple (a fault): passed: organic profile: p95 0.81°, 0 faults
- surface_organic_as_quality on h2-r7-5/whole (a fault): passed: organic profile: p95 0.22°, 1 faults
- surface_organic_as_quality on h2-r7-5/temple (a fault): passed: organic profile: p95 0.04°, 0 faults
- relief_organic on block-dented/whole (a fault): passed: organic profile: p95 0.07°, 0 faults
- relief_organic_slow on block-dented/whole (a control): flagged: organic profile: p95 0.32°, 5 faults
- relief_organic_slow on h2-r7-5/temple (a fault): passed: organic profile: p95 0.68°, 0 faults
- relief_band on block-dented/whole (a fault): passed: organic profile: p95 0.07°, 0 faults
- relief_band_slow on block-dented/whole (a control): flagged: organic profile: p95 0.32°, 5 faults
- relief_band_slow on h2-r7-5/temple (a fault): passed: organic profile: p95 0.67°, 0 faults, relief under 0.0051 ignored

## Synthetic surface shapes

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| silhouette_front | silhouette | silhouette | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| silhouette_side | silhouette | silhouette | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| relief_organic | surface_quality | stroke_marks, lumps | **all** | 1 | 1 | 0 | 2 | 0 | 0 | misses 1 |
| relief_organic | surface_quality | stroke_marks, lumps | hard_surface | 0 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| relief_organic | surface_quality | stroke_marks, lumps | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| relief_organic_slow | surface_quality | banding | **all** | 3 | 0 | 1 | 2 | 0 | 0 | 1 false alarms |
| relief_organic_slow | surface_quality | banding | hard_surface | 2 | 0 | 1 | 1 | 0 | 0 | 1 false alarms |
| relief_organic_slow | surface_quality | banding | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| relief_band | surface_quality | stroke_marks, lumps | **all** | 1 | 1 | 0 | 2 | 0 | 0 | misses 1 |
| relief_band | surface_quality | stroke_marks, lumps | hard_surface | 0 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| relief_band | surface_quality | stroke_marks, lumps | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| relief_band_slow | surface_quality | banding | **all** | 3 | 0 | 1 | 2 | 0 | 0 | 1 false alarms |
| relief_band_slow | surface_quality | banding | hard_surface | 2 | 0 | 1 | 1 | 0 | 0 | 1 false alarms |
| relief_band_slow | surface_quality | banding | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| hard_surface_clean | details | hard_surface_flaws | **all** | 2 | 0 | 0 | 1 | 0 | 0 | trusted |
| panel_form | outline_fit | form_off | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |

Wrong or unanswered:

- relief_organic on block-dented/whole (a fault): passed: organic profile: p95 0.07°, 0 faults
- relief_organic_slow on block-dented/whole (a control): flagged: organic profile: p95 0.32°, 5 faults
- relief_band on block-dented/whole (a fault): passed: organic profile: p95 0.07°, 0 faults
- relief_band_slow on block-dented/whole (a control): flagged: organic profile: p95 0.32°, 5 faults

## Synthetic structure shapes

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| lid_coverage | coverage | lid_missing | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | **all** | 2 | 0 | 0 | 2 | 0 | 0 | trusted |
| lips_attached | attachment | detached | hard_surface | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| mouth_form | outline_fit | form_off | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_loops | edge_loops | no_edge_loops | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| eye_line | proportion | eye_line | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_spacing | proportion | eye_spacing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| nose_base_line | proportion | nose_base | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| mouth_line | proportion | mouth_line | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| chin_projection | proportion | chin_recessed | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |

## Dose-response on synthetic shapes

| check | mutation | base | answers by severity (0 is the control) | control passes | caught from |
|---|---|---|---|---|---|
| relief_organic_slow | bands | ball-smooth | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_band_slow | bands | ball-smooth | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_organic | dent | ball-smooth | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_band | dent | ball-smooth | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_organic | grain | ball-smooth | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_organic_slow | grain | ball-smooth | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band | grain | ball-smooth | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band_slow | grain | ball-smooth | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_organic_slow | bands | block-rounded | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_band_slow | bands | block-rounded | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_organic | dent | block-rounded | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_band | dent | block-rounded | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_organic | grain | block-rounded | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_organic_slow | grain | block-rounded | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band | grain | block-rounded | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band_slow | grain | block-rounded | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| lid_coverage | lid_deleted | eye-lidded | 0:. 1:X | yes | 1 |
| lips_attached | detach | lip-extruded | 0:. 0.001:X 0.005:X 0.02:X 0.05:X | yes | 0.001 |
| lips_attached | detach | knob-extruded | 0:. 0.001:X 0.005:X 0.02:X 0.05:X | yes | 0.001 |

### Confusion over the variants at or above the severity a check must catch

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| silhouette_front | silhouette | silhouette | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| silhouette_side | silhouette | silhouette | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| relief_organic | surface_quality | stroke_marks, lumps | **all** | 4 | 0 | 0 | 8 | 0 | 0 | trusted |
| relief_organic | surface_quality | stroke_marks, lumps | hard_surface | 2 | 0 | 0 | 4 | 0 | 0 | trusted |
| relief_organic | surface_quality | stroke_marks, lumps | primitive | 2 | 0 | 0 | 4 | 0 | 0 | trusted |
| relief_organic_slow | surface_quality | banding | **all** | 4 | 0 | 0 | 10 | 0 | 0 | trusted |
| relief_organic_slow | surface_quality | banding | hard_surface | 2 | 0 | 0 | 5 | 0 | 0 | trusted |
| relief_organic_slow | surface_quality | banding | primitive | 2 | 0 | 0 | 5 | 0 | 0 | trusted |
| relief_band | surface_quality | stroke_marks, lumps | **all** | 4 | 0 | 0 | 8 | 0 | 0 | trusted |
| relief_band | surface_quality | stroke_marks, lumps | hard_surface | 2 | 0 | 0 | 4 | 0 | 0 | trusted |
| relief_band | surface_quality | stroke_marks, lumps | primitive | 2 | 0 | 0 | 4 | 0 | 0 | trusted |
| relief_band_slow | surface_quality | banding | **all** | 4 | 0 | 0 | 10 | 0 | 0 | trusted |
| relief_band_slow | surface_quality | banding | hard_surface | 2 | 0 | 0 | 5 | 0 | 0 | trusted |
| relief_band_slow | surface_quality | banding | primitive | 2 | 0 | 0 | 5 | 0 | 0 | trusted |
| hard_surface_clean | details | hard_surface_flaws | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| panel_form | outline_fit | form_off | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| lid_coverage | coverage | lid_missing | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | **all** | 6 | 0 | 0 | 2 | 0 | 0 | trusted |
| lips_attached | attachment | detached | hard_surface | 3 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | primitive | 3 | 0 | 0 | 1 | 0 | 0 | trusted |
| mouth_form | outline_fit | form_off | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_loops | edge_loops | no_edge_loops | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_line | proportion | eye_line | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_spacing | proportion | eye_spacing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| nose_base_line | proportion | nose_base | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| mouth_line | proportion | mouth_line | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| chin_projection | proportion | chin_recessed | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |

## Dose-response on saved sessions

The dent spot is 1.5% of the mesh across (it was 5%): relief checks claim fine relief only, and a broad dent on a dense mesh is form, not relief.

| check | mutation | base | answers by severity (0 is the control) | control passes | caught from |
|---|---|---|---|---|---|
| relief_organic_slow | bands | h2-r5-2 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_band_slow | bands | h2-r5-2 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_organic | dent | h2-r5-2 | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_band | dent | h2-r5-2 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_organic | grain | h2-r5-2 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_organic_slow | grain | h2-r5-2 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band | grain | h2-r5-2 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band_slow | grain | h2-r5-2 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_organic_slow | bands | hd-c3 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_band_slow | bands | hd-c3 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_organic | dent | hd-c3 | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_band | dent | hd-c3 | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_organic | grain | hd-c3 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_organic_slow | grain | hd-c3 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band | grain | hd-c3 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band_slow | grain | hd-c3 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| eye_line | eyes_up | hd-c3 | 0:. 0.01:. 0.02:. 0.04:. 0.06:X 0.1:X | yes | 0.06 |
| eye_line | eyes_down | hd-c3 | 0:. 0.01:. 0.02:X 0.04:X 0.06:X 0.1:X | yes | 0.02 |
| mouth_line | mouth_down | hd-c3 | 0:. 0.01:X 0.02:X 0.04:X 0.06:X 0.1:X | yes | 0.01 |
| mouth_line | mouth_up | hd-c3 | 0:. 0.01:. 0.02:. 0.04:X 0.06:X 0.1:X | yes | 0.04 |
| chin_projection | chin_back | hd-c3 | 0:. 0.01:. 0.02:. 0.04:. 0.06:X 0.1:X | yes | 0.06 |

### Confusion over the variants at or above the severity a check must catch

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| silhouette_front | silhouette | silhouette | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| silhouette_side | silhouette | silhouette | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| relief_organic | surface_quality | stroke_marks, lumps | **all** | 4 | 0 | 0 | 8 | 0 | 0 | trusted |
| relief_organic_slow | surface_quality | banding | **all** | 4 | 0 | 0 | 10 | 0 | 0 | trusted |
| relief_band | surface_quality | stroke_marks, lumps | **all** | 4 | 0 | 0 | 8 | 0 | 0 | trusted |
| relief_band_slow | surface_quality | banding | **all** | 4 | 0 | 0 | 10 | 0 | 0 | trusted |
| hard_surface_clean | details | hard_surface_flaws | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| panel_form | outline_fit | form_off | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| lid_coverage | coverage | lid_missing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| lips_attached | attachment | detached | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| mouth_form | outline_fit | form_off | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_loops | edge_loops | no_edge_loops | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_line | proportion | eye_line | **all** | 5 | 1 | 0 | 5 | 0 | 0 | misses 1 |
| eye_spacing | proportion | eye_spacing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| nose_base_line | proportion | nose_base | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| mouth_line | proportion | mouth_line | **all** | 6 | 0 | 0 | 5 | 0 | 0 | trusted |
| chin_projection | proportion | chin_recessed | **all** | 2 | 1 | 0 | 5 | 0 | 0 | misses 1 |

Wrong or unanswered:

- eye_line on hd-c3+eyes_up@0.04/whole (a fault): passed: ratio 0.477, reference 0.500 (-0.023; allowed 0.460 to 0.540)
- chin_projection on hd-c3+chin_back@0.04/whole (a fault): passed: ratio 0.073 (range -0.030 to 0.080)

## Detail checklists on built controls

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| panel_face_details | details | panel_details_missing, panel_flaws | **all** | 2 | 0 | 0 | 1 | 0 | 0 | trusted |
| bracket_bevels | details | bevel_missing | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| face_details | details | face_details_missing | **all** | 4 | 0 | 0 | 1 | 0 | 0 | trusted |

## Detail checklists: erase dose

| check | mutation | base | answers by severity (0 is the control) | control passes | caught from |
|---|---|---|---|---|---|
| panel_face_details | seams_erased | panel-good | 0:. 0.25:. 0.5:. 0.75:. 1:X | yes | 1 |
| panel_face_details | rivets_erased | panel-good | 0:. 0.25:. 0.5:X 0.75:X 1:X | yes | 0.5 |
| face_details | upper_erased | ball-detailed | 0:. 0.25:. 0.5:. 0.75:X 1:X | yes | 0.75 |
| face_details | lower_erased | ball-detailed | 0:. 0.25:. 0.5:. 0.75:. 1:X | yes | 1 |
| face_details | grain | ball-detailed | 0:. 0.0002:. 0.0005:. | yes | harmless: quiet to 0.0005 |

### Confusion over the controls and the fully erased variants

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| panel_face_details | details | panel_details_missing, panel_flaws | **all** | 2 | 0 | 0 | 2 | 0 | 0 | trusted |
| bracket_bevels | details | bevel_missing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| face_details | details | face_details_missing | **all** | 2 | 0 | 0 | 2 | 0 | 0 | trusted |

## Hard-surface flaws

| check | mutation | base | answers by severity (0 is the control) | control passes | caught from |
|---|---|---|---|---|---|
| hard_surface_clean | dent | plate | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| hard_surface_clean | bands | plate | 0:. 0.0005:. 0.001:X 0.002:X 0.004:X 0.008:X | yes | 0.001 |
| hard_surface_clean | lump | plate | 0:. 0.0005:. 0.001:X 0.002:X 0.004:X 0.008:X | yes | 0.001 |
| hard_surface_clean | grain | plate | 0:. 0.0002:. 0.0005:. | yes | harmless: quiet to 0.0005 |
| panel_face_details | dent | panel-good | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| panel_face_details | bands | panel-good | 0:. 0.0005:X 0.001:X 0.002:X 0.004:X 0.008:X | yes | 0.0005 |
| panel_face_details | lump | panel-good | 0:. 0.0005:. 0.001:X 0.002:X 0.004:X 0.008:X | yes | 0.001 |

### Confusion over the controls and the 0.008 variants

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| hard_surface_clean | details | hard_surface_flaws | **all** | 2 | 0 | 0 | 2 | 0 | 0 | trusted |
| panel_face_details | details | panel_details_missing, panel_flaws | **all** | 2 | 0 | 0 | 2 | 0 | 0 | trusted |
| bracket_bevels | details | bevel_missing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |

## Profile landmarks: synthetic plate

| check | mutation | base | answers by severity (0 is the control) | control passes | caught from |
|---|---|---|---|---|---|
| plate_profile | main_up | plate-bumped | 0:. 0.005:. 0.01:. 0.02:X 0.04:X 0.08:X | yes | 0.02 |
| plate_profile | main_down | plate-bumped | 0:. 0.005:. 0.01:. 0.02:. 0.04:X 0.08:X | yes | 0.04 |
| plate_profile | grain | plate-bumped | 0:. 0.0002:. 0.0005:. | yes | harmless: quiet to 0.0005 |

### Confusion over the control and the 0.08 moves

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| plate_profile | profile | profile_landmark_moved | **all** | 2 | 0 | 0 | 1 | 0 | 0 | trusted |

## Profile landmarks: saved heads

| head | landmarks (share of crown to the main peak) |
|---|---|
| h2-r3-6 | every expected landmark in place; landmarks: peak 1.000, valley 1.316, peak 1.405, valley 2.063, peak 2.405 |
| h2-r5-2 | every expected landmark in place; landmarks: peak 0.671, valley 0.747, peak 1.000, valley 1.316, peak 1.405, valley 2.063, peak 2.405 |
| h2-r7-5 | every expected landmark in place; landmarks: peak 1.000 |
| hd-b11 | every expected landmark in place; landmarks: peak 0.627, valley 0.698, peak 1.000 |
| hd-c3 | every expected landmark in place; landmarks: peak 1.000, valley 1.227, peak 1.345, valley 1.445, peak 1.597 |
| hd-d1e | every expected landmark in place; landmarks: peak 1.000, valley 1.229, peak 1.339, valley 1.441, peak 1.492 |
| hd-g5-pruned | every expected landmark in place; landmarks: peak 0.738, valley 0.838, peak 1.000, valley 1.069, peak 1.100 |

## Drawing extraction: Fairbanks side view

peak 0.146, valley 0.178, valley 0.197, peak 1.000, valley 1.325, peak 1.433, valley 1.620

record: profile.peak.-1 0.146, profile.peak.0 1.000, profile.peak.1 1.433, profile.valley.-1 0.197, profile.valley.-2 0.178, profile.valley.1 1.325, profile.valley.2 1.620

## Drawing extraction: c3 line render, bare and with guide lines

bare render: peak 1.000, valley 1.228, peak 1.338, valley 1.463, peak 1.555

record: profile.peak.0 1.000, profile.peak.1 1.338, profile.peak.2 1.555, profile.valley.1 1.228, profile.valley.2 1.463

with guide lines: peak 1.000, valley 1.228, peak 1.338, valley 1.463, peak 1.555

record: profile.peak.0 1.000, profile.peak.1 1.338, profile.peak.2 1.555, profile.valley.1 1.228, profile.valley.2 1.463

mesh midline: peak 1.000, valley 1.225, peak 1.333, valley 1.441, peak 1.595

worst gaps (share): bare to marked 0.000, marked to bare 0.000, mesh to drawing 0.040

## Profile against c3's drawing record: dose

record: {"profile.peak.0": 1.0, "profile.peak.1": 1.3380782918149465, "profile.peak.2": 1.5551601423487544, "profile.valley.1": 1.2277580071174377, "profile.valley.2": 1.4626334519572954}

control: Ok(Verdict { flagged: false, readings: [("landmarks", 5.0), ("profile.peak.1", 1.3333333333333333), ("profile.peak.2", 1.5947712418300655), ("profile.valley.1", 1.2254901960784315), ("profile.valley.2", 1.4411764705882353), ("off", 0.0)], note: "every expected landmark in place (profile.peak.1 1.333 (reference 1.338); profile.peak.2 1.595 (reference 1.555); profile.valley.1 1.225 (reference 1.228); profile.valley.2 1.441 (reference 1.463)); landmarks: peak 1.000, valley 1.225, peak 1.333, valley 1.441, peak 1.595" })

| check | mutation | base | answers by severity (0 is the control) | control passes | caught from |
|---|---|---|---|---|---|
| side_profile | nose_up | hd-c3 | 0:. 0.01:X 0.02:X 0.04:X 0.08:X | yes | 0.01 |
| side_profile | nose_down | hd-c3 | 0:. 0.01:. 0.02:X 0.04:X 0.08:X | yes | 0.02 |

## Gross form: synthetic outlines

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| mouth_form | outline_fit | form_off | **all** | 24 | 0 | 0 | 2 | 0 | 0 | trusted |
| mouth_form | outline_fit | form_off | hard_surface | 12 | 0 | 0 | 1 | 0 | 0 | trusted |
| mouth_form | outline_fit | form_off | head | 12 | 0 | 0 | 1 | 0 | 0 | trusted |
| panel_form | outline_fit | form_off | **all** | 24 | 0 | 0 | 2 | 0 | 0 | trusted |
| panel_form | outline_fit | form_off | hard_surface | 12 | 0 | 0 | 1 | 0 | 0 | trusted |
| panel_form | outline_fit | form_off | head | 12 | 0 | 0 | 1 | 0 | 0 | trusted |

## Gross form: dose-response

| check | mutation | base | answers by severity (0 is the control) | control passes | caught from |
|---|---|---|---|---|---|
| mouth_form | widen | mouth-patch | 0:. 0.1:X 0.2:X 0.35:X 0.4:X | yes | 0.1 |
| mouth_form | narrow | mouth-patch | 0:. 0.1:. 0.2:X 0.35:X 0.4:X | yes | 0.2 |
| mouth_form | thicken | mouth-patch | 0:. 0.1:X 0.2:X 0.35:X 0.4:X | yes | 0.1 |
| mouth_form | thin | mouth-patch | 0:. 0.1:. 0.2:X 0.35:X 0.4:X | yes | 0.2 |
| panel_form | widen | plate | 0:. 0.1:X 0.2:X 0.35:X 0.4:X | yes | 0.1 |
| panel_form | narrow | plate | 0:. 0.1:. 0.2:X 0.35:X 0.4:X | yes | 0.2 |
| panel_form | thicken | plate | 0:. 0.1:X 0.2:X 0.35:X 0.4:X | yes | 0.1 |
| panel_form | thin | plate | 0:. 0.1:. 0.2:X 0.35:X 0.4:X | yes | 0.2 |
