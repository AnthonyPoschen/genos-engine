# Asset previews in Find and Inspect

This is a proposal for the existing editor. Today, [Find → Assets](../asset-browser.md#find-in-genos-editor)
opens file details. Supported mesh documents have **Open in viewer**.
Settings → Meshes still opens the document drawer.

## Picking a tree among thousands

Give each visible result a small, fixed-size image slot. Keep the result in
place as the image arrives. Keyboard navigation and Enter should work immediately.

- **Assets** shows one row per logical asset, including unused assets. Show a
  preview, source name and the shortest path that distinguishes similar names.
- **Scene** shows a row per placement. Show the instance name, source and
  camera distance. Two thousand identical trees can share one image. For
  “which tree by the gate?”, highlight the focused placement in the scene
  without changing selection. Offer Frame for an offscreen object.
- Use a recognizable icon for lights, cameras, missing sources and unsupported
  formats. For a light, show its current color beside the icon.

## Getting a useful image

Start with PNG and JPEG textures using `Library::thumbnail`. A companion
albedo map can be a texture swatch. It says little about a tree's silhouette.

For models, render the object alone against a neutral background. Start from
a slightly elevated three-quarter view with soft lighting. Fit the visible
bounds with a margin, preserving the object's authored up direction. Keep the
preview independent of the scene camera, weather, occlusion and editor overlays.
Try an alternate angle for an edge-on silhouette. Let an author choose a better
view for unusual assets. Check tall trees, flat signs, long props and dark
materials at the actual row size.

## When a cached preview expires

Key the image by project and source identity, the content of the model and
its render dependencies, any appearance overrides, view, size and preview
renderer version. Use the live document revision for unsaved edits. A rename
of a placement, camera movement or a change of distance can reuse the image.

1. Draw cached results immediately. Schedule missing visible rows first and
   merge requests for the same image. Queue only a small look-ahead.
2. Use file change notifications and Refresh to identify possible changes.
   Recheck affected dependency hashes off the UI thread. Changing a leaf
   texture invalidates every preview using it, even if the mesh never changed.
   Start with [the asset registry](../../../crates/assets/src/registry.rs)
   and the [reference graph](../asset-references.md).
3. Drop completed work if its source revision changed. Match results by key
   after scrolling or reordering. Bound memory and disk use and evict the
   least recently used images. A missing or corrupt image falls back to an
   icon. Retry when its source changes.
4. Upload small images together. Measure cold searches, warm searches, frame
   time, queued work, cache hits and bytes. Avoid one UI rectangle per texel.

## Opening a larger preview

Give a supported file or instance a **Preview** action beside its source.
Return with Escape to the same query, scroll position, selection, pins and
camera. Keep the instance label separate from the source. Reuse the existing
[background loader](../../../crates/editor-dock/src/window/viewer_load.rs)
and viewer controls. Test two files with the same name in different folders.
The current document lookup in `view_open_file` uses the file stem.

Keep recording controls reachable before enabling a viewer transition during
a walkthrough. Until then, leave the author in the scene with the recording
intact. A future walkthrough should identify the source, instance and viewer
action at the time of each interaction.

## Delivery checks

1. Show texture previews, placeholders and scene focus. Compare Find with
   empty and warm caches. Arrow keys must remain responsive during loading.
2. Add native mesh thumbnails and the larger preview. Test 2,048 placements
   sharing one source, then a material override on just one. Verify a texture
   edit updates the affected previews and a placement rename renders none.
3. Test missing files, quick changes of preview, duplicate file names and
   Escape while loading. Confirm the editor restores the previous view.
   Add imported models such as GLB through a read-only render path once
   those checks pass. Inspect saved images for both search scopes.
