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
