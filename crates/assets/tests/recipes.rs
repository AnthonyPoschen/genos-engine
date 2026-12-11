//! Material recipes: parse errors name the field, parameters keep their
//! ranges, and a mesh part's recipe is a reference the index lists both ways.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use std::path::Path;

use genos_assets::recipe::{ParamValue, Pattern, Recipe};
use genos_assets::{Index, Kind};

const GOOD: &str = r#"{
  "format": "genos-material-recipe", "version": 1,
  "base_color": [0.3, 0.3, 0.2], "roughness": 0.8, "metallic": 0,
  "pattern": "fabric_weave", "tintable": true,
  "params": [{"name": "wear", "default": 0.6, "min": 0.1, "max": 0.9}]
}"#;

fn error_of(text: &str) -> String {
    Recipe::parse(text).expect_err("refused")
}

#[test]
fn a_recipe_reads_its_fields_and_overrides_a_parameter_inside_its_range() {
    let recipe = Recipe::parse(GOOD).expect("recipe");
    assert_eq!(recipe.pattern, Pattern::FabricWeave);
    assert!(recipe.tintable);
    let values = recipe.values(&[]).expect("defaults");
    assert!((values.wear - 0.6).abs() < 1e-12);
    assert!((values.pattern_scale - Pattern::FabricWeave.default_scale()).abs() < 1e-12);
    assert_eq!(values.tint, [1.0; 3]);
    let tinted = recipe.values(&[("tint".to_owned(), ParamValue::Color([0.5, 0.4, 0.3]))]).expect("tint");
    assert_eq!(tinted.tint, [0.5, 0.4, 0.3]);
    let again = Recipe::from_json(&recipe.to_json()).expect("round trip");
    assert_eq!(again, recipe);
}

#[test]
fn parse_errors_name_the_field() {
    let cases = [
        (GOOD.replace("\"roughness\": 0.8", "\"roughness\": 1.5"), "roughness: 1.5 is outside 0 to 1"),
        (GOOD.replace("\"base_color\": [0.3, 0.3, 0.2]", "\"base_color\": [0.3, 0.3]"), "base_color:"),
        (GOOD.replace("[0.3, 0.3, 0.2]", "[0.3, 2, 0.2]"), "base_color[1]: 2 is outside 0 to 1"),
        (GOOD.replace("fabric_weave", "tweed"), "pattern: \"tweed\" is not a pattern"),
        (GOOD.replace("\"default\": 0.6", "\"default\": 0.95"), "params[0].default: 0.95 is outside 0.1 to 0.9"),
        (GOOD.replace("\"name\": \"wear\"", "\"name\": \"shine\""), "params[0].name: shine is not a material parameter"),
        (GOOD.replace("\"tintable\": true", "\"tintable\": true, \"glow\": 1"), "glow: a recipe has no field glow"),
        (GOOD.replace("\"metallic\": 0,", ""), "metallic: a recipe needs metallic"),
        (GOOD.replace("genos-material-recipe", "genos-skeleton"), "format:"),
    ];
    for (text, want) in cases {
        let got = error_of(&text);
        assert!(got.contains(want), "want {want:?} in {got:?}");
    }
    let recipe = Recipe::parse(GOOD).expect("recipe");
    let out_of_range = recipe.values(&[("wear".to_owned(), ParamValue::Scalar(0.95))]).expect_err("range");
    assert!(out_of_range.contains("wear: 0.95 is outside 0.1 to 0.9"), "{out_of_range}");
    let unknown = recipe.values(&[("gloss".to_owned(), ParamValue::Scalar(0.5))]).expect_err("unknown");
    assert!(unknown.contains("gloss is not a material parameter"), "{unknown}");
}

#[test]
fn every_library_recipe_parses_and_only_the_metals_are_metal() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/materials");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("the library folder")
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".recipe")).map(str::to_owned))
        .collect();
    names.sort();
    let mut metals = Vec::new();
    for name in &names {
        let text = std::fs::read_to_string(dir.join(format!("{name}.recipe"))).expect("a library recipe");
        if text.starts_with("version https://git-lfs") {
            continue;
        }
        let recipe = Recipe::parse(&text).map_err(|e| format!("{name}: {e}")).expect("a library recipe parses");
        recipe.values(&[]).map_err(|e| format!("{name}: {e}")).expect("its defaults are in range");
        assert_eq!(Recipe::from_json(&recipe.to_json()).as_ref(), Ok(&recipe), "{name} round-trips");
        if recipe.metallic > 0.5 {
            metals.push(name.as_str());
        }
    }
    assert_eq!(metals, ["anodized_aluminium", "blued_steel", "brass", "machined_steel"]);
}

const LAYERED: &str = r#"{
  "format": "genos-material-recipe", "version": 1,
  "base_color": [0.4, 0.35, 0.25], "roughness": 0.8, "metallic": 0,
  "pattern": "fabric_weave",
  "detail": {"pattern": "ripstop", "scale": 0.005, "strength": 0.3, "relief": 0.4},
  "camo": {"layers": [{"color": [0.2, 0.22, 0.12], "scale": 0.08, "coverage": 0.4, "warp": 0.9, "stretch": [1, 1.5, 1]},
                      {"color": [0.05, 0.04, 0.03], "scale": 0.01, "coverage": 0.05, "edge": 0.3, "shape": "band"}]},
  "params": [{"name": "relief", "default": 0.3}]
}"#;

#[test]
fn a_layered_camo_and_a_second_detail_read_and_round_trip() {
    use genos_assets::recipe::{Camo, Detail};
    let recipe = Recipe::parse(LAYERED).expect("recipe");
    let layers = match &recipe.camo {
        Some(Camo::Layers(layers)) => Some(layers.clone()),
        _ => None,
    }
    .expect("a layered camo");
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].stretch, [1.0, 1.5, 1.0]);
    assert!((layers[1].warp - 0.6).abs() < 1e-12, "warp defaults to 0.6");
    assert_eq!(layers[1].stretch, [1.0; 3]);
    assert_eq!((layers[0].edge, layers[0].shape), (genos_assets::recipe::CAMO_HARD_EDGE, genos_assets::recipe::CamoShape::Blob), "a printed blob by default");
    assert_eq!((layers[1].edge, layers[1].shape), (0.3, genos_assets::recipe::CamoShape::Band));
    assert_eq!(recipe.detail, Some(Detail { pattern: Pattern::Ripstop, scale: 0.005, strength: 0.3, relief: 0.4 }));
    assert!((recipe.values(&[]).expect("values").relief - 0.3).abs() < 1e-12);
    assert_eq!(Recipe::from_json(&recipe.to_json()).expect("round trip"), recipe);
    let cases = [
        (LAYERED.replace("\"coverage\": 0.4", "\"coverage\": 1.4"), "camo.layers[0].coverage: 1.4 is outside 0 to 1"),
        (LAYERED.replace("\"warp\": 0.9", "\"warp\": 3"), "camo.layers[0].warp: a number, 0 to 2"),
        (LAYERED.replace("[1, 1.5, 1]", "[1, 1.5]"), "camo.layers[0].stretch:"),
        (LAYERED.replace("\"edge\": 0.3", "\"edge\": 2"), "camo.layers[1].edge: a number, 0 to 1"),
        (LAYERED.replace("\"band\"", "\"twig\""), "camo.layers[1].shape: blob or band"),
        (LAYERED.replace("\"camo\": {\"layers\"", "\"camo\": {\"scale\": 1, \"layers\""), "camo.scale: a layered camo has only layers"),
        (LAYERED.replace("\"pattern\": \"ripstop\"", "\"pattern\": \"tweed\""), "detail.pattern: \"tweed\" is not a pattern"),
        (LAYERED.replace("\"strength\": 0.3", "\"strength\": 3"), "detail.strength: a number, 0 to 2"),
        (LAYERED.replace("\"relief\": 0.4", "\"relief\": 0.4, \"tone\": 1"), "detail.tone: a detail has"),
    ];
    for (text, want) in cases {
        let got = error_of(&text);
        assert!(got.contains(want), "want {want:?} in {got:?}");
    }
}

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
    std::fs::write(file, text).expect("write");
}

#[test]
fn a_part_material_reference_is_listed_as_uses_and_used_by() {
    let root = std::env::temp_dir().join(format!("genos-recipes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    write(&root, "assets/materials/polymer.recipe", GOOD);
    write(
        &root,
        "assets/meshes/rifle.json",
        r#"{"format":"genos-mesh-document","version":1,"mesh":{"bones":[],"clips":[],"slots":[],
          "parts":[{"name":"stock","material":{"path":"assets/materials/polymer.recipe"}},{"name":"barrel","material":"parkerized_steel"}]}}"#,
    );
    let index = Index::build(&root);
    let kinds: Vec<Kind> = genos_assets::Library::scan(&root).assets().iter().filter(|a| a.path.ends_with(".recipe")).map(|a| a.kind).collect();
    assert_eq!(kinds, vec![Kind::MaterialRecipe]);
    let users: Vec<(String, String)> = index.used_by("assets/materials/polymer.recipe", 1, false).expect("used by").into_iter().map(|l| (l.from, l.field)).collect();
    assert_eq!(users, vec![("assets/meshes/rifle.json".to_owned(), "parts[stock].material".to_owned())]);
    let fields: Vec<String> = index.uses("assets/meshes/rifle.json", 1, false).expect("uses").into_iter().map(|l| l.field).collect();
    assert_eq!(fields, vec!["parts[stock].material".to_owned()], "a material name is not a file reference");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_test_recipes_parse_and_their_metals_are_the_metals() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/test/materials");
    let mut metals = Vec::new();
    for name in ["test_coated", "test_dielectric", "test_metal", "test_tintable"] {
        let text = std::fs::read_to_string(dir.join(format!("{name}.recipe"))).expect("a test recipe");
        let recipe = Recipe::parse(&text).map_err(|e| format!("{name}: {e}")).expect("a test recipe parses");
        recipe.values(&[]).map_err(|e| format!("{name}: {e}")).expect("its defaults are in range");
        if recipe.metallic > 0.5 {
            metals.push(name);
        }
    }
    assert_eq!(metals, ["test_metal"]);
}

#[test]
fn features_add_pattern_layers_and_round_trip() {
    use genos_assets::recipe::{Detail, MAX_FEATURES};
    let text = r#"{"format":"genos-material-recipe","version":1,"base_color":[0.3,0.3,0.3],"roughness":0.8,"metallic":0,"pattern":"basket_weave",
  "features":[{"pattern":"molle","scale":0.0381,"strength":0.35,"relief":0.4},{"pattern":"lug_tread"}]}"#;
    let recipe = Recipe::parse(text).expect("recipe");
    assert_eq!(recipe.features.len(), 2);
    assert_eq!(recipe.features[0], Detail { pattern: Pattern::Molle, scale: 0.0381, strength: 0.35, relief: 0.4 });
    assert_eq!(recipe.features[1].pattern, Pattern::LugTread);
    assert!((recipe.features[1].scale - Pattern::LugTread.default_scale()).abs() < 1e-12, "a feature's scale defaults to its pattern's");
    assert_eq!(Recipe::from_json(&recipe.to_json()).expect("round trip"), recipe);
    let five = format!(r#"{{"format":"genos-material-recipe","base_color":[0,0,0],"roughness":0.5,"metallic":0,"features":[{}]}}"#, [r#"{"pattern":"molle"}"#; MAX_FEATURES + 1].join(","));
    assert!(error_of(&five).contains("features: at most"), "{}", error_of(&five));
    let bad = text.replace("\"relief\":0.4", "\"relief\":1.4");
    assert!(error_of(&bad).contains("features[0].relief"), "{}", error_of(&bad));
}
