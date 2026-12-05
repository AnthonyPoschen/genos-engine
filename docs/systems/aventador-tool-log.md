# Aventador car: tool log
Every live call goes through `C DOC 'json'` (see env.sh) which appends the command here. Classes: [M] missing tool, [W] weak tool, [G] too little geometry, [A] agent reasoning.
Server: /workspace/ge-car/target/release/genos-mesh on port 8833 (own instance). Doc names: car*.

## 17:19 setup (refs)
- reference prep script `refs/prep_refs.py` (measurement/prep of images only, no geometry).
- 17:18:37 `[{"command":"region_set","name":"car-s","center":[0,0.568,0],"radius":3.0025,"yaw":90,"pitch":0,"reference":"/workspace/ge-live/car/refs/side-lines.png","crop":[0,0,1,1]},{"command":"region_set","name":"car-t","center":[0,0.568,0],"radius":3.0025,"yaw":0,"pitch":-90,"reference":"/workspace/ge-live/car/refs/top-lines.png","crop":[0,0,1,1]},{"command":"region_set","name":"car-f","center":[0,0.568,0],"radius":1.5638,"yaw":0,"pitch":0,"reference":"/workspace/ge-live/car/refs/front-lines.png","crop":[0,0,1,1]},{"command":"region_set","name":"car-r","center":[0,0.568,0],"radius":1.5638,"
- 17:18:47 `{"command":"reference_overlay","region":"car-s","png":"/workspace/ge-live/car/renders/ov0-car-s.png","size":600,"mode":"blend","opacity":0.5}`
- 17:18:47 `{"command":"reference_overlay","region":"car-t","png":"/workspace/ge-live/car/renders/ov0-car-t.png","size":600,"mode":"blend","opacity":0.5}`
- 17:18:48 `{"command":"reference_overlay","region":"car-f","png":"/workspace/ge-live/car/renders/ov0-car-f.png","size":600,"mode":"blend","opacity":0.5}`
- 17:18:48 `{"command":"reference_overlay","region":"car-r","png":"/workspace/ge-live/car/renders/ov0-car-r.png","size":600,"mode":"blend","opacity":0.5}`
- 17:19:32 `[{"command":"add_primitive","primitive":{"kind":"cuboid","size":[1.015,1.046,4.776]},"at":[0.5075,0.613,0.088]},{"command":"select_mode","mode":"edge"},{"command":"select","by":"ring","center":[1.015,0.09,0.0]},{"command":"selection_inspect"}]`
- 17:19:37 `[{"command":"select_loop_cut","cuts":17},{"command":"selection_inspect"}]`
- 17:19:43 `[{"command":"select","by":"box","min":[1.0,0.08,-2.4],"max":[1.03,0.1,2.5]},{"command":"selection_inspect"},{"command":"select_loop_cut","cuts":17},{"command":"selection_inspect"}]`
- 17:19:48 `[{"command":"check"}]`
- 17:19:48 `[{"command":"select","by":"box","min":[-0.01,0.08,2.45],"max":[1.03,0.1,2.5]},{"command":"select_loop_cut","cuts":1},{"command":"select","by":"box","min":[1.0,0.08,2.45],"max":[1.03,1.2,2.5]},{"command":"selection_inspect"}]`
- 17:19:53 `[{"command":"select_loop_cut","cuts":3},{"command":"check"}]`
- 17:19:53 `{"command":"describe"}`
- 17:19:58 `[{"command":"group","op":"live_mirror","axis":"x","keep":"+","weld":0.002}]`
- 17:19:58 `{"command":"describe"}`
- 17:19:58 `{"command":"render_view","yaw":35,"pitch":20,"size":600,"wire":true,"png":"/workspace/ge-live/car/renders/lm0.png"}`
- 17:20:05 `[{"command":"select_mode","mode":"face"},{"command":"select","by":"box","min":[-0.01,0.0,-3],"max":[0.01,1.2,3]},{"command":"selection_inspect"}]`
- 17:20:11 `[{"command":"select_delete"},{"command":"check"}]`
- 17:20:11 `{"command":"describe"}`
- 17:20:23 `{"command":"outline_extract","region":"car-s","path":"/workspace/ge-live/car/refs/side-sil.png","store":true,"blur":1,"open":2,"simplify":2.0}`
- 17:20:24 `{"command":"outline_extract","region":"car-t","path":"/workspace/ge-live/car/refs/top-sil.png","store":true,"blur":1,"open":2,"simplify":2.0}`
- 17:20:24 `{"command":"outline_extract","region":"car-f","path":"/workspace/ge-live/car/refs/front-sil.png","store":true,"blur":1,"open":2,"simplify":2.0}`
- 17:20:24 `{"command":"outline_extract","region":"car-r","path":"/workspace/ge-live/car/refs/rear-sil.png","store":true,"blur":1,"open":2,"simplify":2.0}`
- 17:20:28 `{"command":"outline_extract","region":"car-s","path":"/workspace/ge-live/car/refs/side-sil.png","store":true,"blur":1,"open":2,"simplify":2.0}`
- 17:20:34 `[{"command":"region_set","name":"car-s","center":[0,0.568,0],"radius":3.0025,"yaw":90,"pitch":0,"reference":"/workspace/ge-live/car/refs/side-lines.png","crop":[0,0,1,1]},{"command":"region_set","name":"car-t","center":[0,0.568,0],"radius":3.0025,"yaw":0,"pitch":-90,"reference":"/workspace/ge-live/car/refs/top-lines.png","crop":[0,0,1,1]},{"command":"region_set","name":"car-f","center":[0,0.568,0],"radius":1.5638,"yaw":0,"pitch":0,"reference":"/workspace/ge-live/car/refs/front-lines.png","crop":[0,0,1,1]},{"command":"region_set","name":"car-r","center":[0,0.568,0],"radius":1.5638,"
- 17:21:11 `{"command":"save","path":"/workspace/ge-live/car/car-00-lattice.json"}`

## Findings so far (classified)
1. [W] live_mirror on a half body with the x=0 wall -> 44 non-manifold edges; had to delete plane faces (72) by hand.
2. [W] select_loop_cut refuses a 4-edge ring ("needs one selected edge, not 4").
3. [W] select by ring has no single-edge pick; used a narrow edge-mode box select.
4. [A] region reference needs square canvas with known mm/px; padded blueprints in refs/prep_refs.py (images only).
5. [W] regions live per document; close/open loses them (re-issued 4 region_set + 4 outline_extract).
6. [W] outline_extract wants a filled silhouette; made *-sil.png (fill_holes) from the line art.
- 17:22:24 `[{"command":"group","op":"set","name":"nose","from":{"box":{"min":[-0.001,0,1.0],"max":[2,1.3,2.5]}}},{"command":"group","op":"set","name":"cabin","from":{"box":{"min":[-0.001,0,-1.1],"max":[2,1.3,1.0]}}},{"command":"group","op":"set","name":"deck","from":{"box":{"min":[-0.001,0,-2.4],"max":[2,1.3,-1.1]}}},{"command":"group","op":"list"}]`
- 17:22:31 `[{"command":"group","op":"lock","names":["nose"]},{"command":"select_mode","mode":"vertex"},
{"command":"select","by":"box","min":[-0.001,0,2.4],"max":[2,1.3,2.55]},{"command":"select_scale","factor":[0.542,0.3155,1],"pivot":[0,0.09,2.476]},
{"command":"select","by":"box","min":[-0.001,0,2.15],"max":[2,1.3,2.27]},{"command":"select_scale","factor":[0.712,0.479,1],"pivot":[0,0.09,2.211]},
{"command":"select","by":"box","min":[-0.001,0,1.88],"max":[2,1.3,2.0]},{"command":"select_scale","factor":[0.878,0.569,1],"pivot":[0,0.09,1.945]},
{"command":"select","by":"box","min":[-0.001,0,1.62],"max":[2,1.3,1.74]},{"command":"select_scale","factor":[0.967,0.634,1],"pivot":[0,0.09,1.68]},
{"command":"select","by":"box","min":[-0.001,0,1.35],"max":[2,1.3,1.47]},{"command":"select_scale","factor":[0.977,0.686,1],"pivot":[0,0.09,1.415]},
{"command":"select","by":"box","min":[-0.001,0,1.09],"max":[2,1.3,1.21]},{"command":"select_scale","factor":[0.974,0.776,1],"pivot":[0,0.09,1.149]},
{"command":"group","op":"unlock"}]`
- 17:22:40 `[{"command":"group","op":"lock","names":["cabin"]},
{"command":"select","by":"box","min":[-0.001,0,0.82],"max":[2,1.3,0.95]},{"command":"select_scale","factor":[0.961,0.863,1],"pivot":[0,0.09,0.884]},
{"command":"select","by":"box","min":[-0.001,0,0.55],"max":[2,1.3,0.68]},{"command":"select_scale","factor":[0.952,0.935,1],"pivot":[0,0.09,0.619]},
{"command":"select","by":"box","min":[-0.001,0,0.29],"max":[2,1.3,0.42]},{"command":"select_scale","factor":[0.949,0.986,1],"pivot":[0,0.09,0.353]},
{"command":"select","by":"box","min":[-0.001,0,0.02],"max":[2,1.3,0.15]},{"command":"select_scale","factor":[0.952,1.011,1],"pivot":[0,0.09,0.088]},
{"command":"select","by":"box","min":[-0.001,0,-0.24],"max":[2,1.3,-0.11]},{"command":"select_scale","factor":[0.959,1.011,1],"pivot":[0,0.09,-0.177]},
{"command":"select","by":"box","min":[-0.001,0,-0.51],"max":[2,1.3,-0.38]},{"command":"select_scale","factor":[0.988,0.998,1],"pivot":[0,0.09,-0.443]},
{"command":"select","by":"box","min":[-0.001,0,-0.77],"max":[2,1.3,-0.64]},{"command":"select_scale","factor":[0.995,0.975,1],"pivot":[0,0.09,-0.708]},
{"command":"select","by":"box","min":[-0.001,0,-1.04],"max":[2,1.3,-0.91]},{"command":"select_scale","factor":[0.998,0.935,1],"pivot":[0,0.09,-0.973]},
{"command":"group","op":"unlock"},
{"command":"group","op":"lock","names":["deck"]},
{"command":"select","by":"box","min":[-0.001,0,-1.31],"max":[2,1.3,-1.18]},{"command":"select_scale","factor":[0.999,0.901,1],"pivot":[0,0.09,-1.239]},
{"command":"select","by":"box","min":[-0.001,0,-1.57],"max":[2,1.3,-1.44]},{"command":"select_scale","factor":[0.998,0.859,1],"pivot":[0,0.09,-1.504]},
{"command":"select","by":"box","min":[-0.001,0,-1.83],"max":[2,1.3,-1.70]},{"command":"select_scale","factor":[0.970,0.814,1],"pivot":[0,0.09,-1.769]},
{"command":"select","by":"box","min":[-0.001,0,-2.10],"max":[2,1.3,-1.97]},{"command":"select_scale","factor":[0.861,0.766,1],"pivot":[0,0.09,-2.035]},
{"command":"select","by":"box","min":[-0.001,0,-2.4],"max":[2,1.3,-2.2]},{"command":"select_scale","factor":[0.739,0.44,1],"pivot":[0,0.09,-2.3]},
{"command":"group","op":"unlock"}]`
- 17:22:40 `{"command":"save","path":"/workspace/ge-live/car/car-01-stations.json"}`
- 17:22:48 `[{"command":"outline_extract","region":"car-s","path":"/workspace/ge-live/car/refs/side-sil.png","store":true,"blur":1,"open":2,"simplify":2.0,"ignore":[[-1.75,-0.6,-0.95,-0.40],[0.95,-0.6,1.75,-0.40]]},{"command":"outline_extract","region":"car-t","path":"/workspace/ge-live/car/refs/top-sil.png","store":true,"blur":1,"open":2,"simplify":2.0,"ignore":[[1.0,-1.1,1.4,-0.5],[-1.4,-1.1,-1.0,-0.5]]},{"command":"outline_extract","region":"car-f","path":"/workspace/ge-live/car/refs/front-sil.png","store":true,"blur":1,"open":2,"simplify":2.0,"ignore":[[1.02,0.25,1.4,0.6],[-1.4,0.25,-1.02,
- 17:23:33 `[{"command":"group","op":"lock","names":["nose"]},{"command":"select","by":"box","min":[-0.001,0,2.4],"max":[2,1.3,2.55]},{"command":"select_scale","factor":[1,0.2,1],"pivot":[0,0.42,2.476]},{"command":"group","op":"unlock"},{"command":"group","op":"lock","names":["deck"]},{"command":"select","by":"box","min":[-0.001,0,-2.4],"max":[2,1.3,-2.2]},{"command":"select_scale","factor":[1,0.2,1],"pivot":[0,0.53,-2.3]},{"command":"group","op":"unlock"},{"command":"select","by":"box","min":[-0.001,0.0,-2.2],"max":[2,0.095,2.3]},{"command":"select_move","delta":[0,0.038,0]}]`
- 17:27:49 `{"command":"save","path":"/workspace/ge-live/car/car-02-warp-top.json"}`
- 17:28:19 `[{"command":"select_mode","mode":"edge"},{"command":"select","by":"box","min":[-0.01,0.1,2.2],"max":[0.01,0.37,2.5]},{"command":"selection_inspect"},{"command":"select_loop_cut","cuts":2},{"command":"select_mode","mode":"edge"},{"command":"select","by":"box","min":[-0.01,0.1,-2.31],"max":[0.01,0.5,-2.0]},{"command":"selection_inspect"}]`
- 17:28:24 `[{"command":"group","op":"unlock"},{"command":"select_mode","mode":"edge"},{"command":"select","by":"box","min":[-0.01,0.1,2.2],"max":[0.01,0.37,2.5]},{"command":"select_loop_cut","cuts":2},{"command":"select_mode","mode":"edge"},{"command":"select","by":"box","min":[-0.01,0.1,-2.31],"max":[0.01,0.5,-2.0]},{"command":"selection_inspect"}]`
- 17:28:34 `[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"sphere","center":[0.279,0.354,2.476],"radius":0.02},{"command":"select","by":"sphere","center":[0.3665,0.128,2.2107],"radius":0.02,"op":"add"},{"command":"select_mode","mode":"edge"},{"command":"selection_inspect"}]`
- 17:28:38 `[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"sphere","center":[0.279,0.354,2.476],"radius":0.007},{"command":"select","by":"sphere","center":[0.3665,0.128,2.2107],"radius":0.007,"op":"add"},{"command":"select_mode","mode":"edge"},{"command":"select_loop_cut","cuts":2},{"command":"selection_inspect"}]`
- 17:28:47 `[{"command":"group","op":"live_mirror","axis":"off"},{"command":"select_mode","mode":"vertex"},{"command":"select","by":"sphere","center":[0.279,0.354,2.476],"radius":0.007},{"command":"select","by":"sphere","center":[0.3665,0.128,2.2107],"radius":0.007,"op":"add"},{"command":"select_mode","mode":"edge"},{"command":"select_loop_cut","cuts":2},{"command":"group","op":"live_mirror","axis":"x","keep":"+","weld":0.002},{"command":"check"}]`
- 17:28:53 `[{"command":"group","op":"live_mirror","axis":"off"},{"command":"select_mode","mode":"vertex"},{"command":"select","by":"sphere","center":[0.375,0.442,-2.3],"radius":0.007},{"command":"select","by":"sphere","center":[0.437,0.128,-2.0347],"radius":0.007,"op":"add"},{"command":"select_mode","mode":"edge"},{"command":"select_loop_cut","cuts":2},{"command":"group","op":"live_mirror","axis":"x","keep":"+","weld":0.002},{"command":"describe"}]`
- 17:29:00 `[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[-0.001,0,2.368],"max":[2,1.3,2.408]},{"command":"selection_inspect"}]`
- 17:29:00 `[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[-0.001,0,2.279],"max":[2,1.3,2.319]},{"command":"selection_inspect"}]`
- 17:29:00 `[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[-0.001,0,-2.1430000000000002],"max":[2,1.3,-2.103]},{"command":"selection_inspect"}]`
- 17:29:00 `[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[-0.001,0,-2.232],"max":[2,1.3,-2.192]},{"command":"selection_inspect"}]`
- 17:29:11 `[{"command":"select_mode","mode":"vertex"},
{"command":"select","by":"box","min":[-0.001,0,2.45],"max":[2,1.3,2.5]},{"command":"select_scale","factor":[0.09,1,1],"pivot":[0,0.4,2.476]},
{"command":"select","by":"box","min":[-0.001,0,2.37],"max":[2,1.3,2.41]},{"command":"select_scale","factor":[0.51,1.8,1],"pivot":[0,0.477,2.388]},
{"command":"select","by":"box","min":[-0.001,0,2.28],"max":[2,1.3,2.32]},{"command":"select_scale","factor":[0.902,1.276,1],"pivot":[0,0.534,2.299]},
{"command":"select","by":"box","min":[-0.001,0,-2.14],"max":[2,1.3,-2.10]},{"command":"select_scale","factor":[0.925,1.149,1],"pivot":[0,0.2327,-2.123]},
{"command":"select","by":"box","min":[-0.001,0,-2.23],"max":[2,1.3,-2.19]},{"command":"select_scale","factor":[0.771,1.65,1],"pivot":[0,0.3373,-2.212]},
{"command":"select","by":"box","min":[-0.001,0,-2.32],"max":[2,1.3,-2.28]},{"command":"select_scale","factor":[0.13,1,1],"pivot":[0,0.5,-2.3]}]`
- 17:29:15 `{"command":"save","path":"/workspace/ge-live/car/car-02-ends.json"}`
- 17:29:40 `[{"command":"world_to_pixel","region":"car-t","point":[0,0.568,2.476]},{"command":"world_to_pixel","region":"car-t","point":[0.5,0.568,0]},{"command":"world_to_pixel","region":"car-s","point":[0,0.568,2.476]}]`
- 17:29:42 `[{"command":"world_to_pixel","region":"car-t","points":[[0,0.568,2.476],[0.5,0.568,0]]},{"command":"world_to_pixel","region":"car-s","points":[[0,0.568,2.476],[0,0.568,0]]}]`
- 17:29:54 `[{"command":"region_set","name":"car-t","center":[0,0.568,0],"radius":3.0025,"yaw":0,"pitch":90,"reference":"/workspace/ge-live/car/refs/top-lines.png","crop":[0,0,1,1]},{"command":"world_to_pixel","region":"car-t","points":[[0,0.568,2.476],[0.5,0.568,0]]},{"command":"outline_extract","region":"car-t","path":"/workspace/ge-live/car/refs/top-sil.png","store":true,"blur":1,"open":2,"simplify":2.0,"ignore":[[1.0,0.5,1.4,1.1],[-1.4,0.5,-1.0,1.1]]}]`
- 17:30:05 `{"command":"outline_extract","region":"car-t","path":"/workspace/ge-live/car/refs/top-sil.png","store":true,"blur":1,"open":2,"simplify":2.0,"ignore":[[1.0,-1.1,1.4,-0.5],[-1.4,-1.1,-1.0,-0.5]]}`
- top region needs pitch +90 for a view from above with nose at screen bottom (pitch -90 maps +z to screen top, i.e. a view from below, x right): [A]/[W] sign convention undocumented; found by world_to_pixel.
- 17:30:36 `[{"command":"group","op":"lock","names":["cabin"]},{"command":"select_mode","mode":"vertex"},
{"command":"select","by":"box","min":[-0.001,0.98,0.85],"max":[2,1.3,0.92]},{"command":"select_scale","factor":[0.74,1,1],"pivot":[0,0.99,0.884]},
{"command":"select","by":"box","min":[-0.001,1.055,0.58],"max":[2,1.3,0.66]},{"command":"select_scale","factor":[0.64,1,1],"pivot":[0,1.06,0.619]},
{"command":"select","by":"box","min":[-0.001,1.11,0.31],"max":[2,1.3,0.39]},{"command":"select_scale","factor":[0.54,1,1],"pivot":[0,1.12,0.353]},
{"command":"select","by":"box","min":[-0.001,1.135,0.05],"max":[2,1.3,0.13]},{"command":"select_scale","factor":[0.476,1,1],"pivot":[0,1.14,0.088]},
{"command":"select","by":"box","min":[-0.001,1.135,-0.22],"max":[2,1.3,-0.14]},{"command":"select_scale","factor":[0.473,1,1],"pivot":[0,1.14,-0.177]},
{"command":"select","by":"box","min":[-0.001,1.12,-0.48],"max":[2,1.3,-0.40]},{"command":"select_scale","factor":[0.5,1,1],"pivot":[0,1.13,-0.443]},
{"command":"select","by":"box","min":[-0.001,1.10,-0.75],"max":[2,1.3,-0.67]},{"command":"select_scale","factor":[0.594,1,1],"pivot":[0,1.1,-0.708]},
{"command":"select","by":"box","min":[-0.001,1.055,-1.01],"max":[2,1.3,-0.93]},{"command":"select_scale","factor":[0.71,1,1],"pivot":[0,1.06,-0.973]},
{"command":"group","op":"unlock"},{"command":"group","op":"lock","names":["deck"]},
{"command":"select","by":"box","min":[-0.001,1.02,-1.28],"max":[2,1.3,-1.20]},{"command":"select_scale","factor":[0.84,1,1],"pivot":[0,1.03,-1.239]},{"command":"group","op":"unlock"}]`
- 17:31:17 `[{"command":"group","op":"lock","names":["cabin"]},{"command":"select_mode","mode":"vertex"},
{"command":"select","by":"box","min":[-0.001,0.81,0.58],"max":[2,0.86,0.66]},{"command":"select_scale","factor":[0.92,1,1],"pivot":[0,0.83,0.619]},
{"command":"select","by":"box","min":[-0.001,0.85,0.31],"max":[2,0.90,0.39]},{"command":"select_scale","factor":[0.92,1,1],"pivot":[0,0.87,0.353]},
{"command":"select","by":"box","min":[-0.001,0.87,0.05],"max":[2,0.92,0.13]},{"command":"select_scale","factor":[0.92,1,1],"pivot":[0,0.89,0.088]},
{"command":"select","by":"box","min":[-0.001,0.87,-0.22],"max":[2,0.92,-0.14]},{"command":"select_scale","factor":[0.92,1,1],"pivot":[0,0.89,-0.177]},
{"command":"select","by":"box","min":[-0.001,0.86,-0.48],"max":[2,0.91,-0.40]},{"command":"select_scale","factor":[0.92,1,1],"pivot":[0,0.88,-0.443]},
{"command":"select","by":"box","min":[-0.001,0.84,-0.75],"max":[2,0.89,-0.67]},{"command":"select_scale","factor":[0.92,1,1],"pivot":[0,0.86,-0.708]},
{"command":"group","op":"unlock"}]`
- 17:31:31 `[{"command":"group","op":"lock","names":["deck"]},{"command":"select_mode","mode":"vertex"},
{"command":"select","by":"box","min":[-0.001,0.97,-1.57],"max":[2,1.3,-1.44]},{"command":"select_scale","factor":[0.75,1,1],"pivot":[0,0.99,-1.504]},
{"command":"select","by":"box","min":[-0.001,0.93,-1.83],"max":[2,1.3,-1.70]},{"command":"select_scale","factor":[0.86,1,1],"pivot":[0,0.94,-1.769]},
{"command":"group","op":"unlock"}]`
- 17:32:02 `[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[-0.001,0,-2.32],"max":[2,1.3,-2.28]},{"command":"select_scale","factor":[1,5.5,1],"pivot":[0,0.5,-2.3]},{"command":"select_move","delta":[0,0.16,0.065]}]`
- tail cap pulled in to z=-2.235 with a tall face: the blueprint tail is a near-vertical panel plus a thin lower lip; one ring spacing cannot hold both (too little geometry [G]).
- 17:32:16 `{"command":"save","path":"/workspace/ge-live/car/car-03-blockout.json"}`
- 17:32:17 `{"command":"group","op":"info","name":"cabin"}`
- 17:32:23 `[{"command":"group","op":"lock","names":["cabin"]},{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[-0.001,0,1.9],"max":[2,1.3,2.0]},{"command":"select_move","delta":[0,0.05,0]}]`
- 17:32:23 `[{"command":"group","op":"list"}]`
- 17:32:23 `[{"command":"group","op":"unlock"},{"command":"select","by":"box","min":[-0.001,0.5,0.0],"max":[2,1.3,0.2]},{"command":"selection_inspect"}]`
- 17:32:30 `[{"command":"group","op":"lock","names":["cabin"]}]`
- 17:32:31 `[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[-0.001,0,1.9],"max":[2,1.3,2.0]},{"command":"select_move","delta":[0,0.05,0]}]`
- 17:32:31 `[{"command":"select","by":"box","min":[-0.001,0,1.9],"max":[2,1.3,2.0]},{"command":"selection_inspect"}]`
- 17:32:31 `{"command":"group","op":"unlock"}`
- 17:32:53 `{"command":"save","path":"/workspace/ge-live/car/car-paused.json"}`

## Burst 2 summary (stages and findings)
Saved: car-00-lattice, car-01-stations, car-02-warp-top (superseded, spiked ends), car-02-ends, car-03-blockout, car-paused.
Outline deviation at car-03/paused (mm, p95 / max; wheels and mirrors ignored): side 58.6/168, top 39.1/180, front 32.6/102, rear 81.4/149. Target of 15 p95 NOT reached.
Sheet: /workspace/ge-live/car/renders/sheet-s11.png (4 view edge overlays + 3/4 + wire).

Groups and lock on this hard-surface model:
- Group lock enforced: a rewire (loop cut) touching locked faces is refused with a clear message, and the refusal rolled back the whole batch including an unlock in the same batch. Group-scoped scaling of station rings (nose / cabin / deck) worked as intended.
- A position edit on a fully locked selection is NOT refused: the reply reports a moved selection centroid but the revision does not bump and positions are unchanged (verified with a re-inspect). Silent no-op; the reply should say nothing moved / refuse. [W]
- Live mirror: loop cuts across the mid-plane are refused while it is on ("would delete or rewire a face that is entirely locked"). Workaround that works: group live_mirror axis off, cut, group live_mirror axis x keep + (354 verts, check clean). A mirror-safe loop cut is a missing capability. [W]
- Mirror after undo: the active lock set can come back after mesh.doc_undo (lock state is part of the undone state); a refused cut after an undo was caused by that. [W]
- conform_warp on the lattice: side and front views reported a constant 1204 / 627 mm "no edge within reach" for every sample while OD scored them 100 to 200 mm, and the round pulled the nose and tail cap vertices into spikes. Not usable for a box lattice with flat end caps; undone. [W/G]
- Top region: pitch +90 is the view from above (nose at screen bottom); pitch -90 maps +z to screen top. Found with world_to_pixel; wrong sign cost two scoring rounds. [A]
- Tail: blueprint is a near-vertical panel plus a thin lower lip, plan view is a round end: side and top want contradicting end rings at this ring spacing (too little geometry [G]).
- Vehicle code not yet located (next burst: search crates/physics and the PR #201 vehicle demo).
