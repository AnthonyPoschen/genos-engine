# Asset organization

Status: built for the catalogue, the manifest, the mount match, the search and the scaffold (`crates/assets`: `catalogue.rs`, `manifest.rs`, `mount.rs`), on the `genos-assets` CLI, on MCP (`editor_assets_catalogue`, `editor_assets_search`, `editor_assets_related`) and in the editor's Assets panel. The M4, its attachments and magazines, the pistol and the soldier have manifests; the 38 material recipes describe themselves. No file has moved yet: the migration below is a later, separate change.

## Goal

An agent or a person finds the thing they need, sees what it is for, and reuses it instead of making a copy. One thing (the M4) is one entry, not files in five folders. A new weapon, attachment, magazine or garment goes in a known place, and the tools say what fits what.

## The problem it fixes

- About 350 registry lines. Each mesh brings 4 to 6 companion files (albedo, normal, ORM and tint maps, a material legend, a `.weapon` rig) at the same level as the mesh.
- Folders are by type (`meshes/`, `weapons/`, `anims/`, `materials/`), so the M4 is in five folders.
- Nothing says what a file is for.
- An agent finds only what it thinks to search for, by path.

## Intent: five parts

1. **Logical assets.** One entry per thing, with its companion and built files folded under it. Companions are hidden by default.
2. **Role and description.** Every top-level asset has a role and a one-line description, written by whoever makes it. `genos-assets check` names a top-level asset without them.
3. **Families and libraries.** A family folder holds what is unique to one thing (`assets/weapons/m4/`). Shared things live in a library by what they are (`assets/attachments/optics/acog/`, `assets/magazines/stanag_30/`, `assets/materials/`, `assets/clothing/`). Each family or library item has a manifest at its root.
4. **Compatibility by mount standard.** A weapon slot names the interface it accepts and its room; an attachment names the interface it provides and its footprint. Fit is a match, plus short per-weapon overrides. Clothing fits a body type and a magazine fits a well the same way.
5. **One search.** The panel and MCP search name, description, tags, role, family, slot, mount and material names, with synonyms, thumbnails and relationship queries.

## Terms

`CONTEXT.md` defines logical asset, companion file, family, library, manifest and mount standard.

## Logical assets

`Catalogue::build(&Index)` makes the list. A file belongs to one logical asset:

| Rule | Example |
|---|---|
| A manifest item owns the files its `files` lists. The first is the main file. The manifest is a member too. | `m4_rifle.manifest` owns `m4_rifle.json`, its maps and `m4_rifle.weapon` |
| A file named `<main>_<suffix>` beside a main file is its companion. Suffixes: `albedo`, `normal`, `orm`, `tint_mask`, `roughness`, `metallic`, `ao`, `height`, `emissive`, `id`, `materials`. | `pistol_orm.png` belongs to `pistol.json` |
| A `.weapon` rig belongs to the mesh it names. | `assets/weapons/pistol.weapon` belongs to `assets/meshes/pistol.json` |
| The material legend `<main>_materials.json` is read for its material names (search). It is not a listed asset; it is a member. | `m4_rifle_materials.json` gives `anodized_aluminium`, `brass`, ... |
| Maps with no main file are one `texture_set`, the first map the main. | `assets/built/soldier/tex/soldier_gear_*` |
| Any other file is its own logical asset, with a role read from its folder and kind (`test_fixture` under `assets/test/`, `source` under `assets/source/`, `template`, else `mesh`, `texture`, `rig`, `animation_set`, ...). | `assets/rigs/humanoid.skeleton` is a `rig` |

A material recipe (`.recipe`) that has a `description` is described: it needs no manifest. A family with no `family` field is read from the first folder that is not a type folder (`assets/meshes/m4/...` is `m4`).

## Roles

`character`, `weapon`, `attachment`, `magazine`, `clothing`, `kit` (worn equipment), `prop`, `material`, `animation_set`, `animator`, `rig`, `template`, `texture_set`, `scene`, `script`, `source`, `test_fixture`, and `library` (a manifest of several items). Attachment categories: `optic`, `sight`, `muzzle`, `grip`, `light`, `laser`, `mount`.

## Target layout

```text
assets/characters/<name>/        one character: body, rig fit, its own clothing variants
assets/weapons/<name>/           only what is unique to one weapon: body mesh, maps, .weapon rig, its clip sets
assets/attachments/<category>/<name>/   shared attachments: optics, sights, muzzle, grips, lights, lasers, mounts
assets/magazines/<name>/         shared magazines
assets/clothing/<name>/          shared garments, by body type
assets/kit/<name>/               shared worn equipment (helmets, pouches, carriers)
assets/props/<name>/             placed objects
assets/materials/                material recipes (a library; a recipe describes itself)
assets/anims/                    clip sets and animators shared by a skeleton
assets/rigs/                     skeletons
assets/source/<name>/            originals, references, build scripts, CREDITS.md
assets/test/                     engine test fixtures (test_*), not game art
```

Something unique to one weapon (its receiver, its own rig clips) goes in the family. Something two weapons could use, or a player could swap (an optic, a magazine), goes in a library, even when only one weapon uses it today.

## The manifest

A JSON file `<name>.manifest` (format `genos-asset-manifest`, version 1) at the root of a family or library item. Plain text in Git, not LFS. `format`, `version` and `key` come first, so the index reads the key from the head.

| Field | Meaning |
|---|---|
| `key` | The manifest's asset key. |
| `name` | Lowercase words with `_`. |
| `role` | One of the roles above. |
| `description` | One line: what it is and what it is for. |
| `tags` | Search words: other names, calibers, slang (`rco`, `5.56x45`). |
| `category` | For an attachment: `optic`, `sight`, `muzzle`, `grip`, `light`, `laser` or `mount`. |
| `family` | The family or library (`m4`, `optics`, `magazines`). Default: the name. |
| `files` | References (`{"path","key"}`), main file first. |
| `provides` | Mounts it provides: `[{"mount": "picatinny", "rail_slots": 4, "height_over_bore_mm": 64}]`. |
| `slots` | Slots it has: `name` (the mesh document's slot), `accepts` (mounts; any one will do), `categories` (empty takes any), `exclude` (item names that match and still do not fit here), `fit` (item name to a `[x, y, z]` placement correction in metres). |

A library manifest has `name`, `description`, an optional `role` its items inherit, and `items` (each an item as above).

```json
{
  "format": "genos-asset-manifest",
  "version": 1,
  "key": "0f2b9ab4f984ca8a",
  "name": "offset_mount_reflex",
  "role": "attachment",
  "description": "45 degree offset mount that carries a mini reflex sight beside the main optic.",
  "tags": ["offset", "45_degree", "canted", "mini_reflex"],
  "category": "mount",
  "family": "mounts",
  "files": [{"path": "assets/meshes/m4/offset_mount_reflex.json", "key": "0e60b69b504b5485"}],
  "provides": [{"mount": "picatinny", "rail_slots": 5}],
  "slots": [{"name": "offset_optic", "accepts": [{"mount": "rmr_footprint"}, {"mount": "picatinny", "rail_slots": 4}], "categories": ["optic"], "exclude": ["acog", "holographic"]}]
}
```

The M4 manifest (`assets/meshes/m4_rifle.manifest`) is the worked example of slots: `optic` (Picatinny, 12 free slots, optic or sight), `optic_offset` (5 slots, mount), `rail_top` (11 slots: the RAS top rail after the offset mount's 0 to 4, laser, light or sight), `rail_side` and `rail_side_r` (16 slots), `foregrip` (16 slots, grip), `muzzle` (1/2-28 thread), `magazine` (STANAG well, 5.56x45).

## Mount standards

The list is `mount::STANDARDS`. A **span** is a room parameter counted in discrete positions. A parameter is **room** (the slot's value is the room, the item's must not be larger), **same** (must be equal) or **info** (not matched).

| Standard | Sort | What it is | Parameters |
|---|---|---|---|
| `socket` | socket | Equipment interface named by the project | `profile` (required, same nonblank text on both sides) |
| `webbing` | webbing | Load-bearing webbing | `columns` (span) |
| `picatinny` | rail | MIL-STD-1913: 10.01 mm slot pitch, 5.23 mm slots, 21.2 mm across the top | `rail_slots` (span: free slots; the item's clamp and the body where it rests on the rail), `height_over_bore_mm` (info) |
| `rmr_footprint` | plate | Trijicon RMR screw plate most micro reflex sights share | `height_over_bore_mm` (info) |
| `m_lok` | rail | M-LOK: 32 mm slots on a 40 mm pitch | `mlok_slots` (span) |
| `thread_1_2x28` | thread | 1/2-28 UNEF, right hand (5.56 mm AR-15, M4) | `thread_length_mm` (info), `max_diameter_mm` (room) |
| `thread_5_8x24` | thread | 5/8-24 UNEF, right hand (7.62x51) | as above |
| `thread_14x1_lh` | thread | M14x1 left hand (AKM, 7.62x39) | as above |
| `thread_24x1_5` | thread | M24x1.5 right hand (AK-74, 5.45x39) | as above |
| `stanag_well` | magazine_well | STANAG 4179: AR-15 and M4 box magazines, straight insert | `caliber` (same), `rounds` (info) |
| `ak_mag_well` | magazine_well | AK: rock-in insert, front lug and rear catch | `caliber` (same), `rounds` (info) |
| `ak_side_dovetail` | dovetail | AK receiver left-wall side rail (Warsaw Pact optic mount) | `height_over_bore_mm` (info) |
| `humanoid_body` | body | A body on a humanoid skeleton: clothing and kit fit one body type | `body` (same) |

For a fitted holster, put `{"mount":"socket","profile":"service_pistol"}`
in the holster slot's `accepts` and in the pistol's `provides`.
The profile names the interface. Several items can share it.
`genos-assets fits holster pistol --json` reports a missing or different
profile. The check compares names exactly and does not measure the mesh.

A new standard is added in `mount.rs` and in this table in the same change.

## Compatibility

An item fits a slot when all of these hold:

1. The item is not in the slot's `exclude`.
2. The slot has no `categories`, or the item's category is one of them.
3. Some mount the slot accepts and some mount the item provides are the same standard, no room parameter of the item is larger than the slot's, and every same parameter is equal.

`fits` lists each refusal's reasons (`rail_slots 16 is more than the slot's 11`; `category optic; the slot takes laser, light, sight`; `m4 excludes it on top`) and the option of the weapon's mesh document that equips the item. A physical clash the mount data cannot see (a scope bell that hits a sight post) is the fit check's job: `target/release/examples/weapon_build fit m4` places every option; the follow-up below runs it over every weapon and option pair that `fits` reports.

### Shared attachment space

A host can have several slots along one strip of webbing or rail. Add a
`space` to each slot on the strip. Each slot gives the same strip name
and total length, plus the zero-based position where an item starts.

```json
{
  "name": "left",
  "accepts": [{"mount": "webbing"}],
  "categories": ["pouch"],
  "space": {"name": "front", "start": 0, "length": 3}
}
```

A pouch providing `{"mount":"webbing","columns":2}` at `left` occupies
positions 0 and 1. A second pouch can start at 2 if it covers one column.
Use a new strip name across a gap such as a buckle. For Picatinny or
M-LOK the item gives `rail_slots` or `mlok_slots` respectively. The
first matching mount pair with a positive whole span that fits determines
the footprint. Slots without `space` stay independent.

`fits` checks one candidate against an empty strip. Use
`genos-assets layout vest left=double middle=single --json` to check
the combination. If `middle` starts at 1, the command exits 1 and names
the overlapping ranges. Ranges exclude the end. A valid selection
returns each placement and exits 0. Omit a placement to free its space.

Call `Catalogue::check_layout(host, &[(slot_name, item_index)])` with
the full proposed selection for **one host instance** before applying it.
Two instances of the same vest each have their own space. The caller owns
the selection. The check has no side effects and does not drive mesh slots
or detect geometric intersections.

## Search

`Catalogue::search(query, filter)` ranks logical assets. Every query word must match one field. A word matches a field word exactly (full weight), as a prefix of three or more letters, or inside a word of four or more letters. Weights: name 10, tags, role and category 6, family 5, slots and mounts 4, description and material names 3, path 1. A described asset ranks over an undescribed file; test fixtures and sources rank last. Synonyms (`SYNONYMS` in `catalogue.rs`): scope, sight to optic; gun, firearm, rifle to weapon; mag, clip to magazine; silencer, can to suppressor; torch, flashlight to light; grip to foregrip; clothes, outfit, uniform to clothing; gear to kit; anim, animation to animation_set; skeleton to rig; person to character. A plural finds the singular. With no hit, `suggest` gives close words (edit distance 2 or less) from the names, tags, roles, categories, families and synonyms.

Filters: `role` (with synonyms), `family`, `mount` (provided or accepted), `slot` (has a slot of that name, or fits one on some weapon).

## Tools

| CLI | MCP | What |
|---|---|---|
| `genos-assets catalogue [--json]` | `editor_assets_catalogue` | Counts by role (described and all, with the described names), families, the roles, the mount standards. Call it first. |
| `genos-assets search [QUERY] [--role] [--family] [--mount] [--slot] [--limit N] [--json]` | `editor_assets_search` (`query`, `role`, `family`, `mount`, `slot`, `offset`, `limit`) | Ranked results: name, role, description, path, key, family, category, thumbnail, member count. Suggestions on a miss; the CLI exits 1. |
| `genos-assets related PATH\|KEY\|NAME [--json]` | `editor_assets_related` (`target`, `slot`) | Files, tags, materials, mounts, slots, uses, used by, family, fits. |
| `genos-assets fits WEAPON [SLOT]`, `fits --attachment ITEM` | `editor_assets_related` with `slot` | Every item judged against the slot, or every weapon slot the item fits. |
| `genos-assets layout HOST [SLOT=ITEM ...] [--json]` | CLI | Check a complete selection. Use names, paths or keys for the host and items. |
| `genos-assets new KIND NAME --description TEXT [--role] [--category] [--tags A,B] [--mount ID,param=value]... [--slot NAME=ID,param=value]... [--force]` | none (an agent runs the CLI) | The folder in the right place, `NAME.manifest`, a `CREDITS.md` stub, the manifest's registry line. Refuses an existing name, or a close name of the same role, and prints similar assets; `--force` makes it anyway. `--slot` takes `categories=optic\|sight` among its parameters. |

The arguments are the only input. There is no environment variable. `new` writes inside the project (`--root`, default the current directory); it is not an output-writing debug command.

## Assets in Find

Find searches paths, descriptions, tags and synonyms. A logical asset includes
its companion files. Inspect shows the role, description, family and files.
Agents can query companions and filter by role through
[`editor_asset_tree`](asset-browser.md#agent-folder-queries).

## Failure modes and probes

| Failure | Probe |
|---|---|
| A manifest does not parse | `manifest_unreadable` (error) |
| A manifest item has no role, an unknown role, or no description | `manifest_no_role`, `manifest_role_unknown`, `manifest_no_description` (warnings) |
| A manifest lists no file yet | `manifest_no_files` (note) |
| Missing or conflicting strip length, invalid start or mount without discrete positions | `genos-assets check` reports `manifest_unreadable`. Inspect valid spaces with `related HOST --json`. |
| Missing, fractional or oversized item span | `fits HOST SLOT --json` reports the reason. |
| Duplicate slot or overlapping attachments | `layout HOST SLOT=ITEM ... --json` reports the conflict. |
| An attachment, magazine or garment provides no mount; an attachment has no category | `attachment_no_mount`, `attachment_no_category` (warnings) |
| A mount names an unknown standard or parameter, or lacks a valid socket profile | `mount_unknown` (warning) |
| A slot accepts a mount no item provides | `slot_mount_unprovided` (note) |
| A manifest slot is not in the main mesh document | `slot_not_in_document` (warning) |
| A mesh document option puts an item on a slot it does not fit | `slot_option_misfit` (warning, with the reasons) |
| A top-level asset has no role and description | `asset_undescribed` (note; not for sources, scenes, scripts, fixtures) |
| A manifest's file moved or is gone | the reference checks (`ref_moved`, `ref_missing`) on its `files[i]` |
| Which logical asset a file belongs to | `genos-assets related PATH`, `editor_assets_related` |

Tunables: the search `limit` and `offset`; the panel's companion toggle and role filter.

## Cost

The catalogue is built from the index it reads (`Index::build`), plus one read of each recipe and material legend. `genos-assets catalogue` on this repository takes about as long as `genos-assets check` (the index is most of it).

## Migration plan (not done in this change)

1. Per family, `git mv` the files into the target layout: `assets/meshes/m4_rifle*` and `assets/weapons/m4_rifle.weapon` to `assets/weapons/m4/`, `assets/anims/humanoid_m4*.clips` to `assets/weapons/m4/anims/`, each `assets/meshes/m4/<attachment>*` to `assets/attachments/<category>/<name>/`, the magazines to `assets/magazines/<name>/`, the pistol to `assets/weapons/pistol/`, the soldier's built maps and cages to `assets/characters/soldier/`.
2. Move each manifest with its files. Then run `genos-assets sync` (the content hash follows each move) and `genos-assets check --fix` (it writes the new paths into the JSON referrers: mesh documents, manifests, `.weapon` files).
3. Update the build scripts in `assets/source/m4/build/` and the `.gitattributes` LFS globs (`assets/weapons/**`, `assets/attachments/**`, `assets/magazines/**`, `assets/characters/**` hold mesh JSON).
4. Run `genos-assets check` (0 findings) and the weapon and soldier gates. One family per commit, so a revert is small.
5. Write manifests for the clip sets, the animator, the skeleton and the templates, so `asset_undescribed` reaches only sources and fixtures.

## Networking

- Replicated state: none. A logical asset, a manifest and a fit are offline data. The equipped slot option (the asset references record) and the `AssetId` content hash are what replicate.
- Authority: the server decides which option is equipped; the client checks the same manifest data when it builds a loadout menu.
- Prediction / rollback: n/a.
- Determinism: the catalogue, the search order and the fits are a pure function of the files (sorted paths, stable ties).
- Headless server: reads the manifests and the mount match to refuse an invalid loadout; it needs no thumbnails.

## Limits and follow-ups

- Shared space measures one contiguous strip. Separate rows do not reserve positions on each other.
- The fit check (`weapon_build fit m4`) uses a Rust implementation for each weapon. A follow-up reads `genos-assets fits --json` and places every weapon and option pair that fits.
- Thumbnails are the main texture's albedo; meshes need a rendered thumbnail (see [asset browser](asset-browser.md)).
- The panel shows roles and descriptions in rows of the existing tree. A grouped view by family, a fits view for a selected slot, and thumbnails in rows are later UI work.
- `new` makes the folder and the manifest, not the mesh. The mesh, maps and rig are made with the mesh tools, then listed in `files`.

## Decisions

- [ADR 0047](../adr/0047-asset-references-are-paths-with-a-key-fallback.md): a manifest's `files` are references, paths with a key fallback.
- Related records: [asset references](asset-references.md), [asset browser](asset-browser.md), [weapons](weapons.md), [engine assets](../engine/assets.md).
