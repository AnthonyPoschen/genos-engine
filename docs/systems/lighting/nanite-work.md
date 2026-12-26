# Reduce lighting work in Genos

## Decision and limits

Spend less CPU and GPU time on the same presented frame. Test one change at a time against the last accepted build. The initial target is 25% less time between the G-buffer and the end of lighting. That interval includes volumetrics. Record actual results even if a change misses the target. Keep a faster path only when the complete workload supports it. Save a rejected experiment as a patch with the measurements so it can be repeated.

At engine revision 28b64432 the three Windows fly-ins under Wine on an RTX 4070 averaged 6.08 ms in this interval and 8.94 ms for the GPU frame. These are samples 120 through 179 from each profile. They motivate this work. Use fresh native measurements for decisions. The 149,408 landscape casters included a median 126 changed placements. Cross-check CPU time across packing and field updates together.

## Order and acceptance checks

1. **Profile without waiting.** Read the cone timestamp range for the completed flight after its normal fence. Record startup separately, all 19 steady stages, frame collection index and flight. Avoid an idle call. Check coverage, valid deltas and overhead against the same sequence without the added reads. Retain the existing GPU total for comparisons.
2. **Share change detection.** Reuse the geometry traversal or its exact pose data for the lighting instance trees. Preserve hidden objects, direct public edits, changes outside the view, scene replacement and alternate draws. Fall back to the complete scan when the input cannot be tracked. Measure CPU packing plus fields and check moving shadows.
3. **Classify visible work.** Use final surface validity across the 8 by 8 tiles used by Nanite. Account for legacy draws and the scope projection. Skip a tile or a work item only when its output is known. Include the cost of producing and reading any metadata. Check sky, silhouettes, thin surfaces and transitions.
4. **Deduplicate probe requests.** Combine identical requests within a tile before global insertion. Include level, cell, face and screen ownership. Preserve both levels in blends and keep individual requests on collisions or overflow. Compare insertion, downstream tracing and the complete frame. Check thin walls and turns.
5. **Reject impossible shadow intersections.** Test conservative broad phase rejection before detailed landscape traversal. Include objects outside the camera, moved instances, contact offsets and origins in the scope. Retain exact ray tests on uncertainty. Check shared traversal cost as well as sun and resolve. Look for detached shadows and light leaks.
6. **Reuse cooked acceleration data.** Identify data in the cooked hierarchy that bounds the actual lighting triangles. Prefer existing records. Use a fallback for missing, stale, transformed or incompatible data. Compare preparation time, resident memory and file size. Verify source and cooked lighting agree.
7. **Adapt detail and reuse.** Use projected demand and existing temporal controls. Preserve fine detail near discontinuities and during aiming, camera turns and motion. Reject approximations that change lighting or introduce lag. Compare steady and moving views and check first-frame coverage.

## Measurement and visual protocol

Use the release renderer with the NVIDIA Vulkan driver. Keep the executable, profile log, rendered images and per-stage patch for each variant under the local evidence directory. Run the same resolution and settings within each pair. Separate startup and settled samples. Repeat matched trials and report spread. Consider the effect of GPU clocks, frame caps and streaming. Compare like camera poses for quality. Inspect actual saved images and compare to repeat noise. Exercise existing cone stability, moving shadow and scope checks. A fly-in alone cannot prove exact pixel equality because simulation time varies. Keep the full cost of extra preparation or dispatches in the total. Repeat mixed or marginal results before enabling a change.

Only the rendering client uses these results. There is no replicated state, authority change, prediction or rollback. Ordering differences must preserve visible lighting. Headless servers do no lighting work.

## Progress and evidence

Update this section after each experiment. The next experiment starts from the last accepted change.

### 1. Completed flight profiling

The release game now writes a CONE_MS line next to GPU_MS with the same collected_at and slot. The pass names follow CONE_STAGE_NAMES. A flight recorded before the field was ready contains only startup_direct. The live profile uses the normal fence, while the existing interactive diagnostic can still wait for a single sample.

Native Linux, RTX 4070, 1366 by 768, 360 frames per launch, ae-game --performance-profile --frames 360. Coverage went from zero to 358 rows for 358 GPU samples. There were 190 startup and 168 complete rows and no malformed range. In frames 260 to 360 the GPU lighting median was 6.694 ms before and 5.197 ms after. The camera reached different points in the fly-in, so this does not establish a speedup or isolate overhead. The after run spent median 1.788 ms in shade, 1.377 in resolve, 0.597 in fill and 0.123 in insert. No rendering code changed.

For fixed poses, the local lighting_work example imports the cooked Humvee body as a landscape in a walled scene with one lamp, with and without a sun. High lighting, 1280 by 720, 220 frames per view. Turn away for frames 150–159 and capture frames 149, 160 and 219. Use samples 70–145 and 190–215 for settled timings. Images show the wall, body panels, ground contact and cast shadow. The body fixture has no wheels. Keep the measurements separate from game timings.

### 2. Share the geometry walk — accepted

The scan visits each object before any camera rejection. It produces a one-use placement key only if every caster matched in order. A changed layout, missing object or separate upload falls back to the original scan. A public object edit is still observable. This removes a second walk over cold objects. It still compares all poses.

Native game frames 120–360, pack plus movers plus fields, median and p95 in ms. Separate scan 4.367 and 11.024, fused 3.639 and 12.652. Both detected 126 changes. A repeat was interrupted at 124 frames during memory pressure. Camera variation prevents a tail latency claim. In a release test with 149,408 triangle placements and 126 visibility changes per iteration, 100 alternating pairs after 10 warm-ups compared both paths on the same world. The median fell from 2.046 to 1.869 ms and p95 from 2.428 to 2.147 ms. Every key matched. All three landscape unit tests passed, including pose, visibility and layout changes. All six fixed-camera images were identical. See cpu.rs, cpures and diff2q in the evidence.

### 3. Classify surface tiles — rejected

Use final Nanite and legacy G-buffer distances so a tile with one valid surface still runs the full resolve. Check all 64 pixels before populating the shared gather cache. The two barriers and atomic flag cost as much as the skipped work. Three alternating runs per build gave resolve medians of 0.644–0.648 ms before and 0.648–0.650 after. GPU frame medians were 5.476–5.809 and 5.397–5.579. The small frame difference was within run variation. The fixed views retained the ground shadow and bright edge of the roof. Maximum normalized RMSE across the first pair was 0.000054. No shader change retained. See 3.patch, results3, diff3x and pair3x.jpg.

### 4. Deduplicate probe requests — rejected

A 128-entry shared table per 8 by 8 workgroup used the exact nonzero neighbour key. Collisions followed the old lookup. Own requests kept the counted and uncounted paths. Three runs per build increased insertion from 0.1167–0.1178 to 0.1403–0.1406 ms. Median GPU frames spanned 5.650–5.885 and 5.665–5.870 ms. The extra shared atomics outweighed any lookup savings on this GPU. The first pair matched at all six checkpoints. See 4.patch, results4 and pair4x.jpg.

### 5. Reject individual instance misses — rejected

Split each static multi-instance leaf into one world box per instance. A ray can skip the inverse transform and local tree for each miss. All camera-independent casters remain, movers retain their existing tree and no triangle precision changes. Across six runs per build the median resolve range improved from 0.645–0.654 to 0.613–0.619 ms. Fill improved from 0.315–0.339 to 0.287–0.312 ms. The first three-run median frame went from 5.495 to 5.897 ms. The repeat went from 5.585 to 5.758 ms. Distributions overlap, but neither set demonstrates a full-frame win. Keep the smaller original hierarchy. The first six paired images were identical. See 5.patch, results5, results5a and pair5x.jpg.

### 6. Cook exact triangle splits — accepted

Nanite LOD group bounds can describe quantized replacement geometry. The lighting tree needs the original triangle order and positions. Store the exact source permutation and preorder leaf sizes once per primitive with at least 128 faces in a BVH1 suffix of the GCR4 scene. No duplicated vertices or bounds. The cook settings stamp changes so the next cook refreshes previous assets. Older GCR4 files load in the updated runtime. Ship updated readers with new files. An older reader rejects the suffix.

The importer keys on expanded local positions. A missing record, edited or split mesh or invalid tree takes the full builder. Even on a hit the mesh code validates the permutation and tree and derives every box from current vertices. Retained topology payload is capped at 64 MiB per process. Cache pressure can cause rebuilds. The mesh test checks a refit, moved point, duplicate index and truncated tree. The updated cooker reported Cooked then UpToDate on a second run.

Native release, Humvee body as landscape, three processes per variant in alternating order, eight imports each. Median and p95 for add_landscape fell from 39.497/42.972 to 16.764/23.646 ms. Including runtime load they fell from 114.933/134.197 to 92.087/115.541 ms. Maximum process high water rose from 171,028 to 180,736 KiB. File size rose from 7,560,525 to 7,854,129 bytes. This is an import win for this asset, not a frame time estimate. All six pilot images matched. In the final run normalized RMSE was at most 0.000245, within observed repeat variation. Roof, windows, body shading, contact shadows and lamp falloff remained consistent. See fprepold, fprepnew, frssold, frssnew, diff6fnew, pair6fnew.jpg and refit.

### 7. Adaptive coarse lighting updates — rejected

Double the time between traces for cascades 2–4 only when the view planes and geometry are unchanged, the field and lights have settled, and no moving proxy or scope requires detail. Keep all fine samples. At the turn the renderer resumes its normal period. Three runs per build reduced trace2 from 0.075–0.076 to 0.065 ms and trace3 from 0.067–0.070 to 0.059–0.061 ms. The full lighting median went from 4.144 to 4.155 ms. GPU frame medians ranged from 5.694 to 6.095 before and 5.681 to 5.752 after. The first six images matched, including the return frame. The small change in coarse work did not demonstrate a net lighting win worth risking history lag. Keep the previous cadence. See 7.patch, results7, diff7x and pair7x.jpg.

## Repeat the comparison

The [experiment files](experiments/nanite/) belong to this record. Each numbered patch starts from the retained code. Apply one at a time in a disposable checkout. For the original comparison, copy the same fixtures into a checkout of 28b64432. The output path and input model are arguments to the local fixture. Create the output directory first. Use absolute paths.

```sh
mkdir -p crates/render/examples
cp docs/systems/lighting/experiments/nanite/lighting_*.rs crates/render/examples/
cargo build --locked --release -p genos-render --examples
target/release/examples/lighting_work "$out" "$model" --performance-profile > "$out/log"
target/release/examples/lighting_prepare "$model"
```

Use the Assault Element assets/vehicles/humvee/body.gcook fixture. To measure stage 6, copy its original GLB into a temporary directory and use the updated genos-cook --sidecar on that copy. Use a separate process for each input so the topology cache cannot cross over. For the CPU comparison append cpu.rs to crates/render/src/landscape.rs in a disposable checkout and run `cargo test --locked --release -p genos-render --lib measure_scan -- --nocapture`. Each pair compares the same state before committing the changes to the resident tree.

Each GPU pair uses the order A B B A A B. Each run produces two views and 438 completed timestamp ranges. Group samples by the IMPORT_US line. Count RENDER_US records from one within each group. Compare GPU observations after counts 70–145 and 190–215 inclusive. Report the middle sample of the sorted observations for each launch, then the range and median of the three launch medians. Small differences at this scale can be run variation. Convert raw buffers with `magick -size 1280x720 -depth 8 bgra:input.bgra -alpha off output.png`. Compare matching captures using `magick compare -metric RMSE before.png after.png null:`. The two rows per build show sun plus lamp and lamp alone.

## Verification

- A fresh archive of 28b64432 and the stage 1 build produced GPU median ranges of 5.701–5.761 and 5.642–5.859 ms. Lighting medians spanned 4.143–4.262 and 4.146–4.237 ms. The first six images were identical. This check cannot resolve a small profiling overhead.
- The retained engine passed all 31 active tests in cone_moving_shadow, cone_stability and scope_picture with one ignored measurement. These include the rolling wheel, a moving light, room walls, camera turns, lens magnification and ADS transitions.
- From the Assault Element root the rebuilt release editor rendered the old and new standalone models at 1280 by 720 after 64 frames. The two images had normalized RMSE 0.0000271. The door edges, roof and body panels stayed aligned.
- Clippy reports the same eleven renderer errors at baseline and after the changes. The errors include casts, similar names and a pre-existing expect. No lint policy changed.

## Final decision

Keep stages 1, 2 and 6. The runtime reports completed lighting work, shares pose comparisons with geometry packing and can load cooked triangle splits. Stages 3, 4, 5 and 7 remain isolated experiments. The 25% GPU lighting target was not reached. The next investigation should measure the gather and fallback fill at game scale. Shortening the trace period or counting fewer requests in isolation does not establish a frame saving.

### Original and retained builds

Compare 28b64432 with the old GCR4 against the retained renderer with the newly cooked asset. Both ran under native Linux on the RTX 4070. Each build completed three 440-frame runs with 438 GPU samples per run. Other build or test processes overlapped part of this comparison and the first original run was slower. These results do not establish a GPU improvement.

| Time in ms | Original run medians | Retained run medians |
| --- | --- | --- |
| GPU frame | 7.149, 5.598, 5.488 | 5.641, 5.553, 5.710 |
| Lighting including volumetrics | 5.273, 4.104, 4.031 | 4.089, 3.946, 4.134 |

Fifteen of eighteen matched captures were identical. The other three were daytime frames with normalized RMSE between 0.000019 and 0.006880. The largest variation was at the wall, also seen on a repeat of the same build (0.006882). All six final settled frames matched. No visible loss was apparent in the inspected shadows or body detail. The fixture does not cover every game map or GPU.

Raw local evidence lives under `genos-debug/lighting-work/` in the engine checkout. Use `resultsend`, `pair6fend6{a,b,c}.jpg` and the matching `diff` files for the final comparison. The workspace build succeeded with the existing audio-check manifest warning. The cooker, loader, packager and mesh suites passed 188 tests. The renderer passed 333 library tests.

The separate Assault Element suite was interrupted before completion in both debug and release runs. The debug log records 192 passing library tests and no failure before interruption. These partial logs are game_final and game_done.

## Assault Element follow-up: gather and fill

Measure the actual packaged Long Rise world on the RTX 4070. Use the same game process, world, camera, lighting settings and resident assets across variants. Alternate pipelines in blocks after settling and allow for the timestamp delay. Compare shade, fill, combined cost, total lighting and GPU frame time. Inspect matched captures and same-build repeats. Preserve all rays, lamp selection, material rules and coverage. Reject changes that trade quality for time or shift cost into another pass.

1. Test exiting before direction integration when no probe can contribute. Keep lamp collection, blend weights, diagnostics and occlusion rules.
2. Test removing hidden probes from the inner loop. Keep surviving samples in order.
3. Test avoiding near landscape reads where a fully resident distant sample has all the blend weight. Keep partial coverage and edge fallbacks.
4. Compare the strongest candidates in the game, check frame tails and image differences, run graphics tests and record the decision here.

### Measurement setup

Use a temporary comparison build of ae-game with the cooked-only Long Rise content, native Linux RTX 4070, 1366 by 768. Freeze the world after fly-in. Render three directions at the same point, yaw 0, 1.6 and 3.2 radians with pitch −0.14. Use 26-frame blocks and discard the first six samples of each block for delayed timestamps and settling. Read back the final frame. Streaming may still change a block. The initial harness accidentally replaced a comment instead of a shader include. The SPIR-V checksums exposed the duplicate code. Discard all of those timings. Verify each distinct binary before comparing variants.

### Confirmed costs

The first valid run used 500 game frames before the replay. All seven gather binaries and all seven fill binaries had distinct checksums. The middle original block separates the forward and reverse sequence of three candidates.

| Candidate | Median gather + fill (ms) | Median GPU frame (ms) |
| --- | ---: | ---: |
| Original | 2.915 | 8.577 |
| Stop when the probe list is empty | 2.953 | 8.602 |
| Also compact hidden probes | 2.969 | 8.692 |
| Read distant coverage first past 12 m | 3.025 | 8.705 |

Reject all three. In separate diagnostic blocks removing lamp shadow traversal reduced gather plus fill to 0.355 ms. Removing probe integration yielded 3.141 ms. Forcing full landscape coverage yielded 2.965 ms. These are diagnostic substitutions with different output and fewer samples. They identify point-lamp visibility as the next target.

### Point-lamp traversal

Preserve the origin at the lamp, ray direction, offscreen and moving geometry, leaf order, trim fade, near cutoff and exact triangle intersection. Test six variants in forward then reverse order with original blocks at the start, middle and end. Compare skipping branches, descending to the next leaf before testing a mesh, flattening the two levels of traversal, early count reads and two variants specialized for the zero local ray origin. Check distinct binaries and compare original repeats before making a decision.

The six-way screen ran after 550 frames. All fourteen pass binaries were distinct. Each candidate had 120 samples against 180 original samples.

| Traversal | Median gather + fill (ms) | GPU frame median (ms) |
| --- | ---: | ---: |
| Original | 3.332 | 8.948 |
| Select next node before branching | 3.023 | 8.685 |
| Descend until leaf | 3.715 | 9.284 |
| Single loop for world and mesh nodes | 2.575 | 8.304 |
| Load count early | 3.252 | 8.913 |
| Select next node and specialize origin | 3.171 | 8.847 |
| Descend and specialize origin | 3.876 | 9.847 |

Retest the single loop against the original alone. The screen showed image drift even across original blocks. Allow 140 warm-up frames per direction, then two ABBA cycles of 26 frames with six discarded per block. Repeat from a fresh launch. Require gains across directions and compare each capture with its adjacent original and repeats. Check the integrated shader and the moving-shadow, stability and scope suites before accepting it.

### Decision after the two matched runs

Keep the single loop for point lamps. Each ray keeps its position in the world tree while it visits the current instance's triangle tree. The GPU can test both kinds of box in the same instruction sequence. Skip retired instances, finish the last mesh even when the world cursor reaches the end and return on the first blocker. The lamp remains the ray origin. Sun and diffuse rays retain the nested traversal and their separate origin offsets. No extra buffers, reduced resolution, ray limits or changes to probe weights.

The two launches reached the same position (−12242.728, 208.716, −16364.544) after 550 frames. The first was daylight and the second was dark. Compare within each launch. Both used the same cooked content. Each shader had 80 samples per view per launch. The table pools 480 samples per shader. Times are GPU milliseconds. Sum gather and fill on each frame before computing percentiles.

| Stage | Before median | After median | Before p95 | After p95 |
| --- | ---: | ---: | ---: | ---: |
| Gather | 1.537 | 1.414 | 2.364 | 2.127 |
| Fill | 1.357 | 0.918 | 2.081 | 1.561 |
| Gather + fill | 2.879 | 2.336 | 4.161 | 3.173 |
| Lighting | 5.898 | 5.340 | 7.131 | 6.530 |
| GPU frame | 8.370 | 7.730 | 9.609 | 8.767 |

| Median gather + fill | Yaw 0 | Yaw 1.6 | Yaw 3.2 | All directions |
| --- | ---: | ---: | ---: | ---: |
| Daylight | 3.443 → 2.570 | 2.274 → 2.216 | 2.743 → 2.236 | 2.783 → 2.329 |
| Dark | 3.579 → 2.454 | 2.515 → 2.256 | 2.851 → 2.301 | 2.920 → 2.336 |

Fill made the largest contribution. Gather alone rose from 1.425 to 1.486 ms in daylight and fell from 1.589 to 1.376 ms in darkness. Combined work fell 18.9%, lighting fell 9.5% and the GPU frame fell 7.6%. The original 25% lighting target remains open. This fixed-camera test does not establish Windows performance, CPU frame time or turning behaviour. Test those separately before predicting player FPS.

### Visual checks and reproduction

Across the two ABBA cycles per direction, 16 of 24 adjacent original and candidate pairs matched pixel for pixel. The largest normalized RGB image RMSE was 0.00100242, compared with 0.00100771 between original repeats. Each direction had an exact match in both launches. Inspected the day and night comparisons and the lit hangar crop. No persistent change to light coverage, silhouettes or shadow edges was visible. The comparison swaps only gather and fill. Startup and resolve also call the shared lamp helper in production. Check those paths in the integrated build.

The [experiment patches](experiments/nanite/gather/) follow the table order, numbered from 1 after the original. Use a scratch directory outside the repository with copies of the corresponding shader from 440cb51d. Apply one patch with git apply there. All nine reproduced their test sources byte for byte. For lamp variants substitute the patched landscape_sun.glsl only into the gather include for shade and fill. Never install variants 5 or 6 as general shaders. They assume a zero ray origin. Variant 3 and the cleaned production implementation generate identical gather and fill SPIR-V after stripping debug information and compacting IDs.

Local evidence is under genos-debug/gather-fill. The gamegfa and gamegfb directories hold the screens. The gamegfc and gamegfcr directories hold the two final runs. Use the stats script on both trial.log files together. Suffix 0 is the original and 3 is the selected shader. PNG names encode pose and block. Compare blocks 1–2, 3–4, 5–6 and 7–8, with 1–4 and 5–8 as original controls. The experimental pipelines and replay code stay out of the runtime.

The release game without the harness completed 550 frames with 548 GPU samples and a clean quit. Inspected its Long Rise night capture and the rebuilt release editor's vehicle renders from the game checkout. The workspace built with the existing audio-check manifest warning. All 333 renderer library tests passed. Moving-shadow, stability and scope tests passed 31 checks, with one measurement sweep ignored by design.

## Follow-up on local shadow casters and duplicate fill

Use cc13640a as the new control. The original matched baseline of 5.898 ms gives a 4.424 ms goal. Recheck the control within each experiment. Genos already indexes lamps by the receiver's world cell and separates fixed and moving geometry in both the solid and trim layers. First test clipping the existing hierarchy to each lamp's neighbourhood. Reuse references rather than duplicating triangles. A bounded traversal must fall back to the whole tree on overflow, on a long ray or without a valid index. Include preparation in the measured pass. Match the original order and account for objects moving into or out of the light in the same frame.

Then test exact same-frame reuse when fill requests the pixel already sampled by gather. Preserve unquantized light and all lamp shares. Keep the existing paths for unmatched pixels, debug picks and invalid samples. Measure the extra storage and bandwidth against work saved. Compare isolated variants in alternating order at Long Rise with fixed cameras and judge combined gather and fill, full lighting, frame tails and paired pictures. Reject a slower implementation even if it removes work. Keep shadow ranges, all samples, probe density, cadence and precision fixed.

### Initial comparison

After 550 frames at Long Rise, warm each direction for 140 frames. Run original, variants 1 to 5, original, variants 5 to 1, original. Keep the final 20 of 26 samples per block. The comparison reserves the same scratch space in every block. The first three use one GPU pipeline with different subtree limits. Each prepares up to 62 references per lamp from the current world and moving trees before gather, with a 384-node budget and fallback. The last two use one unquantized record per gather cell.

| Variant | Gather + fill median / p95 (ms) | Lighting median (ms) | GPU frame median / p95 (ms) |
| --- | ---: | ---: | ---: |
| Original | 2.440 / 3.194 | 5.793 | 8.073 / 10.347 |
| Subtrees up to 65,536 words | 2.523 / 3.538 | 5.867 | 8.142 / 9.477 |
| Subtrees up to 8,192 words | 2.671 / 3.376 | 6.072 | 8.241 / 9.386 |
| Subtrees up to 1,024 words | 2.642 / 3.444 | 5.807 | 8.062 / 9.746 |
| Reuse raw irradiance and lamp shares | 2.415 / 3.355 | 5.635 | 7.844 / 10.499 |
| Reuse lamp shares alone | 2.301 / 3.183 | 5.715 | 7.923 / 14.180 |

Reject the lists. Next test a single start offset per light and separate duplicate pixels from other fill work. Read back the queue after captures to check how many pixels qualify. Keep readback outside timed samples.

### Start offsets and split fill queues

The scene has 515 lamps. The first two experiments bounded the index to the first 256, falling back for the rest. The second stored just the first potentially relevant node, then resumed normal traversal. At 16, 32 and 128 metres the median gather and fill costs were 2.347, 2.468 and 2.547 ms against 2.387 ms. A 16 m start saved 0.040 ms in this run. Check all lamps and separate directions before accepting it.

Separating duplicate and ordinary requests at opposite ends of the same queue gave 2.349 ms with seven extra floats per gather cell, or 2.113 ms with four. The latter increased GPU frame p95 from 9.742 to 12.886 ms. Readbacks on control captures showed 0/5,367, 3/2,536 and 7,101/29,345 fill pixels coinciding with a gather sample. At most one group of 32 consecutive pixels consisted entirely of duplicates. The last direction is the important test for actual reuse. Apparent gains in the first two cannot be credited to avoiding duplicate rays.

Test eight direction-dependent start offsets per light for up to 2,048 lights. Separately use the existing packed lamp IDs at the exact same receiver near the camera. A surviving ranked lamp in this range has binary landscape visibility before moving occlusion. Recompute the moving share at full precision instead of reading the quantized value. Keep distant rays and unranked scenes on their original path. Compare using the original and split queues.

### Directional starts and integration

The third screen compared directional start reaches of 16, 32 and 64 m against a 2.384 ms gather and fill control. The medians were 2.313, 2.333 and 2.343 ms respectively. Reusing only the IDs with the existing queue gave 2.339 ms. With the split queue this gave 2.306 ms, but lighting p95 rose from 7.565 to 11.138 ms. Skip the specialized ID-only reconstruction. It depends on the trim fade rule and repeats moving coverage.

Repeat with four blocks of each variant per camera in forward, reverse and shuffled orders. The table shows 300 original and 240 candidate samples per row in milliseconds.

| Change | Gather + fill | Lighting | GPU frame |
| --- | ---: | ---: | ---: |
| Original | 2.386 | 5.654 | 7.924 |
| 16 m directional starts | 2.419 | 5.623 | 7.919 |
| Split queue with lamp shares | 2.216 | 5.696 | 7.890 |
| Starts plus lamp shares | 2.205 | 5.681 | 7.836 |
| Split queue with full sample | 2.182 | 5.666 | 7.947 |
| Starts plus full sample | 2.398 | 5.749 | 8.052 |

The separate preparation dispatch and barrier did not pay for themselves reliably. Move preparation alongside probe insertion so they share a barrier. Retest the complete implementation against the original shaders. Include the insertion cost and total lighting. Use the full sample to avoid all repeated gather work at matching pixels. Reclaim the obsolete voxel lamp hash reservation for both features. The per-probe code has been using the scene grid and the hash producer was no longer dispatched. The hash header now reports zero capacity.

### Integrated result

Keep the bounded directional index and exact sample reuse. At the start of each frame the GPU records eight offsets per indexed lamp. A 16 m segment lies inside the padded half-box in the ray's octant. Walk past disjoint subtrees and descend through overlapping parents until the first possible small subtree, leaf or budget limit. Continue ordinary traversal from there. This skips a prefix, never changes the light's range and makes no assumption that 99% of node visits can be removed. The data costs 64 KiB total. The first 2,048 lamps can use it. Longer rays, higher indices, startup, spotlights and probe-ranked scenes use the original root. On first motion the existing tree update retires the object's fixed references and the moving tree takes over. Neither a per-light copy of the mesh nor a cache invalidation list is required.

When there are more than 16 lights and gather runs below full resolution, reserve seven floats per gather cell. In a ranked landscape store unquantized RGB irradiance and four visibility shares. The current maximum of 4,096 lights fits the 16-bit IDs already in the grid. Only enqueue a reuse request when the exact surface pixel was gathered this frame and is not the diagnostic pick. Resolve appends ordinary requests at the front and exact matches at the back. One append per pixel bounds their sum by the screen size. The existing indirect dispatch processes both ends. Fill still applies the receiver's material, ambient occlusion and specular response. The higher resolution does increase scratch memory with pixel count. At 1366 by 768 and scale two, the cache is 7,343,616 bytes. Removing both old lamp hash reservations saved 288 MiB in this scene. The logged work buffer dropped from 735,024,640 to 440,443,904 bytes, a net saving of 280.9 MiB. This measures the lighting work buffer, not whole-process VRAM.

Repeat the Long Rise replay with two fresh launches, daylight and dusk. After 550 game frames, use 140 warm-up frames per direction and two ABBA cycles. Keep 480 GPU samples per version. Both paths use the same new memory layout and indirect count calculation. The control uses the original cc13640a gather, resolve and fill shaders and skips the new dispatch. The test uses the production shaders with preparation timed in insertion. Compare within the replay, not against the earlier launch's absolute frame time.

| GPU milliseconds | Original median | Integrated median | Original p95 | Integrated p95 |
| --- | ---: | ---: | ---: | ---: |
| Insert including start preparation | 0.125 | 0.136 | 0.164 | 0.360 |
| Gather | 1.480 | 1.455 | 1.950 | 1.921 |
| Resolve | 1.270 | 1.226 | 1.835 | 1.828 |
| Fill | 0.952 | 0.860 | 1.438 | 1.317 |
| Gather + fill | 2.441 | 2.304 | 3.139 | 3.029 |
| Lighting | 5.625 | 5.428 | 7.636 | 6.809 |
| GPU frame | 7.853 | 7.687 | 10.183 | 9.142 |

Median lighting improved in each direction and in both launches. Daylight went from 5.631 to 5.527 ms, dusk from 5.570 to 5.269 ms. Pooled gather and fill improved 5.6%, lighting 3.5% and GPU frame time 2.1%. The insertion stage became more expensive. Gather and fill p99 rose from 3.424 to 3.482 ms. Frame p99 was effectively unchanged at 13.776 versus 13.782 ms. The previous 4.424 ms goal remains open. Re-run the original baseline on the same build of the game before claiming a cumulative percentage. These results are fixed views on native Linux, not measurements of turning or Windows performance.

Of 24 adjacent pairs, 17 matched pixel for pixel. The maximum normalized image RMSE of 0.00241413 also occurred between original repeats. The shadow-edge direction with 7,101 duplicate requests matched exactly in every pair. Inspected both comparison sheets. No persistent change to shading, light coverage or shadow boundaries was visible.

Local evidence under genos-debug/local-lamps includes the initial lists (la), single starts (lb), directional starts (lc), combinations (ld), final daylight (le) and dusk (ler) runs. The tools directory holds comparison patches, shader sources, timing and screenshot scripts. From the evidence directory run `node tools/p99 le/trial.log ler/trial.log` for the table. The all-0 and all-3 rows show median, p95 and p99. The game and engine release executables contain no comparison pipelines.

The release game completed 550 frames with 548 GPU samples and a clean quit. Its work buffer matched the comparison build. Checked the night capture and the release editor's vehicle views from the game directory. The workspace built with the existing audio-check manifest warning. All 333 renderer library tests, 31 moving-shadow, scope and stability checks and 11 landscape tests passed. One optional measurement sweep stayed ignored. The crowded lamp test now moves the shadow caster 24 m out and back before hiding it, checking that the old shadow clears and the new one returns.
