# Project layout: where an asset goes, and how to describe it

Read this before you make or move an asset. The record is `docs/systems/asset-organization.md` in the engine repository.

## 1. Find before you make

1. Run `genos-assets catalogue` (MCP `editor.assets_catalogue`). It lists the logical assets by role and family, the roles, and the mount standards.
2. Search for the thing: `genos-assets search <words> [--role R] [--mount M] [--slot S]` (MCP `editor.assets_search`). Synonyms count (scope finds optics, mag finds magazines). A miss prints close words: try them.
3. For a candidate, run `genos-assets related <name>`: its files, what uses it, its family, and what it fits.

Done when the search for the thing and its synonyms finds nothing you can reuse. Reuse an existing asset, or a variant of it (a slot option, a tint), over a copy. A copy is a second thing to keep right.

## 2. Pick the place

A **family** holds what is unique to one thing. A **library** holds what two things could share, or a player could swap, even when one thing uses it today.

| You make | Kind for `new` | Folder |
|---|---|---|
| A character (body, its rig fit, its own variants) | `character` | `assets/characters/<name>/` |
| A weapon's own parts (body, maps, `.weapon` rig, its clip sets) | `weapon` | `assets/weapons/<name>/` |
| An optic, sight, muzzle device, grip, light, laser or mount | `attachment --category <c>` | `assets/attachments/<optics\|sights\|muzzle\|grips\|lights\|lasers\|mounts>/<name>/` |
| A magazine | `magazine` | `assets/magazines/<name>/` |
| A garment | `clothing` | `assets/clothing/<name>/` |
| Worn equipment (helmet, pouch, carrier) | `kit` | `assets/kit/<name>/` |
| A placed object | `prop` | `assets/props/<name>/` |
| A material recipe | `material` | `assets/materials/` (a recipe's `description` field describes it) |
| Clip sets for a skeleton | `animation_set` | `assets/anims/` |
| Originals, references, build scripts | none | `assets/source/<name>/` with `CREDITS.md` |

Names are lowercase words with `_`. A file's companions keep its stem: `acog.json`, `acog_albedo.png`, `acog_normal.png`, `acog_orm.png`, `acog_tint_mask.png`, `acog_materials.json`. The tools fold them under the main file.

## 3. Scaffold and describe

```sh
genos-assets new attachment elcan --category optic \
  --mount picatinny,rail_slots=5,height_over_bore_mm=62 \
  --tags scope,1x4,specter --description "ELCAN SpecterDR 1x/4x combat optic with a rail clamp."
genos-assets new weapon ak74 --description "AK-74 rifle, 5.45x39." \
  --slot optic=ak_side_dovetail --slot muzzle=thread_24x1_5,categories=muzzle \
  --slot magazine=ak_mag_well,caliber=5.45x39
```

`new` makes the folder, `<name>.manifest`, a `CREDITS.md` stub and the registry line. It refuses a name, or a close name of the same role, that exists, and prints the similar assets: reuse one of them. `--force` only when the new thing is truly different.

The description is one line: what it is and what it is for. Tags are the other names a person would search for (model names, calibers, slang).

Then make the files with the mesh tools, put them in the folder, and list them in the manifest's `files`, main file first:

```json
"files": [{"path": "assets/attachments/optics/elcan/elcan.json"}, {"path": "assets/attachments/optics/elcan/elcan_albedo.png"}]
```

## 4. Declare the mounts

Fit is a match of mount standards, not a list of parts. The standards and their parameters are in `genos-assets catalogue`.

- An attachment, magazine or garment lists what it **provides**: `{"mount": "picatinny", "rail_slots": 4}` (rail slots its clamp and resting body cover), `{"mount": "stanag_well", "caliber": "5.56x45", "rounds": 30}`, `{"mount": "humanoid_body", "body": "humanoid"}`.
- A weapon or character lists its **slots**, named as in its mesh document: `accepts` (any one mount will do; a room value such as `rail_slots` is the free length), `categories` (which attachments), `exclude` (items that match and still clash on this weapon), `fit` (item to a `[x, y, z]` correction in metres).

Check every slot: `genos-assets fits <weapon> [slot]` judges each item with the reason for each refusal; `fits --attachment <item>` lists the slots it fits. A clash the numbers cannot see (a scope bell on a sight post) goes in `exclude`, and the weapon's fit check proves it.

For slots sharing a rail or webbing, declare [shared attachment space](../../docs/systems/asset-organization.md#shared-attachment-space).
Two items can each pass `fits` and still overlap. Check them together with
`genos-assets layout vest left=double middle=single --json`. Try a collision
and an adjacent pair. The collision must name both ranges and exit 1.

## 5. Finish

1. `genos-assets sync`, then `genos-assets check`: 0 findings. Warnings name a manifest with no role or description, an attachment with no mount, a slot the mesh document lacks, and a slot option that does not fit its slot.
2. `genos-assets related <name>`: the files fold under it and the fits are the ones you meant.

For `key_duplicate`, decide which document keeps the original key before running `genos-assets check --fix` in a clean checkout. For Dunlin, both `head.json` files kept their keys and the three variants received new ones. Review the registry diff separately because the command also synchronizes unrelated entries. Verify that only the intended keys changed and rerun `genos-assets check`.

## Make something shared

When a family holds something another thing could use (an optic inside `assets/weapons/m4/`):

1. `git mv` its files into the library folder, with its manifest. Set the manifest's `family` to the library (`optics`).
2. `genos-assets sync` (the content hash follows the move), then `genos-assets check --fix` (it writes the new path into the mesh documents and manifests that name it).
3. Give each other weapon that can take it a slot option; `genos-assets fits --attachment <item>` lists the slots.
