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

## Execution coherence and resolve

Start from c4da6555. Keep the pixel grid, lamp order, ray coverage, tolerance, filter weights and precision. Test the following in order on the cooked Assault Element Long Rise replay.

1. Change which adjacent gather cells execute together. Compare 32 and 64 lane groups and remaps within each tile. Count the same cells including partial screen tiles.
2. Test larger resolve tiles to share more filtered samples, then reduce redundant shared memory and per-pixel work. Retain a complete one-cell border around all four interpolation neighbours. Check the shared memory budget and scales 1 through 4.
3. Test grouping fill requests from the same tile to reduce scattering. Time queue construction as well as consumption. Preserve both ends of the queue, all unmatched surfaces, sun edges, specular pixels and debug views.
4. Compare the best combination with the original in alternating ABBA blocks at the same three cameras. Inspect GPU stage, lighting and frame medians and tails, including the cost in other stages. Check matched images against original repeats, the release editor, the production game and renderer tests. Record rejected candidates. Avoid claims about frame hitches from fixed views alone.

### Gather group screen

At Long Rise, run each variant forward and backward between original blocks, after 550 game frames and 140 warm-up frames per direction. Keep 20 of each 26 samples. The original 8×8 gather measured 1.362 ms and the three passes combined measured 3.293 ms. For 8×4, 4×8, 4×16, 16×4 and 16×8 the gather medians were 1.313, 1.297, 1.462, 1.327 and 1.451 ms. Transposing an 8×8 tile, splitting it into two vertical halves and using Morton order gave 1.392, 1.441 and 1.316 ms. None reduced the three-pass median. Keep the existing mapping. Check shared resolve data and queue order next.

### Resolve tile screen

A larger tile can share more of the filter border. The original implementation reads an unfiltered flux matrix and overwrites it after all neighbours have read it. A second shared array makes that intermediate barrier unnecessary. Compare each shape with an unchanged gather and fill shader. Times below are medians in GPU milliseconds, 180 original and 120 samples per candidate. Each combined sample sums gather, resolve and fill before taking the median.

| Tile and filter | Resolve | Combined | Lighting | Frame |
| --- | ---: | ---: | ---: | ---: |
| 8×8 original | 1.252 | 3.798 | 5.858 | 8.153 |
| 16×8 | 1.298 | 3.858 | 5.953 | 8.206 |
| 8×16 | 1.332 | 3.880 | 5.815 | 8.220 |
| 16×16 | 1.349 | 3.895 | 6.093 | 8.470 |
| 12×8 | 1.290 | 3.860 | 6.096 | 8.472 |
| 8×12 | 1.353 | 3.808 | 5.995 | 8.300 |
| 8×8 separate output | 1.326 | 3.829 | 6.003 | 8.220 |
| 8×8 unrolled filter | 1.234 | 3.737 | 5.892 | 8.153 |
| 16×8 separate output | 1.264 | 3.677 | 5.723 | 8.002 |
| 8×16 separate output | 1.238 | 3.631 | 5.545 | 7.845 |

Carry 8×16 with separate output into confirmation. Resolve alone changed little. Check queue order, solar shadow traversal and the cost of the ground filter before deciding.

### Fill queue screen

The original 64-thread fill took 0.750 ms with 3.424 ms for the three passes. Adjusting both the indirect group count and local size to 32, 128 or 256 threads yielded 0.795, 0.884 or 0.870 ms respectively. Reject these changes. They did not reduce fill or the combined cost.

Next, reserve one contiguous range per nonempty queue per resolve tile, keeping the ordinary and reuse queues separate. Shared atomic counters in 8×8, 16×8 and 8×16 tiles gave 3.434, 3.451 and 3.449 ms combined. An 8×8 tile with one lane per queue counting and emitting requests in pixel order gave 3.311 ms. Its fill median was 0.727 ms and frame median was 7.774 ms versus 8.047 ms. Repeat that candidate against the separate filter output. Also test replacing the dynamically indexed final lamp reads with ordered shifts, preserving the first eight distinct IDs and their per-lamp accumulation order.

### Find the expensive part of resolve

In the next screen, fusing world and mesh traversal for sunlight produced a 1.493 ms resolve against 1.527 ms, with the three stages essentially flat at 3.955 vs 3.953 ms. Combining with a larger tile, unrolling its filter or remapping lanes vertically did not improve both metrics. Four diagnostic runs deliberately changed the output. Disabling the landscape sun check reduced resolve to 0.512 ms. Removing ground filtering yielded 1.438 ms, disabling direct lamps yielded 1.221 ms and removing spotlights yielded 1.438 ms. Only use these measurements to select the next experiment.

With different sunlight in a fresh launch, the original measured 1.796 ms resolve and 3.954 ms combined. Shifting the ordered lamp table gave 1.791 and 3.984 ms. Two four-wide vectors yielded 2.213 and 4.445 ms. Unrolling neighbour reads gave 1.797 and 4.040 ms. The 8×16 separate-output tile and ordered 8×8 queue failed to repeat their combined gains, at 4.024 and 3.991 ms. Their five combinations with table changes or each other ranged from 4.042 to 4.443 ms. Reject them.

Next isolate the exact landscape visibility ray from material and lamp evaluation. Compare adjacent workgroup shapes, one visibility word per pixel versus a bit per pixel, and a version that also checks the voxel field before traversing. Run preparation beside gather, including its time in the three-stage total. Shadow edges continue through the existing sun pass. Require a full lighting gain because resolve alone will no longer include the traversal cost.

### Separate sun rays

The original in this run took 1.140 ms in resolve, 3.445 ms across gather, resolve and fill, and 5.525 ms for lighting. A word per pixel with 8×8, 16×8, 8×4 and 4×8 groups yielded 3.542, 3.330, 3.461 and 3.376 ms combined. Repeating the voxel light check in the separate pass cost 3.554 ms combined. The fused traversal with a word per pixel took 3.316 ms.

The two-word bit mask per 8×8 tile took 3.329 ms combined and 5.249 ms lighting. Pairing it with the 8×16 separate filter output gave 3.306 and 5.176 ms. The ordered fill queue took 3.495 and 5.595 ms. Drop the queue. Repeat both traversals and tile shapes with packed visibility in forward, reverse and shuffled order. The screen reserved one word per pixel in all variants for a common comparison layout. Size the actual allocation for the packed bits only.

### Production candidate and validation protocol

The shuffled tile run stopped before all directions completed. Discard its partial timings. Prefer the simpler 8×8 mask with the original box and triangle traversal and the original 8×8 resolve. Extra storage is two 32-bit words for every 8×8 tile, including partially filled right and bottom tiles. At 1366×768 this is 131,328 bytes. No extra image or persistent history is needed. Preparation and gather write disjoint regions before the existing compute barrier. The profile includes both in shade. For an end-to-end comparison sum shade, resolve and fill on each frame before taking percentiles.

A pixel only contributes a blocker bit if it has a surface within the configured shadow range and faces a contributing sun. The shader uses the same eye-relative ray, material normal, lift, moving geometry and any-hit query as before. Resolve still computes the exact voxel and moving-object contributions. A bit can only remove light that the original query would have blocked. Edge pixels retain their own sun pass. When shadows are disabled, the tree is empty or there is no sun, the reader bypasses the mask. Test disabling and restoring shadows while a known blocker is still present.

Compare the original and candidate with one shared scratch layout, two fresh launches and two ABBA cycles at each of three orientations. Each block has six discarded samples and 20 retained GPU timestamps. Compare adjacent screenshots and repeats of the original, and inspect both sheets. Keep the production game build free of the temporary benchmark code.

The workspace and release editor built. All 333 renderer unit tests passed. The moving-shadow, stability, scope and landscape suites passed 42 checks, including the new shadow toggle check. One optional measurement sweep stayed ignored. The first attempt at the repeat was terminated by the system's out-of-memory service during concurrent application tests. Exclude that run and restart after the competing test releases memory.

### Replay results in Assault Element

The first two complete launches reduced median lighting time from 5.803 to 5.673 ms and from 5.244 to 5.154 ms. The second launch barely changed the combined median for shade, resolve and fill (3.338 to 3.332 ms). Pooled lighting p95 increased from 7.793 to 8.866 ms. Add a third launch under the same protocol and keep all three complete runs. Compare each launch separately because their frame times differ.

The release game without the comparison harness completed 550 frames and recorded 548 GPU samples. Its lighting buffer occupied 440,575,232 bytes, up 131,328 bytes as expected. The rebuilt release editor rendered the Humvee body fixture twice from the game checkout. Both captures showed the same lighting on the cabin and body. This checks editor rendering only. The game comparisons below use the actual Long Rise world.

The third launch loaded night lighting. Compare it separately from the two daylight launches. Each comparison alternates the old and new shaders within the same launched world. The fixed camera uses yaw 0, 1.6 and 3.2 radians, pitch −0.14 and 140 warm-up frames per direction. The RTX 4070 ran Linux Vulkan at 1366×768. All entries are GPU milliseconds, original → mask. Daylight has 480 samples per path and night has 240.

| Measurement | Daylight | Night |
| --- | --- | --- |
| Shade median including preparation | 1.439 → 1.982 | 1.377 → 1.984 |
| Resolve median | 1.041 → 0.462 | 0.997 → 0.329 |
| Fill median | 0.825 → 0.771 | 0.842 → 0.832 |
| Shade + resolve + fill median | 3.416 → 3.387 | 3.345 → 3.380 |
| Shade + resolve + fill p95 | 4.749 → 4.472 | 4.201 → 4.299 |
| Lighting median | 5.540 → 5.498 | 5.222 → 5.241 |
| Lighting p95 | 7.793 → 8.866 | 8.324 → 8.440 |
| Lighting p99 | 11.079 → 10.792 | 11.106 → 10.591 |
| GPU frame median | 7.888 → 7.884 | 7.627 → 7.692 |
| GPU frame p95 | 10.501 → 11.787 | 10.968 → 10.908 |
| GPU frame p99 | 13.424 → 13.117 | 13.244 → 12.995 |

The daylight p95 is a pooled percentile. It is sensitive to the mix of slower frames across runs. The individual daylight lighting p95 pairs were 7.758 → 7.875 and 9.374 → 9.387 ms. All three launches saw higher lighting p95 and lower p99. These fixed views cannot establish a change in turning hitches or predict Windows performance.

Of 36 original versus mask screenshot pairs, 29 matched pixel for pixel. Maximum normalized RGB RMSE was 0.000589, compared with 0.000553 between repeats of the original. Inspection of the three sheets showed no visible shadow loss, seams or missing geometry. This establishes visual agreement in these views only.

**Decision** — Reject the mask for production. The 56% reduction in daylight resolve time mostly moved work to shade. Total daylight lighting improved just 0.76% and night lighting cost 0.36% more. Keep the original shaders and the new regression test for disabling and restoring shadows with a blocker present. Credit no additional savings toward the 25% target. Resolve already skips zero-light landscape queries. Next, measure the distribution of node and triangle visits per ray for the remaining pixels. Check whether a few expensive rays dominate each workgroup before changing traversal order.

Local evidence in `genos-debug/coherence/` includes the candidate in `mask.patch`, the comparison harness under `tools/h-src/`, daylight runs `h/` and `hr/`, and night run `hrr/`. Each launch has a trial log, statistics, captures, a contact sheet and image errors. Label 0 is original and label 3 is the mask. The candidate smoke run is under `production/`.

After restoring the original shaders, all 42 graphics checks passed again with one optional sweep ignored. The rebuilt release game completed 550 frames, recorded 548 GPU samples and used the original 440,443,904-byte lighting buffer. The rebuilt editor completed both fixture renders. The final game and editor captures and logs are under `genos-debug/coherence/final/`.

## Individual landscape ray costs

Start at 7b64c47e. Use Long Rise to count world boxes, instance transitions, mesh boxes and triangle tests for individual lamp and sun rays. Sample whole workgroups so the longest rays can be compared with their neighbours. Separate gather, resolve and fill. Counters and GPU readback belong only in diagnostic runs. Use the distribution to choose an exact traversal change, then compare ordinary GPU timestamps with counters removed. Preserve triangle order, moving and retired references, trim rules, reach, precision and shadow edges. Check paired images against original repeats and gate the decision on total lighting and GPU frames.

### Measured work per ray

The first night replay on the RTX 4070 sampled every 37th workgroup for one frame per direction after warm-up. Each sampled lane recorded up to 16 queries in order. No lane overflowed. Counts below exclude the separate shadow-edge and probe passes. An instance visit includes checking for a retired reference. Total tests count world boxes, mesh boxes and triangles, with equal weight. The last column compares average and longest test counts within consecutive groups of 32 lanes at the same query ordinal, averaged over groups with at least eight participating rays. It estimates variation in work, not measured GPU cycles.

| Path | Rays | Mean world boxes | Mean instances | Mean mesh boxes | Mean triangles | Total p50 / p95 / p99 / max | Group mean / longest |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- |
| Gather lamps | 56,424 | 81.64 | 6.79 | 25.23 | 14.96 | 109 / 226 / 317 / 437 | 121.8 / 131.6 |
| Resolve sun | 54,873 | 60.89 | 1.67 | 4.87 | 3.29 | 74 / 88 / 135 / 428 | 69.3 / 71.4 |
| Fill lamps | 3,574 | 75.90 | 5.90 | 22.49 | 13.37 | 110 / 244 / 314 / 504 | 111.9 / 173.3 |

Fill has the largest within-group disparity. Most gather and sun rays already have similar costs to their neighbours. World boxes account for 67% of gather tests and 88% of resolve sun tests. The original world leaf can send up to four instances through a matrix transform and local tree check on one broad hit. Test individual static bounds in original order, retaining the parent, replacing it, or retaining it only for three or four siblings. Leave the animated tree and mesh trees alone. Count the extra world tests against the avoided transforms and measure the complete frame.

### Static instance bounds screen

Use a temporary replay selector to rebuild the static tree at block changes. Reuse the same world, movers, triangle data, lighting and shaders within a launch. Discard the first six GPU timestamps of each 26-frame block, including the switch and upload. CPU rebuilds here are a diagnostic convenience. Production builds the static tree on geometry changes. The first daylight screen ran 0, 1, 2, 3, 0, 3, 2, 1, 0 after 140 warm-up frames at each direction.

| Tree | Shade + resolve + fill p50 / p95 | Lighting p50 / p95 | Frame p50 / p95 |
| --- | --- | --- | --- |
| 0. Original | 3.412 / 4.487 | 5.130 / 6.203 | 7.721 / 8.654 |
| 1. Keep parents | 3.314 / 3.993 | 5.265 / 6.111 | 7.660 / 8.466 |
| 2. Replace parents | 3.277 / 4.128 | 4.975 / 6.223 | 7.432 / 8.619 |
| 3. Keep parents with three or more children | 3.001 / 3.876 | 5.079 / 6.138 | 7.489 / 8.380 |

All times are GPU milliseconds. Repeat variant 3 in two ABBA cycles because it had the lowest median and p95 for the three passes and improved total lighting and frame times. Compare per-ray counters in a separate binary against 0 and 2. Verify that the existing worst-case allocation accommodates the extra nodes.

### Counter check on the same night world

Run the instrumented original (label 4), variant 3 and variant 2 back to back. Compare by workgroup, lane and query ordinal. All 56,424 sampled gather rays and 54,818 resolve rays agreed on hit status, query kind and number of triangle tests between the original and variant 3. Fill uses an unordered queue, so its samples compare distributions only.

| Original → variant 3 | Mean world tests | Mean instance visits | Instance visits p99 | Mean mesh tests | Mean triangle tests |
| --- | --- | --- | --- | --- | --- |
| Gather | 82.36 → 89.62 | 7.25 → 3.17 | 21 → 11 | 25.85 → 21.77 | 15.03 → 15.03 |
| Resolve sun | 60.41 → 62.88 | 2.46 → 1.23 | 12 → 5 | 5.79 → 4.55 | 3.52 → 3.52 |
| Fill | 78.80 → 88.58 | 7.93 → 2.99 | 29 → 11 | 25.80 → 21.62 | 14.34 → 15.09 |

Individual world boxes cost extra comparisons. The gain comes from avoiding instance data loads, transforms and local tree entries. Removing all parents in variant 2 raised gather world tests to 97.02 with the same 3.17 instance visits. Keep the enclosing test for three or more instances. The bound on space still holds because every internal node has at least two children. The existing reservation covers two headers and one payload per instance. More of those bytes are now written when the static tree changes. The dynamic tree and per-frame update rules stay unchanged.

### Implementation checks

The production encoder keeps a word offset for each original node, including the start of a replaced pair. It patches subtree skips after writing all children. Each new child stores the fixed skip past its header and transform. The owner still points to the payload so a retiring object can zero its mesh reference. The existing triangle encoder still emits grouped triangles. A new CPU test traces through rows of 2, 3, 4, 5, 17 and 65 static instances. Rays in gaps visit no instance and rays through boxes visit only the correct instance. The test also checks the reservation and termination of each walk.

A separate Rust comparison of the benchmark and production encoders produced byte-identical words for 515 trees with 0 through 512, 2,048 and 150,000 instances. All 334 renderer unit tests passed with the change isolated against 7b64c47e. The workspace build passed. During this work another change in the shared checkout added a Nanite streaming test. An intermediate shared run failed in that test, then all 335 tests passed on rerun after the concurrent edits. The isolated graphics run passed 42 checks for moving shadows, stability, scopes and landscape lighting. One optional sweep stayed ignored. The shared renderer lint check still reported errors and cast budget failures outside the changed file.

The rebuilt release game completed 550 frames with 548 GPU samples. The release editor rendered both Humvee body fixtures from the game root. The game and editor captures showed intact geometry and shadows. These are smoke checks. Use only the uninstrumented matched blocks below for performance.

### Matched timing protocol

Run the cooked Long Rise package on Linux Vulkan at 1366×768 on an RTX 4070. Start with 550 game frames, then hold the eye at the spawn point. For yaw 0, 1.6 and 3.2 radians at pitch −0.14, warm for 140 frames and run original, candidate, candidate, original twice. Keep the last 20 of 26 GPU samples per block. Compare captures 1–2, 3–4, 5–6 and 7–8 against 1–4 and 5–8 as original repeats. Inspect each sheet. Record static rebuilds separately from steady-state GPU costs. Do not add these percentages to earlier measurements from a different world state.

### Decision and measurements

Keep variant 3. Each launch improved median lighting and GPU frame time. Across both launches all three directions improved at the median. The 960 retained frames split evenly between paths. Values below are GPU milliseconds, original → production candidate. The three-pass row sums the stages on each frame before taking percentiles.

| Measurement | Median | p95 | p99 |
| --- | --- | --- | --- |
| Gather | 1.445 → 1.359 | 2.172 → 2.048 | 2.387 → 2.272 |
| Resolve | 1.259 → 1.279 | 2.052 → 2.013 | 2.450 → 2.531 |
| Fill | 0.870 → 0.649 | 1.476 → 1.167 | 1.839 → 1.577 |
| Gather + resolve + fill | 3.704 → 3.433 | 4.859 → 4.531 | 5.529 → 4.718 |
| All lighting | 5.685 → 5.453 | 7.179 → 6.798 | 11.221 → 9.984 |
| GPU frame | 8.017 → 7.823 | 9.553 → 9.288 | 13.832 → 12.118 |

Fill fell 25.4%, the three passes fell 7.3%, total lighting fell 4.1% and GPU frame time fell 2.4%. Resolve increased 0.020 ms at the median. The 25% target for total lighting remains open.

- Dusk lighting median fell from 5.763 to 5.518 ms. Lighting p95 rose from 7.335 to 8.366 ms. Frame p95 rose from 9.631 to 11.097 ms.
- Daylight lighting median fell from 5.592 to 5.434 ms. Lighting p95 fell from 6.958 to 6.524 ms. Frame p95 fell from 9.217 to 8.741 ms. This run logged scene deltas for both trees.
- At yaw 1.6 the pooled frame p95 increased from 10.278 to 11.706 ms. The fixed views and mixed tails leave turning hitches unresolved. Other development and test processes shared the machine during this work. Repeat on Windows and in motion before drawing conclusions for other hardware.

The second run reported 149,408 meshes and 126 movers. The active instance data grew from 4,235,071 to 5,890,647 words, an extra 6.32 MiB within the same allocation. The median CPU field update on 12 forced rebuilds per path went from 119.76 to 122.22 ms. The replay deliberately forces full static rebuilds to change variants. Ordinary frames reuse the tree. Measure the frequency of compaction when many static objects start moving because the larger tree leaves less spare space.

Of 24 paired captures, 17 matched pixel for pixel. Maximum normalized RMSE was 0.002536 versus 0.002595 for original repeats. The largest difference was around the hangar and boundary wall. Both original captures showed similar variation. The inspected sheets and full-size crop showed no missing geometry, lost shadows or visible change in lighting quality.

Local evidence under `genos-debug/ray-traversal/` includes `ray/` and `raypair/` for counters, `raytree/` for the screen, `raytreea/` and `raytreeb/` for matched replays, `combined` for pooled results and `rayprod/` for the release smoke check. The temporary replay patches against 7b64c47e are under `tools/src/`. Set `RAY_SEQUENCE=0,0,3,3,0,0,3,3,0` in the tree harness and launch with `--performance-profile --frames 550 --out` followed by a fresh output directory. Run `node tools/stats` with both trial logs. The release build contains no benchmark switches or counter buffers.

## World hierarchy traversal

Use f7158cf6 as the control and the same cooked Assault Element package. Isolate the benchmark sources from concurrent engine and game work. Count world boxes by subtree size in gather, resolve and fill. Check how often large subtrees can be skipped. Test removing redundant internal boxes while preserving leaf order, per-instance rejection, the solid and trim boundary, mesh data and motion updates. Compare the GPU cost with counters removed. Require repeatable gains in total lighting, compare screenshot pairs with control repeats and check memory and rebuild cost before keeping a change.

### Broad internal boxes

Compare the surface area of a static internal box with that of its nearest retained ancestor. If the ratio is close to one, the two boxes tend to admit the same rays. Promote the children into the parent's stackless walk. The parent still skips all descendants on a miss. On a hit, the children perform their existing exact tests. Removing too many boxes can increase child visits, so compare thresholds of 90%, 70%, 50% and 35% in both orders against the original. Leave moving trees, all instance tests, triangle trees and lamp settings unchanged. Use the existing subtree end index to patch skips after promotion.

For a separate diagnostic launch, count world leaves and internal nodes with packed sizes below 256 words, 256–8,191 words and at least 8,192 words. Record box hits as well as visits. The intervals describe packed sizes in each variant, so a node can change class after compaction. Use total visits for comparisons. Collect one frame per pose and configuration, sampling every 37th workgroup. Do not use those frames for timings.

An independent CPU walk through 104 generated trees of up to 150,000 instances checked 106,496 combinations of ray and threshold. All visited the same instances in the same order. The original took 854,459 box tests. The four thresholds took 848,658, 806,085, 799,209 and 849,316. The synthetic reduction did not carry through to the first Long Rise timing run.

| Internal box threshold | Instance words | Gather + resolve + fill median | Lighting median / p95 | GPU frame median |
| --- | ---: | ---: | --- | ---: |
| Original | 5,890,647 | 3.415 | 5.406 / 6.459 | 7.737 |
| 90% | 5,872,495 | 3.488 | 5.488 / 9.137 | 7.693 |
| 70% | 5,841,727 | 3.407 | 5.437 / 7.614 | 7.738 |
| 50% | 5,718,415 | 3.468 | 5.415 / 7.505 | 7.572 |
| 35% | 5,614,503 | 3.485 | 5.419 / 7.850 | 7.732 |

Reject global flattening. The original world tree stays intact. Next test tighter per-lamp intervals for short rays. The existing octant table skips a prefix. Find the last possibly relevant subtree as well, or skip an independent prefix at the trim boundary. Charge preparation to insertion. Fall back to the full remaining range when the search exhausts its budget.

The first timing screen at night had 15 pixel-identical comparisons, including the three control repeats. The subsequent counter run showed why collapsing the broadest nodes failed. Gather rays visited 88.01 world boxes on average. Of these, 8.55 were leaves and 12.17, 28.62 and 38.67 were small, medium and large internal boxes. Only 21.38 of the large boxes admitted the ray. Removing a parent can expose several children on a miss.

| Mean visits | Original | 90% | 70% | 50% | 35% |
| --- | ---: | ---: | ---: | ---: | ---: |
| Gather lamps | 88.01 | 91.06 | 93.08 | 93.84 | 96.88 |
| Resolve sun | 62.39 | 64.43 | 66.06 | 68.45 | 71.47 |
| Fill lamps | 86.15 | 85.81 | 86.22 | 84.16 | 88.38 |

The counter run recorded 56,424 gather rays and 54,759 resolve rays per layout. The unordered fill sample ranged from 3,594 to 3,595 rays. The diagnostic switch rebuilds static references and can compact retired entries. Use this table for traversal cost and the matched captures for visual agreement.

### Lamp intervals

For the first three variants walk up to 384 nodes during setup. Record both ends of the range that can intersect the padded lamp octant. A partially searched tree retains the unsearched suffix. For variants 4 and 5 prepare independent starts at the solid and trim roots and advance to the second start at the layer boundary. The sixth variant only changes the size at which the original prefix walk stops. Longer rays always use the original full tree. All timing variants reserve two words per lamp octant to keep offsets equal. The control uses the original single-word lookup.

| Setup, reach and subtree cutoff | Gather boxes | Fill boxes | Insertion | Three passes | Lighting | Frame |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Original 16 m, 256 words | 88.25 | 85.53 | 0.138 | 3.387 | 5.448 | 7.708 |
| Both ends 16 m, 256 | 83.96 | 85.69 | 0.197 | 3.320 | 5.507 | 7.754 |
| Both ends 16 m, 2,048 | 84.22 | 85.98 | 0.148 | 3.320 | 5.564 | 7.761 |
| Both ends 8 m, 256 | 92.06 | 88.38 | 0.177 | 3.409 | 5.763 | 7.966 |
| Separate trim start 16 m, 256 | 84.65 | 83.32 | 0.141 | 3.373 | 5.568 | 7.892 |
| Separate trim start 8 m, 256 | 91.97 | 89.34 | 0.140 | 3.392 | 5.728 | 7.926 |
| Prefix 16 m, 32 | 87.84 | 84.39 | 0.141 | 3.365 | 5.386 | 7.729 |

Box counts are means from the diagnostic binary. Timings are medians in GPU milliseconds from the separate uninstrumented screen. All variants averaged 3.15 instance checks, 21.59 mesh boxes and 14.96 triangle tests in gather. The largest reduction in gather world tests was 4.9%. Neither the second start nor the end paid for itself. Repeat the smaller prefix cutoff because its median lighting time fell but frame time rose. Then test extending the existing single start to 32, 64, 128 and 256 metres. This trades a wider, less selective octant for fewer full walks on longer rays. It does not change shadow reach.

The 32-word cutoff at 16 m did not hold up on repeat. In two ABBA cycles per direction, the 240 original and 240 candidate samples gave 6.038 → 6.046 ms median lighting and 8.502 → 9.001 ms p95. Median GPU frame time went from 8.525 to 8.579 ms. Nine of 12 pairs matched pixel for pixel and the maximum normalized RMSE was 0.002358, within the 0.002423 original repeat. Reject that change.

### Longer indexed rays

Use the original table allocation, rebuild it once per frame as before and change the single shared reach constant for setup and lookup together. Compare the existing 16 m reach against 32, 64, 128 and 256 m with a 256-word cutoff. Also test the smaller 32-word cutoff at 64 and 32 m. Run one forward and reverse screen with original blocks at the start, middle and end. Recheck the most promising result against the original in isolation.

| Reach / cutoff | Mean gather boxes | Mean fill boxes | Three passes median | Lighting median / p95 | Frame median |
| --- | ---: | ---: | ---: | --- | ---: |
| 16 m / 256 | 88.25 | 84.33 | 3.152 | 5.151 / 6.251 | 7.313 |
| 32 m / 256 | 84.79 | 88.63 | 2.940 | 5.191 / 5.976 | 7.375 |
| 64 m / 256 | 76.35 | 75.32 | 2.974 | 5.108 / 5.897 | 7.360 |
| 128 m / 256 | 78.29 | 75.72 | 3.081 | 5.107 / 5.860 | 7.322 |
| 256 m / 256 | 79.00 | 73.89 | 2.935 | 5.077 / 7.594 | 7.243 |
| 64 m / 32 | 76.92 | 74.45 | 2.877 | 4.933 / 8.245 | 7.085 |
| 32 m / 32 | 84.49 | 84.49 | 3.114 | 5.265 / 6.431 | 7.355 |

The 64 m / 32-word candidate reduced gather world tests by 12.8% and sampled fill world tests by 11.7%. Across 56,424 corresponding gather rays, all query counts, hit states, instance visits, mesh box counts and triangle test counts matched. The fill queue is unordered. The first timing screen favoured this variant for median lighting and GPU frame time, but both p95 values increased. Repeat in two fresh launches. Measure at fixed camera poses after warm-up and examine each launch separately.

### Matched comparisons

Each candidate gets two fresh launches and two ABBA cycles per pose after 140 warm-up frames. Use the same 550-frame Long Rise launch, three poses and six discarded plus 20 retained timestamps per block. The table compares pooled GPU milliseconds over 480 samples per path for each candidate. Also compare the medians of adjacent original and candidate blocks. Those 24 pairs help identify changes driven by a small number of expensive blocks. These are fixed views on one RTX 4070 running Linux Vulkan at 1366×768. Other development work shared the host. An interrupted diagnostic startup which overlapped another game was restarted before recording counters.

With 64 m / 32 words, lighting medians were 5.390 → 5.355 and 6.162 → 6.094 ms. Pooled lighting fell 5.818 → 5.699 ms, but p95 increased 7.190 → 7.206 ms and p99 increased 10.313 → 10.621 ms. Frame median fell 8.203 → 8.033 ms and p95 increased 9.458 → 9.720 ms. Only 13 of 24 paired blocks improved total lighting. The three combined passes improved in 18 pairs. Of 24 image pairs, 22 matched exactly. The worst normalized RMSE of 0.000555 was below 0.002494 between control repeats. Test the 64 m range alone with the original cutoff because it skipped slightly more gather boxes and had better p95 in the screen.

### Keep the 64 m lookup with the original 256-word cutoff

Only change the reach used to build and select the existing octant entry. The table is rebuilt from current world and lamp positions. A segment up to 64 m stays within its padded octant box. The lookup skips only leading subtrees disjoint from that box. Longer rays and unindexed lamps still walk from the root. This keeps storage, dispatches, triangle order, precision, lamp range, occlusion rules and the moving tree unchanged.

Both final matched replays were at night. In the first, median lighting fell 5.276 → 5.183 ms and p95 fell 6.642 → 6.115 ms. In the second, median lighting fell 5.939 → 5.648 ms and p95 fell 7.823 → 7.136 ms. Lighting p99 improved in the first run and regressed in the second. The original and this candidate used the same game state within each launch. The pooled results cover 480 timestamps per path.

| GPU ms | Median | p95 | p99 |
| --- | --- | --- | --- |
| Insertion including lookup preparation | 0.137 → 0.139 | 0.373 → 0.516 | 0.983 → 0.823 |
| Gather | 1.454 → 1.352 | 2.158 → 2.036 | 2.718 → 2.302 |
| Resolve | 1.162 → 1.104 | 1.915 → 1.731 | 2.371 → 2.011 |
| Fill | 0.710 → 0.684 | 1.189 → 1.116 | 1.563 → 1.632 |
| Gather + resolve + fill | 3.420 → 3.276 | 4.611 → 4.170 | 5.322 → 4.658 |
| Lighting | 5.587 → 5.339 | 7.205 → 6.687 | 9.944 → 10.648 |
| GPU frame | 7.986 → 7.726 | 9.711 → 9.146 | 12.440 → 13.052 |

Median lighting improved in 20 of 24 adjacent block pairs and the three passes improved in 21. The median difference between paired lighting medians was −0.161 ms. Pooled median lighting fell 4.4% and GPU frame time fell 3.3%. All three orientations improved at median and p95. The p99 regression was concentrated in the first orientation. The direction and magnitude of very slow frames remain uncertain. Profile moving cameras and repeat on Windows before claiming a hitch improvement. The 25% total lighting target remains open.

Mean gather world tests fell 13.5% and sampled fill world tests fell 10.7%. All 56,424 matched gather rays agreed on query count by lane, instance visits, mesh box and triangle counts and hit status. Twenty-one of 24 night image pairs matched pixel for pixel. Maximum normalized RMSE was 0.001009 versus 0.002796 between original repeats. The largest paired difference was around the shelter lights. The inspected crop showed intact lamps and shadows. All three forward daylight screen captures for this candidate matched their controls exactly. The daylight screen recorded a small GPU frame median increase, so the night result should not be generalized to all light conditions.

### Reproduction and checks

The trial builds used the isolated f7158cf6 engine and eca88ad4 game with temporary selectors. The final release uses the same reach in the common shader include for both producer and consumer. No selector, wider buffer or diagnostic readback ships. Rebuild the game and editor to pick up the shader. Existing cooked assets work without changes.

Local evidence is under `genos-debug/world-traversal/`. The tree screen and counters are in `a/` and `p/`. The interval screen, cutoff repeat and counters are in `ia/`, `ib/` and `q/`. The reach screen and counters are in `da/` and `z/`. Matched launches `db/` and `dc/` use the smaller cutoff. The retained version is in `dd/` and `de/`. Each matched run includes the captures, contact sheet, image comparisons, GPU log and statistics. The diagnostic control is label 7 for the distance sweep. In the timed distance sweep label 0 is the control and label 2 is the retained candidate. Recompute from the evidence directory with these commands.

```sh
node tools/stats dd/trial.log de/trial.log
node tools/paired dd/trial.log de/trial.log
```

The release smoke check in `prod/` completed 550 frames with 548 GPU timestamps. The release editor rendered the Humvee body fixture twice from the game checkout. These were launch and rendering checks only. The performance comparisons above use the cooked Long Rise replay. The crowded-lamp picture check keeps the same offscreen panel in place and moves the light to approximately 51 m and 76 m from the receiver. The first segment uses the indexed range and the second exercises the full traversal. The direction stays fixed and intensity compensates for inverse-square attenuation. In both cases the panel must darken the receiver and hiding it must restore the light.

The isolated 089a5214 engine with the final lookup and test passed 335 renderer unit checks and 42 moving-shadow, stability, scope and landscape checks. The extended lamp check passed both distances. One optional sweep stayed ignored. During concurrent atlas work the shared checkout initially failed an atlas test and a build reported unused mip code. The subsequent shared workspace build and all 336 renderer unit tests passed. No atlas changes are part of this work.

Next, separate the rare expensive frames by pass and camera motion. The reduction in box visits is reliable for this sample, but the pooled p99 result makes a moving-camera comparison more useful than another cutoff sweep.

## Turning and slow frames

Start with engine 10dbc6d7 and Assault Element b35db7c3 in an isolated build. Keep the 64 m lookup. The earlier p99 comparison used fixed cameras. In its second night launch the first cone interval reached 8.03 ms. This interval includes preparation of replacement landscape lighting. Establish whether the same outliers recur during rotation, check CPU work and separate GPU passes before choosing a fix.

Use the cooked Long Rise game with 550 startup frames. Hold the world and eye fixed after spawning, settle for 140 draws and rotate 1.5 degrees per draw at a pitch of −0.14 radians. Record a first 360°, a repeat and a reverse turn. Follow with 180 draws at each of two fixed headings. Capture twelve views 30° apart in a separate pass. Use GPU timestamps and wall time around the renderer call. Include the first turn and keep screenshot readback outside timed samples. This measures rendering and submission under a moving view. It excludes simulation, input and networking. Compare image differences with repeats and check that any replacement work still finishes.

### Landscape preparation hypothesis

In the two earlier night replays, nine of the ten slowest GPU frames in each launch spent more than 2 ms in the first cone interval. The peaks in those sets reached 8.87 and 8.03 ms. These spikes occurred in a short span during background light preparation. They affected both lookup settings. The block a spike fell into could change the earlier p99 result.

Check a dispatch inefficiency before lowering the preparation budget. Each pair of distant link lanes currently loads the same surface twice. The shader discards one lane by parity, then divides the surviving index by two. The cursor starts at zero and advances by two or four, so each distant surface always receives exactly the consecutive half-range of link pairs. Test dispatching that half-range directly, retaining the original local sequence, pair order, barriers and completion cursor. Record the total work and time to handoff as well as p99. Do not treat deferring expensive work past the end of the replay as a saving.

### Separate the CPU and GPU stalls

The first unpinned control peaked at 340 ms during a concurrent compile. Exclude it. Two clean exploratory launches, one with compact link dispatch, peaked at 74.87 and 70.38 ms on the same first turn draw (index 89). The draw loop alone took 51.15 and 47.94 ms. Extra checkpoints identified four newly visible cooked roots taking 18.37, 11.89, 5.87 and 2.34 ms in one diagnostic launch. On the return trip the dominant stall was different. At index 141, processing streamed geometry took 21.59 ms with 244 requests and a 16 MiB increase in residency. The idle GPU cannot fix those CPU stalls.

1. Compacting distant pairs alone left 5.59 ms p99 in the first cone interval. Target the lesser of 22% of the measured base frame and the remaining time to 18.5 ms, clamped to 0.6–3 ms. This controls the next batch estimate. It cannot cap a dispatch that has already started. Keep the previous complete field active until replacement finishes.
2. Expand independent requested pages concurrently in batches of at most 256. Use the existing worker count (at most six, including the caller) and at least eight requests per worker before splitting. Preserve scheduler order when validating generations, activating siblings, patching headers and allocating pool space. Keep the upload and residency limits.
3. For simultaneous cold compact roots of at least 128 KiB, expand at most one per worker, with 16 MiB total encoded input. This bounds the encoded input. Decoded data can require more CPU memory. Keep single and oversized roots on the existing path. Admit all visible roots synchronously in draw order.

The exploratory runs used random game time. For the comparison, pin the lobby clock to minute 360 (midnight) in the isolated fixture only. Rebase both measurements on engine 1dbca72b to include the unrelated atlas fix identically. Run control, candidate, candidate, control in separate processes. Keep the same package and renderer settings. Track replacement latency and check repeat captures independently of timing.

### Batch size trial

Across two runs per version, the 22% target with parallel decoding brought turning p99 from 35.74 to 24.42 ms around the renderer and from 14.39 to 12.49 ms on the GPU. But 720 fixed draws after those turns got worse on the GPU, from 10.62 to 12.18 ms p99. A valid replacement took 7.24–7.48 s on the second build against 5.84–6.12 s. The work was still running after the camera stopped. The second control and candidate both handled 140,384 link groups per second build. On the first launch the corresponding link time increased from 229 to 356 ms, spread across 243 draws instead of 96.

Try 35% with a 3 ms target ceiling. Limit links to 1,152 groups and direct light to 128 so that cheap ranges do not produce oversized batches on entering a dense area. Keep the 0.6 ms floor and 32 group minimum. Expand roots after collecting visible uncooked work to preserve its first opportunity within the frame deadline.

### Keep the 35% target and parallel page expansion

Two more fresh launches tested the revised limits against the same two pinned controls. This last pair ran after the four alternating launches. Use nearest-rank percentiles pooled across equal-length runs. Attribute GPU timestamps to the draw two frames earlier. Wall time includes renderer work and any driver or fence waits. The two clocks overlap and cannot be added together. Hardware was a Ryzen 7 9800X3D and RTX 4070 on Linux Vulkan at 1366 × 768.

| Long Rise, ms | Samples per version | Median before → after | p95 before → after | p99 before → after | Worst before → after |
| --- | ---: | ---: | ---: | ---: | ---: |
| First turn, renderer | 480 | 13.63 → 13.04 | 25.83 → 22.54 | 36.52 → 31.37 | 72.16 → 55.99 |
| Repeat and reverse, renderer | 960 | 10.83 → 10.08 | 17.18 → 15.86 | 32.06 → 22.72 | 42.78 → 27.60 |
| All turns, renderer | 1,440 | 11.98 → 10.89 | 21.24 → 19.82 | 35.74 → 24.62 | 72.16 → 55.99 |
| All turns, GPU frame | 1,440 | 8.80 → 8.12 | 12.45 → 12.13 | 14.39 → 13.55 | 16.24 → 15.24 |
| All turns, GPU lighting | 1,440 | 6.29 → 5.58 | 9.63 → 9.43 | 11.94 → 10.87 | 13.84 → 12.71 |
| Fixed after turning, renderer | 720 | 9.68 → 9.88 | 11.52 → 11.64 | 17.35 → 16.46 | 22.13 → 26.72 |
| Fixed after turning, GPU frame | 720 | 8.63 → 8.77 | 10.05 → 10.20 | 10.62 → 10.76 | 11.27 → 12.64 |
| Full replay, renderer | 2,160 | 10.59 → 10.31 | 19.06 → 18.07 | 32.06 → 24.06 | 72.16 → 55.99 |
| Full replay, GPU frame | 2,160 | 8.70 → 8.51 | 11.92 → 11.39 | 14.14 → 13.31 | 16.24 → 15.24 |

Turning renderer p99 improved 31%. Individual controls measured 34.10 and 35.74 ms, versus 24.24 and 24.85 ms. Calls over 25 ms fell from 41 to 12. The preparation phase fell from 15.08 to 6.82 ms at p99. The first turn still took 49.31 and 55.99 ms at index 89. Next investigate preparing those large roots ahead of visibility without pinning speculative GPU pages. Keep a synchronous fallback for a sudden camera cut.

The GPU tradeoff is real. The smaller target gave better turning GPU p99. The chosen limit gave similar renderer p99, shorter replacement times and much less spill into the fixed interval. The second replacement was valid in all four runs and took 5.84 and 6.12 s before, 6.96 and 6.97 s after. Both initial controls discarded one stale build. Both candidates finished their initial build with valid inputs. This measures pacing. Smaller batches can increase total dispatch time. The fixed GPU p99 still increased by 0.14 ms. This replay includes rotation and different camera poses from the earlier traversal test. It cannot establish that the earlier fixed-camera regression disappeared on every view.

### Image review and reproduction

Compared twelve headings per launch after the turns. The maximum normalized RGB RMSE was 0.00118 for the first pair and 0.01213 for the second. Repeating the control alone reached 0.01107. Candidate repeats reached 0.00192. The largest difference was the 330° view. Mean channel intensity was 0.33185 and 0.32208 in controls, then 0.33186 and 0.33280. The second control was darker. Inspection showed the same buildings, lamps, lit walls, ground detail and shadow edges. These are close images with exposure variation. They do not guarantee identical pixels or rule out brief differences during streaming.

Local evidence is in `genos-debug/turning`. H and H2 are the controls, K and K2 the lower target, L and L2 the chosen build. In an isolated checkout insert `loop` in the editor game playback function before its final readback and set the Assault Element lobby clock seed to 360. Build the release game with the game feature and run the cooked package with `GENOS_GPU_TIMES=1`, `--performance-profile --frames 550` and a fresh output directory. Keep compilation and other GPU loads outside the replay. From the evidence directory run `node report H/turn.log H2/turn.log` and repeat for L and L2. Passes 1–3 are the turns and 4–5 the fixed views. Columns after the count are median, p95, p99, maximum and counts over 16.667 and 25 ms. No replay code or clock override ships.

### Verification record

Genos commits c480deb0 and acda06f9 passed the locked workspace build and all 338 renderer unit tests. The 12 landscape and hard day/night tests passed. Moving shadows, cone stability, scope and the selected Nanite suites contributed 57 more passes. The moving lamp measurement is marked ignored. Rebuilt the release editor, checked the cooked Humvee body from the game checkout and ran the production Assault Element release without overrides for 550 presented frames.

The extra cooked-package suite passed its geometry and corruption check. Its two glTF picture checks failed identically in the isolated 1dbca72b control and the changed engine. The ramp measured 18.829/255 mean absolute error and the Sponza floor 7.777/255 against a 3/255 threshold. Keep that separate material parity issue open. Strict Clippy remains blocked by existing diagnostics including genos-ui documentation and older renderer tests. No thresholds were changed.

These results apply to a local Linux renderer replay. They do not measure Windows driver behavior, full gameplay frame time or performance on an 8 GB GPU.

The default Assault Element test run passed 200 library tests with two ignored. It stopped later at the loopback burst_udp integration test. That test also failed alone at tests/burst_udp.rs line 235, reporting a masked health value of 2 where 3 was expected. The default game test dependency tree excludes genos-render. No gameplay or test expectations changed.

## First-turn root preparation

Reproduce the cold turn on cf576fb4 and Assault Element b35db7c3 using the same pinned midnight replay. At draw 89 (133.5°) the renderer took 55.68 ms, including 16.07 ms preparing geometry, 17.09 ms in the draw loop and 8.66 ms in submission. The worst GPU frame of this turn took 10.28 ms. Focus on the CPU and the burst of root uploads. Keep the synchronous path when the camera cuts to an unprepared asset.

Record the root sizes, locality and remaining speculative budget before selecting the approach. Compare draw 89, the worst draw anywhere on the first turn, repeated turns, the preceding warmup and GPU time. Check the twelve headings and capture the hitch itself separately from timings. Keep the same geometry, page validation, lighting and residency limits.

### Identify the missed roots

The diagnostic build found 15 unseen compact roots over 128 KiB after spawn. The two largest were approximately 38 km from the camera, within the 64 km scan radius. They had 2,363 and 1,616 clusters and 4,561,984 and 3,118,802 encoded bytes. Both exceeded the 1,024-cluster synchronous warmup cutoff. Smaller objects had already consumed all but 216 bytes of the 64 MiB speculative GPU root allowance at frame 500.

The first experiment expanded large compact roots off the draw thread and kept up to 48 MiB of prepared vertex and index data in system memory. Draw 89 fell from 55.68 to 38.92 ms. Preparation dropped from 16.07 to 0.15 ms, but draws and submission still took 13.24 and 7.95 ms. First-turn p99 went from 31.27 to 32.75 ms. Test allowing a completed root through the existing speculative admission checks on a later scan. Preserve the lifetime GPU cap, per-frame byte limit and heap headroom.

### Choose which roots go first

Putting prepared roots back into the distance queue left the hitch at 36.90 ms. Temporarily reserving half the allowance while still sorting by distance gave 36.70 ms. Giving completed work priority alone produced 44.54 ms. In that trial 55.15 MB of 67.11 MB was already committed by the time the first large root became ready. Its 15.83 MB upload no longer fit.

Let the worker take compact roots of at least 2 MiB on the first two scenery sweeps, then accept roots from 256 KiB. Keep small synchronous prefetch within the old cluster cutoff. Ready work goes ahead of distance-sorted candidates. The existing heap checks, per-frame transfer allowance and world lifetime GPU root cap still decide whether admission can proceed. This prioritizes expensive first use over the number of assets prefetched.

One worker per manager can decode and pack a root. The renderer polls for completion and never waits for unfinished work. A camera cut uses the normal admission path if needed. The background cache checks a conservative expansion estimate and then the actual vector capacities against 48 MiB. That limit covers retained speculative payloads. Temporary decoder allocations and visible work are additional. A weak reference protects each key from address reuse. Release unused results after a full scan outside the warmup region or a world reset.

The instrumented priority trial admitted 15,832,688 bytes on startup frame 75 and 10,809,248 on frame 113. Prefetch took 3.61 and 1.03 ms on those draws. The old hitch draw took 24.97 ms and the slowest first-turn draw shifted to index 148 at 34.43 ms. Check fresh launches without these diagnostic prints before accepting the change.

### Cold turn results

Use the same Linux Vulkan system, cooked Long Rise package, 550 startup frames, fixed midnight lighting, 140 settling frames and three rotations as the earlier trial. Two fresh launches per build, ordered control, candidate, control, candidate. The first control reused the previous release replay binary. The other three binaries included an optional screenshot branch, disabled for timings. Use renderer wall time, nearest-rank percentiles and two-frame GPU timestamp alignment. Exclude diagnostic builds and screenshot runs.

| Renderer time in ms | Control 1 | Control 2 | Candidate 1 | Candidate 2 |
| --- | ---: | ---: | ---: | ---: |
| Draw 89 | 55.68 | 57.15 | 26.25 | 25.94 |
| Preparation on draw 89 | 16.07 | 15.74 | 0.95 | 1.03 |
| Draw loop on draw 89 | 17.09 | 19.73 | 8.26 | 8.12 |
| Submission on draw 89 | 8.66 | 8.25 | 2.56 | 2.42 |
| Slowest first-turn draw | 55.68 | 57.15 | 34.70 | 35.00 |

Mean time at the original hitch fell 54%. The slowest first-turn draw improved 39% across the two launches. Both new peaks were at draw 151, with about 13 ms in geometry preparation. Investigate that burst and the smaller uploads displaced by the large roots before extending speculative work further.

| Pooled samples | Median before → after | p95 before → after | p99 before → after | Worst before → after |
| --- | ---: | ---: | ---: | ---: |
| First turn, renderer (480) | 13.17 → 13.46 | 23.54 → 23.77 | 31.27 → 30.39 | 57.15 → 35.00 |
| Repeat and reverse, renderer (960) | 10.63 → 10.45 | 16.33 → 15.45 | 21.81 → 23.10 | 30.47 → 28.59 |
| All turns, renderer (1,440) | 11.22 → 11.11 | 19.59 → 20.21 | 25.10 → 26.24 | 57.15 → 35.00 |
| All turns, GPU (1,440) | 8.80 → 8.40 | 12.16 → 12.23 | 14.33 → 13.79 | 15.95 → 15.00 |

Keep this change for the severe first-use stall. Smaller hitches remain. Renderer calls over 40 ms fell from two to zero, but calls over 25 ms increased from 15 to 22. The 280 settling draws reached 26.81 ms against 22.51 ms before. Prefetch p99 over startup frames 11–550 fell from 5.30 and 3.78 ms to 1.42 and 1.21 ms. Gameplay startup still has unrelated long frames. The replay measures rendering at a fixed eye with a moving camera and excludes simulation and networking. Check constrained GPUs separately because a lower upload allowance can keep these roots on the CPU until first use.

### Cold turn quality checks

Launch the isolated fixture twice more with `COLD_SHOT=1` to read back only first-turn draw 89 and stop. Readback changes frame pacing, so these runs contribute images only. The normalized RGB RMSE for that view was 0.00079. Across the twelve later headings the maximum was 0.00326 for the first comparison and 0.00263 for the repeat. Two controls differed by up to 0.00135 and two candidates by up to 0.00121. The pictures differ slightly. Inspection shows the same tower silhouettes, fences, lit hangars, ground detail and shadow edges. The change does not alter shader code, culling, texture resolution or geometry detail.

See local evidence in `genos-debug/first-turn`. The two controls are `turnLcoldA` and `coldBase`. The candidates are `coldFinal` and `coldFinal2`. Files `before` and `after` contain the pooled results. Use the preceding replay instructions with `coldloop` in place of `loop`. The two shot directories contain the original PNGs. The profiling, clock override and screenshot code are exclusive to the isolated fixture.

The locked workspace and release editor builds passed. All 339 renderer unit tests passed, including a new cold versus prepared upload comparison for 5,000 clusters. All 26 selected Nanite integration tests passed, including first-frame disocclusion and streamed parent fallback. Strict Clippy still reports existing diagnostics in the renderer. No diagnostic pointed at a changed line.

All 12 landscape and day/night checks passed. The standard release game built with Genos a11cb5fe presented 550 frames in the cooked Assault Element package and exited normally.

## Geometry upload pacing

Start from Genos 1fb2a675 and Assault Element b35db7c3. Reuse the pinned midnight Long Rise turn. The fresh control reproduced 34.60 ms at draw 151 (12.08 ms in preparation, 320 runtime builds) and 32.48 ms at draw 148 (16.08 ms in submission). Distinguish streamed page feedback from visible cluster construction, pool growth and speculative uploads. Record their sizes, whether work drains, and first-turn and repeated-turn tails. Do not skip visible geometry, change LOD thresholds or weaken residency checks. Capture draws 147–155 separately for image comparison as well as the settled views.

The instrumented control spent 7.84 ms preparing visible meshes at draw 151. One uncooked mesh accounted for 94,980 of 140,112 vertices in a diagnostic capture. Prioritize meshes of at least 32,768 vertices in the existing background queue after ready roots. Draw 148 spent 15.68 ms submitting work, including just 0.12 ms staging geometry. Glass first appeared near that spike. Test preparing its pipeline with the other pipelines after the initial clear. An intermediate build with mesh priority and paced pages still reached 35.80 ms at draw 160, including 17.32 ms submitting work.

Aim for 8 MiB per draw across page feedback and background work. Retain the original device ceiling and let the first eligible page exceed the soft target so a large page can progress. Visible misses still upload immediately. Compare both the page payload and all geometry writes to catch work displaced into later frames.

### Measured turn and upload costs

Use the same Linux RTX 4070 Long Rise replay as above. Run control, candidate, control, candidate with identical phase timers, separate fresh pipeline caches and no readback during timed turns. Pool nearest-rank percentiles over two runs per version. Wall time covers the renderer call, including waits. GPU timestamps lag by two draws. The separate 34.60 ms reproduction above has fewer timers and is excluded from the table.

| Renderer wall time or count | Control | Candidate |
| --- | ---: | ---: |
| First turn draw 148, ms | 31.65 / 20.67 | 15.95 / 15.50 |
| First turn draw 151, ms | 30.68 / 32.94 | 22.15 / 22.65 |
| First turn p99 / max, ms | 27.90 / 32.94 | 25.66 / 31.75 |
| Repeat and reverse p99 / max, ms | 22.89 / 30.39 | 19.80 / 34.59 |
| All turns median / p95 / p99, ms | 10.01 / 18.27 / 24.27 | 10.26 / 18.08 / 23.59 |
| Draws over 16.67 / 25 ms out of 1,440 | 98 / 11 | 120 / 9 |
| Stationary p99 / max, ms | 14.84 / 22.73 | 15.59 / 16.80 |
| GPU frame / lighting p99 during turns, ms | 12.94 / 10.36 | 13.10 / 10.52 |

At draw 151 visible preparation excluding feedback fell from 7.95 / 9.34 ms to 0.83 / 0.94 ms. Glass compilation cost 2.5 / 2.4 ms after the first present. Total pipeline startup went from 35.7 / 37.9 ms to 39.8 / 39.0 ms. The first present itself took under 1 ms in each run. The glass timing alone does not explain all submission variance.

Across the turns, peak page bytes fell from 15.98 / 15.99 to 7.98 / 7.99 MiB. Peak feedback processing went from 8.41 / 9.10 to 5.26 / 4.45 ms. The p99 of **all** geometry writes fell from 12.33 / 12.33 to 8.06 / 8.11 MiB. The visible burst at draw 89 still reached 17.00 MiB. Each run streamed 184.4 MiB including both stationary holds. The holds absorbed 35.8 MiB each run, up from 17.1 / 16.8 MiB. Spreading the work reduced peaks but increased the count of frames missing 60 Hz. There is no demonstrated average frame rate or GPU lighting win here.

The new first-turn maximum at draw 173 includes 9.73 ms packing and 9.15 ms building draws, with 0.07 ms servicing pages. Profile those two phases next. The second candidate's 34.59 ms repeat-turn draw 147 includes 16.39 ms between parts and palettes. A similar 16 ms delay occurs in the second control at other headings. Split the skin cache, palette hashing, buffer mapping and copies before attributing it to one operation.

### Check detail during streaming

Use the previous replay instructions with the local files in `genos-debug/upload-pacing`. The isolated harness uses `paceloop` and `diagnostics.patch`. Set `COLD_SHOT=1` for a separate 17-image capture from draw 139 through 155. The original control is `paceImageBaseShot`. The two candidate captures are `paceDShot` and `paceImageShot`. For performance use `node report paceCtrl/turn.log paceCtrl2/turn.log` and repeat with `paceD` and `paceD2`. Run `node extended paceD/run` for page processing and geometry writes, then repeat for each run. The intervals cover renderer frames 691–1410 and 1411–1770.

Normalized RGB RMSE peaked at 0.01369 and 0.00786 against the control during streaming. The two candidate captures differed by up to 0.02085. Across twelve settled headings, maxima were 0.00008 and 0.00547, compared with 0.00711 between controls. Inspect `cold.jpg`, `turn.jpg` and the full-resolution crop in `detail.png`. Shadow edges shift slightly between runs. Tent poles, chairs, the perimeter wall, ground texture and the long cast shadow remain visible. No visible detail loss appeared in these views. This check cannot rule out slower refinement during other camera moves. The release editor also rendered both versions of the cooked Humvee body from the Assault Element root (RMSE 0.000026).

Genos 89689350 and fd013094 passed the locked workspace and release editor builds, 115 loader tests, 339 renderer unit tests, 26 Nanite integration checks, 15 landscape, day/night and glass checks and 9 scope picture checks. The new loader test exercises deferred pages, a page larger than the target and rejection above the device ceiling. The uninstrumented release game presented 550 frames from the cooked package and exited normally. Strict Clippy still reports 12 diagnostics outside changed lines. This replay covers Linux on one GPU.

## Scene packing, draw preparation and palettes

Start with Genos fa713086 and Assault Element b35db7c3. Split the pack timer at the scene walk, admission and draw assembly. Measure skin scheduling separately from palette hashing and upload. Recheck first-turn draws 172–175 and repeat-turn draw 147, plus p99, peak and misses of the 16.67 ms budget across all turns. Use the same fixed midnight replay and compare both streaming and settled pictures. Preserve draw order, visibility, animation data, lighting invalidation and the two independent in-flight buffers.

### Find the CPU costs

The first control reached 8.45 ms p99 packing. The scene walk and mesh keys took 7.58 ms p99 and admission took 0.15 ms. At draw 173 the renderer received 8,110 draws. A separate probe attributed 6.51 ms to rigid mesh packing and 7.56 ms to rigid Nanite submissions there. At draw 89, admitting 79 cooked roots that took more than 10 µs each cost 6.33 ms in aggregate. Skinned submissions repeatedly cost about 1.1 ms even with a fixed pose. The previous 16.39 ms palette spike did not recur in the first control. The largest palette phase was 1.25 ms.

Split visible work across four geometry key caches for large batches. Restore original object order before relief, budget admission, particle handling and palette assembly. Decode batches of compact roots in parallel under the existing 16 MiB encoded limit, with at most 512 roots. Compare preparation plus draws to account for work moved between phases. Reuse skinned cluster bounds only for the same pose and corrective table. Keep one snapshot per mesh, with independent references for submissions using other poses.

Each flight tracks up to 2 MiB of exact palette bytes. On an unchanged frame reuse the lighting key and skip the dynamic upload. On edits, hash the full current palette and upload the span of changed 4 KiB blocks. An initial trial skipped 669 of 720 dynamic writes but rewrote the whole prefix when the palette length changed. Test retaining matching leading blocks across length changes and retaining corrective tables whose end-relative offsets stay the same.

### Check the palette stall and the long tail

The second control reproduced the stall on repeat draw 200. The palette phase took 16.47 ms, including 0.17 ms to hash the bytes and 16.16 ms after hashing in the upload path. Both candidates skipped the dynamic write at that draw. The first two pairs each processed 32,228,457 palette records per replay. Dynamic writes fell from 720 to 51 and from 983.53 to 0.97 MiB per 720 draws. This count excludes the immutable corrective tables. The large saving depends on this fixed replay. A character changing every joint each frame will still upload its changed blocks.

The second candidate had an outlier at reverse draw 237 (48.59 ms). Packing took 12.98 ms, preparation 11.43 ms, scene updates 15.85 ms and the palette phase 0.40 ms. The first stationary hold then peaked at 84.66 ms, with 48.60 ms in scene updates. A separate asset build was active on this host. The timings cannot establish causation. Retain the outliers and run another pair in reverse order.

### Visual evidence and regression checks

Read back first-turn draws 139–155 separately. The largest normalized RGB RMSE was 0.00212 rounded up. The roof line, perimeter wall, light pole, gravel texture, chairs and shadow edges remained visible. Inspect the twelve headings after the turns in the same replay. The two control captures differed by up to 0.00092 and the first two candidate captures by up to 0.00370. The release editor rendered the two cooked Humvee body fixtures with RMSE 0.000075. These are body-only fixtures.

The locked workspace and release editor builds passed. All 343 renderer unit tests passed. New checks cover a turn with more than 1,024 visible objects, immediate versus batched roots in reverse admission order, shared meshes with different poses, and edits that reach the partial final palette block. The root fixture uses one manager per path so both paths assign asset IDs in the same order. All 51 selected GPU checks passed, including animated skinning, corrective tables, hidden regions, glass, landscapes and scopes. The normal release game presented 550 frames in the cooked package and exited cleanly. Clippy reports the same 12 existing diagnostics, all outside changed lines.

### Reproduce the CPU comparison

Use the Linux RTX 4070 and Ryzen 7 9800X3D fixture above. Use the isolated replay with the same camera, world, 550 startup frames, fixed midnight clock and separate pipeline cache per launch. The raw logs, screenshots and helpers are under local `genos-debug/scene-cpu`. Use `paceloop` in the isolated game harness. Apply `control-probe` to fa713086 and `cpuprobe` to the candidate in isolated checkouts. The candidate timers count dirty payload bytes. The control timers split hash and write time. The timed build predates two defensive changes to allocation capacity and failed writes. The production build and tests include both changes.

Run `node cpustats cpuBase/turn.log cpuBase2/turn.log`, then substitute `cpuC` and `cpuC2`. Use `node report` on the same logs to include GPU timestamps. Compare `cpuC3` with `cpuBase3` separately. The first two pairs ran control then candidate. The last ran candidate then control. Use the raw COUNT and BONES lines for frames 691–1410 to check workload and transfer volume. Exclude the separate screenshot runs from the timings.

### Results at 1366×768

Each column below pools the first two launches of a build. Each has 1,440 turning frames. Use nearest-rank p99 per phase and wall time for the complete renderer call. The combined preparation row sums both timers on each draw before taking the percentile.

| Metric | Control | Candidate |
| --- | ---: | ---: |
| Packing p99, ms | 8.74 | 6.36 |
| Draw loop p99, ms | 5.93 | 2.04 |
| Preparation plus draw loop p99, ms | 7.77 | 6.08 |
| Palettes median / p99 / max, ms | 0.31 / 0.96 / 16.47 | 0.09 / 0.40 / 0.58 |
| Draw 173 on first turn, ms | 29.51 / 30.56 | 23.37 / 25.92 |
| First turn p99 / max, ms | 26.42 / 30.56 | 22.44 / 28.69 |
| Repeat and reverse p99 / max, ms | 20.86 / 32.10 | 21.10 / 48.59 |
| All turns median / p95 / p99, ms | 11.30 / 19.08 / 25.12 | 10.92 / 17.80 / 22.26 |
| All turns over 16.67 / 25 ms | 135 / 15 | 107 / 9 |
| GPU frame / lighting p99, ms | 14.82 / 11.97 | 15.06 / 12.15 |
| Stationary p99 / max, ms | 17.42 / 20.84 | 34.58 / 84.66 |

All-turn p99 changed from 24.90 to 20.84 ms in the first pair and from 25.12 to 25.44 ms in the second. The engine spent less time on the three target phases overall. The results do not establish an improvement in worst-case frame time or GPU lighting cost.

### CPU contention remains open

During the reverse-order pair a separate asset build ran about six mesh workers. Record the pair separately because the load varied. Across 720 turning frames per build, p99 packing went from 13.64 to 18.44 ms, preparation plus drawing from 13.23 to 12.83 ms and palettes from 1.86 to 0.92 ms. Renderer p99 increased from 40.94 to 49.42 ms and the peak from 50.29 to 69.01 ms. Both versions submitted about 2.52 million draws and 32,228,457 palette records. The third pair reproduced the same dynamic transfer totals as the first two pairs. The largest settled image difference was 0.00973 at heading 11. Both captures show the same barriers, lamps, buildings, mountain outline and ground detail, with small lighting differences.

Keep the CPU contention result as a regression until isolated. The host also slowed down on small batches that used serial packing. The next experiment should compare fixed serial, two-worker and four-worker packing with the same controlled background load and camera trace. Measure thread startup, time waiting for the last worker, and scene updates separately. Track the 16.67 ms budget as well as phase times. See `runs` and `images` in the local evidence directory. Files named `Base.stats` and `C.stats` pool all three runs, including the load test.

## Follow-up on worker contention, scene uploads and lighting invalidation

Skip the cumulative original-engine comparison for this pass. Start from 7ae2ed4d and use focused Long Rise checks on the existing fixture. Split the old CPU scene timer into instances, scene_bytes, nanite_finish, effects and the remaining scene synchronisation. The first trace showed 7.37 ms in Nanite assembly at draw 173 and only 0.07 ms preparing the serialized scene. The resident Vulkan path already compares 256-byte blocks. Keep that comparison, reuse the frame allocation and borrow the grid words during serialization.

A page arrival or eviction previously rechecked every page and group in every streamed asset. Keep the page and group results in two CPU arrays. Recheck all dependencies of each affected asset on admission, upload and eviction. Publish a complete snapshot when either address space grows so group indices move with the page count. Reset on world clear. On the focused turn, assembly p99 fell from 9.64 to 2.73 ms and draw 173 took 0.48 ms for assembly. Serialization p99 fell from 0.128 to 0.072 ms. These are single diagnostic runs and do not establish a cumulative frame rate gain.

### Visibility lifetime and lighting cost

Revisit the prior cpuC and cpuC2 profiles. The screen passes account for about 64% of mean lighting time. The light interval accounts for about two thirds of the extra GPU time on the slowest 5% of frames. It includes scene updates, landscape visibility, voxel lighting and apron work. The new GPU_MS froxel field splits fog injection and integration including header handling out for inspection. It remains part of lighting and is counted once in the frame. It measured 0.014 ms at p99 in the first instrumented Long Rise run. This includes header release when fog is inactive. It does not measure a fog-heavy scene.

The cone path already retains sun shares across steady frames and reuses landscape visibility between rebuilds. Avoid caching a final point-light result by object or screen pixel. In cone_gather.glsl the camera footprint and wall inset change the receiver. The unmapped fade in landscape_sun.glsl depends on view distance. A reusable static result would need the exact adjusted ray, light and mapping state and a revision covering every static caster along the segment, including offscreen changes. Reapply view fade and moving occlusion on every draw. Test hit agreement, thin walls and moving shadows before enabling any reuse. The current change keeps these visibility tests intact.

### Intermediate storage

In cone_shade.comp each valid cell writes five 32-bit words for resolve. Ranked lamps at gather scales above one add seven words for exact reuse in fill. At 1920 × 1080 with scale two and full coverage that is 518,400 cells, or 10.37 MB for resolve plus 14.52 MB for reuse per frame. These are logical shader writes. Cache hits, reads and actual memory traffic require separate hardware counters. Invalid cells only write the sentinel. Keep full precision in the reuse path. Next compare the number of reuse reads with valid cells written and check device memory counters before changing this layout.

### CPU worker scheduling

Keep up to three helpers per frame memory, created on demand. The caller participates. Below 2,048 visible objects or four available logical CPUs, work stays serial. Use two lanes above those thresholds and four from 4,096 objects and eight CPUs. Retain per-object cache ownership and restore visible order. A wait over 2 ms selects serial packing for the next 30 calls. Borrowed jobs must finish before returning or resuming a panic. Test both caller and helper panic paths and reuse afterwards.

| Long Rise turn p99 in ms | Instrumented control | Incremental residency and serialization | With persistent workers |
|---|---:|---:|---:|
| Nanite assembly | 9.640 | 2.731 | 2.628 |
| Scene packing | 10.928 | 9.665 | 11.128 |

The worker run overlapped Windows compilation. Packing did not show a reliable win. Keep contention open and collect helper wait and serial fallback counts under real gameplay load. Do not infer a change in total lighting or completion of the 25% goal from these CPU observations.

### Verification and limits

Compared 12 settled directions with the instrumented control and 17 first-turn frames with the earlier cpuCShot control. Maximum normalized RMSE was 0.0115 and 0.0174 respectively. The images differ slightly. Review of the contact sheets showed consistent geometry, lighting and shadows. No shader, resolution, sampling or visibility quality setting changed.

The native Linux replay and Windows GNU build under Wine used the same host GPU. Wine presented 550 frames with affinity limited to four logical CPUs and logged 548 GPU timing records. Exercised the large-turn test with two and four CPUs and the material tests with simulated heap pressure. This leaves native Windows drivers, a physical lower-spec GPU and a fog-heavy scene unverified. Local evidence is in genos-debug/scene-updates.

The workspace and release editor built. All 346 renderer unit tests and 57 selected integration tests passed, including Nanite, skinned meshes, landscape, glass, scopes and material streaming. The existing 12 renderer Clippy errors and three unrelated file size violations remain.

## CPU contention and lighting buffer traffic

Start at 031a992b. Run the same release Long Rise replay with four logical CPUs, 550 startup frames, 140 warmup draws, three 240-frame rotations and two stationary views. Compare staging, worker waits, packing, CPU frame tails and GPU shade, resolve, fill and total lighting. Inspect settled headings and first-turn captures separately. Count shader payload from the actual gather grid. This machine lacks a hardware DRAM profiler, so keep logical bytes separate from elapsed GPU time. Preserve exact visibility values, object order, quality settings and resolution.

### First candidate

Split the visible list into one contiguous range per worker. Share the previous mesh keys read-only and merge misses in scene order. Retain the staging buffers. For exact fill, group the three raw components and four visibility shares by component and skip empty lamp slots. The first pair exposed an imbalance. Mean time waiting for a helper rose from 0.091 to 0.255 ms. Most valid cells had three or four lamps, so skipping empty slots alone left most writes intact. Try distributing small blocks across helpers and tagging exact unit visibility separately.

### Second candidate

Distribute blocks of 128 visible indices round-robin across the available workers. Each worker writes to disjoint slices of the retained staging vector. Merge only mesh key misses after the join. Compact skipped draws before relief and budget admission. Preserve the previous cooldown after long waits. Check changes in visibility, empty frames, shade changes, world identity and switching between parallel and serial frames.

For the ranked scale-two path, bit 15 of the packed lamp ID records exactly 1.0 visibility. The engine allows 4,096 lamps and the Rust assertion protects this boundary. The packed visibility in bits 16 through 31 stays unchanged. Resolve masks the flag from the ID. Fill uses 1.0 only for tagged lamps and reads the original full float otherwise, even when its packed representation rounded to the maximum. Empty entries still terminate the list. The three raw irradiance values stay full precision. No earlier frame can supply a shadow result.

Read the GPU gather buffer after each of 12 settled headings at 1366 × 768. Both builds had 2,195,546 valid cells, 35,493 exact reuse requests and 142,191 fresh fill requests in total. Of the 8,782,184 possible visibility words, 7,401,546 slots contained lamps and only 14,636 required a separate float. The shader writes three raw words per valid cell plus those floats. Exact reuse payload fell from 5.123 to 2.200 MB per frame (57.0%). Including the five packed words per valid cell and one sentinel per invalid cell, gather writes fell 32.1%. This counts logical stores. It does not measure DRAM transactions, reduce the reserved buffer size or imply a proportional timing improvement.

The first two second-candidate runs overlapped an unrelated game test and builds. Keep them separate. On the first run a 1,008 ms frame spent 895 ms in shape preparation and 9.55 ms in packing. The second run reached 31.72 ms CPU p99. Do not attribute that stall to a worker wait or claim that the new packing strategy fixes it.

### Image and shader checks

Compare the baseline readback run with the second candidate. The maximum normalized RMSE across 12 settled headings was 0.00485. In a separate capture of draws 139 through 155 on the first turn, the maximum was 0.00957. Contact sheets showed the same structures, ground detail, shadow edges and illumination. These frames are not pixel-identical. Retain the same lighting samples, shadow tests, resolution and geometry settings.

After moving the gather layout and lamp packing helpers to their own GLSL includes, compiled shade, fill and resolve with glslc. All three SPIR-V modules matched the measured candidate after stripping debug records and compacting IDs. The profiler reads the gather grid only after each screenshot and outside the timed rotations.

### Balancing expensive blocks

The quieter 550-frame startup runs stopped at different heights before the character had settled. Increase startup to 850 frames and check the logged camera eye before accepting a timing comparison. The baseline and fixed-block runs then started at (−12242.728, 208.71593, −16364.544). On the three turns, mean staging fell from 0.907 to 0.869 ms, but mean helper wait grew from 0.020 to 0.037 ms and mean packing from 3.013 to 3.133 ms. The fixed assignment can still give one worker many expensive objects.

Try 64-object blocks claimed on demand. Hold the mutex only to remove the next disjoint pair of input and output slices from the iterator. Do all draw preparation, key lookup and key creation outside it. The ordered output and per-worker pending keys stay unchanged. Use the same serial path below the parallel threshold. Check the 99th percentile of helper wait and packing separately from whole-frame time.

### Final verification

On Linux with the RTX 4070, restrict the game to logical CPUs 0–3. Use the instrumented release game and the same cooked Long Rise fixture. Count worker wait after the caller finishes its work, with zero on serial frames. Capture screenshots separately from the timed turns. Each timed run has 720 rotation frames, 360 stationary frames and 12 readback views. The replay instrumentation and logs are local in genos-debug/contention. The production build does not read back the gather buffer every frame.

All 347 renderer unit tests and 57 selected integration tests passed, including the two- and four-CPU order checks, Nanite rendering, skinned regions, glass, landscape shadows, scope pictures and material streaming. The workspace and release editor built. The editor rendered both cooked Humvee body fixtures identically. The final on-demand version showed no visible regression against the control in 12 settled views (maximum normalized RMSE 0.00218) and 17 first-turn frames (0.00677). These tests do not cover every scene or GPU. The same 12 Clippy findings and two unrelated file-size violations remain.

### Matched results and decision

Run control then on-demand, followed by on-demand then control. All four 850-frame starts reached the same camera coordinates. Pool the 1,440 rotation frames per build separately from the 720 stationary frames. Times below are milliseconds. CPU draw duration includes waits and presentation. GPU times are timestamp intervals and overlap CPU work.

| Rotation metric | Control mean | Updated mean | Control p99 | Updated p99 |
|---|---:|---:|---:|---:|
| Helper wait | 0.025 | 0.010 | 0.687 | 0.129 |
| Visible draw staging | 0.949 | 0.869 | 4.201 | 3.134 |
| Scene packing | 3.104 | 3.067 | 7.082 | 6.376 |
| CPU draw | 9.996 | 10.122 | 16.638 | 17.130 |
| GPU shade | 1.508 | 1.504 | 2.680 | 2.737 |
| GPU resolve | 1.171 | 1.159 | 2.168 | 2.183 |
| GPU fill | 0.955 | 0.998 | 2.134 | 2.263 |
| GPU lighting | 5.936 | 6.025 | 10.176 | 9.454 |
| GPU frame | 8.515 | 8.581 | 13.029 | 12.266 |

Helper wait p99 improved in both orders (0.600 to 0.223 and 0.687 to 0.038). Packing p99 changed from 6.365 to 6.542 in the first pair and 7.889 to 5.757 in the reverse pair. CPU draw p99 changed from 15.319 to 17.456 and 16.960 to 16.031 respectively. For the stationary cameras, CPU draw p99 fell from 12.947 to 12.147 and GPU frame p99 from 10.921 to 10.534. Mean stationary fill rose from 0.641 to 0.742. The final first pair reproduced the same valid cell and full-float counts as above.

Keep on-demand scheduling for the lower helper waits and the planar cache for lower logical writes and improved pooled GPU tails. Two pairs do not prove a general frame-rate improvement. Total CPU draw p99 rose 3.0% and mean GPU lighting rose 1.5%. The 25% lighting goal remains open. Next isolate fill reads versus stores on hardware with DRAM counters, then trace shape preparation during memory pressure separately from CPU packing. Repeat on native Windows and a lower-memory GPU before generalizing.

## GPU fill and geometry under pressure

Start from 0e5c3ab3. Repeat the 850-frame Long Rise setup on four CPUs. Exercise a full geometry heap in the isolated replay while leaving texture budgets and visible draw admission unchanged. Track actual dirty bytes, misses, time in shape upload, fill and total lighting. Check the same camera positions and compare against ordinary residency. The earlier 895 ms event spent only eight microseconds building three misses and submitted 2,496 bytes. Separate upload resource churn from mesh generation and driver waits.

### First pressure run and changes

In a private replay build set heap usage to the heap budget when calculating the retention radius and return allowance. Check that cached bytes and the radius stay at zero. This forces geometry churn without starving the OS or changing shader inputs. The control had 342 upload frames in 720 turn draws. The largest upload was 6,720 bytes. Mean miss construction on these frames took 3.96 microseconds and the shape upload interval took 630 microseconds. This interval includes waiting on the previous copy, page management and submission.

For a batch of up to 64 KiB and 32 spans, record the bytes with vkCmdUpdateBuffer into a reusable graphics command buffer. Wait for the previous submission before page retirement or command reuse. Keep vertex and index reads ordered with the transfer. Retain a single fence and pool until teardown. Fall back to the existing staged copies above either limit. Both paths validate the spans first. Repeated turns at full usage and a return to ordinary usage must preserve upload accounting.

In the separate GPU fill experiment, unroll the fixed-size loads for exact reuse. Keep all four lamp slots in registers and guard loads from absent or exact-unit shares. Preserve the first-empty termination in actual light evaluation, including the order of floating-point additions. Measure fresh and reused pixels together and compare against the earlier scalar loop.

### Separate the two ends of the fill list

The first combined experiment reduced median upload time on dirty frames from 0.654 to 0.023 ms. GPU fill mean rose from 0.990 to 1.017 ms. Do not adopt the loop change alone.

The second experiment uses the same shader with a Vulkan specialization constant. The fresh pipeline gathers surfaces and the exact pipeline loads only same-frame results. Each consumes a separate indirect count generated by the existing argument pass. Use header words 108–110 between the specular word and the previous layout at 112. Clamp the two counts to the combined pixel capacity. Dispatch the exact path only for ranked scenes above scale one. Both dispatches stay inside the existing fill timestamp. Neither pipeline changes the light list, attenuation, shadow tests or precision.

### Reject the extra dispatch and investigate preparation stalls

The split dispatch averaged 1.017 ms fill against 0.991 ms for the control in a repeat pair. Stationary fill also increased, from 0.735 to 0.804 ms. Remove the extra pipeline and indirect argument. Two other split runs had unusually slow CPU preparation. On the worst frame (225.505 ms preparation), shape upload took 0.071 ms. This is distinct from the earlier upload stall. Other builds ran during the experiment. The forced heap does not reproduce OS paging or driver stalls deterministically.

Nanite started scoped threads for batches of newly visible clusters immediately after draw packing had joined. Test the existing persistent team on these borrowed jobs. Preserve the largest-first queue, deadline, per-worker minimum progress, and serial insertion order. In fill, test reading the four packed words together. A lamp needs a float only when its ID is nonzero and its exact unit flag is clear. Skip the entire fractional-load loop when none qualify.

### Checks and comparison method

The updated engine built the workspace and release editor. All 348 renderer unit tests passed. The selected integration suites passed 27 Nanite and skinning tests, 19 lighting, shadow and geometry growth tests, nine scope tests and 14 material streaming tests. The latter include entering full pressure twice and returning to normal residency. The same 12 Clippy findings remain. The two pre-existing file-size failures are in cone_gpu.rs and nanite_world.rs.

The first candidate and control were run in both orders. Later builds overlapped unrelated application tests, so report the final consecutive pair separately. Each release run uses 850 startup frames, 140 warmup draws, 720 turn draws, two 180-frame stationary directions and 12 readback directions. The geometry override runs only in the private test executable. All 342 dirty turn frames per build together uploaded 468,288 visible bytes from 669 misses. There were no speculative uploads in the pressure test.

For the fill screen, rotate six pipelines in one process every 20 frames at each of three fixed Long Rise headings. Discard the first 120 draws per heading and three frames at each block boundary. Keep the middle 14 of each block. Assign GPU timestamps to the submitting frame two flight slots earlier. Compare the original, fixed-loop unroll, packed ID test, unrolled lamp evaluation, non-unrolled lamp evaluation and glslc -O.

### Packed ID experiment under pressure (rejected)

Run the persistent workers, small updates and packed ID candidate, then the control. The camera started at (−12242.728, 208.71593, −16364.544) in both runs. Times in milliseconds. The first row includes only draws with visible uploads. The other rows include all rotations.

| Interval | Before median | After median | Before p99 | After p99 |
|---|---:|---:|---:|---:|
| Shape uploads on dirty draws | 0.656 | 0.021 | 1.229 | 0.065 |
| Shape uploads across turns | 0.359 | 0.003 | 1.165 | 0.050 |
| Earlier geometry preparation | 0.531 | 0.484 | 8.131 | 8.687 |
| CPU draw | 10.089 | 9.642 | 22.272 | 21.412 |
| GPU fill | 0.830 | 0.804 | 2.161 | 2.204 |
| GPU lighting | 5.944 | 5.792 | 9.345 | 9.873 |
| GPU frame | 8.527 | 8.336 | 12.336 | 12.565 |

The upload reduction held across pressure runs. On dirty frames the maximum rose from 2.843 to 6.057 ms despite lower p99. Across all turns the maximum shape interval fell from 9.438 to 6.057 ms. The previous 895 ms stall did not recur in this control, so the test cannot establish that extreme system-memory stalls are fixed. The earlier preparation interval includes feedback and cluster processing. Its mean fell from 0.978 to 0.918 ms but p99 rose. Mean GPU fill changed from 0.976 to 0.971 ms on turns and 0.735 to 0.733 ms stationary. That alone is insufficient evidence of a GPU win.

Compared the 12 settled pressure views (maximum normalized RMSE 0.00186) and 17 first-turn frames against the earlier ordinary-residency control (maximum 0.01679). The views showed consistent structures, shadow edges and ground detail. There were small pixel differences. No changes to view distance, asset detail, lighting samples or shadow quality. Local images, timings and replay scripts are in genos-debug/fill-pressure.

### Keep the original fill shader

Two launches at 0°, 210° and 270° yielded 420 timed draws per shader across both launches. The packed load reduced mean fill from 0.940 to 0.921 ms in the first launch and increased it from 0.920 to 0.938 ms in the second. Combined mean fill was 0.930 versus 0.929 ms, and GPU frame p95 rose from 10.504 to 10.954 ms. Unrolling loads also reversed direction between launches. None of the six variants demonstrated a reliable lighting improvement. Keep the original shader and the single dispatch. The 25% lighting target remains open.

### Final geometry changes with the original shader

Compare 0e5c3ab3 with a6fbb00e and 61c47005 together. Both use the original shader. In the final consecutive Long Rise replay on RTX 4070 Vulkan, run the changed build first (fillProdRev), then the control (fillALast). Both used the same eye, 342 frames with uploads, 669 misses and 468,288 bytes. All times below are milliseconds.

| Turn interval | Before mean | After mean | Before median | After median | Before p99 | After p99 |
|---|---:|---:|---:|---:|---:|---:|
| Upload on frames with new geometry | 0.653 | 0.018 | 0.632 | 0.017 | 1.354 | 0.041 |
| Upload across all turns | 0.361 | 0.009 | 0.352 | 0.003 | 1.138 | 0.035 |
| Earlier geometry preparation | 0.799 | 0.781 | 0.438 | 0.415 | 7.170 | 7.269 |
| CPU draw | 10.230 | 9.466 | 9.552 | 8.685 | 19.414 | 18.443 |
| GPU fill | 0.986 | 1.058 | 0.835 | 0.984 | 2.169 | 2.212 |
| GPU lighting | 6.065 | 5.542 | 5.800 | 5.014 | 10.615 | 10.792 |
| GPU frame | 8.719 | 8.052 | 8.363 | 7.508 | 14.539 | 13.323 |

In the earlier comparison (fillAPair to fillProd), other builds overlapped the changed run. Median upload on frames with new geometry fell from 0.656 to 0.030 ms and p99 from 1.229 to 0.080 ms. Preparation p99 rose from 8.131 to 18.251 ms and CPU draw p99 from 22.272 to 48.676 ms. Mean fill moved from 0.976 to 0.960 ms. Only the upload savings were consistent. Worker reuse removes thread creation but its independent timing effect remains uncertain. Stationary lighting in the consecutive pair averaged 5.804 and 5.802 ms. Avoid extrapolating turn averages to a general lighting gain.

Inspected both sets of 12 settled views and 17 first-turn frames against ordinary residency. Maximum normalized RMSE was 0.00479 and 0.00310 for the settled pairs and 0.00394 for the first turn. No visible loss of terrain detail, structures or shadow edges. The rebuilt editor also rendered the Assault Element Humvee body fixture. All 348 renderer unit and 69 selected GPU integration tests passed on the final code. Local comparisons are in genos-debug/fill-pressure/{prod,rev,prodcold}.jpg.

Next, capture real heap pressure with separate fence wait, page allocation and queue submission timings if the extreme stall recurs. For fill, measure fresh and exact pixel counts alongside GPU time per heading before testing another shader change.

## Share visible work across passes

The [native receiver experiment](experiments/shared-receivers.md) covers
the ranked lamp layout, shared tile classification, material gradients,
empty GI intervals and the three rejected ways of sharing triangles across pixels.
It separates counter readback from frame time and measures lighting
including the sky, glass and reflections.
