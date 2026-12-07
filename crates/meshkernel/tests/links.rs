//! A mesh document's references (ADR 0047): slot options, the skeleton, clip
//! sets and own actions save and load; a save gives the document a key; a
//! moved reference is followed by its key.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::{starting_mesh, Documents};
use genos_meshkernel::layers::Target;
use genos_meshkernel::Mesh;

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn run(docs: &mut Documents, command: &str) -> Result<Value, String> {
    docs.execute("hero", "agent", &json(command), None)
}

fn hero() -> Documents {
    let mut docs = Documents::new();
    let mesh = starting_mesh(&json(r#"{"primitive":{"kind":"cuboid","size":[2,2,2]}}"#)).unwrap_or_default();
    assert!(docs.open("hero", mesh).is_ok());
    assert!(run(&mut docs, r#"{"command":"add_part","name":"body","vertices":[1,2,3,4,5,6,7,8]}"#).is_ok());
    docs
}

fn saved(docs: &mut Documents) -> Mesh {
    saved_to(docs, &common::unique_temp_dir().join("hero.json"))
}

fn saved_to(docs: &mut Documents, path: &std::path::Path) -> Mesh {
    let done = run(docs, &format!(r#"{{"command":"save","path":"{}"}}"#, path.display()));
    assert!(done.is_ok(), "{done:?}");
    let text = std::fs::read_to_string(path).unwrap_or_default();
    Mesh::load_text(&text).unwrap_or_default()
}

#[test]
fn a_slot_holds_part_mesh_and_material_options_and_saves_them() {
    let mut docs = hero();
    let set = run(
        &mut docs,
        r#"{"command":"set_slot","name":"weapon","order":9,"optional":true,"default":"rifle","options":[
            {"name":"rifle","mesh":{"path":"assets/meshes/rifle.json","key":"aaaaaaaaaaaaaaa6"},"clip_sets":[{"path":"assets/anims/rifle.clips"}]},
            {"name":"fists","parts":["body"]},
            {"name":"camo","material":{"path":"assets/materials/camo.material"}}]}"#,
    );
    assert!(set.is_ok(), "{set:?}");
    let back = saved(&mut docs);
    let slot = back.slots.get("weapon");
    assert!(slot.is_some_and(|s| s.optional && s.active.as_deref() == Some("rifle") && s.options.len() == 3), "{slot:?}");
    let rifle = slot.and_then(|s| s.option("rifle"));
    assert!(rifle.is_some_and(|o| matches!(&o.target, Target::Mesh(r) if r.path == "assets/meshes/rifle.json" && r.key.is_some()) && o.clip_sets.len() == 1), "{rifle:?}");
    assert_eq!(slot.map(genos_meshkernel::layers::Slot::all_parts), Some(vec!["body".to_owned()]));
    assert!(run(&mut docs, r#"{"command":"set_active","slot":"weapon","option":"none"}"#).is_ok(), "an optional slot can show nothing");
    assert!(run(&mut docs, r#"{"command":"set_active","slot":"weapon","option":"bow"}"#).is_err_and(|e| e.contains("bow is not an option")));
    assert!(run(&mut docs, r#"{"command":"set_slot","name":"bad","options":[{"name":"x","parts":["nope"]}]}"#).is_err_and(|e| e.contains("no part named nope")));
    assert!(run(&mut docs, r#"{"command":"set_slot","name":"bad","options":[{"name":"x","parts":["body"],"mesh":"a/b.json"}]}"#).is_err_and(|e| e.contains("one of parts, mesh or material")));
}

#[test]
fn the_older_alternatives_read_as_part_options() {
    let mut docs = hero();
    assert!(run(&mut docs, r#"{"command":"set_slot","name":"body","order":0,"alternatives":["body"]}"#).is_ok());
    let back = saved(&mut docs);
    let slot = back.slots.get("body");
    assert!(slot.is_some_and(|s| !s.optional && s.active.as_deref() == Some("body") && s.active_parts() == ["body".to_owned()]), "a slot that is not optional takes its first option: {slot:?}");
    let old = Mesh::new().save_text().replace(r#""slots":[]"#, r#""slots":[{"name":"hat","order":2,"alternatives":["cap","helmet"],"active":"helmet"}]"#);
    assert!(old.contains("alternatives"), "the empty document has a slots list to replace");
    let loaded = Mesh::load_text(&old);
    assert!(loaded.as_ref().is_ok_and(|m| m.slots.get("hat").is_some_and(|s| s.options.len() == 2 && s.active.as_deref() == Some("helmet"))), "{loaded:?}");
}

#[test]
fn the_skeleton_clip_sets_and_own_actions_save_and_a_save_gives_a_key() {
    let mut docs = hero();
    assert!(run(&mut docs, r#"{"command":"add_bone","name":"root","position":[0,0,0]}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"set_clip","name":"fall","duration":1,"tracks":[{"bone":"root","keys":[{"time":0,"rotation":[0,0,0]}]}]}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"set_skeleton","skeleton":{"path":"assets/rigs/humanoid.skeleton","key":"aaaaaaaaaaaaaaa1"}}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"set_clip_sets","clip_sets":[{"path":"assets/anims/locomotion.clips"}]}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"set_action","name":"death","mode":"extend","variants":[{"name":"death_c","clip":"fall","weight":2,"tags":["front"]}]}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"set_action","name":"x","variants":[{"name":"x","clip":"nope"}]}"#).is_err_and(|e| e.contains("no clip named nope")));
    let links = run(&mut docs, r#"{"command":"links"}"#).unwrap_or(Value::Null);
    assert!(links.get("key").is_some_and(Value::is_null), "no key before the first save");
    let revision = docs.revision("hero");
    let file = common::unique_temp_dir().join("hero.json");
    let back = saved_to(&mut docs, &file);
    assert!(back.links.key.is_some(), "the save gave the file a key");
    assert_eq!(docs.revision("hero"), revision, "the save is not an edit"); 
    assert_eq!(back.links.skeleton.as_ref().map(|r| r.path.as_str()), Some("assets/rigs/humanoid.skeleton"));
    assert_eq!(back.links.clip_sets.len(), 1);
    assert_eq!(back.links.actions.first().map(|a| (a.name.as_str(), a.variants[0].weight)), Some(("death", 2.0)));
    let key = back.links.key.clone();
    assert_eq!(saved_to(&mut docs, &file).links.key, key, "a second save to the file keeps its key");
    assert_ne!(saved(&mut docs).links.key, key, "a save to a new file is a new asset");
    assert!(run(&mut docs, r#"{"command":"remove_action","name":"death"}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"remove_action","name":"death"}"#).is_err());
}

#[test]
fn the_binary_format_keeps_slot_options_and_references() {
    let mut docs = hero();
    assert!(run(&mut docs, r#"{"command":"set_slot","name":"weapon","order":9,"optional":true,"default":"rifle","options":[{"name":"rifle","mesh":{"path":"assets/meshes/rifle.json","key":"aaaaaaaaaaaaaaa6"},"clip_sets":[{"path":"assets/anims/rifle.clips"}]},{"name":"fists","parts":["body"]}]}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"set_skeleton","skeleton":{"path":"assets/rigs/humanoid.skeleton","key":"aaaaaaaaaaaaaaa1"}}"#).is_ok());
    let file = common::unique_temp_dir().join("hero.gmesh");
    let done = run(&mut docs, &format!(r#"{{"command":"save","path":"{}"}}"#, file.display()));
    assert!(done.is_ok(), "{done:?}");
    let back = Mesh::load_file(&file);
    let back = back.as_ref().ok();
    assert!(back.is_some_and(|m| m.links.key.is_some()), "the binary save carries a key");
    assert_eq!(back.and_then(|m| m.links.skeleton.as_ref()).map(|r| r.path.as_str()), Some("assets/rigs/humanoid.skeleton"));
    let slot = back.and_then(|m| m.slots.get("weapon"));
    assert!(slot.is_some_and(|s| s.optional && s.options.len() == 2 && s.option("rifle").is_some_and(|o| o.clip_sets.len() == 1)), "{slot:?}");
}

#[test]
fn a_reference_whose_file_moved_is_followed_by_its_key() {
    let root = common::unique_temp_dir();
    let write = |path: &str, text: &str| {
        let file = root.join(path);
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(&root));
        let _ = std::fs::write(file, text);
    };
    write("assets/rigs/moved/humanoid.skeleton", r#"{"format":"genos-skeleton","version":1,"key":"aaaaaaaaaaaaaaa1","bones":[]}"#);
    write("assets/tex/new/hero.png", "hero");
    let sha = genos_assets::registry::content_hash(&root.join("assets/tex/new/hero.png")).map_or_else(|_| String::new(), |(h, _)| h);
    // The registry still has the texture at its old path; its content hash finds it.
    write(
        genos_assets::registry::FILE,
        &format!("{{\"format\":\"genos-asset-registry\",\"version\":1}}\n{{\"key\":\"aaaaaaaaaaaaaaa2\",\"path\":\"assets/tex/hero.png\",\"sha256\":\"{sha}\",\"bytes\":4,\"created\":\"2026-12-08T00:00:00Z\",\"updated\":\"2026-12-08T00:00:00Z\"}}\n"),
    );
    let mut mesh = Mesh::new();
    mesh.links.skeleton = Some(genos_assets::AssetRef::new("assets/rigs/humanoid.skeleton", genos_assets::Key::parse("aaaaaaaaaaaaaaa1").ok()));
    mesh.texture = Some("assets/tex/hero.png".into());
    mesh.links.texture_key = genos_assets::Key::parse("aaaaaaaaaaaaaaa2").ok();
    let moved = mesh.repair_refs(&root);
    assert_eq!(moved, vec!["assets/rigs/humanoid.skeleton -> assets/rigs/moved/humanoid.skeleton".to_owned(), "assets/tex/hero.png -> assets/tex/new/hero.png".to_owned()]);
    assert_eq!(mesh.links.skeleton.as_ref().map(|r| r.path.as_str()), Some("assets/rigs/moved/humanoid.skeleton"));
    assert_eq!(mesh.texture.as_deref(), Some("assets/tex/new/hero.png"));
    let text = mesh.save_text();
    assert!(text.contains(r#""texture":{"path":"assets/tex/new/hero.png","key":"aaaaaaaaaaaaaaa2"}"#), "the texture saves with its key");
}

#[test]
fn rename_bone_keeps_the_weights_children_and_clip_tracks() {
    let mut docs = hero();
    assert!(run(&mut docs, r#"{"command":"add_bone","name":"hips","position":[0,0,0]}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"add_bone","name":"chest","parent":"hips","position":[0,0.5,0]}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"set_weights","vertices":[1,2],"weights":[{"bone":"hips","weight":1}]}"#).is_ok());
    assert!(run(&mut docs, r#"{"command":"set_clip","name":"sway","duration":1,"tracks":[{"bone":"hips","keys":[{"time":0,"rotation":[0,10,0]}]}]}"#).is_ok());
    let renamed = run(&mut docs, r#"{"command":"rename_bone","name":"hips","to":"pelvis"}"#);
    assert!(renamed.as_ref().is_ok_and(|r| r.get("weights").and_then(Value::as_u64) == Some(2)), "{renamed:?}");
    let mesh = docs.value("hero").cloned().unwrap_or_default();
    assert!(mesh.model.bones.iter().any(|b| b.name == "pelvis") && !mesh.model.bones.iter().any(|b| b.name == "hips"));
    assert!(mesh.model.bones.iter().any(|b| b.name == "chest" && b.parent.as_deref() == Some("pelvis")), "the child follows");
    assert!(mesh.model.weights.values().flatten().all(|i| i.bone != "hips"), "the weights follow");
    assert!(mesh.clips().iter().flat_map(|c| c.tracks.iter()).all(|t| t.bone == "pelvis"), "the clip track follows");
    assert!(run(&mut docs, r#"{"command":"rename_bone","name":"pelvis","to":"chest"}"#).is_err_and(|e| e.contains("a bone named chest exists")));
    assert!(run(&mut docs, r#"{"command":"rename_bone","name":"nope","to":"x"}"#).is_err_and(|e| e.contains("no bone named nope")));
}
