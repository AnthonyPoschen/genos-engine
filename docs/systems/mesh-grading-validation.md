# Mesh grading: validation snapshot

Generated on 2026-12-05 with `GENOS_EVAL_OUT=<dir> cargo test -p genos-meshkernel --release --test grade --test mutate --test details`, with the saved head sessions and hd-g5-pruned under `GENOS_EVAL_CORPUS` (default `/workspace/ge-eval`). Controls are our own meshes and synthetic shapes only. A check is trusted only with no misses, no false alarms, nothing it failed to answer, and at least one fault and one control. n/a = the mesh lacked what the check measures (not evidence). What the tables mean for agents: [mesh-grading.md](mesh-grading.md).

## Saved sessions and synthetic shapes (after the lid fix)

The b11 and c3 eyes are labelled clean of `lid_missing` (their lid shells cover the ball) and carry `lid_shape`.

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
| relief_hard_surface | surface_quality | lumps | **all** | 1 | 5 | 0 | 8 | 0 | 0 | misses 5 |
| relief_hard_surface | surface_quality | lumps | hard_surface | 0 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| relief_hard_surface | surface_quality | lumps | head | 1 | 3 | 0 | 6 | 0 | 0 | misses 3 |
| relief_hard_surface | surface_quality | lumps | primitive | 0 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| relief_hard_surface_bands | surface_quality | banding | **all** | 2 | 5 | 0 | 9 | 0 | 0 | misses 5 |
| relief_hard_surface_bands | surface_quality | banding | hard_surface | 0 | 2 | 0 | 2 | 0 | 0 | misses 2 |
| relief_hard_surface_bands | surface_quality | banding | head | 2 | 2 | 0 | 6 | 0 | 0 | misses 2 |
| relief_hard_surface_bands | surface_quality | banding | primitive | 0 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| relief_band | surface_quality | stroke_marks, lumps | **all** | 9 | 1 | 0 | 8 | 0 | 0 | misses 1 |
| relief_band | surface_quality | stroke_marks, lumps | hard_surface | 0 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| relief_band | surface_quality | stroke_marks, lumps | head | 8 | 0 | 0 | 6 | 0 | 0 | trusted |
| relief_band | surface_quality | stroke_marks, lumps | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| relief_band_slow | surface_quality | banding | **all** | 6 | 1 | 1 | 8 | 0 | 0 | misses 1, 1 false alarms |
| relief_band_slow | surface_quality | banding | hard_surface | 2 | 0 | 1 | 1 | 0 | 0 | 1 false alarms |
| relief_band_slow | surface_quality | banding | head | 3 | 1 | 0 | 6 | 0 | 0 | misses 1 |
| relief_band_slow | surface_quality | banding | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| lid_coverage | coverage | lid_missing | **all** | 1 | 0 | 0 | 5 | 0 | 0 | trusted |
| lid_coverage | coverage | lid_missing | head | 0 | 0 | 0 | 4 | 0 | 0 | no positives |
| lid_coverage | coverage | lid_missing | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | **all** | 5 | 2 | 0 | 2 | 0 | 0 | misses 2 |
| lips_attached | attachment | detached | hard_surface | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | head | 3 | 2 | 0 | 0 | 0 | 0 | misses 2, no controls |
| lips_attached | attachment | detached | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| eye_loops | edge_loops | no_edge_loops | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| eye_line | proportion | eye_line | **all** | 0 | 0 | 0 | 2 | 0 | 0 | no positives |
| eye_spacing | proportion | eye_spacing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| nose_base_line | proportion | nose_base | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| mouth_line | proportion | mouth_line | **all** | 0 | 0 | 0 | 1 | 0 | 0 | no positives |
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
- relief_hard_surface on ball-stroked/whole (a fault): passed: hard_surface profile: p95 0.28°, 0 faults
- relief_hard_surface on block-dented/whole (a fault): passed: hard_surface profile: p95 0.07°, 0 faults
- relief_hard_surface on hd-d1e/whole (a fault): passed: hard_surface profile: p95 2.88°, 0 faults
- relief_hard_surface on hd-d1e/neck (a fault): passed: hard_surface profile: p95 5.21°, 0 faults
- relief_hard_surface on hd-g5-pruned/neck_under (a fault): passed: hard_surface profile: p95 5.54°, 2 faults
- relief_hard_surface_bands on ball-banded/whole (a fault): passed: hard_surface profile: p95 4.30°, 0 faults
- relief_hard_surface_bands on block-banded/whole (a fault): passed: hard_surface profile: p95 3.55°, 0 faults
- relief_hard_surface_bands on block-banded/front (a fault): passed: hard_surface profile: p95 6.62°, 0 faults
- relief_hard_surface_bands on h2-r5-2/temple (a fault): passed: hard_surface profile: p95 7.54°, 2 faults
- relief_hard_surface_bands on h2-r7-5/temple (a fault): passed: hard_surface profile: p95 0.68°, 0 faults
- relief_band on block-dented/whole (a fault): passed: organic profile: p95 0.07°, 0 faults
- relief_band_slow on block-dented/whole (a control): flagged: organic profile: p95 0.32°, 5 faults
- relief_band_slow on h2-r7-5/temple (a fault): passed: organic profile: p95 0.67°, 0 faults, relief under 0.0051 ignored
- lips_attached on hd-c3/lip_upper (a fault): passed: 480 faces join it to the rest; nearest gap 0.0004
- lips_attached on hd-c3/lip_lower (a fault): passed: 480 faces join it to the rest; nearest gap 0.0004

## Surface checks on synthetic shapes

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
| relief_hard_surface | surface_quality | lumps | **all** | 0 | 2 | 0 | 2 | 0 | 0 | misses 2 |
| relief_hard_surface | surface_quality | lumps | hard_surface | 0 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| relief_hard_surface | surface_quality | lumps | primitive | 0 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| relief_hard_surface_bands | surface_quality | banding | **all** | 0 | 3 | 0 | 3 | 0 | 0 | misses 3 |
| relief_hard_surface_bands | surface_quality | banding | hard_surface | 0 | 2 | 0 | 2 | 0 | 0 | misses 2 |
| relief_hard_surface_bands | surface_quality | banding | primitive | 0 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| relief_band | surface_quality | stroke_marks, lumps | **all** | 1 | 1 | 0 | 2 | 0 | 0 | misses 1 |
| relief_band | surface_quality | stroke_marks, lumps | hard_surface | 0 | 1 | 0 | 1 | 0 | 0 | misses 1 |
| relief_band | surface_quality | stroke_marks, lumps | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| relief_band_slow | surface_quality | banding | **all** | 3 | 0 | 1 | 2 | 0 | 0 | 1 false alarms |
| relief_band_slow | surface_quality | banding | hard_surface | 2 | 0 | 1 | 1 | 0 | 0 | 1 false alarms |
| relief_band_slow | surface_quality | banding | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |

Wrong or unanswered:

- relief_organic on block-dented/whole (a fault): passed: organic profile: p95 0.07°, 0 faults
- relief_organic_slow on block-dented/whole (a control): flagged: organic profile: p95 0.32°, 5 faults
- relief_hard_surface on ball-stroked/whole (a fault): passed: hard_surface profile: p95 0.28°, 0 faults
- relief_hard_surface on block-dented/whole (a fault): passed: hard_surface profile: p95 0.07°, 0 faults
- relief_hard_surface_bands on ball-banded/whole (a fault): passed: hard_surface profile: p95 4.30°, 0 faults
- relief_hard_surface_bands on block-banded/whole (a fault): passed: hard_surface profile: p95 3.55°, 0 faults
- relief_hard_surface_bands on block-banded/front (a fault): passed: hard_surface profile: p95 6.62°, 0 faults
- relief_band on block-dented/whole (a fault): passed: organic profile: p95 0.07°, 0 faults
- relief_band_slow on block-dented/whole (a control): flagged: organic profile: p95 0.32°, 5 faults

## Structural checks on synthetic controls

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| lid_coverage | coverage | lid_missing | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | **all** | 2 | 0 | 0 | 2 | 0 | 0 | trusted |
| lips_attached | attachment | detached | hard_surface | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | primitive | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| eye_loops | edge_loops | no_edge_loops | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| eye_line | proportion | eye_line | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_spacing | proportion | eye_spacing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| nose_base_line | proportion | nose_base | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| mouth_line | proportion | mouth_line | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| chin_projection | proportion | chin_recessed | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |

## Dose-response: synthetic bases

Severity is a share of the base's largest extent. `X` = flagged, `.` = passed.

| check | mutation | base | answers by severity (0 is the control) | control passes | caught from |
|---|---|---|---|---|---|
| relief_organic_slow | bands | ball-smooth | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_hard_surface_bands | bands | ball-smooth | 0:. 0.0005:. 0.001:. 0.002:. 0.004:. 0.008:. | yes | **never** |
| relief_band_slow | bands | ball-smooth | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_organic | dent | ball-smooth | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_hard_surface | dent | ball-smooth | 0:. 0.0005:. 0.001:. 0.002:. 0.004:. 0.008:. | yes | **never** |
| relief_band | dent | ball-smooth | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_organic | grain | ball-smooth | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_organic_slow | grain | ball-smooth | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_hard_surface | grain | ball-smooth | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_hard_surface_bands | grain | ball-smooth | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band | grain | ball-smooth | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band_slow | grain | ball-smooth | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_organic_slow | bands | block-rounded | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_hard_surface_bands | bands | block-rounded | 0:. 0.0005:. 0.001:. 0.002:. 0.004:. 0.008:. | yes | **never** |
| relief_band_slow | bands | block-rounded | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_organic | dent | block-rounded | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_hard_surface | dent | block-rounded | 0:. 0.0005:. 0.001:. 0.002:. 0.004:. 0.008:. | yes | **never** |
| relief_band | dent | block-rounded | 0:. 0.0005:. 0.001:. 0.002:X 0.004:X 0.008:X | yes | 0.002 |
| relief_organic | grain | block-rounded | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_organic_slow | grain | block-rounded | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_hard_surface | grain | block-rounded | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_hard_surface_bands | grain | block-rounded | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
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
| relief_hard_surface | surface_quality | lumps | **all** | 0 | 4 | 0 | 10 | 0 | 0 | misses 4 |
| relief_hard_surface | surface_quality | lumps | hard_surface | 0 | 2 | 0 | 5 | 0 | 0 | misses 2 |
| relief_hard_surface | surface_quality | lumps | primitive | 0 | 2 | 0 | 5 | 0 | 0 | misses 2 |
| relief_hard_surface_bands | surface_quality | banding | **all** | 0 | 4 | 0 | 10 | 0 | 0 | misses 4 |
| relief_hard_surface_bands | surface_quality | banding | hard_surface | 0 | 2 | 0 | 5 | 0 | 0 | misses 2 |
| relief_hard_surface_bands | surface_quality | banding | primitive | 0 | 2 | 0 | 5 | 0 | 0 | misses 2 |
| relief_band | surface_quality | stroke_marks, lumps | **all** | 4 | 0 | 0 | 8 | 0 | 0 | trusted |
| relief_band | surface_quality | stroke_marks, lumps | hard_surface | 2 | 0 | 0 | 4 | 0 | 0 | trusted |
| relief_band | surface_quality | stroke_marks, lumps | primitive | 2 | 0 | 0 | 4 | 0 | 0 | trusted |
| relief_band_slow | surface_quality | banding | **all** | 4 | 0 | 0 | 10 | 0 | 0 | trusted |
| relief_band_slow | surface_quality | banding | hard_surface | 2 | 0 | 0 | 5 | 0 | 0 | trusted |
| relief_band_slow | surface_quality | banding | primitive | 2 | 0 | 0 | 5 | 0 | 0 | trusted |
| lid_coverage | coverage | lid_missing | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | **all** | 6 | 0 | 0 | 2 | 0 | 0 | trusted |
| lips_attached | attachment | detached | hard_surface | 3 | 0 | 0 | 1 | 0 | 0 | trusted |
| lips_attached | attachment | detached | primitive | 3 | 0 | 0 | 1 | 0 | 0 | trusted |
| eye_loops | edge_loops | no_edge_loops | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_line | proportion | eye_line | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_spacing | proportion | eye_spacing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| nose_base_line | proportion | nose_base | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| mouth_line | proportion | mouth_line | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| chin_projection | proportion | chin_recessed | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |

Wrong or unanswered:

- relief_hard_surface on ball-smooth+dent@0.004/spot (a fault): passed: hard_surface profile: p95 2.69°, 0 faults
- relief_hard_surface on ball-smooth+dent@0.008/spot (a fault): passed: hard_surface profile: p95 5.35°, 0 faults
- relief_hard_surface on block-rounded+dent@0.004/spot (a fault): passed: hard_surface profile: p95 3.07°, 0 faults
- relief_hard_surface on block-rounded+dent@0.008/spot (a fault): passed: hard_surface profile: p95 6.10°, 0 faults
- relief_hard_surface_bands on ball-smooth+bands@0.004/area (a fault): passed: hard_surface profile: p95 5.36°, 0 faults
- relief_hard_surface_bands on ball-smooth+bands@0.008/area (a fault): passed: hard_surface profile: p95 10.61°, 2 faults
- relief_hard_surface_bands on block-rounded+bands@0.004/area (a fault): passed: hard_surface profile: p95 3.69°, 0 faults
- relief_hard_surface_bands on block-rounded+bands@0.008/area (a fault): passed: hard_surface profile: p95 7.31°, 0 faults

## Dose-response: saved sessions

| check | mutation | base | answers by severity (0 is the control) | control passes | caught from |
|---|---|---|---|---|---|
| relief_organic_slow | bands | h2-r5-2 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_hard_surface_bands | bands | h2-r5-2 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:. 0.008:. | yes | **never** |
| relief_band_slow | bands | h2-r5-2 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_organic | dent | h2-r5-2 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:. 0.008:. | yes | **never** |
| relief_hard_surface | dent | h2-r5-2 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:. 0.008:. | yes | **never** |
| relief_band | dent | h2-r5-2 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:. 0.008:. | yes | **never** |
| relief_organic | grain | h2-r5-2 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_organic_slow | grain | h2-r5-2 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_hard_surface | grain | h2-r5-2 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_hard_surface_bands | grain | h2-r5-2 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band | grain | h2-r5-2 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band_slow | grain | h2-r5-2 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_organic_slow | bands | hd-c3 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_hard_surface_bands | bands | hd-c3 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:. 0.008:. | yes | **never** |
| relief_band_slow | bands | hd-c3 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_organic | dent | hd-c3 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_hard_surface | dent | hd-c3 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:. 0.008:. | yes | **never** |
| relief_band | dent | hd-c3 | 0:. 0.0005:. 0.001:. 0.002:. 0.004:X 0.008:X | yes | 0.004 |
| relief_organic | grain | hd-c3 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_organic_slow | grain | hd-c3 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_hard_surface | grain | hd-c3 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_hard_surface_bands | grain | hd-c3 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band | grain | hd-c3 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| relief_band_slow | grain | hd-c3 | 0:. 0.0002:. 0.0005:. 0.001:. | yes | harmless: quiet to 0.001 |
| eye_line | eyes_up | hd-c3 | 0:. 0.01:. 0.02:. 0.04:. 0.06:. 0.1:. | yes | **never** |
| eye_line | eyes_down | hd-c3 | 0:. 0.01:. 0.02:. 0.04:. 0.06:X 0.1:X | yes | 0.06 |
| mouth_line | mouth_down | hd-c3 | 0:. 0.01:. 0.02:. 0.04:X 0.06:X 0.1:X | yes | 0.04 |
| mouth_line | mouth_up | hd-c3 | 0:. 0.01:. 0.02:. 0.04:. 0.06:X 0.1:X | yes | 0.06 |
| chin_projection | chin_back | hd-c3 | 0:. 0.01:. 0.02:. 0.04:. 0.06:X 0.1:X | yes | 0.06 |

### Confusion over the variants at or above the severity a check must catch

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| silhouette_front | silhouette | silhouette | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| silhouette_side | silhouette | silhouette | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| relief_organic | surface_quality | stroke_marks, lumps | **all** | 2 | 2 | 0 | 8 | 0 | 0 | misses 2 |
| relief_organic_slow | surface_quality | banding | **all** | 4 | 0 | 0 | 10 | 0 | 0 | trusted |
| relief_hard_surface | surface_quality | lumps | **all** | 0 | 4 | 0 | 10 | 0 | 0 | misses 4 |
| relief_hard_surface_bands | surface_quality | banding | **all** | 0 | 4 | 0 | 10 | 0 | 0 | misses 4 |
| relief_band | surface_quality | stroke_marks, lumps | **all** | 2 | 2 | 0 | 8 | 0 | 0 | misses 2 |
| relief_band_slow | surface_quality | banding | **all** | 4 | 0 | 0 | 10 | 0 | 0 | trusted |
| lid_coverage | coverage | lid_missing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| lips_attached | attachment | detached | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_loops | edge_loops | no_edge_loops | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| eye_line | proportion | eye_line | **all** | 2 | 4 | 0 | 2 | 0 | 0 | misses 4 |
| eye_spacing | proportion | eye_spacing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| nose_base_line | proportion | nose_base | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| mouth_line | proportion | mouth_line | **all** | 5 | 1 | 0 | 2 | 0 | 0 | misses 1 |
| chin_projection | proportion | chin_recessed | **all** | 2 | 1 | 0 | 1 | 0 | 0 | misses 1 |

Wrong or unanswered:

- relief_organic on h2-r5-2+dent@0.004/spot (a fault): passed: organic profile: p95 0.25°, 0 faults
- relief_organic on h2-r5-2+dent@0.008/spot (a fault): passed: organic profile: p95 0.48°, 0 faults
- relief_hard_surface on h2-r5-2+dent@0.004/spot (a fault): passed: hard_surface profile: p95 0.25°, 0 faults
- relief_hard_surface on h2-r5-2+dent@0.008/spot (a fault): passed: hard_surface profile: p95 0.48°, 0 faults
- relief_hard_surface on hd-c3+dent@0.004/spot (a fault): passed: hard_surface profile: p95 1.62°, 0 faults
- relief_hard_surface on hd-c3+dent@0.008/spot (a fault): passed: hard_surface profile: p95 3.18°, 0 faults
- relief_hard_surface_bands on h2-r5-2+bands@0.004/area (a fault): passed: hard_surface profile: p95 2.27°, 0 faults
- relief_hard_surface_bands on h2-r5-2+bands@0.008/area (a fault): passed: hard_surface profile: p95 4.39°, 0 faults
- relief_hard_surface_bands on hd-c3+bands@0.004/area (a fault): passed: hard_surface profile: p95 2.60°, 0 faults
- relief_hard_surface_bands on hd-c3+bands@0.008/area (a fault): passed: hard_surface profile: p95 5.18°, 0 faults
- relief_band on h2-r5-2+dent@0.004/spot (a fault): passed: organic profile: p95 0.19°, 0 faults, relief under 0.0051 ignored
- relief_band on h2-r5-2+dent@0.008/spot (a fault): passed: organic profile: p95 0.38°, 0 faults, relief under 0.0051 ignored
- eye_line on hd-c3+eyes_up@0.04/whole (a fault): passed: ratio 0.477 (range 0.400 to 0.600)
- eye_line on hd-c3+eyes_up@0.06/whole (a fault): passed: ratio 0.452 (range 0.400 to 0.600)
- eye_line on hd-c3+eyes_up@0.1/whole (a fault): passed: ratio 0.403 (range 0.400 to 0.600)
- eye_line on hd-c3+eyes_down@0.04/whole (a fault): passed: ratio 0.575 (range 0.400 to 0.600)
- mouth_line on hd-c3+mouth_up@0.04/whole (a fault): passed: ratio 0.553 (range 0.520 to 0.720)
- chin_projection on hd-c3+chin_back@0.04/whole (a fault): passed: ratio 0.073 (range -0.030 to 0.080)

## Detail checklist: built controls and faults

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| panel_face_details | details | panel_details_missing | **all** | 2 | 0 | 0 | 1 | 0 | 0 | trusted |
| bracket_bevels | details | bevel_missing | **all** | 1 | 0 | 0 | 1 | 0 | 0 | trusted |
| face_details | details | face_details_missing | **all** | 4 | 0 | 0 | 1 | 0 | 0 | trusted |

## Detail checklist: erase dose-response

Severity is the share of the detail erased.

| check | mutation | base | answers by severity (0 is the control) | control passes | caught from |
|---|---|---|---|---|---|
| panel_face_details | seams_erased | panel-good | 0:. 0.25:. 0.5:. 0.75:. 1:X | yes | 1 |
| panel_face_details | rivets_erased | panel-good | 0:. 0.25:. 0.5:X 0.75:X 1:X | yes | 0.5 |
| panel_face_details | grain | panel-good | 0:. 0.0002:. 0.0005:. | yes | harmless: quiet to 0.0005 |
| face_details | upper_erased | ball-detailed | 0:. 0.25:. 0.5:. 0.75:X 1:X | yes | 0.75 |
| face_details | lower_erased | ball-detailed | 0:. 0.25:. 0.5:. 0.75:. 1:X | yes | 1 |
| face_details | grain | ball-detailed | 0:. 0.0002:. 0.0005:. | yes | harmless: quiet to 0.0005 |

### Confusion over the controls and the fully erased variants

| check | evaluator | claims | subject | TP | FN | FP | TN | can't say | n/a | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| panel_face_details | details | panel_details_missing | **all** | 2 | 0 | 0 | 2 | 0 | 0 | trusted |
| bracket_bevels | details | bevel_missing | **all** | 0 | 0 | 0 | 0 | 0 | 0 | no positives, no controls |
| face_details | details | face_details_missing | **all** | 2 | 0 | 0 | 2 | 0 | 0 | trusted |
