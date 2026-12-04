# Grading corpus sources

The corpus documents and scans are not in the repo (sizes, and licences that ask for attribution). Put them in one folder and point `GENOS_EVAL_CORPUS` at it (default `/workspace/ge-eval`); scans go in its `scans/` subfolder.

## Known-good controls (imported from glTF)

- `scans/LeePerrySmith.glb`: "Infinite, 3D Head Scan" by Lee Perry-Smith (Infinite Realities, based on a work at triplegangers.com). Licence CC BY 3.0 Unported (https://creativecommons.org/licenses/by/3.0/). File from the three.js examples: https://raw.githubusercontent.com/mrdoob/three.js/dev/examples/models/gltf/LeePerrySmith/LeePerrySmith.glb, licence text alongside it (`LeePerrySmith_License.txt`). 405 KB, 8,844 vertices after welding. Used only as a measuring control; attribute if redistributed.
- `scans/grab3d-human-head-light.glb`: "Human Head" by Grab3D, light GLB, https://grab3d.com/models/anatomy/human-head/ (download https://grab3d.com/dl/human-head/human-head-light.glb). Licence CC0 1.0 (`LICENSE.txt` in the download). The licence discloses it is AI-assisted: an image-to-3D base mesh and textures, cleaned up in Blender. It is a well-made head, not a scan of a person; treat it as a second, independent control. 15 MB, 239,053 vertices after welding.

## Known-bad and in-progress sessions (kernel documents)

Saved from the agent's own head runs on 2026-12-04 (`/workspace/ge-live/h2`, `/workspace/ge-live/hd`): `h2-r3-6.json`, `h2-r5-2.json`, `h2-r7-5.json`, `hd-b11.json`, `hd-c3.json`, `hd-d1e.json`, `hd-g5-pruned.json`. Own work.

## Photo references

The feature photos and the Fairbanks proportion guide are listed with their Commons pages and licences in `/workspace/ge-live/refs/SOURCES.md`.
