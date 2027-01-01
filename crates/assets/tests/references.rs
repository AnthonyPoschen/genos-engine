//! The reference graph (ADR 0047): paths with a key fallback, uses and used
//! by, the checks, the repairs, and action resolution, on a scratch project.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

#[path = "../../../tests/scratch.rs"]
mod scratch;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use genos_assets::anim::{pick, Source};
use genos_assets::{AssetRef, Index, Key, Resolution};

const SKELETON: &str = "aaaaaaaaaaaaaaa1";
const TEXTURE: &str = "aaaaaaaaaaaaaaa2";
const LOCOMOTION: &str = "aaaaaaaaaaaaaaa3";
const RIFLE_SET: &str = "aaaaaaaaaaaaaaa4";
const RIFLE: &str = "aaaaaaaaaaaaaaa6";
const HERO: &str = "aaaaaaaaaaaaaaa7";
const CREATURE_SKELETON: &str = "aaaaaaaaaaaaaaa8";

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
    std::fs::write(file, text).expect("write");
}

fn r(path: &str, key: &str) -> String {
    format!(r#"{{"path":"{path}","key":"{key}"}}"#)
}

const T0: &str = "2026-12-08T00:00:00Z";
const T1: &str = "2026-12-09T00:00:00Z";

/// A humanoid skeleton, a walk clip, a locomotion clip set, a rifle clip set,
/// a rifle mesh, a hero mesh that opts in to locomotion and wears the rifle in
/// an optional slot, its texture (registered with a known key), and a scene,
/// all registered.
fn project() -> PathBuf {
    let root = scratch::unique_temp_dir();
    write(&root, "assets/rigs/humanoid.skeleton", &format!(r#"{{"format":"genos-skeleton","version":1,"key":"{SKELETON}","bones":[{{"name":"root","parent":null,"position":[0,0,0]}},{{"name":"chest","parent":"root","position":[0,1,0]}}]}}"#));
    write(&root, "assets/rigs/creature.skeleton", &format!(r#"{{"format":"genos-skeleton","version":1,"key":"{CREATURE_SKELETON}","bones":[{{"name":"spine","parent":null,"position":[0,0,0]}}]}}"#));
    write(
        &root,
        "assets/anims/locomotion.clips",
        &format!(
            r#"{{"format":"genos-clip-set","version":1,"key":"{LOCOMOTION}","skeleton":{},"clips":[
              {{"name":"walk","duration":1,"tracks":[{{"bone":"chest","keys":[]}}]}},
              {{"name":"idle","duration":2,"tracks":[]}},
              {{"name":"death_a","duration":1,"tracks":[]}},
              {{"name":"death_b","duration":1,"tracks":[]}}],
              "actions":[{{"name":"death","variants":[{{"name":"death_a","clip":"death_a","weight":3,"tags":["front"]}},{{"name":"death_b","clip":"death_b","tags":["back"]}}]}}]}}"#,
            r("assets/rigs/humanoid.skeleton", SKELETON)
        ),
    );
    write(&root, "assets/anims/rifle.clips", &format!(r#"{{"format":"genos-clip-set","version":1,"key":"{RIFLE_SET}","skeleton":{},"clips":[{{"name":"reload","duration":2,"tracks":[]}}]}}"#, r("assets/rigs/humanoid.skeleton", SKELETON)));
    write(&root, "assets/meshes/rifle.json", &format!(r#"{{"format":"genos-mesh-document","version":1,"key":"{RIFLE}","mesh":{{"bones":[],"clips":[],"slots":[]}}}}"#));
    write(&root, "assets/tex/hero.png", "hero-png");
    let (sha, bytes) = genos_assets::registry::content_hash(&root.join("assets/tex/hero.png")).expect("hash");
    write(
        &root,
        genos_assets::registry::FILE,
        &format!("{{\"format\":\"genos-asset-registry\",\"version\":1}}\n{{\"key\":\"{TEXTURE}\",\"path\":\"assets/tex/hero.png\",\"sha256\":\"{sha}\",\"bytes\":{bytes},\"created\":\"{T0}\",\"updated\":\"{T0}\"}}\n"),
    );
    write(
        &root,
        "assets/meshes/hero.json",
        &format!(
            r#"{{"format":"genos-mesh-document","version":1,"key":"{HERO}","skeleton":{},"clip_sets":[{}],
              "actions":[{{"name":"death","mode":"extend","variants":[{{"name":"death_c","clip":"fall"}}]}},{{"name":"idle","variants":[{{"name":"idle_own","clip":"breathe"}}]}}],
              "mesh":{{"texture":{},"bones":[{{"name":"root"}},{{"name":"chest"}}],"clips":[{{"name":"wave"}},{{"name":"fall"}},{{"name":"breathe"}}],
              "slots":[{{"name":"weapon","order":9,"optional":true,"default":"rifle","options":[{{"name":"rifle","mesh":{},"clip_sets":[{}]}}]}},
                       {{"name":"body","order":0,"default":"body","options":[{{"name":"body","parts":["body"]}}]}}]}}}}"#,
            r("assets/rigs/humanoid.skeleton", SKELETON),
            r("assets/anims/locomotion.clips", LOCOMOTION),
            r("assets/tex/hero.png", TEXTURE),
            r("assets/meshes/rifle.json", RIFLE),
            r("assets/anims/rifle.clips", RIFLE_SET)
        ),
    );
    write(&root, "debug/scenes/yard.scene", "name yard\nmesh assets/meshes/hero.json\n");
    Index::build(&root).sync(false, T0).expect("sync");
    root
}

fn codes(index: &Index, path: Option<&str>) -> Vec<String> {
    index.check(path).expect("check").into_iter().filter(|f| f.severity != genos_assets::Severity::Note).map(|f| format!("{} {} {}", f.code, f.asset, f.field.unwrap_or_default())).collect()
}

#[test]
fn terrain_references_are_relative_to_the_scene_and_keep_spaces() {
    let root = scratch::unique_temp_dir();
    let scene = "assets/scenes/river.scene";
    write(&root, scene, "name river\nkind terrain\n\
        terrain ../world/valley floor.terrain\n\
        terrain-level -40 8 -2 ./lower cave.terrain\n\
        terrain-inset ./fine road.terrain\n\
        terrain-detail ../world/gray gravel.png span-mm=48\n\
        terrain-grass ../world/field cover.json\n\
        terrain-model old stone bridge.glb\n\
        terrain-vehicle hill {\"body\":\"../cars/old  truck.glb\", \"wheel\":\"tire.glb\"}\n\
        # terrain missing.terrain\n");
    let terrain = "assets/world/valley floor.terrain";
    let grass = "assets/world/field cover.json";
    let paths = [terrain, grass, "assets/scenes/lower cave.terrain", "assets/scenes/fine road.terrain", "assets/world/gray gravel.png", "assets/scenes/old stone bridge.glb", "assets/cars/old  truck.glb", "assets/scenes/tire.glb"];
    for path in paths {
        write(&root, path, "fixture");
    }
    write(&root, grass, r#"{ "strokes": [] }"#);
    let index = Index::build(&root);
    assert_eq!(codes(&index, None), Vec::<String>::new());
    assert_eq!(index.reach(scene).expect("references"), paths.map(str::to_owned).into());
    let catalogue = genos_assets::Catalogue::build(&index);
    assert_eq!(catalogue.owner_of(terrain).expect("heightfield").role, "terrain");
    std::fs::remove_file(root.join(terrain)).expect("remove terrain");
    assert_eq!(codes(&Index::build(&root), Some(scene)), ["ref_missing assets/scenes/river.scene line 3 terrain"]);
}

#[test]
fn a_texture_lists_the_meshes_that_use_it_and_a_mesh_lists_its_references() {
    let root = project();
    let index = Index::build(&root);
    assert_eq!(codes(&index, None), Vec::<String>::new(), "a clean project has no errors or warnings");
    let texture_users: Vec<(String, String)> = index.used_by("assets/tex/hero.png", 1, false).expect("used by").into_iter().map(|l| (l.from, l.field)).collect();
    assert_eq!(texture_users, vec![("assets/meshes/hero.json".to_owned(), "texture".to_owned())]);
    let hero_refs: Vec<(String, Option<String>)> = index.uses("assets/meshes/hero.json", 1, false).expect("uses").into_iter().map(|l| (l.field, l.resolved)).collect();
    for (field, target) in [
        ("skeleton", "assets/rigs/humanoid.skeleton"),
        ("clip_sets[0]", "assets/anims/locomotion.clips"),
        ("texture", "assets/tex/hero.png"),
        ("slots[weapon].options[rifle].mesh", "assets/meshes/rifle.json"),
        ("slots[weapon].options[rifle].clip_sets[0]", "assets/anims/rifle.clips"),
    ] {
        assert!(hero_refs.contains(&(field.to_owned(), Some(target.to_owned()))), "{field} -> {target} in {hero_refs:?}");
    }
    // Two steps out, the skeleton is used by the hero through the clip sets and the clips.
    let far: Vec<(String, usize)> = index.used_by("assets/rigs/humanoid.skeleton", 3, false).expect("used by").into_iter().map(|l| (l.from, l.depth)).collect();
    assert!(far.contains(&("assets/meshes/hero.json".to_owned(), 1)), "{far:?}");
    assert!(far.contains(&("assets/anims/locomotion.clips".to_owned(), 1)), "{far:?}");
    assert!(far.contains(&("assets/anims/rifle.clips".to_owned(), 1)), "{far:?}");
    assert!(far.contains(&("debug/scenes/yard.scene".to_owned(), 2)), "{far:?}");
    assert!(index.uses("assets/nowhere.png", 1, false).expect_err("unknown").contains("no asset assets/nowhere.png"));
}

#[test]
fn a_moved_texture_is_found_by_its_content_and_the_fix_writes_the_new_path() {
    let root = project();
    std::fs::create_dir_all(root.join("assets/textures")).expect("dir");
    std::fs::rename(root.join("assets/tex/hero.png"), root.join("assets/textures/hero.png")).expect("move");
    let index = Index::build(&root);
    let written = AssetRef::new("assets/tex/hero.png", Some(Key::parse(TEXTURE).expect("key")));
    assert_eq!(index.resolve(&written), (Some("assets/textures/hero.png".to_owned()), Resolution::Moved), "the registry line's hash finds the moved file");
    assert_eq!(index.key("assets/textures/hero.png"), None, "the new path has no line until a sync");
    assert_eq!(codes(&index, Some("assets/meshes/hero.json")), vec!["ref_moved assets/meshes/hero.json texture".to_owned()]);
    assert_eq!(codes(&index, Some("assets/textures/hero.png")), vec!["registry_moved assets/textures/hero.png ".to_owned()]);
    let users: Vec<String> = index.used_by("assets/textures/hero.png", 1, false).expect("used by").into_iter().map(|l| l.from).collect();
    assert_eq!(users, vec!["assets/meshes/hero.json".to_owned()], "the moved texture still knows its user");
    let changes = index.fix(T1).expect("fix");
    assert_eq!(changes[0], "assets/meshes/hero.json: assets/tex/hero.png -> assets/textures/hero.png");
    assert!(changes.contains(&format!("registry: moved assets/tex/hero.png -> assets/textures/hero.png key {TEXTURE} (by content)")), "{changes:?}");
    let after = Index::build(&root);
    assert_eq!(codes(&after, None), Vec::<String>::new());
    assert_eq!(after.key("assets/textures/hero.png").map(Key::as_str), Some(TEXTURE), "the line moved with its key");
    let line = after.registry().by_path("assets/textures/hero.png").expect("line");
    assert_eq!((line.created.as_str(), line.updated.as_str()), (T0, T1), "created stays, updated is the move");
}

#[test]
fn a_file_that_moved_and_changed_is_lost_with_its_last_path_until_found_or_forgotten() {
    let root = project();
    std::fs::remove_file(root.join("assets/tex/hero.png")).expect("remove");
    write(&root, "assets/textures/hero_v2.png", "hero-png, repainted");
    let index = Index::build(&root);
    let found = index.check(None).expect("check");
    let lost = found.iter().find(|f| f.code == "asset_lost").expect("lost");
    assert_eq!(lost.asset, "assets/tex/hero.png");
    assert!(lost.message.contains(TEXTURE) && lost.message.contains("git log --oneline --name-status -M -- assets/tex/hero.png") && lost.message.contains(T0), "{}", lost.message);
    let missing = found.iter().find(|f| f.code == "ref_missing").expect("missing");
    assert!(missing.message.contains("registry last saw it at assets/tex/hero.png"), "{}", missing.message);
    let changes = index.sync(false, T1).expect("sync");
    assert!(changes.iter().any(|c| c.line() == format!("lost assets/tex/hero.png key {TEXTURE}")), "a sync keeps a lost line: {changes:?}");
    assert!(Index::build(&root).registry().by_path("assets/tex/hero.png").is_some());
    // A person names the file: putting it back at the path resolves it.
    write(&root, "assets/tex/hero.png", "hero-png");
    assert_eq!(codes(&Index::build(&root), Some("assets/meshes/hero.json")), Vec::<String>::new());
    std::fs::remove_file(root.join("assets/tex/hero.png")).expect("remove again");
    let gone = Index::build(&root).forget(TEXTURE).expect("forget");
    assert_eq!(gone.path, "assets/tex/hero.png");
    let after = codes(&Index::build(&root), None);
    assert!(!after.iter().any(|c| c.starts_with("asset_lost")), "{after:?}");
    assert!(after.contains(&"ref_missing assets/meshes/hero.json texture".to_owned()), "the reference is still broken: {after:?}");
}

#[test]
fn the_path_wins_over_the_key_and_a_lost_key_is_missing_or_ambiguous() {
    let root = project();
    let index = Index::build(&root);
    let other = Key::parse("bbbbbbbbbbbbbbbb").expect("key");
    // A file at the path with another key: the path wins.
    let (to, how) = index.resolve(&AssetRef::new("assets/tex/hero.png", Some(other.clone())));
    assert_eq!((to.as_deref(), how), (Some("assets/tex/hero.png"), Resolution::KeyMismatch { key_at: None }));
    // A key held by the skeleton, at a path that holds another key.
    let (_, how) = index.resolve(&AssetRef::new("assets/tex/hero.png", Some(Key::parse(SKELETON).expect("key"))));
    assert_eq!(how, Resolution::KeyMismatch { key_at: Some("assets/rigs/humanoid.skeleton".to_owned()) });
    assert_eq!(index.resolve(&AssetRef::new("assets/gone.png", Some(other))), (None, Resolution::Missing));
    assert_eq!(index.resolve(&AssetRef::path("assets/gone.png")), (None, Resolution::Missing));
    assert_eq!(index.resolve(&AssetRef::path("assets/tex/hero.png")).1, Resolution::NoKey);
    // A copied document keeps its key: a duplicate; the fix gives the copy no reference names a new one.
    std::fs::copy(root.join("assets/meshes/rifle.json"), root.join("assets/meshes/rifle_copy.json")).expect("copy");
    let index = Index::build(&root);
    let found = codes(&index, None);
    assert!(found.contains(&"key_duplicate assets/meshes/rifle_copy.json ".to_owned()), "{found:?}");
    let changes = index.fix(T1).expect("fix");
    assert!(changes[0].starts_with(&format!("assets/meshes/rifle_copy.json: key {RIFLE} -> ")), "{changes:?}");
    assert_eq!(codes(&Index::build(&root), None), Vec::<String>::new());
    // Two copies hold the key of a document that is gone: ambiguous.
    std::fs::copy(root.join("assets/meshes/rifle.json"), root.join("assets/meshes/rifle_b.json")).expect("copy");
    std::fs::rename(root.join("assets/meshes/rifle.json"), root.join("assets/meshes/rifle_a.json")).expect("move");
    let (_, how) = Index::build(&root).resolve(&AssetRef::new("assets/meshes/rifle.json", Some(Key::parse(RIFLE).expect("key"))));
    assert_eq!(how, Resolution::Ambiguous(vec!["assets/meshes/rifle_a.json".to_owned(), "assets/meshes/rifle_b.json".to_owned()]));
}

#[test]
fn a_sync_records_changed_and_moved_documents_and_prunes_what_nothing_names() {
    let root = project();
    let index = Index::build(&root);
    assert_eq!(index.sync(false, T1).expect("sync again"), Vec::new(), "an up-to-date registry has nothing to do");
    let scene = index.registry().by_path("debug/scenes/yard.scene").cloned().expect("scene line");
    assert_eq!(scene.created, T0);
    // Edited in place: the hash and the time change, the key stays.
    write(&root, "debug/scenes/yard.scene", "name yard\nmesh assets/meshes/hero.json\n# edited\n");
    let changes = Index::build(&root).sync(false, T1).expect("sync");
    assert_eq!(changes.iter().map(genos_assets::registry::Change::line).collect::<Vec<_>>(), vec!["changed debug/scenes/yard.scene".to_owned()]);
    let line = Index::build(&root).registry().by_path("debug/scenes/yard.scene").cloned().expect("line");
    assert_eq!((line.key, line.updated.as_str()), (scene.key, T1));
    // A document that moved and changed is still found: it holds its key.
    let text = std::fs::read_to_string(root.join("assets/meshes/rifle.json")).expect("read");
    std::fs::remove_file(root.join("assets/meshes/rifle.json")).expect("remove");
    write(&root, "assets/weapons/rifle.json", &text.replace(r#""slots":[]"#, r#""slots":[],"texture":null"#));
    let changes = Index::build(&root).sync(false, T1).expect("sync");
    assert!(changes.iter().any(|c| c.line() == format!("moved assets/meshes/rifle.json -> assets/weapons/rifle.json key {RIFLE} (by key)")), "{changes:?}");
    // An unreferenced lost line goes with prune; a referenced one stays.
    std::fs::remove_file(root.join("assets/anims/rifle.clips")).expect("remove");
    std::fs::remove_file(root.join("debug/scenes/yard.scene")).expect("remove");
    let changes: Vec<String> = Index::build(&root).sync(true, T1).expect("prune").iter().map(genos_assets::registry::Change::line).collect();
    assert!(changes.iter().any(|c| c.starts_with("forgot debug/scenes/yard.scene")), "{changes:?}");
    assert!(changes.iter().any(|c| c.starts_with("lost assets/anims/rifle.clips")), "the hero's slot option still names it: {changes:?}");
}

#[test]
fn a_timestamp_is_utc_to_the_second() {
    assert_eq!(genos_assets::registry::timestamp(0), "1970-01-01T00:00:00Z");
    assert_eq!(genos_assets::registry::timestamp(1_796_688_000), "2026-12-08T00:00:00Z");
    assert_eq!(genos_assets::registry::timestamp(951_782_399), "2000-02-28T23:59:59Z");
    assert_eq!(genos_assets::registry::timestamp(951_868_800), "2000-03-01T00:00:00Z");
}
#[test]
fn the_checks_name_a_wrong_kind_a_skeleton_mismatch_and_a_bone_off_the_skeleton() {
    let root = project();
    write(
        &root,
        "assets/meshes/beast.json",
        &format!(
            r#"{{"format":"genos-mesh-document","version":1,"skeleton":{},"clip_sets":[{},{}],"actions":[{{"name":"roar","variants":[{{"name":"roar","clip":"nope"}},{{"name":"far","clip":"walk","from":{}}}]}}],"mesh":{{"texture":{},"bones":[{{"name":"spine"}},{{"name":"tail"}}],"clips":[],"slots":[{{"name":"horns","options":[{{"name":"big","parts":["big"]}}],"default":"small"}}]}}}}"#,
            r("assets/rigs/creature.skeleton", CREATURE_SKELETON),
            r("assets/anims/locomotion.clips", LOCOMOTION),
            r("assets/rigs/humanoid.skeleton", SKELETON),
            r("assets/anims/locomotion.clips", LOCOMOTION),
            r("assets/rigs/humanoid.skeleton", SKELETON)
        ),
    );
    let found = codes(&Index::build(&root), Some("assets/meshes/beast.json"));
    for code in [
        "skeleton_mismatch assets/meshes/beast.json clip_sets[0]",
        "ref_wrong_kind assets/meshes/beast.json clip_sets[1]",
        "ref_wrong_kind assets/meshes/beast.json texture",
        "bone_not_in_skeleton assets/meshes/beast.json bones",
        "clip_unknown assets/meshes/beast.json actions[roar].variants[roar].clip",
        "skeleton_mismatch assets/meshes/beast.json actions[roar].variants[far].clip",
        "slot_default_unknown assets/meshes/beast.json slots[horns].default",
    ] {
        assert!(found.contains(&code.to_owned()), "{code} in {found:?}");
    }
    write(&root, "assets/anims/bad.clips", &format!(r#"{{"format":"genos-clip-set","version":1,"skeleton":{},"clips":[{{"name":"fly","duration":1,"tracks":[{{"bone":"wing","keys":[]}}]}}],"actions":[{{"name":"soar","variants":[{{"name":"soar","clip":"glide"}}]}}]}}"#, r("assets/rigs/humanoid.skeleton", SKELETON)));
    let found = codes(&Index::build(&root), Some("assets/anims/bad.clips"));
    assert_eq!(found, vec!["clip_unknown assets/anims/bad.clips actions[soar].variants[soar].clip".to_owned(), "bone_not_in_skeleton assets/anims/bad.clips clips[fly]".to_owned()]);
}

#[test]
fn a_mesh_gets_its_clip_sets_then_its_slot_options_then_its_own_actions() {
    let root = project();
    let index = Index::build(&root);
    let worn = index.actions("assets/meshes/hero.json", &BTreeMap::new()).expect("actions");
    assert_eq!(worn.active, vec![("body".to_owned(), Some("body".to_owned())), ("weapon".to_owned(), Some("rifle".to_owned()))]);
    let names: Vec<&str> = worn.actions.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["walk", "idle", "death", "reload", "wave"], "the clip set's ungrouped clips, then its actions; the option's next; own clips not in an action last");
    let death = &worn.actions[2];
    let variants: Vec<(&str, String)> = death.variants.iter().map(|v| (v.variant.name.as_str(), v.source.label())).collect();
    assert_eq!(variants, [("death_a", "clip_set:assets/anims/locomotion.clips".to_owned()), ("death_b", "clip_set:assets/anims/locomotion.clips".to_owned()), ("death_c", "own".to_owned())], "extend adds the own variant");
    let idle = &worn.actions[1];
    assert_eq!(idle.variants.len(), 1, "the own idle replaces the shared one");
    assert_eq!(idle.replaced, vec![Source::ClipSet("assets/anims/locomotion.clips".to_owned())]);
    assert_eq!(worn.actions[3].variants[0].source.label(), "slot:weapon/rifle:assets/anims/rifle.clips");
    let bare = index.actions("assets/meshes/hero.json", &BTreeMap::from([("weapon".to_owned(), "none".to_owned())])).expect("no rifle");
    assert!(!bare.actions.iter().any(|a| a.name == "reload"), "no rifle, no reload");
    assert!(index.actions("assets/meshes/hero.json", &BTreeMap::from([("body".to_owned(), "none".to_owned())])).expect_err("not optional").contains("not optional"));
    assert!(index.actions("assets/meshes/hero.json", &BTreeMap::from([("weapon".to_owned(), "bow".to_owned())])).expect_err("unknown").contains("bow is not an option of slot weapon"));
    assert!(index.actions("assets/tex/hero.png", &BTreeMap::new()).expect_err("not a mesh").contains("actions belong to a mesh document"));
}

#[test]
fn pick_is_the_same_for_one_seed_follows_the_weights_and_keeps_to_the_tags() {
    let root = project();
    let worn = Index::build(&root).actions("assets/meshes/hero.json", &BTreeMap::new()).expect("actions");
    let death = worn.actions.iter().find(|a| a.name == "death").expect("death");
    let first: Vec<String> = (0..64).map(|seed| pick(death, seed, &[]).expect("a variant").variant.name.clone()).collect();
    let again: Vec<String> = (0..64).map(|seed| pick(death, seed, &[]).expect("a variant").variant.name.clone()).collect();
    assert_eq!(first, again, "the same seed gives the same variant");
    let count = |name: &str| (0..10_000).filter(|seed| pick(death, *seed, &[]).expect("variant").variant.name == name).count();
    let (a, b, c) = (count("death_a"), count("death_b"), count("death_c"));
    assert_eq!(a + b + c, 10_000);
    assert!((5600..6400).contains(&a) && (1600..2400).contains(&b) && (1600..2400).contains(&c), "weights 3:1:1 give {a} {b} {c}");
    for seed in 0..32 {
        assert_eq!(pick(death, seed, &["back".to_owned()]).expect("back").variant.name, "death_b");
    }
    assert!(pick(death, 1, &["side".to_owned()]).is_none(), "no variant carries the tag");
}

#[test]
fn a_key_is_sixteen_hex_digits_and_a_document_head_takes_one() {
    let key = Key::mint().expect("mint");
    assert_eq!(key.as_str().len(), 16);
    assert_eq!(Key::parse(key.as_str()).expect("parse"), key);
    assert_ne!(Key::mint().expect("mint"), key);
    assert!(Key::parse("ABCDEF0123456789").is_err(), "upper case is refused");
    assert!(Key::parse("abc").is_err());
    let doc = r#"{"format":"genos-skeleton","version":1,"bones":[]}"#;
    let with = genos_assets::key::set_json_key(doc, &key).expect("add");
    assert_eq!(with, format!(r#"{{"format":"genos-skeleton","version":1,"key":"{key}","bones":[]}}"#));
    let other = Key::parse("0123456789abcdef").expect("key");
    let replaced = genos_assets::key::set_json_key(&with, &other).expect("replace");
    assert_eq!(genos_assets::key::json_head_key(&replaced).expect("read"), Some(other));
    let root = project();
    write(&root, "assets/anims/extra.clips", &format!(r#"{{"format":"genos-clip-set","version":1,"skeleton":{},"clips":[]}}"#, r("assets/rigs/humanoid.skeleton", SKELETON)));
    let index = Index::build(&root);
    let minted = index.ensure_key("assets/anims/extra.clips", false).expect("ensure");
    assert_eq!(genos_assets::key::json_head_key(&std::fs::read_to_string(root.join("assets/anims/extra.clips")).expect("read")).expect("key"), Some(minted), "the key is written into the document");
    assert_eq!(index.ensure_key("assets/tex/hero.png", false).expect("kept").as_str(), TEXTURE, "a held key is kept");
    let scene = index.ensure_key("debug/scenes/yard.scene", false).expect("registered");
    let fresh = index.ensure_key("debug/scenes/yard.scene", true).expect("new key");
    assert_ne!(fresh, scene);
    let registry = std::fs::read_to_string(root.join(genos_assets::registry::FILE)).expect("registry");
    assert!(registry.contains(&format!("\"key\":\"{fresh}\",\"path\":\"debug/scenes/yard.scene\"")), "the key is on the scene's registry line");
    assert!(!root.join("debug/scenes/yard.scene.gkey").exists(), "no sidecar");
}

#[test]
fn a_git_lfs_pointer_is_a_note_and_not_an_unreadable_asset() {
    let root = project();
    write(&root, "assets/models/statue.gltf", "version https://git-lfs.github.com/spec/v1\noid sha256:00\nsize 12\n");
    let index = Index::build(&root);
    let found: Vec<(String, genos_assets::Severity)> = index.check(Some("assets/models/statue.gltf")).expect("check").into_iter().map(|f| (f.code.to_owned(), f.severity)).collect();
    assert!(found.contains(&("asset_not_pulled".to_owned(), genos_assets::Severity::Note)), "{found:?}");
    assert!(found.iter().all(|(_, s)| *s == genos_assets::Severity::Note), "a clone without the LFS bytes has no errors: {found:?}");
}

#[test]
fn a_slot_option_hiding_a_missing_part_or_driving_a_missing_slot_shape_is_an_error_and_refs_lists_both() {
    let root = project();
    write(
        &root,
        "assets/meshes/trooper.json",
        r#"{"format":"genos-mesh-document","version":1,"mesh":{"parts":[{"name":"body"},{"name":"hair"}],"correctives":[{"name":"ear_tuck","driver":"slots","deltas":[]},{"name":"elbow","bone":"arm","axis":[1,0,0],"trigger_deg":90,"deltas":[]}],"slots":[{"name":"helmet","optional":true,"default":"ach","options":[{"name":"ach","parts":["body"],"hides":["hair","feet"],"shapes":{"ear_tuck":1,"elbow":1,"cuff_tight":0.5}}]}]}}"#,
    );
    let index = Index::build(&root);
    let found = codes(&index, Some("assets/meshes/trooper.json"));
    let hide = "slot_hide_unknown assets/meshes/trooper.json slots[helmet].options[ach].hides".to_owned();
    let shape = "slot_shape_unknown assets/meshes/trooper.json slots[helmet].options[ach].shapes".to_owned();
    assert_eq!(found.iter().filter(|c| **c == hide).count(), 1, "feet is not a part; hair is: {found:?}");
    assert_eq!(found.iter().filter(|c| **c == shape).count(), 2, "elbow is a bone shape and cuff_tight is none: {found:?}");
    let effects = index.slot_effects("assets/meshes/trooper.json");
    assert_eq!(effects.len(), 1);
    assert_eq!(genos_assets::report::slot_effect_line(&effects[0]), "slots[helmet].options[ach] hides hair, feet; shapes ear_tuck 1, elbow 1, cuff_tight 0.5");
    let json = genos_json::encode(&genos_assets::report::links(&index, "assets/meshes/trooper.json", "uses", &[]));
    assert!(json.contains(r#""slot_effects":[{"slot":"helmet","option":"ach","hides":["hair","feet"]"#), "{json}");
}

#[test]
fn a_surface_socket_on_a_missing_vertex_or_face_is_an_error_and_a_none_shape_is_checked() {
    let root = project();
    write(
        &root,
        "assets/meshes/vested.json",
        r#"{"format":"genos-mesh-document","version":1,"sockets":[{"name":"ok","position":[0,0,0],"surface":{"vertex":1}},{"name":"gone","position":[0,0,0],"surface":{"vertex":9}}],"mesh":{"vertices":[[1,0,0,0],[2,1,0,0],[3,0,1,0]],"faces":[[1,[1,2,3]]],"parts":[{"name":"body"}],"correctives":[],"slots":[{"name":"top","optional":true,"options":[{"name":"vest","parts":["body"],"sockets":[{"name":"pouch","position":[0,0,0],"surface":{"face":1,"bary":[0.5,0.5]}}]}],"none":{"shapes":{"vest_fit_bare":1}}}]}}"#,
    );
    let index = Index::build(&root);
    let found = codes(&index, Some("assets/meshes/vested.json"));
    assert!(found.contains(&"socket_anchor_unknown assets/meshes/vested.json sockets[gone].surface".to_owned()), "{found:?}");
    assert!(found.contains(&"socket_anchor_unknown assets/meshes/vested.json slots[top].options[vest].sockets[pouch].surface".to_owned()), "two weights on a triangle: {found:?}");
    assert!(!found.iter().any(|c| c.contains("sockets[ok]")), "{found:?}");
    assert!(found.contains(&"slot_shape_unknown assets/meshes/vested.json slots[top].options[none].shapes".to_owned()), "the none shapes are checked: {found:?}");
}

#[test]
fn a_skeleton_keeps_its_limits_and_shares_and_a_clip_key_past_a_limit_is_an_error() {
    let root = project();
    let bones = r#"[{"name":"root","parent":null,"position":[0,0,0]},
        {"name":"chest","parent":"root","position":[0,1,0],"tail":[0,1.2,0],"limit":{"shape":"box","flex":[-20,40],"side":[-25,25],"twist":[-30,30]}},
        {"name":"head","parent":"chest","position":[0,1.2,0],"tail":[0,1.4,0],"limit":{"shape":"cone","flex":[-30,30],"side":[-20,20],"twist":[-40,40]}}]"#;
    let text = format!(r#"{{"format":"genos-skeleton","version":1,"key":"{SKELETON}","bones":{bones},"shares":[{{"name":"look","bones":["chest","head"],"flex":[0.4,0.6],"side":[0.5,0.5],"twist":[0.3,0.7]}}]}}"#);
    write(&root, "assets/rigs/humanoid.skeleton", &text);
    let skeleton = genos_assets::anim::Skeleton::from_json(&genos_json::parse(&text).expect("json")).expect("skeleton");
    let again = genos_assets::anim::Skeleton::from_json(&skeleton.to_json()).expect("round trip");
    assert_eq!(again, skeleton);
    assert_eq!(skeleton.bone("chest").and_then(|b| b.limit).map(|l| l.flex), Some([-20.0, 40.0]));
    assert_eq!(skeleton.share("look").map(|r| r.twist.clone()), Some(vec![0.3, 0.7]));
    // The old file, with no limits and no shares, still loads.
    let old = r#"{"format":"genos-skeleton","version":1,"bones":[{"name":"root","parent":null,"position":[0,0,0]}]}"#;
    assert_eq!(genos_assets::anim::Skeleton::from_json(&genos_json::parse(old).expect("json")).expect("old").shares.len(), 0);
    // A clip whose chest key bends 55 forward (15 past) and whose other keys are inside.
    write(&root, "assets/anims/locomotion.clips", &format!(r#"{{"format":"genos-clip-set","version":1,"key":"{LOCOMOTION}","skeleton":{},"clips":[{{"name":"walk","duration":1,"tracks":[{{"bone":"chest","keys":[{{"time":0,"rotation":[10,5,0]}},{{"time":0.5,"rotation":[55,0,0]}}]}},{{"bone":"head","keys":[{{"time":0,"rotation":[20,0,10]}}]}}]}},{{"name":"idle","duration":2,"tracks":[]}},{{"name":"death_a","duration":1,"tracks":[]}},{{"name":"death_b","duration":1,"tracks":[]}}]}}"#, r("assets/rigs/humanoid.skeleton", SKELETON)));
    let found: Vec<String> = Index::build(&root).check(Some("assets/anims/locomotion.clips")).expect("check").into_iter().filter(|f| f.code == "clip_past_limit").map(|f| f.message).collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("bone chest is 15.0 degrees past"), "{found:?}");
    // The same key on an anchored layer's anchor (`model_space`) is still the anchor's turn on its parent in the clip's pose: checked too.
    write(&root, "assets/anims/locomotion.clips", &format!(r#"{{"format":"genos-clip-set","version":1,"key":"{LOCOMOTION}","skeleton":{},"clips":[{{"name":"walk","duration":1,"model_space":["chest"],"tracks":[{{"bone":"chest","keys":[{{"time":0.5,"rotation":[55,0,0]}}]}}]}},{{"name":"idle","duration":2,"tracks":[]}},{{"name":"death_a","duration":1,"tracks":[]}},{{"name":"death_b","duration":1,"tracks":[]}}]}}"#, r("assets/rigs/humanoid.skeleton", SKELETON)));
    assert!(Index::build(&root).check(Some("assets/anims/locomotion.clips")).expect("check").iter().any(|f| f.code == "clip_past_limit" && f.message.contains("bone chest is 15.0 degrees past")));
    // A limit that does not hold rest, or a share whose parts do not sum to 1 or that is not root first, makes the skeleton unreadable.
    for bad in [r#""limit":{"flex":[5,40]}"#, r#""limit":{"shape":"ball"}"#] {
        let text = format!(r#"{{"format":"genos-skeleton","version":1,"key":"{SKELETON}","bones":[{{"name":"root","parent":null,"position":[0,0,0],{bad}}}]}}"#);
        write(&root, "assets/rigs/humanoid.skeleton", &text);
        assert!(codes(&Index::build(&root), Some("assets/rigs/humanoid.skeleton")).iter().any(|c| c.starts_with("asset_unreadable")), "{bad}");
    }
    for share in [r#"["chest","head"],"flex":[0.4,0.4]"#, r#"["head","chest"],"flex":[0.5,0.5]"#] {
        let text = format!(r#"{{"format":"genos-skeleton","version":1,"key":"{SKELETON}","bones":{bones},"shares":[{{"name":"look","bones":{share},"side":[0.5,0.5],"twist":[0.3,0.7]}}]}}"#);
        write(&root, "assets/rigs/humanoid.skeleton", &text);
        assert!(codes(&Index::build(&root), Some("assets/rigs/humanoid.skeleton")).iter().any(|c| c.starts_with("asset_unreadable")), "{share}");
    }
}

#[test]
fn project_check_distinguishes_scratch_copies_from_duplicate_assets() {
    let root = project();
    let mesh = std::fs::read_to_string(root.join("assets/meshes/rifle.json")).expect("rifle");
    let scratch = "genos-debug/work/copy.json";
    write(&root, scratch, &mesh);
    let check = || {
        std::process::Command::new(env!("CARGO_BIN_EXE_genos-assets"))
            .arg("check")
            .arg("--root")
            .arg(&root)
            .output()
            .expect("check assets")
    };
    assert!(Index::build(&root).key(scratch).is_some());
    assert!(check().status.success());
    write(&root, "assets/meshes/copy.json", &mesh);
    let duplicate = check();
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stdout).contains("key_duplicate"));
}
