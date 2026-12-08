//! The bundled mesh asset: built by commands in an open document, and each
//! planted defect is named by its code and the path to it.

use genos_json::{parse, Value};
use genos_meshasset::{check, Documents, Known, MeshAsset};

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn run(docs: &mut Documents, name: &str, command: &str) -> Result<Value, String> {
    docs.execute(name, "agent", &json(command), None)
}

/// A sound asset: two parts, three levels, two slots, a three-bone rig, a clip and four shapes.
const SOUND: &str = r#"[
  {"command":"set_slot","name":"steel","material":"mat/steel","maps":{"normal":"tex/steel_n","orm":"tex/steel_orm"}},
  {"command":"set_slot","name":"leather","material":"mat/leather"},
  {"command":"set_part","name":"blade","mesh":"mesh/blade","slot":"steel"},
  {"command":"set_part","name":"grip","mesh":"mesh/grip","slot":"leather"},
  {"command":"set_lod","level":0,"keeps":1,"distance":0},
  {"command":"set_lod","level":1,"keeps":0.5,"distance":15,"meshes":{"blade":"mesh/blade_lod1"}},
  {"command":"set_lod","level":2,"keeps":0.25,"distance":40},
  {"command":"set_rig","bones":[{"name":"root"},{"name":"hand","parent":"root"},{"name":"tip","parent":"hand"}]},
  {"command":"set_clip","name":"swing","source":"clip/swing","duration":0.8,"bones":["hand","tip"]},
  {"command":"set_shape","name":"body","layer":"physics","form":{"kind":"box","half":[0.1,0.6,0.05]}},
  {"command":"set_shape","name":"tip_hit","layer":"physics","form":{"kind":"capsule","radius":0.05,"half_height":0.1},"bone":"tip","offset":[0,0.1,0]},
  {"command":"set_shape","name":"select","layer":"pick","form":{"kind":"part","part":"blade"}},
  {"command":"set_shape","name":"reach","layer":"trigger","form":{"kind":"sphere","radius":1.5},"senses":["player"]}
]"#;

const ALL_KNOWN: &str = r#"{"meshes":["mesh/blade","mesh/grip","mesh/blade_lod1"],"materials":["mat/steel","mat/leather"],"textures":["tex/steel_n","tex/steel_orm"],"clips":["clip/swing"]}"#;

fn sword() -> (Documents, String) {
    let mut docs = Documents::new();
    docs.open("sword", MeshAsset::default()).ok();
    let built = run(&mut docs, "sword", SOUND);
    assert!(built.is_ok(), "setup failed: {built:?}");
    (docs, "sword".into())
}

fn codes(docs: &mut Documents, name: &str, known: &str) -> Vec<(String, String)> {
    let command = format!(r#"{{"command":"check","known":{known}}}"#);
    let reply = run(docs, name, &command).unwrap_or(Value::Null);
    let text = |f: &Value, key: &str| f.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
    let list = reply.get("findings").and_then(Value::as_array).unwrap_or(&[]);
    list.iter().map(|f| (text(f, "code"), text(f, "path"))).collect()
}

fn has(found: &[(String, String)], code: &str, path: &str) -> bool {
    found.iter().any(|(c, p)| c == code && p == path)
}

#[test]
fn a_sound_asset_has_nothing_to_name_when_the_host_says_what_exists() {
    let (mut docs, name) = sword();
    assert_eq!(codes(&mut docs, &name, ALL_KNOWN), Vec::new());
    let described = run(&mut docs, &name, r#"{"command":"describe"}"#).unwrap_or(Value::Null);
    let n = |k: &str| described.get(k).and_then(Value::as_u64);
    assert_eq!((n("parts"), n("lods"), n("slots"), n("bones"), n("clips"), n("shapes"), n("findings")), (Some(2), Some(3), Some(2), Some(3), Some(1), Some(4), Some(0)));
}

#[test]
fn what_the_host_did_not_say_is_not_checked_rather_than_clean() {
    let asset = sword_asset();
    let report = check(&asset, &Known::default());
    assert_eq!(report.findings, Vec::new());
    assert_eq!(report.not_checked, vec!["meshes", "materials", "textures", "clips"]);
}

fn sword_asset() -> MeshAsset {
    let (docs, name) = sword();
    docs.value(&name).cloned().unwrap_or_default()
}

#[test]
fn a_missing_level_zero_a_gap_and_levels_that_do_not_fall_are_named() {
    let (mut docs, name) = sword();
    run(&mut docs, &name, r#"[{"command":"remove_lod","level":0}]"#).ok();
    assert!(has(&codes(&mut docs, &name, ALL_KNOWN), "lod_missing_base", "lods"));
    run(&mut docs, &name, r#"[{"command":"set_lod","level":0,"keeps":1,"distance":0},{"command":"remove_lod","level":1}]"#).ok();
    assert!(has(&codes(&mut docs, &name, ALL_KNOWN), "lod_gap", "lods/2"));
    run(&mut docs, &name, r#"[{"command":"set_lod","level":1,"keeps":0.6,"distance":15},{"command":"set_lod","level":2,"keeps":0.7,"distance":10}]"#).ok();
    let found = codes(&mut docs, &name, ALL_KNOWN);
    assert!(has(&found, "lod_keeps_not_falling", "lods/2"));
    assert!(has(&found, "lod_distance_not_rising", "lods/2"));
    run(&mut docs, &name, r#"[{"command":"set_lod","level":3,"keeps":1.5,"distance":99,"meshes":{"wing":"mesh/wing"}}]"#).ok();
    let found = codes(&mut docs, &name, ALL_KNOWN);
    assert!(has(&found, "lod_keeps_range", "lods/3"));
    assert!(has(&found, "lod_part_unknown", "lods/3/meshes/wing"));
}

#[test]
fn an_empty_slot_and_a_slot_no_part_uses_and_a_part_with_no_slot_are_named() {
    let (mut docs, name) = sword();
    run(&mut docs, &name, r#"[{"command":"set_slot","name":"visor"},{"command":"set_part","name":"crest","mesh":"mesh/crest","slot":"plume"}]"#).ok();
    let found = codes(&mut docs, &name, r#"{"meshes":["mesh/blade","mesh/grip","mesh/blade_lod1","mesh/crest"]}"#);
    assert!(has(&found, "slot_empty", "slots/visor"));
    assert!(has(&found, "slot_unused", "slots/visor"));
    assert!(has(&found, "part_slot_unknown", "parts/crest"));
}

#[test]
fn a_bone_attached_shape_with_a_missing_bone_is_named_and_so_is_a_broken_rig() {
    let (mut docs, name) = sword();
    run(&mut docs, &name, r#"[{"command":"set_shape","name":"guard","layer":"physics","form":{"kind":"sphere","radius":0.2},"bone":"elbow"}]"#).ok();
    assert!(has(&codes(&mut docs, &name, ALL_KNOWN), "shape_bone_missing", "collision/guard"));
    run(&mut docs, &name, r#"{"command":"set_rig","bones":[{"name":"root","parent":"tip"},{"name":"hand","parent":"root"},{"name":"tip","parent":"hand"}]}"#).ok();
    let found = codes(&mut docs, &name, ALL_KNOWN);
    assert_eq!(found.iter().filter(|(c, _)| c == "bone_cycle").count(), 1, "one report for the cycle, not one per bone: {found:?}");
    run(&mut docs, &name, r#"{"command":"set_rig","bones":[{"name":"root"},{"name":"hand","parent":"root"},{"name":"orphan","parent":"nowhere"},{"name":"hand","parent":"root"}]}"#).ok();
    let found = codes(&mut docs, &name, ALL_KNOWN);
    assert!(has(&found, "bone_parent_missing", "rig/orphan"));
    assert!(has(&found, "bone_duplicate", "rig/hand"));
}

#[test]
fn bad_collision_shapes_are_named() {
    let (mut docs, name) = sword();
    run(
        &mut docs,
        &name,
        r#"[
          {"command":"set_shape","name":"flat","layer":"physics","form":{"kind":"box","half":[1,0,1]}},
          {"command":"set_shape","name":"thin","layer":"physics","form":{"kind":"hull","points":[[0,0,0],[1,0,0],[0,1,0]]}},
          {"command":"set_shape","name":"ghost","layer":"pick","form":{"kind":"part","part":"wing"}},
          {"command":"set_shape","name":"zone","layer":"trigger","form":{"kind":"sphere","radius":2}}
        ]"#,
    )
    .ok();
    let found = codes(&mut docs, &name, ALL_KNOWN);
    assert!(has(&found, "shape_size", "collision/flat"));
    assert!(has(&found, "hull_points", "collision/thin"));
    assert!(has(&found, "shape_part_unknown", "collision/ghost"));
    assert!(has(&found, "trigger_senses_nothing", "collision/zone"));
}

#[test]
fn clips_that_key_missing_bones_or_have_no_rig_or_no_length_are_named() {
    let (mut docs, name) = sword();
    run(&mut docs, &name, r#"[{"command":"set_clip","name":"flourish","source":"clip/flourish","duration":0,"bones":["hand","elbow"]}]"#).ok();
    let found = codes(&mut docs, &name, ALL_KNOWN);
    assert!(has(&found, "clip_bone_missing", "clips/flourish"));
    assert!(has(&found, "clip_duration", "clips/flourish"));
    assert!(has(&found, "clip_unknown", "clips/flourish"));
    run(&mut docs, &name, r#"[{"command":"clear_rig"}]"#).ok();
    assert!(has(&codes(&mut docs, &name, ALL_KNOWN), "clip_no_rig", "clips/swing"));
}

#[test]
fn references_the_host_does_not_know_are_named_when_it_says_what_exists() {
    let (mut docs, name) = sword();
    let found = codes(&mut docs, &name, r#"{"meshes":["mesh/blade"],"materials":["mat/steel"],"textures":["tex/steel_n"],"clips":[]}"#);
    assert!(has(&found, "mesh_unknown", "parts/grip"));
    assert!(has(&found, "mesh_unknown", "lods/1/meshes/blade"));
    assert!(has(&found, "material_unknown", "slots/leather"));
    assert!(has(&found, "texture_unknown", "slots/steel/maps/orm"));
    assert!(has(&found, "clip_unknown", "clips/swing"));
    assert!(!has(&found, "mesh_unknown", "parts/blade"));
}

#[test]
fn a_set_replaces_in_place_and_a_remove_of_nothing_is_refused() {
    let (mut docs, name) = sword();
    run(&mut docs, &name, r#"{"command":"set_part","name":"blade","mesh":"mesh/blade_v2","slot":"steel"}"#).ok();
    let asset = docs.value(&name).cloned().unwrap_or_default();
    assert_eq!(asset.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["blade", "grip"]);
    assert_eq!(asset.parts[0].mesh, "mesh/blade_v2");
    let err = run(&mut docs, &name, r#"{"command":"remove_shape","name":"nothing"}"#).err().unwrap_or_default();
    assert!(err.contains("there is no shape named nothing"), "{err}");
}

#[test]
fn separate_pbr_map_slots_and_ao_alias_round_trip() {
    let mut docs = Documents::new();
    docs.open("hero", MeshAsset::default()).ok();
    let built = run(
        &mut docs,
        "hero",
        r#"[
          {"command":"set_slot","name":"skin","maps":{"albedo":"tex/hero_albedo.png","normal":"tex/hero_normal.png","ao":"tex/hero_ao.png","roughness":"tex/hero_roughness.png","metallic":"tex/hero_metallic.png"}},
          {"command":"set_part","name":"body","mesh":"mesh/body","slot":"skin"},
          {"command":"set_lod","level":0,"keeps":1,"distance":0}
        ]"#,
    );
    assert!(built.is_ok(), "pbr slot setup failed: {built:?}");
    let asset = docs.value("hero").cloned().unwrap_or_default();
    let text = asset.to_text();
    let restored = MeshAsset::from_text(&text).unwrap_or_default();
    assert_eq!(restored, asset);
    let slot = &restored.slots[0];
    assert_eq!(slot.maps.get(&genos_meshasset::Map::Albedo).map(String::as_str), Some("tex/hero_albedo.png"));
    assert_eq!(slot.maps.get(&genos_meshasset::Map::Normal).map(String::as_str), Some("tex/hero_normal.png"));
    assert_eq!(slot.maps.get(&genos_meshasset::Map::Occlusion).map(String::as_str), Some("tex/hero_ao.png"));
    assert_eq!(slot.maps.get(&genos_meshasset::Map::Roughness).map(String::as_str), Some("tex/hero_roughness.png"));
    assert_eq!(slot.maps.get(&genos_meshasset::Map::Metallic).map(String::as_str), Some("tex/hero_metallic.png"));
}

#[test]
fn slot_tints_round_trip_and_recolour_only_the_masked_texels() {
    let mut docs = Documents::new();
    docs.open("hero", MeshAsset::default()).ok();
    let set = run(
        &mut docs,
        "hero",
        r#"{"command":"set_slot","name":"gear","maps":{"albedo":"built/hero_albedo.png","orm":"built/hero_orm.png","tint_mask":"built/hero_tint_mask.png"},"tints":[[0.5,0.6,0.4],[1,1,1]]}"#,
    );
    assert!(set.is_ok(), "{set:?}");
    let asset = docs.value("hero").cloned().unwrap_or_default();
    let restored = MeshAsset::from_text(&asset.to_text()).unwrap_or_default();
    assert_eq!(restored, asset);
    assert_eq!(restored.slots[0].tints, vec![[0.5, 0.6, 0.4], [1.0, 1.0, 1.0]]);
    let five = r#"{"command":"set_slot","name":"gear","tints":[[1,1,1],[1,1,1],[1,1,1],[1,1,1],[1,1,1]]}"#;
    assert!(run(&mut docs, "hero", five).err().is_some_and(|e| e.contains("at most 4")));
    assert!(run(&mut docs, "hero", r#"{"command":"set_slot","name":"gear","tints":[[2,0,0]]}"#).err().is_some_and(|e| e.contains("tints[0] channels are 0 to 1")));

    // Three texels: under channel R, under channel G, and under no channel.
    let mut colour = vec![200, 200, 200, 255, 200, 200, 200, 255, 200, 200, 200, 255];
    let mask = vec![255, 0, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0];
    assert!(genos_meshasset::apply_tint(&mut colour, &mask, &[[0.5, 0.5, 0.5], [1.0, 0.0, 0.0]]).is_ok());
    // sRGB 200 is linear 0.578; half of it is linear 0.289, sRGB 146.
    assert_eq!(&colour[0..4], &[146, 146, 146, 255], "R channel at half");
    assert_eq!(&colour[4..8], &[200, 0, 0, 255], "G channel keeps red only");
    assert_eq!(&colour[8..12], &[200, 200, 200, 255], "an unmasked texel is untouched");
    assert!(genos_meshasset::apply_tint(&mut colour, &mask[..8], &[[0.5; 3]]).is_err(), "sizes must match");
}

#[test]
fn bad_fields_are_refused_by_name_and_change_nothing() {
    let (mut docs, name) = sword();
    let before = docs.value(&name).cloned().unwrap_or_default();
    let cases = [
        (r#"{"command":"set_part","name":"","mesh":"m","slot":"s"}"#, "name is a name"),
        (r#"{"command":"set_lod","level":-1,"keeps":1,"distance":0}"#, "level is a whole number"),
        (r#"{"command":"set_lod","level":1,"keeps":"half","distance":0}"#, "keeps is a number"),
        (r#"{"command":"set_slot","name":"x","maps":{"shiny":"t"}}"#, "not a texture map"),
        (r#"{"command":"set_shape","name":"s","layer":"solid","form":{"kind":"sphere","radius":1}}"#, "not a layer"),
        (r#"{"command":"set_shape","name":"s","layer":"pick","form":{"kind":"cone"}}"#, "not a shape form"),
        (r#"{"command":"set_shape","name":"s","layer":"pick","form":{"kind":"box","half":[1,2]}}"#, "a point is [x, y, z]"),
        (r#"{"command":"set_rig","bones":[{"name":"a","colour":"red"}]}"#, "no field colour"),
        (r#"{"command":"melt"}"#, "not a mesh asset command"),
    ];
    for (command, why) in cases {
        let err = run(&mut docs, &name, command).err().unwrap_or_default();
        assert!(err.contains(why), "{command}: {err}");
    }
    assert_eq!(docs.value(&name).cloned().unwrap_or_default(), before);
    assert_eq!(docs.revision(&name), Ok(2));
}

#[test]
fn the_asset_is_one_document_with_a_journal_and_undo_and_other_assets_do_not_feel_it() {
    let (mut docs, name) = sword();
    docs.open("shield", MeshAsset::default()).ok();
    run(&mut docs, "shield", r#"{"command":"set_slot","name":"wood","material":"mat/wood"}"#).ok();
    run(&mut docs, &name, r#"{"command":"remove_part","name":"grip"}"#).ok();
    assert_eq!((docs.revision(&name), docs.revision("shield")), (Ok(3), Ok(2)));
    docs.undo(&name, "agent").ok();
    let asset = docs.value(&name).cloned().unwrap_or_default();
    assert_eq!(asset.parts.len(), 2, "undo brings the part back");
    assert_eq!(docs.value("shield").map(|a| a.slots.len()), Ok(1), "undo did not touch the other asset");
    let kinds = docs.journal(&name).map(|j| j.iter().flat_map(|e| e.commands.clone()).last());
    assert_eq!(kinds, Ok(Some("undo".to_string())));
    let err = docs.execute("nope", "agent", &json(r#"{"command":"describe"}"#), None).err().unwrap_or_default();
    assert!(err.contains("not an open mesh asset document"), "{err}");
}

#[test]
fn read_gives_the_whole_asset_back_in_one_reply() {
    let (mut docs, name) = sword();
    let read = run(&mut docs, &name, r#"{"command":"read"}"#).unwrap_or(Value::Null);
    let len = |k: &str| read.get(k).and_then(Value::as_array).map(<[Value]>::len);
    assert_eq!((len("parts"), len("lods"), len("slots"), len("rig"), len("clips"), len("collision")), (Some(2), Some(3), Some(2), Some(3), Some(1), Some(4)));
    let tip = read.get("collision").and_then(Value::as_array).and_then(|c| c.get(1)).cloned().unwrap_or(Value::Null);
    assert_eq!(tip.get("bone").and_then(Value::as_str), Some("tip"));
    assert_eq!(tip.get("layer").and_then(Value::as_str), Some("physics"));
}

#[test]
fn an_asset_saved_as_text_loads_back_the_same_and_a_bad_file_is_refused_with_its_place() {
    let mut docs = Documents::new();
    docs.open("sword", MeshAsset::default()).ok();
    assert!(run(&mut docs, "sword", SOUND).is_ok(), "build");
    let built = docs.value("sword").cloned().unwrap_or_default();
    let text = built.to_text();
    let loaded = MeshAsset::from_text(&text).unwrap_or_default();
    assert_eq!(loaded, built, "same asset");
    assert_eq!(loaded.to_text(), text, "same text");
    assert_eq!(MeshAsset::from_text("{}"), Ok(MeshAsset::default()));
    let bad = text.replacen("\"layer\":\"physics\"", "\"layer\":\"ghost\"", 1);
    let err = MeshAsset::from_text(&bad).err().unwrap_or_default();
    assert!(err.starts_with("collision[0]:") && err.contains("not a layer"), "{err}");
    let err = MeshAsset::from_text(r#"{"mesh":[]}"#).err().unwrap_or_default();
    assert!(err.contains("no section mesh"), "{err}");
    let err = MeshAsset::from_text(r#"{"parts":{}}"#).err().unwrap_or_default();
    assert!(err.contains("parts is a list"), "{err}");
}
