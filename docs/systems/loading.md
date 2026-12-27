# Loading

Loading turns file bytes into assets. A caller can load an asset with no window and no GPU.

The [native mesh path](asset-loading.md#native-mesh-loading-in-the-scene-runner) uses the same in-memory PNG decoder as other callers. The scene program decodes sibling maps concurrently with at most two extra workers per set. It caches requested resolutions by file path and modification time, evicting the least recently used entries above 96 images or 512 MiB. Eviction releases cache references. Active snapshots and world atlases own their own references or pixels.

After a large import, a game can call `native_mesh::release_texture_cache()`
to release the source and packed maps. Active snapshots keep their pixels.
A later request for an evicted map can read the file again.

On 64-bit Linux, the texture and collision workers share the
`genos_load::page_file::Mapping` implementation. It accepts a byte slice
or a writer that fills an anonymous temporary file. The resulting mapping
is read-only. See [terrain residency](terrain.md#collision-residency) for
the distance policy and fallback.

The renderer shares RGBA atlas pixels with the world. When the image exceeds
the device limit, it rearranges the rows into strips. It keeps filtered mips
of 4 MiB or less and regenerates larger ones in batches when a page is due.
Each step uses the same box filter and rounding as the full chain. Repeated
uploads trade CPU time for less retained RAM. Cooked block textures keep
their supplied mip data. The Vulkan texture buffer holds the complete transfer.

When an atlas changes size, the renderer waits for the device, preserves
any saved preview and releases the superseded image before allocating its
replacement. This avoids holding two large images during the switch to Play.
The `material_stream` tests check world changes and preview restoration.

Each reusable command buffer keeps up to 16 MiB of mapped staging space for
routine updates. Larger scene uploads use temporary buffers released on reuse
after the fence signals. A single large import no longer sizes the standing
allocation for subsequent frames.

When a geometry pool grows, the GPU needs both buffers until the copy
finishes. If Vulkan still reports insufficient device memory after cache
eviction, the renderer tries a compatible host-visible, coherent memory
type outside the local heap. The log records `gpu_pool_fallback` with the
allocation size and both memory types. That pool can stay in system RAM
until replacement or teardown. Access across PCIe can slow frames. Check
available system RAM as well as the GPU budget when running games together.

For output, `genos_load::encode_rgb` writes tightly packed RGB8 rows
to a PNG in memory. The debug tools and project server use this encoder
for the same top-left image orientation.

## Goal

A game can load an image, a texture, a texture map, a mesh, a material, an animation, PCM samples, and a font. The same bytes produce the same asset from a file path and from memory.

## Intent

Decoders read bytes only. They do not open a window, an audio device, a GPU, or a socket.

A mapped window does not decode a scene on the frame thread. The frame shows a loading picture and keeps pumping. The read runs on `genos-scene-load`. See [window](window.md).

A file path and a memory block are byte sources. A network payload and a disc payload use the same decoders after the bytes arrive.

An image is RGBA8. The origin is the top-left. A texture keeps a name and that image.

A texture map keeps one image, frame rectangles, and named clips. The description is text. It is not a second image codec.

A mesh is triangles from a Wavefront OBJ file. A material is a flat color and an optional texture file name.

A glTF 2.0 scene (`.gltf` or `.glb`) is meshes, metallic-roughness materials, decoded images and placed instances. A mesh has primitives: indexed triangles with positions, normals, optional `COLOR_0`, `TEXCOORD_0` through `TEXCOORD_7`, and tangents, and one material. An instance is a mesh and its node's world matrix (column-major, as glTF stores it).

An animation is timed transform keys. Rotation is a quaternion in x, y, z, w order. `Quat::slerp` takes the short arc when the dot product is negative.

PCM is 16-bit, mono or stereo. Samples are interleaved. A font glyph has a horizontal advance and a simple outline in font units.

A missing path, a Git LFS pointer, a truncated stream, and unrecognized bytes return `LoadError`. They do not return an asset. A pointer is the text Git leaves when the checkout skipped LFS smudge; the message names the path and says the asset bytes are not in this checkout.

## Code

The crate is `crates/load`, package `genos-load`.

- `ByteSource`, `FileSource`, and `MemorySource` are in `src/source.rs`.
- `load_image` and `decode_image` decode a PNG (`src/png.rs`, inflate in `src/inflate.rs`) or a JPEG (`src/jpeg.rs`), chosen by the first bytes.
- `load_gltf` and `load_gltf_file` read glTF 2.0 in `src/gltf.rs`. JSON comes from the `genos-json` crate (`crates/json`), shared with the MCP server. `cargo run -p genos-load --example gltf_info -- file.glb` prints what a file holds. Its colored vertex count includes each primitive once, after flat shading and before instancing. `GltfScene::image_uris` is the external file URI of each image, parallel to `images`. A buffer image and a `data:` URI are `None`.
- `select_lod` in `src/lod.rs` picks a cooked mesh level from view-space depth and an upper bound on the instance transform's operator norm. It does not simplify. Simplification is `genos-cook`. The draw still uses level 0. `.gcook` version is `GCOOK_VERSION`.
- `load_texture` and `load_texture_map` start in `src/lib.rs`. The map parser is in `src/texture.rs`.
- `load_mesh` reads OBJ text in `src/mesh.rs`.
- `load_material` reads the material text in `src/material.rs`.
- `sample_channel` and `sample_clip` in `src/skin.rs` sample a skeletal clip. Rotation uses `genos-math` `Quat::slerp`. The one-node text clip is gone.
- `load_pcm` reads WAV data in `src/wav.rs`.
- `load_font` reads a TrueType font in `src/ttf.rs`.

`crates/load-check` calls this public API. It does not link the window or the renderer.

The texture map text is:

```text
frame <name> <x> <y> <width> <height>
clip <name> <frame-seconds> <frame-name> <frame-name> ...
```

The material text is `color <red> <green> <blue>` and optional `texture <file-name>`.

`#` starts a comment line in each text file.

## Game use

Build a `FileSource` or a `MemorySource`. Pass that source to the `load_*` function for the file kind.

Pass the image source and the description source to `load_texture_map`. Call `TextureMap::sample` with a clip name and a time in seconds.

Call `sample_clip` with a skeletal clip and a pose time in seconds. Call `Font::glyph` with a character. Read `pixel` on a texture.

Pixels, triangles, frame rectangles, glyph outlines, and PCM samples stay in the load result. Upload or playback is a later call.

## Limits

The loader reads the whole source into memory. It does not stream.

PNG images are 8-bit and not interlaced. Each edge is at most 8192 pixels. JPEG images are baseline or progressive Huffman, 8-bit, greyscale or YCbCr (Adobe RGB too), any chroma subsampling, at most 8192 pixels per edge; chroma is upsampled bilinearly, within 3 levels of libjpeg. Arithmetic-coded, lossless and 12-bit JPEG, GIF, WebP, BMP, DDS, KTX, and block-compressed textures are not decoded.

glTF: triangle lists, strips and fans; points and lines are skipped. A primitive without normals gets flat normals (its vertices are unwelded). Sparse accessors, `byteStride`, normalized integers, `data:` URIs and `KHR_materials_emissive_strength` are read. A file that requires any other extension (Draco, meshopt, KHR_texture_basisu, texture transforms) is refused. Skins, `JOINTS_0`/`WEIGHTS_0` (and a second set, reduced to four influences), inverse bind matrices, and linear or step clips are read onto the scene. A missing inverse bind is identity. Cubic-spline samplers, morph-weight channels, and channels aimed at a node that is not in the skin are noted and omitted. Morph targets, cameras, and lights stay ignored. `TEXCOORD_0` through `TEXCOORD_7` are kept. A material slot's `texCoord` selects the set. Direct glTF loading keeps the linear RGB channels of `COLOR_0` (VEC3 or VEC4) through flat shading. It ignores vertex alpha. The current editable source and cooked mesh formats omit vertex colours. `load_gltf` stores an RGBA8 mip chain on the scene until a BC7 encoder is chosen: sRGB images are boxed in linear light, linear images in the stored values, normals as vectors. Byte 128 is the normal axis zero, so opposite X encodings average to (0, 0, 1). The load marks the coarsest mip resident. Finer mips are a per-frame decision in `stream`: screen-space derivatives, `texture_quality`, and the shared VRAM budget. A missing mip samples the finest coarser resident level, or the factor colour. `HotReload` keeps the old page until the upload finishes, then the next sample sees the new page. The server still uploads nothing. The budget is the client's heap. Images decode on load, single-threaded (Sponza: 69 images, about 4 s in release); the bake cache keeps the result.

FBX is not decoded. A face with more than three vertices becomes a triangle fan.

For [terrain detail height](terrain.md), a direct glTF material can declare `"extras":{"genosHeightInBaseAlpha":true}`. It requires opaque coverage, a base color texture and explicit `metallicFactor` zero. The source raster keeps that texture's alpha for linear height, leaving roughness in the normal atlas alpha.

Set `extras.genosHeightSpanMm` to specify the height difference in millimetres between alpha 0 and 1. The span defaults to 16 mm. An explicit span requires `genosHeightInBaseAlpha` set to `true` and must be an integer from 1 to 1000 inclusive. The loader reports the material index and field for invalid values. The cooked path omits both fields. Use an ordinary RGB base texture without the flag for a flat material.

An editable source directory (`gsrc`, [ADR 0044](../adr/0044-agent-source-assets.md)) is not a loader input. `genos-source` turns that directory into the import document the cook already reads. This crate still reads OBJ, the text material, and glTF.

The material stores a file name. It does not sample that texture.

The animation does not move a mesh. WAV playback is the audio system. This crate does not open a device. OGG, MP3, and FLAC are not decoded.

A composite TrueType glyph returns an error. The loader does not hint, kern, or shape text.

This crate does not upload pixels or triangles to Vulkan.

## Networking

Gameplay networking still waits. These lines are the contract for the shade.

- **Replicated state.** `AssetId` (SHA-256 of the source bytes) and the material-record hash for assets referenced by bodies in interest. Texture pages stay on the client. A BC7 package and an ASTC package share the sim hash and differ in the render hash.
- **Authority.** The server names the `AssetId`. The client loads it. A local sim hash that differs from the snapshot is a fault.
- **Prediction / rollback.** None for a material. Until the render subset arrives, the draw uses the factor colour. A rollback leaves resident pages where they are.
- **Determinism.** The same source bytes and the same cook settings produce the same shade factors on every machine. Block compression may differ by `bc7_colour_rmse` and stays out of the sim hash. The picture is not a sim input.
- **Headless server.** `LoadProfile::Sim`. No texture upload, no Vulkan device, no page table. Factors are not drawn.

## Decisions

[ADR 0007](../adr/0007-native-calls-go-to-the-system-and-vulkan.md) keeps third-party crates off the audio device and the network. This crate does not link those devices. Inflate lives in this crate.

[ADR 0014](../adr/0014-pbr-materials.md) is the shade. `shade_uv` is the one metallic-roughness sample. Diffuse albedo is base colour times (1 − metallic).

## Keep frequently equipped meshes ready

Call `StaticMesh::prepare` on a loader thread to triangulate a rigid mesh
and resolve its texture tiles. Call `PreparedStaticMesh::reserve` once on
the destination world before adding transient actors. Keep the returned
`ResidentStaticMesh` with that world. Its draw instances share the reserved
materials and bind palette. Removing an instance leaves those resources in
place. Discard the handle when replacing the world or rolling back a surface
mark from before the reservation.

Assault Element reserves the two first-person receivers. A change to a
sight only changes the attached geometry and procedural surfaces. Each
reservation costs CPU memory for a draw template and space for unique tiles
in the shared GPU atlases. Reserve a bounded set of interchangeable items.

## Check cooked geometry before packaging

The [editor](editor/README.md#background-model-cooking) and the
[packager](packaging.md) use the same sidecar cook. Each file records the
source hash, the external buffer and image hashes, and the cook settings.
A changed input, invalid record or changed settings triggers a rebuild.
A matching record stays untouched. Each rebuild writes a temporary file
before replacing the old one. When a source is present, the loader checks
its inputs before using the cluster data.

### Load models without glTF source files

`genos-cook --sidecar` writes a GCR4 file beside the source. It can reuse
the cluster data in a matching v3 file on the first upgrade. The older
manifest cook still writes its own geometry records.

The GCR4 header gives the length of the compressed v3 geometry section.
A binary scene follows. Both sections use independent 2 MiB zlib blocks.
The trailer covers the whole record. The scene stores the original vertex
attributes, materials, image pixels, node instances, skins and animation
channels. The loader reconstructs the mip levels with the same filter and
colour spaces as the glTF importer.

The optional BVH1 suffix stores the triangle permutation and preorder leaf
counts for landscape lighting. The renderer refits the bounds on load.
Older GCR4 files without this suffix fall back to a local build. Ship the
updated runtime with newly cooked files. See [lighting measurements](lighting/nanite-work.md).

Call `load_gltf_file` or `load_gltf_file_phased` with the logical model
path. If the glTF source is absent, Genos reads the sibling `.gcook`,
checks the record and binds its cluster data in primitive order. You can
also pass a GCR4 file directly. No external buffer or image is needed.
Use `model_path` before canonicalising a model path for a cache key.

The sidecar loader validates each cluster page and retains its compact bytes in RAM.
The renderer expands the root at admission and detail pages on demand.
After each upload it releases the temporary arrays. The upload budget counts expanded
vertices and indices. Eviction and reload require no file reads. A caller that needs
the vertex arrays of a stored page uses `ClusterPage::decoded`. The standalone
`decode_geometry` API still returns fully expanded pages for tools.

For a terrain import, use `load_gltf_file_scoped`. Pass the returned scene
to the renderer inside `SidecarLease::with_dags` on the importing thread.
When the closure returns, only the selected draws keep their cooked pages.
Independent imports can use the same geometry at the same time.
The regular `load_gltf_file` API keeps its process-wide registry.

For one model, run `genos-cook --sidecar FILE`. Test background updates with
`cargo test --locked -p genos-editor --lib autocook`. Test release selection,
cache reuse and repair with `cargo test --locked -p genos-package`.

## Regenerate glTF test fixtures

Run `cargo run -p genos-load --example make_gltf` to write the cube, quad and triangle fixtures under `./genos-debug/fixtures`.
Use `--out crates/load/fixtures` to replace the checked-in copies. The quad embeds the existing gradient JPEG.
