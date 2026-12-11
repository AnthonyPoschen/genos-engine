//! The asset tools' descriptions and argument schemas: the asset browser
//! (`editor_asset_*`) and the logical assets (`editor_assets_*`,
//! `docs/systems/asset-organization.md`).

use genos_mcp::command::CommandSpec;

use super::spec;

/// The asset browser's tools.
pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "editor_asset_list",
            "The project's assets as one list: path, kind and size. Kinds are model, mesh (a mesh-workbench workspace), source (an agent-editable source asset), skeleton, clip_set, animator, texture, material, sound, scene and script. kind and query narrow it; scene (a name, or current) keeps only what that scene uses: everything it reaches through the reference graph (editor_asset_refs). total counts every match; offset and limit page it; counts gives each kind's size. Read from disk on each call. Works in genos-mesh.",
        ),
        spec(
            "editor_asset_panel",
            "The asset window, a panel opened on demand (Control, Shift and A in the window). Sets what is given and replies with the panel's state: open, kind (all or one kind), search, used_in_scene, chosen. choose selects an asset by path and previews it if it is a png or jpg texture. The window lists the same assets as editor_asset_list.",
        ),
        spec(
            "editor_asset_tree",
            "The docked Assets panel of genos-editor: a folder tree with a kind filter and a fuzzy search. Sets what is given, then replies with kind, search, focus, total, matches, rows_total, open (folder keys), selected, cursor, min_width and a page of rows (depth, key, label, kind or folder, count, open, score). A search opens every folder with a hit and ranks siblings by score; it adds the catalogue search hits (description, tags, synonyms). Rows are logical assets: companion files fold under their main file unless companions is true; role keeps one role. The reply adds role and companions.",
        ),
        spec(
            "editor_asset_refs",
            "The reference graph (ADR 0047): what an asset refers to (direction uses) or what refers to it (used_by), depth steps out (default 1, at most 16). Each link names the field that holds it (texture, skeleton, clip_sets[0], slots[weapon].options[m4].mesh, images[3].uri, line 3 gltf), the path and key as written, where it resolved, the resolved kind, and how: ok, ref_no_key, ref_key_mismatch, ref_moved (the path is gone and the key found it), ref_key_ambiguous or ref_missing. weak adds paths in script strings. Read from disk on each call.",
        ),
        spec(
            "editor_asset_check",
            "The reference checks for one asset (path) or the project: missing, moved and mismatched references, wrong kinds, duplicate keys, registry lines whose file moved (registry_moved) or is lost (asset_lost: its last path, hash and time, to trace in git history), assets with no registry line (a note), cycles, skeleton mismatches between a mesh, its clip sets and the clip sets their variants name, variants naming an unknown clip, bones not on the skeleton, slot defaults, and unreadable assets. Each finding has a code, a severity (error, warning, note), the asset, the field and a sentence; notes only with notes true. genos-assets check runs the same checks.",
        ),
        spec(
            "editor_assets_catalogue",
            "What the project holds before you make anything (docs/systems/asset-organization.md): logical assets (one per thing, companion maps and rigs folded in) counted by role with how many are described, families and libraries with counts, the roles, and the mount standards (picatinny, m_lok, thread_1_2x28, stanag_well, ak_mag_well, rmr_footprint, humanoid_body, ...). Call it first; reuse instead of duplicating.",
        ),
        spec(
            "editor_assets_search",
            "One search over the logical assets: query words (all must match; synonyms such as scope for optic and gun for weapon count) and filters role, family, mount, slot. Ranked results with name, role, description, path, key, family, category, thumbnail (a png to pass to editor_asset_thumbnail) and how many files fold under it. With no hit, suggestions holds close words.",
        ),
        spec(
            "editor_assets_related",
            "One logical asset (target: a path, key or name) in full: its files, tags, materials, provided mounts and slots, the logical assets it uses and that use it, its family, and fits: for a weapon the items that fit its slots, for an attachment the weapon slots it fits, each with the mesh document option that equips it. slot judges every item against one weapon slot, with the reason for each refusal.",
        ),
        spec(
            "editor_asset_actions",
            "The actions a saved mesh document can play (ADR 0047): its clip sets in order, then the clip sets of each slot's active option, then its own clips and actions; a later action of the same name replaces an earlier one, or with mode extend adds its variants. slots picks options (slot to option; none clears an optional slot). Each variant names its source (clip_set:<path>, slot:<slot>/<option>:<path>, own), weight and tags, and each action lists what it replaced.",
        ),
        spec(
            "editor_anim_params",
            "Set the animator parameters of an open mesh document (animation plan stage 1): the .anim its set_anim names plays when the viewer shows the clip named animator. params holds until changed. The reply has every parameter, each layer's weight and target weight (a layer reaches its target over its blend_in or blend_out), the state of the base graph and each layer, each IK's miss, and the feet's pelvis drop and ankle misses on the test ground ground sets; playing false until the viewer has played the animator once.",
        ),
        spec(
            "editor_anim_state",
            "Read the animator of an open mesh document: its parameters, each layer's weight and target, each graph's state, each IK's miss, and the feet (pelvis drop, each ankle's miss, each leg's plant share), as editor_anim_params replies.",
        ),
        spec(
            "editor_anim_limits",
            "Choose the bones whose joint limits the mesh viewer draws on an open document (bones: names, or all; an empty list stops it), and read them. For each bone the viewer draws the swing range's rim and spokes from the head (cyan), the twist range as an arc round the bone (magenta) with the current twist (orange), and the bone's current direction (white, red when the pose is past the limit). The reply has the skeleton path, each chosen bone's limit (shape, roll, flex, side, twist), its turn and excess in the last drawn frame (null before a frame is drawn), every limited bone, the bone the menu edits and the clamp (Scene.animation.limits). The debug menu's Limits tab chooses and edits the same bone.",
        ),
        spec(
            "editor_anim_limit_edit",
            "Edit one bone's joint limit in a skeleton file: the skeleton the open document links (document), or a skeleton path (skeleton). shape, roll, flex, side and twist change only the fields given; a bone with no limit starts from a box of -30 to 30 degrees; remove takes the limit away. Each range must hold 0 and lie within -180 to 180 (JointLimit check), else nothing is written. The file is written with its key, the viewer reads it again and its animators start over so the clamp uses the new ranges. The reply has the new limit, and the bone's turn, excess and past in the last drawn frame (null when it was not drawn).",
        ),
        spec(
            "editor_asset_thumbnail",
            "A small picture of a texture asset: writes a PNG at most edge pixels on its longer side (default 64, at most 256) and replies with its file, width and height. Only png and jpg textures; another asset is refused by name.",
        ),
    ]
}

/// The JSON schema text of an asset tool's arguments.
pub(super) fn schema(name: &str) -> Option<&'static str> {
    Some(match name {
        "editor_asset_list" => r#"{"type":"object","additionalProperties":false,"properties":{"kind":{"type":"string","enum":["model","mesh","source","skeleton","clip_set","animator","texture","material","material_recipe","weapon","manifest","sound","scene","script"],"description":"Only this kind."},"query":{"type":"string","description":"Only paths containing this text, any case."},"scene":{"type":"string","description":"Only what this scene uses: a scene name, or current for the open scene."},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":1000,"description":"Default 100."}}}"#,
        "editor_asset_panel" => r#"{"type":"object","additionalProperties":false,"properties":{"open":{"type":"boolean","description":"Show or hide the asset window."},"kind":{"type":"string","enum":["all","model","mesh","source","skeleton","clip_set","animator","texture","material","material_recipe","weapon","manifest","sound","scene","script"]},"search":{"type":"string","description":"The search text; empty clears it."},"used_in_scene":{"type":"boolean","description":"Only what the open scene uses."},"choose":{"type":"string","description":"An asset path to select and preview; empty clears it."}}}"#,
        "editor_asset_tree" => r#"{"type":"object","additionalProperties":false,"properties":{"kind":{"type":"string","description":"all, or one kind name as editor_asset_list gives it."},"search":{"type":"string","description":"Fuzzy search: the letters in order in the path. Empty clears it."},"expand":{"type":"array","items":{"type":"string"},"description":"Folder keys to open."},"collapse":{"type":"array","items":{"type":"string"},"description":"Folder keys to close."},"select":{"type":"string","description":"An asset path to select; its folders open."},"role":{"type":"string","description":"all, or one role (weapon, attachment, material, ...): only rows whose logical asset has it."},"companions":{"type":"boolean","description":"Show companion files (maps, material legends, rigs, manifests) as rows. Default false: they fold under their main file."},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":0,"description":"Rows in the reply. Default 200."}}}"#,
        "editor_asset_refs" => r#"{"type":"object","additionalProperties":false,"properties":{"path":{"type":"string","description":"An asset path from editor_asset_list."},"direction":{"type":"string","enum":["uses","used_by"],"description":"uses (default): what the asset refers to. used_by: what refers to it."},"depth":{"type":"integer","minimum":1,"maximum":16,"description":"Steps to follow. Default 1."},"weak":{"type":"boolean","description":"Add paths found in script strings. Default false."}},"required":["path"]}"#,
        "editor_assets_search" => r#"{"type":"object","additionalProperties":false,"properties":{"query":{"type":"string","description":"Words; every word must match a name, tag, role, category, family, slot, mount, description, material or path. Synonyms count: scope is optic, gun is weapon, mag is magazine. Empty lists everything the filters keep."},"role":{"type":"string","description":"Only this role, for example weapon, attachment, magazine, clothing, material."},"family":{"type":"string","description":"Only this family or library, for example m4, optics, magazines."},"mount":{"type":"string","description":"Only assets that provide or accept this mount standard, for example picatinny."},"slot":{"type":"string","description":"Only assets with a slot of this name, or that fit one on some weapon."},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":1000,"description":"Default 20."}}}"#,
        "editor_assets_related" => r#"{"type":"object","additionalProperties":false,"properties":{"target":{"type":"string","description":"A path (any of its files), a key, or a name from editor_assets_search."},"slot":{"type":"string","description":"For a weapon: judge every item against this slot, with the reason for each refusal."}},"required":["target"]}"#,
        "editor_asset_check" => r#"{"type":"object","additionalProperties":false,"properties":{"path":{"type":"string","description":"One asset; omit it for the project."},"notes":{"type":"boolean","description":"Add notes (references with no key, unused assets). Default false."}}}"#,
        "editor_asset_actions" => r#"{"type":"object","additionalProperties":false,"properties":{"path":{"type":"string","description":"A saved mesh document path."},"slots":{"type":"object","additionalProperties":{"type":"string"},"description":"Slot name to option name; none clears an optional slot. A slot left out uses its default."}},"required":["path"]}"#,
        "editor_asset_thumbnail" => r#"{"type":"object","additionalProperties":false,"properties":{"path":{"type":"string","description":"A png or jpg texture path from editor_asset_list."},"edge":{"type":"integer","minimum":1,"maximum":256,"description":"The longer side in pixels. Default 64."}},"required":["path"]}"#,
        "editor_assets_catalogue" => r#"{"type":"object","additionalProperties":false,"properties":{}}"#,
        _ => return None,
    })
}
