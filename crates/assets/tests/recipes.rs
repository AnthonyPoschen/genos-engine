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
fn the_starter_library_parses_and_its_metals_are_the_metals() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/materials");
    let mut metals = Vec::new();
    for name in ["multicam_fabric", "nylon_webbing", "polymer_black", "anodized_aluminium", "parkerized_steel", "rubber", "leather", "skin", "brass", "glass_lens"] {
        let text = std::fs::read_to_string(dir.join(format!("{name}.recipe"))).expect("a starter recipe");
        let recipe = Recipe::parse(&text).map_err(|e| format!("{name}: {e}")).expect("a starter recipe parses");
        recipe.values(&[]).map_err(|e| format!("{name}: {e}")).expect("its defaults are in range");
        if recipe.metallic > 0.5 {
            metals.push(name);
        }
    }
    assert_eq!(metals, ["anodized_aluminium", "brass"]);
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
