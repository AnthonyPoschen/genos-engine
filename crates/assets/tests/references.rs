//! The reference graph (ADR 0047): paths with a key fallback, uses and used
//! by, the checks, the repairs, and action resolution, on a scratch project.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use genos_assets::anim::{pick, Source};
use genos_assets::{AssetRef, Index, Key, Resolution};

const SKELETON: &str = "aaaaaaaaaaaaaaa1";
const TEXTURE: &str = "aaaaaaaaaaaaaaa2";
const LOCOMOTION: &str = "aaaaaaaaaaaaaaa3";
const RIFLE_SET: &str = "aaaaaaaaaaaaaaa4";
const WALK: &str = "aaaaaaaaaaaaaaa5";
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

/// A humanoid skeleton, a walk clip, a locomotion clip set, a rifle clip set,
/// a rifle mesh, a hero mesh that opts in to locomotion and wears the rifle in
/// an optional slot, its texture with a key sidecar, and a scene.
fn project(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("genos-refs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    write(&root, "assets/rigs/humanoid.json", &format!(r#"{{"format":"genos-skeleton","version":1,"key":"{SKELETON}","bones":[{{"name":"root","parent":null,"position":[0,0,0]}},{{"name":"chest","parent":"root","position":[0,1,0]}}]}}"#));
    write(&root, "assets/rigs/creature.json", &format!(r#"{{"format":"genos-skeleton","version":1,"key":"{CREATURE_SKELETON}","bones":[{{"name":"spine","parent":null,"position":[0,0,0]}}]}}"#));
    write(&root, "assets/anims/walk.json", &format!(r#"{{"format":"genos-skin-clip","version":1,"key":"{WALK}","skeleton":{},"duration":1,"tracks":[{{"bone":"chest","keys":[]}}]}}"#, r("assets/rigs/humanoid.json", SKELETON)));
    write(&root, "assets/anims/death_a.json", &format!(r#"{{"format":"genos-skin-clip","version":1,"skeleton":{},"duration":1,"tracks":[]}}"#, r("assets/rigs/humanoid.json", SKELETON)));
    write(&root, "assets/anims/death_b.json", &format!(r#"{{"format":"genos-skin-clip","version":1,"skeleton":{},"duration":1,"tracks":[]}}"#, r("assets/rigs/humanoid.json", SKELETON)));
    write(&root, "assets/anims/reload.json", &format!(r#"{{"format":"genos-skin-clip","version":1,"skeleton":{},"duration":2,"tracks":[]}}"#, r("assets/rigs/humanoid.json", SKELETON)));
    write(
        &root,
        "assets/anims/locomotion.json",
        &format!(
            r#"{{"format":"genos-clip-set","version":1,"key":"{LOCOMOTION}","skeleton":{},"actions":[
              {{"name":"walk","variants":[{{"name":"walk","clip":{}}}]}},
              {{"name":"death","variants":[{{"name":"death_a","clip":{{"path":"assets/anims/death_a.json"}},"weight":3,"tags":["front"]}},{{"name":"death_b","clip":{{"path":"assets/anims/death_b.json"}},"tags":["back"]}}]}},
              {{"name":"idle","variants":[{{"name":"idle","clip":{{"path":"assets/anims/walk.json"}}}}]}}]}}"#,
            r("assets/rigs/humanoid.json", SKELETON),
            r("assets/anims/walk.json", WALK)
        ),
    );
    write(&root, "assets/anims/rifle.json", &format!(r#"{{"format":"genos-clip-set","version":1,"key":"{RIFLE_SET}","skeleton":{},"actions":[{{"name":"reload","variants":[{{"name":"reload","clip":{{"path":"assets/anims/reload.json"}}}}]}}]}}"#, r("assets/rigs/humanoid.json", SKELETON)));
    write(&root, "assets/meshes/rifle.json", &format!(r#"{{"format":"genos-mesh-document","version":1,"key":"{RIFLE}","mesh":{{"bones":[],"clips":[],"slots":[]}}}}"#));
    write(&root, "assets/tex/hero.png", "");
    write(&root, "assets/tex/hero.png.gkey", &format!("key {TEXTURE}\n"));
    write(
        &root,
        "assets/meshes/hero.json",
        &format!(
            r#"{{"format":"genos-mesh-document","version":1,"key":"{HERO}","skeleton":{},"clip_sets":[{}],
              "actions":[{{"name":"death","mode":"extend","variants":[{{"name":"death_c","own":"fall"}}]}},{{"name":"idle","variants":[{{"name":"idle_own","own":"breathe"}}]}}],
              "mesh":{{"texture":{},"bones":[{{"name":"root"}},{{"name":"chest"}}],"clips":[{{"name":"wave"}},{{"name":"fall"}},{{"name":"breathe"}}],
              "slots":[{{"name":"weapon","order":9,"optional":true,"default":"rifle","options":[{{"name":"rifle","mesh":{},"clip_sets":[{}]}}]}},
                       {{"name":"body","order":0,"default":"body","options":[{{"name":"body","parts":["body"]}}]}}]}}}}"#,
            r("assets/rigs/humanoid.json", SKELETON),
            r("assets/anims/locomotion.json", LOCOMOTION),
            r("assets/tex/hero.png", TEXTURE),
            r("assets/meshes/rifle.json", RIFLE),
            r("assets/anims/rifle.json", RIFLE_SET)
        ),
    );
    write(&root, "debug/scenes/yard.scene", "name yard\nmesh assets/meshes/hero.json\n");
    root
}

fn codes(index: &Index, path: Option<&str>) -> Vec<String> {
    index.check(path).expect("check").into_iter().filter(|f| f.severity != genos_assets::Severity::Note).map(|f| format!("{} {} {}", f.code, f.asset, f.field.unwrap_or_default())).collect()
}

#[test]
fn a_texture_lists_the_meshes_that_use_it_and_a_mesh_lists_its_references() {
    let root = project("both-ways");
    let index = Index::build(&root);
    assert_eq!(codes(&index, None), Vec::<String>::new(), "a clean project has no errors or warnings");
    let texture_users: Vec<(String, String)> = index.used_by("assets/tex/hero.png", 1, false).expect("used by").into_iter().map(|l| (l.from, l.field)).collect();
    assert_eq!(texture_users, vec![("assets/meshes/hero.json".to_owned(), "texture".to_owned())]);
    let hero_refs: Vec<(String, Option<String>)> = index.uses("assets/meshes/hero.json", 1, false).expect("uses").into_iter().map(|l| (l.field, l.resolved)).collect();
    for (field, target) in [
        ("skeleton", "assets/rigs/humanoid.json"),
        ("clip_sets[0]", "assets/anims/locomotion.json"),
        ("texture", "assets/tex/hero.png"),
        ("slots[weapon].options[rifle].mesh", "assets/meshes/rifle.json"),
        ("slots[weapon].options[rifle].clip_sets[0]", "assets/anims/rifle.json"),
    ] {
        assert!(hero_refs.contains(&(field.to_owned(), Some(target.to_owned()))), "{field} -> {target} in {hero_refs:?}");
    }
    // Two steps out, the skeleton is used by the hero through the clip sets and the clips.
    let far: Vec<(String, usize)> = index.used_by("assets/rigs/humanoid.json", 3, false).expect("used by").into_iter().map(|l| (l.from, l.depth)).collect();
    assert!(far.contains(&("assets/meshes/hero.json".to_owned(), 1)), "{far:?}");
    assert!(far.contains(&("assets/anims/walk.json".to_owned(), 1)), "{far:?}");
    assert!(far.contains(&("assets/anims/locomotion.json".to_owned(), 2)), "{far:?}");
    assert!(far.contains(&("debug/scenes/yard.scene".to_owned(), 2)), "{far:?}");
    assert!(index.uses("assets/nowhere.png", 1, false).expect_err("unknown").contains("no asset assets/nowhere.png"));
}

#[test]
fn a_moved_texture_is_found_by_its_key_and_the_fix_writes_the_new_path() {
    let root = project("moved");
    std::fs::create_dir_all(root.join("assets/textures")).expect("dir");
    std::fs::rename(root.join("assets/tex/hero.png"), root.join("assets/textures/hero.png")).expect("move");
    std::fs::rename(root.join("assets/tex/hero.png.gkey"), root.join("assets/textures/hero.png.gkey")).expect("move key");
    let index = Index::build(&root);
    let written = AssetRef::new("assets/tex/hero.png", Some(Key::parse(TEXTURE).expect("key")));
    assert_eq!(index.resolve(&written), (Some("assets/textures/hero.png".to_owned()), Resolution::Moved));
    assert_eq!(codes(&index, Some("assets/meshes/hero.json")), vec!["ref_moved assets/meshes/hero.json texture".to_owned()]);
    let users: Vec<String> = index.used_by("assets/textures/hero.png", 1, false).expect("used by").into_iter().map(|l| l.from).collect();
    assert_eq!(users, vec!["assets/meshes/hero.json".to_owned()], "the moved texture still knows its user");
    let changes = index.fix().expect("fix");
    assert_eq!(changes, vec!["assets/meshes/hero.json: assets/tex/hero.png -> assets/textures/hero.png".to_owned()]);
    let after = Index::build(&root);
    assert_eq!(codes(&after, None), Vec::<String>::new());
    assert_eq!(after.resolve(&AssetRef::new("assets/textures/hero.png", Some(Key::parse(TEXTURE).expect("key")))).1, Resolution::Same);
}

#[test]
fn the_path_wins_over_the_key_and_a_lost_key_is_missing_or_ambiguous() {
    let root = project("rows");
    let index = Index::build(&root);
    let other = Key::parse("bbbbbbbbbbbbbbbb").expect("key");
    // A file at the path with another key: the path wins.
    let (to, how) = index.resolve(&AssetRef::new("assets/tex/hero.png", Some(other.clone())));
    assert_eq!((to.as_deref(), how), (Some("assets/tex/hero.png"), Resolution::KeyMismatch { key_at: None }));
    // A key held by the skeleton, at a path that holds another key.
    let (_, how) = index.resolve(&AssetRef::new("assets/tex/hero.png", Some(Key::parse(SKELETON).expect("key"))));
    assert_eq!(how, Resolution::KeyMismatch { key_at: Some("assets/rigs/humanoid.json".to_owned()) });
    assert_eq!(index.resolve(&AssetRef::new("assets/gone.png", Some(other))), (None, Resolution::Missing));
    assert_eq!(index.resolve(&AssetRef::path("assets/gone.png")), (None, Resolution::Missing));
    assert_eq!(index.resolve(&AssetRef::path("assets/tex/hero.png")).1, Resolution::NoKey);
    // A copy keeps the key: a duplicate, and once the original is gone, ambiguous.
    std::fs::copy(root.join("assets/tex/hero.png"), root.join("assets/tex/hero_copy.png")).expect("copy");
    std::fs::copy(root.join("assets/tex/hero.png.gkey"), root.join("assets/tex/hero_copy.png.gkey")).expect("copy key");
    let index = Index::build(&root);
    let found = codes(&index, None);
    assert!(found.contains(&"key_duplicate assets/tex/hero_copy.png ".to_owned()), "{found:?}");
    let changes = index.fix().expect("fix");
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert!(changes[0].starts_with("assets/tex/hero_copy.png: key aaaaaaaaaaaaaaa2 -> "), "the copy no reference names gets the new key: {changes:?}");
    assert_eq!(codes(&Index::build(&root), None), Vec::<String>::new());
    std::fs::copy(root.join("assets/tex/hero.png.gkey"), root.join("assets/tex/hero_copy.png.gkey")).expect("copy key again");
    std::fs::remove_file(root.join("assets/tex/hero.png")).expect("remove");
    let index = Index::build(&root);
    let found = codes(&index, None);
    assert!(found.contains(&"key_sidecar_orphan assets/tex/hero.png.gkey ".to_owned()), "{found:?}");
    let (_, how) = index.resolve(&AssetRef::new("assets/tex/hero.png", Some(Key::parse(TEXTURE).expect("key"))));
    assert_eq!(how, Resolution::Moved, "the orphan sidecar is not an asset, so the copy is the one holder");
}

#[test]
fn the_checks_name_a_wrong_kind_a_skeleton_mismatch_and_a_bone_off_the_skeleton() {
    let root = project("checks");
    write(
        &root,
        "assets/meshes/beast.json",
        &format!(
            r#"{{"format":"genos-mesh-document","version":1,"skeleton":{},"clip_sets":[{},{}],"actions":[{{"name":"roar","variants":[{{"name":"roar","own":"nope"}}]}}],"mesh":{{"texture":{},"bones":[{{"name":"spine"}},{{"name":"tail"}}],"clips":[],"slots":[{{"name":"horns","options":[{{"name":"big","parts":["big"]}}],"default":"small"}}]}}}}"#,
            r("assets/rigs/creature.json", CREATURE_SKELETON),
            r("assets/anims/locomotion.json", LOCOMOTION),
            r("assets/rigs/humanoid.json", SKELETON),
            r("assets/rigs/humanoid.json", SKELETON)
        ),
    );
    let found = codes(&Index::build(&root), Some("assets/meshes/beast.json"));
    for code in [
        "skeleton_mismatch assets/meshes/beast.json clip_sets[0]",
        "ref_wrong_kind assets/meshes/beast.json clip_sets[1]",
        "ref_wrong_kind assets/meshes/beast.json texture",
        "bone_not_in_skeleton assets/meshes/beast.json bones",
        "own_clip_unknown assets/meshes/beast.json actions[roar].variants[roar].own",
        "slot_default_unknown assets/meshes/beast.json slots[horns].default",
    ] {
        assert!(found.contains(&code.to_owned()), "{code} in {found:?}");
    }
    write(&root, "assets/anims/bad_walk.json", &format!(r#"{{"format":"genos-skin-clip","version":1,"skeleton":{},"duration":1,"tracks":[{{"bone":"wing","keys":[]}}]}}"#, r("assets/rigs/humanoid.json", SKELETON)));
    let found = codes(&Index::build(&root), Some("assets/anims/bad_walk.json"));
    assert_eq!(found, vec!["bone_not_in_skeleton assets/anims/bad_walk.json tracks".to_owned()]);
}

#[test]
fn a_mesh_gets_its_clip_sets_then_its_slot_options_then_its_own_actions() {
    let root = project("actions");
    let index = Index::build(&root);
    let worn = index.actions("assets/meshes/hero.json", &BTreeMap::new()).expect("actions");
    assert_eq!(worn.active, vec![("body".to_owned(), Some("body".to_owned())), ("weapon".to_owned(), Some("rifle".to_owned()))]);
    let names: Vec<&str> = worn.actions.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["walk", "death", "idle", "reload", "wave"], "shared first, the option's next, own clips not in an action last");
    let death = &worn.actions[1];
    let variants: Vec<(&str, String)> = death.variants.iter().map(|v| (v.variant.name.as_str(), v.source.label())).collect();
    assert_eq!(variants, [("death_a", "clip_set:assets/anims/locomotion.json".to_owned()), ("death_b", "clip_set:assets/anims/locomotion.json".to_owned()), ("death_c", "own".to_owned())], "extend adds the own variant");
    let idle = &worn.actions[2];
    assert_eq!(idle.variants.len(), 1, "the own idle replaces the shared one");
    assert_eq!(idle.replaced, vec![Source::ClipSet("assets/anims/locomotion.json".to_owned())]);
    assert_eq!(worn.actions[3].variants[0].source.label(), "slot:weapon/rifle:assets/anims/rifle.json");
    let bare = index.actions("assets/meshes/hero.json", &BTreeMap::from([("weapon".to_owned(), "none".to_owned())])).expect("no rifle");
    assert!(!bare.actions.iter().any(|a| a.name == "reload"), "no rifle, no reload");
    assert!(index.actions("assets/meshes/hero.json", &BTreeMap::from([("body".to_owned(), "none".to_owned())])).expect_err("not optional").contains("not optional"));
    assert!(index.actions("assets/meshes/hero.json", &BTreeMap::from([("weapon".to_owned(), "bow".to_owned())])).expect_err("unknown").contains("bow is not an option of slot weapon"));
    assert!(index.actions("assets/tex/hero.png", &BTreeMap::new()).expect_err("not a mesh").contains("actions belong to a mesh document"));
}

#[test]
fn pick_is_the_same_for_one_seed_follows_the_weights_and_keeps_to_the_tags() {
    let root = project("pick");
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
    let root = project("keys");
    let index = Index::build(&root);
    let minted = index.ensure_key("assets/anims/death_a.json", false).expect("ensure");
    assert_eq!(Index::build(&root).key("assets/anims/death_a.json"), Some(&minted), "the key is written into the document");
    assert_eq!(index.ensure_key("assets/tex/hero.png", false).expect("kept").as_str(), TEXTURE, "a held key is kept");
    let scene = index.ensure_key("debug/scenes/yard.scene", false).expect("sidecar");
    assert_eq!(std::fs::read_to_string(root.join("debug/scenes/yard.scene.gkey")).expect("sidecar"), format!("key {scene}\n"));
}

#[test]
fn a_git_lfs_pointer_is_a_note_and_not_an_unreadable_asset() {
    let root = project("pointer");
    write(&root, "assets/models/statue.gltf", "version https://git-lfs.github.com/spec/v1\noid sha256:00\nsize 12\n");
    let index = Index::build(&root);
    let found: Vec<(String, genos_assets::Severity)> = index.check(Some("assets/models/statue.gltf")).expect("check").into_iter().map(|f| (f.code.to_owned(), f.severity)).collect();
    assert!(found.contains(&("asset_not_pulled".to_owned(), genos_assets::Severity::Note)), "{found:?}");
    assert!(found.iter().all(|(_, s)| *s == genos_assets::Severity::Note), "a clone without the LFS bytes has no errors: {found:?}");
}
