//! Logical assets on a scratch project: companion files folded under their
//! main file, manifest checks, one search, mount matching, relationships,
//! and the `new` scaffold (docs/systems/asset-organization.md).
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

#[path = "../../../tests/scratch.rs"]
mod scratch;

use std::path::{Path, PathBuf};
use std::process::Command;

use genos_assets::catalogue::Filter;
use genos_assets::{Catalogue, Index, Severity};

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
    std::fs::write(file, text).expect("write");
}

fn mesh(options: &str) -> String {
    format!(r#"{{"format":"genos-mesh-document","version":1,"mesh":{{"bones":[],"clips":[],"slots":[{options}]}}}}"#)
}

fn manifest(fields: &str) -> String {
    format!(r#"{{"format":"genos-asset-manifest","version":1,{fields}}}"#)
}

/// A carbine with two slots in its mesh document, its maps, material legend
/// and rig; an optic and a long laser; a rock texture set; and four bad manifests.
fn project() -> PathBuf {
    let root = scratch::unique_temp_dir();
    let option = |n: &str, p: &str| format!(r#"{{"name":"{n}","mesh":"{p}"}}"#);
    let acog = "assets/meshes/carbine/optic_acog.json";
    let laser = "assets/meshes/carbine/laser_box.json";
    write(
        &root,
        "assets/meshes/carbine.json",
        &mesh(&format!(
            r#"{{"name":"optic","default":"acog","options":[{},{}]}},{{"name":"rail","optional":true,"options":[{}]}}"#,
            option("acog", acog),
            option("box", laser),
            option("box", laser)
        )),
    );
    write(&root, "assets/meshes/carbine_albedo.png", "a");
    write(&root, "assets/meshes/carbine_normal.png", "n");
    write(&root, "assets/meshes/carbine_materials.json", r#"{"format":"genos-material-legend","materials":[{"name":"default"},{"name":"brass"}]}"#);
    write(&root, "assets/weapons/carbine.weapon", r#"{"format":"genos-weapon","version":1,"mesh":"assets/meshes/carbine.json","roles":[]}"#);
    write(&root, acog, &mesh(""));
    write(&root, laser, &mesh(""));
    write(&root, "assets/built/rock/rock_albedo.png", "r");
    write(&root, "assets/built/rock/rock_normal.png", "r");
    write(
        &root,
        "assets/meshes/carbine.manifest",
        &manifest(
            r#""name":"carbine","role":"weapon","description":"A test carbine.","files":["assets/meshes/carbine.json","assets/meshes/carbine_albedo.png"],
            "slots":[{"name":"optic","accepts":[{"mount":"picatinny","rail_slots":8}],"categories":["optic"]},
                     {"name":"rail","accepts":[{"mount":"picatinny","rail_slots":6}],"categories":["laser"]},
                     {"name":"top","accepts":[{"mount":"picatinny","rail_slots":8}],"exclude":["acog"]},
                     {"name":"magazine","accepts":[{"mount":"ak_mag_well","caliber":"7.62x39"}]}]"#,
        ),
    );
    write(
        &root,
        "assets/meshes/carbine/optic_acog.manifest",
        &manifest(r#""name":"acog","role":"attachment","category":"optic","description":"A 4x prism sight.","files":["assets/meshes/carbine/optic_acog.json"],"provides":[{"mount":"picatinny","rail_slots":4}]"#),
    );
    write(
        &root,
        "assets/meshes/carbine/laser_box.manifest",
        &manifest(r#""name":"laser_box","role":"attachment","category":"laser","description":"A long aiming laser.","files":["assets/meshes/carbine/laser_box.json"],"provides":[{"mount":"picatinny","rail_slots":10}]"#),
    );
    write(&root, "assets/props/bad.manifest", &manifest(r#""name":"bad""#));
    write(&root, "assets/props/grip.manifest", &manifest(r#""name":"grip","role":"attachment","category":"grip","description":"A grip.""#));
    write(&root, "assets/props/weird.manifest", &manifest(r#""name":"weird","role":"attachment","category":"light","description":"A light.","provides":[{"mount":"rail9"}]"#));
    root
}

fn built(root: &Path) -> (Index, Catalogue) {
    let index = Index::build(root);
    let cat = Catalogue::build(&index);
    (index, cat)
}

#[test]
fn companion_files_fold_under_their_main_file() {
    let root = project();
    let (_, cat) = built(&root);
    let carbine = cat.owner_of("assets/meshes/carbine_normal.png").expect("owner");
    assert_eq!(carbine.id, "assets/meshes/carbine.json");
    assert_eq!(cat.owner_of("assets/weapons/carbine.weapon").map(|l| l.id.as_str()), Some("assets/meshes/carbine.json"));
    assert_eq!(
        carbine.members,
        [
            "assets/meshes/carbine.manifest",
            "assets/meshes/carbine_albedo.png",
            "assets/meshes/carbine_materials.json",
            "assets/meshes/carbine_normal.png",
            "assets/weapons/carbine.weapon"
        ]
    );
    assert_eq!(carbine.materials, ["brass"]);
    assert_eq!(carbine.thumbnail.as_deref(), Some("assets/meshes/carbine_albedo.png"));
    assert!(cat.is_member("assets/meshes/carbine_albedo.png"));
    assert!(!cat.is_member("assets/meshes/carbine.json"));
    let rock = cat.owner_of("assets/built/rock/rock_normal.png").expect("rock");
    assert_eq!((rock.name.as_str(), rock.role.as_str(), rock.id.as_str()), ("rock", "texture_set", "assets/built/rock/rock_albedo.png"));
}

#[test]
fn the_check_names_undescribed_items_missing_mounts_and_misfit_options() {
    let root = project();
    let (index, _) = built(&root);
    let found: Vec<(&str, Severity, String, Option<String>)> = index.check(None).expect("check").into_iter().filter(|f| !matches!(f.code, "asset_unused" | "ref_no_key")).map(|f| (f.code, f.severity, f.asset, f.field)).collect();
    let has = |code: &str, severity: Severity, asset: &str, field: Option<&str>| found.iter().any(|f| f.0 == code && f.1 == severity && f.2 == asset && f.3.as_deref() == field);
    assert!(has("manifest_no_role", Severity::Warning, "assets/props/bad.manifest", Some("bad.role")), "{found:?}");
    assert!(has("manifest_no_description", Severity::Warning, "assets/props/bad.manifest", Some("bad.description")));
    assert!(has("attachment_no_mount", Severity::Warning, "assets/props/grip.manifest", Some("grip.provides")));
    assert!(has("mount_unknown", Severity::Warning, "assets/props/weird.manifest", Some("weird.mounts")));
    assert!(has("slot_mount_unprovided", Severity::Note, "assets/meshes/carbine.manifest", Some("carbine.slots[magazine]")));
    assert!(has("slot_not_in_document", Severity::Warning, "assets/meshes/carbine.manifest", Some("carbine.slots[top]")));
    assert!(has("slot_option_misfit", Severity::Warning, "assets/meshes/carbine.manifest", Some("carbine.slots[rail].options[box]")));
    assert!(has("slot_option_misfit", Severity::Warning, "assets/meshes/carbine.manifest", Some("carbine.slots[optic].options[box]")));
    assert!(!has("slot_option_misfit", Severity::Warning, "assets/meshes/carbine.manifest", Some("carbine.slots[optic].options[acog]")));
    assert!(has("asset_undescribed", Severity::Note, "assets/built/rock/rock_albedo.png", None));
    assert!(!found.iter().any(|f| f.0 == "asset_undescribed" && f.2 == "assets/meshes/carbine.json"));
}

#[test]
fn one_search_reads_synonyms_and_filters_and_suggests_on_a_miss() {
    let root = project();
    let (_, cat) = built(&root);
    let names = |query: &str, filter: &Filter| cat.search(query, filter).into_iter().map(|h| cat.assets()[h.at].name.clone()).collect::<Vec<_>>();
    // "scope" is not written anywhere: it stands for the optic category.
    assert_eq!(names("scope", &Filter::default())[0], "acog");
    assert_eq!(names("brass", &Filter::default()), ["carbine"]);
    assert_eq!(names("scope laser", &Filter::default()), Vec::<String>::new());
    assert_eq!(names("", &Filter { role: Some("gun".into()), ..Filter::default() }), ["carbine"]);
    assert_eq!(names("", &Filter { mount: Some("picatinny".into()), ..Filter::default() }), ["acog", "carbine", "laser_box"]);
    assert_eq!(names("", &Filter { slot: Some("rail".into()), role: Some("attachment".into()), ..Filter::default() }), Vec::<String>::new());
    assert_eq!(names("", &Filter { slot: Some("optic".into()), role: Some("attachment".into()), ..Filter::default() }), ["acog"]);
    assert_eq!(cat.suggest("scoep"), ["scope"]);
}

#[test]
fn mounts_match_by_standard_room_category_and_the_weapons_own_exclusions() {
    let root = project();
    let (_, cat) = built(&root);
    let carbine = cat.find("carbine").expect("carbine");
    let line = |slot: &str| cat.fits_slot(carbine, slot).expect("slot").iter().map(|f| cat.fit_line(f, false)).collect::<Vec<_>>();
    let optic = line("optic");
    assert_eq!(optic[0], "fits  acog (option acog)");
    assert!(optic.contains(&"no    laser_box (option box): category laser; the slot takes optic; rail_slots 10 is more than the slot's 8".to_owned()), "{optic:?}");
    assert!(line("rail").contains(&"no    laser_box (option box): rail_slots 10 is more than the slot's 6".to_owned()));
    assert!(line("top").contains(&"no    acog: carbine excludes it on top".to_owned()));
    let acog = cat.find("assets/meshes/carbine/optic_acog.json").expect("acog");
    let fits: Vec<(String, bool)> = cat.fits_item(acog).into_iter().map(|f| (f.slot, f.fits)).collect();
    assert_eq!(fits, [("optic".to_owned(), true)]);
    assert!(cat.fits_slot(carbine, "barrel").is_err());
}

#[test]
fn related_maps_the_reference_graph_onto_logical_assets() {
    let root = project();
    let (index, cat) = built(&root);
    let carbine = cat.find("carbine").expect("carbine");
    let acog = cat.find("acog").expect("acog");
    let laser = cat.find("laser_box").expect("laser");
    let r = cat.related(&index, carbine);
    assert_eq!(r.uses.iter().copied().collect::<std::collections::BTreeSet<_>>(), [acog, laser].into_iter().collect());
    assert_eq!(cat.related(&index, acog).used_by, [carbine]);
    assert_eq!(r.fits.iter().filter(|f| f.fits).map(|f| (f.slot.as_str(), cat.assets()[f.item].name.as_str())).collect::<Vec<_>>(), [("optic", "acog")]);
}

fn cli(root: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_genos-assets")).args(args).arg("--root").arg(root).output().expect("run");
    (out.status.code().unwrap_or(-1), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

#[test]
fn new_scaffolds_an_item_and_refuses_a_duplicate_without_force() {
    let root = project();
    let (code, text) = cli(&root, &["new", "attachment", "elcan", "--category", "optic", "--mount", "picatinny,rail_slots=5", "--tags", "scope,1x4", "--description", "A 1x/4x combat optic."]);
    assert_eq!(code, 0, "{text}");
    let manifest = "assets/attachments/optics/elcan/elcan.manifest";
    assert!(root.join("assets/attachments/optics/elcan/CREDITS.md").is_file());
    let registry = std::fs::read_to_string(root.join("asset-registry.jsonl")).expect("registry");
    assert!(registry.contains(manifest), "{registry}");
    let (_, cat) = built(&root);
    let elcan = &cat.assets()[cat.find("elcan").expect("elcan")];
    assert_eq!((elcan.role.as_str(), elcan.category.as_deref(), elcan.provides[0].label()), ("attachment", Some("optic"), "picatinny rail_slots=5".to_owned()));
    assert_eq!(cat.fits_item(cat.find("elcan").expect("elcan")).iter().filter(|f| f.fits).map(|f| f.slot.as_str()).collect::<Vec<_>>(), ["optic", "top"]);

    let (code, text) = cli(&root, &["new", "attachment", "acog", "--category", "optic", "--description", "Another ACOG."]);
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("similar assets that exist") && text.contains("acog") && text.contains("not made"), "{text}");
    assert!(!root.join("assets/attachments/optics/acog").exists());
    let (code, text) = cli(&root, &["new", "attachment", "acog", "--category", "optic", "--mount", "picatinny", "--description", "Another ACOG.", "--force"]);
    assert_eq!(code, 0, "{text}");

    let (code, text) = cli(&root, &["new", "attachment", "laser2", "--description", "x"]);
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("an attachment needs --category"), "{text}");
    let (code, text) = cli(&root, &["search", "scoep"]);
    assert_eq!((code, text.contains("close words: scope")), (1, true), "{text}");
}

fn webbing() -> PathBuf {
    let root = scratch::unique_temp_dir();
    write(&root, "assets/kit/kit.manifest", &manifest(r#""name":"equipment","role":"kit","items":[
        {"name":"belt","slots":[
            {"name":"left","categories":["pouch"],"accepts":{"mount":"webbing"},"space":{"name":"front","start":0,"length":3}},
            {"name":"middle","accepts":{"mount":"webbing"},"space":{"name":"front","start":1,"length":3}},
            {"name":"right","accepts":{"mount":"webbing"},"space":{"name":"front","start":2,"length":3}},
            {"name":"back","accepts":{"mount":"webbing"},"space":{"name":"rear","start":0,"length":2}}
        ]},
        {"name":"single","category":"pouch","provides":{"mount":"webbing","columns":1}},
        {"name":"double","category":"pouch","provides":{"mount":"webbing","columns":2}},
        {"name":"holster","category":"holster","provides":{"mount":"webbing","columns":1}},
        {"name":"missing","category":"pouch","provides":{"mount":"webbing"}},
        {"name":"invalid","category":"pouch","provides":{"mount":"webbing","columns":1.5}}
    ]"#));
    root
}

#[test]
fn a_wide_item_blocks_its_neighbour_in_either_order_but_leaves_other_strips_free() {
    let root = webbing();
    for assignments in [["left=double", "middle=single"], ["middle=single", "left=double"]] {
        let (code, report) = cli(&root, &["layout", "belt", assignments[0], assignments[1], "--json"]);
        assert_eq!(code, 1, "{report}");
        for detail in ["overlap", "middle", "left", "front"] {
            assert!(report.contains(detail), "{report}");
        }
    }
    let (code, report) = cli(&root, &["layout", "belt", "left=double", "right=single", "back=double", "--json"]);
    assert_eq!(code, 0, "{report}");
    assert!(report.contains("rear") && report.contains("front"), "{report}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn individual_fit_and_layout_agree_on_width_bounds_and_category() {
    let root = webbing();
    let (_, cat) = built(&root);
    let belt = cat.find("belt").expect("belt");
    let item = |name| cat.find(name).expect("attachment");
    for (slot, name, why) in [
        ("left", "holster", "category"),
        ("left", "missing", "columns"),
        ("left", "invalid", "columns"),
        ("right", "double", "length"),
    ] {
        let candidates = cat.fits_slot(belt, slot).expect("slot");
        let fit = candidates.iter().find(|f| f.item == item(name)).expect("listed candidate");
        assert!(!fit.fits && fit.why.join(" ").contains(why), "{fit:?}");
        let error = cat.check_layout(belt, &[(slot, item(name))]).expect_err("invalid fit");
        assert!(error.contains(why), "{error}");
    }
    let single = item("single");
    assert!(cat.check_layout(belt, &[("left", single), ("left", single)]).is_err());
    assert!(cat.check_layout(belt, &[("missing", single)]).is_err());
    assert!(cat.check_layout(belt, &[("left", single), ("middle", single), ("right", single)]).is_ok());
    assert!(cat.check_layout(belt, &[("middle", item("double"))]).is_ok());
    assert!(cat.check_layout(belt, &[]).is_ok());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn spaces_require_consistent_lengths_and_valid_anchor_positions() {
    let root = scratch::unique_temp_dir();
    for (start, length) in [(-1, 3), (3, 3), (0, 0), (1, 4)] {
        let fields = format!(r#""name":"belt","role":"kit","slots":[
            {{"name":"left","accepts":{{"mount":"webbing"}},"space":{{"name":"front","start":0,"length":3}}}},
            {{"name":"right","accepts":{{"mount":"webbing"}},"space":{{"name":"front","start":{start},"length":{length}}}}}
        ]"#);
        write(&root, "assets/kit/belt.manifest", &manifest(&fields));
        let (code, report) = cli(&root, &["check"]);
        assert_eq!(code, 1, "{report}");
        assert!(report.contains("manifest_unreadable") && report.contains("space"), "{report}");
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn only_slots_opted_into_shared_space_contend_on_an_existing_rail() {
    let root = project();
    write(&root, "assets/meshes/rail.manifest", &manifest(r#""name":"upper","role":"weapon","slots":[
        {"name":"first","accepts":{"mount":"picatinny"},"space":{"name":"rail","start":0,"length":8}},
        {"name":"offset","accepts":{"mount":"picatinny"},"space":{"name":"rail","start":3,"length":8}},
        {"name":"last","accepts":{"mount":"picatinny"},"space":{"name":"rail","start":4,"length":8}},
        {"name":"independent","accepts":{"mount":"picatinny"}}
    ]"#));
    let (_, cat) = built(&root);
    let upper = cat.find("upper").expect("upper");
    let scope = cat.find("acog").expect("scope");
    assert!(cat.check_layout(upper, &[("first", scope), ("offset", scope)]).is_err());
    assert!(cat.check_layout(upper, &[("first", scope), ("last", scope), ("independent", scope)]).is_ok());
    let _ = std::fs::remove_dir_all(root);
}
