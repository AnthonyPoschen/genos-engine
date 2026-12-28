//! The material pass of the mesh build: the high mesh's part materials reach
//! their texels, metallic stays on the metal, and a parameter of one material
//! changes only that material's texels.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use genos_assets::recipe::ParamValue;
use genos_meshcheck::Model;
use genos_meshkernel::bake_maps::BakeOptions;
use genos_meshkernel::material_bake::{bake_material_maps, MaterialMaps, MaterialOptions};
use genos_meshkernel::{MaterialRef, Mesh};

const RUBBER: &str = r#"{"format":"genos-material-recipe","version":1,"base_color":[0.2,0.2,0.2],"roughness":0.9,"metallic":0,
  "pattern":"rubber","tintable":true,"params":[{"name":"wear","default":0},{"name":"dirt","default":0}]}"#;
const STEEL: &str = r#"{"format":"genos-material-recipe","version":1,"base_color":[0.6,0.6,0.62],"roughness":0.3,"metallic":1,
  "pattern":"brushed_metal","params":[{"name":"wear","default":0},{"name":"dirt","default":0}]}"#;

/// Two flat quads facing +z: `left` at x 0 to 1 with UVs in u 0.05 to 0.45,
/// `right` at x 2 to 3 with UVs in u 0.55 to 0.95.
fn two_quads() -> Mesh {
    let mut model = Model::default();
    let mut add = |face: u64, first: u64, x0: f64, u0: f64| {
        let corners = [(x0, 0.0, u0, 0.1), (x0 + 1.0, 0.0, u0 + 0.4, 0.1), (x0 + 1.0, 1.0, u0 + 0.4, 0.9), (x0, 1.0, u0, 0.9)];
        let mut uvs = BTreeMap::new();
        for (k, (x, y, u, v)) in corners.into_iter().enumerate() {
            let id = first + u64::try_from(k).unwrap_or(0);
            model.vertices.insert(id, [x, y, 0.0]);
            uvs.insert(id, [u, v]);
        }
        model.faces.insert(face, (first..first + 4).collect());
        model.uvs.insert(face, uvs);
    };
    add(1, 1, 0.0, 0.05);
    add(2, 5, 2.0, 0.55);
    Mesh::from_model(model)
}

fn with_parts(mut mesh: Mesh) -> Mesh {
    assert!(mesh.add_part("left", None, &[], &[1]).is_ok());
    assert!(mesh.add_part("right", None, &[], &[2]).is_ok());
    assert!(mesh.set_part_material("left", Some(MaterialRef::Name("rubber".to_owned()))).is_ok());
    assert!(mesh.set_part_material("right", Some(MaterialRef::Recipe(genos_assets::AssetRef::path("lib/steel.recipe")))).is_ok());
    mesh
}

fn project() -> std::path::PathBuf {
    let root = common::unique_temp_dir();
    let write = |path: &str, text: &str| {
        let file = root.join(path);
        assert!(std::fs::create_dir_all(file.parent().unwrap_or(Path::new("."))).is_ok());
        assert!(std::fs::write(file, text).is_ok());
    };
    write("mats/rubber.recipe", RUBBER);
    write("lib/steel.recipe", STEEL);
    root
}

fn bake(root: &Path, params: Vec<(String, String, ParamValue)>) -> MaterialMaps {
    // The high mesh holds the parts; the low cage has none, so each texel's
    // material comes from the face its ray hits on the high mesh.
    let high = with_parts(two_quads());
    let low = two_quads();
    let opts = MaterialOptions { root: root.to_path_buf(), materials_dir: "mats".to_owned(), params, finish_layers: false };
    let bake = BakeOptions { size: 64, ao_samples: 4, padding: 2, ..BakeOptions::default() };
    bake_material_maps(&low, &high, &bake, &opts).expect("the bake runs").1
}

fn index_of(maps: &MaterialMaps, name: &str) -> u16 {
    maps.slots.iter().find(|s| s.name == name).map_or(u16::MAX, |s| s.index)
}

/// The UV `u` at the centre of texel `idx`.
fn u_of(maps: &MaterialMaps, idx: usize) -> f64 {
    let size = u32::try_from(maps.size).unwrap_or(1);
    let x = u32::try_from(idx % maps.size).unwrap_or(0);
    (f64::from(x) + 0.5) / f64::from(size)
}

#[test]
fn the_material_id_bake_puts_each_high_part_material_in_its_texels() {
    let root = project();
    let maps = bake(&root, Vec::new());
    let (rubber, steel) = (index_of(&maps, "rubber"), index_of(&maps, "steel"));
    assert!(rubber != steel && rubber != 0 && steel != 0, "{:?}", maps.slots);
    let (mut on_left, mut on_right) = (0, 0);
    for (idx, id) in maps.ids.iter().enumerate() {
        let u = u_of(&maps, idx);
        if *id == rubber {
            assert!(u < 0.5, "a rubber texel at u {u}");
            on_left += 1;
        } else if *id == steel {
            assert!(u > 0.5, "a steel texel at u {u}");
            on_right += 1;
        }
    }
    assert!(on_left > 500 && on_right > 500, "{on_left} {on_right}");
    let counted: Vec<(String, usize)> = maps.slots.iter().map(|s| (s.name.clone(), s.texels)).collect();
    assert!(counted.iter().all(|(n, t)| n == "default" || *t > 0), "{counted:?}");
    let rubber_colour = maps.slots[usize::from(rubber)].id_color;
    let steel_colour = maps.slots[usize::from(steel)].id_color;
    assert_ne!(rubber_colour, steel_colour);
    let first_rubber = maps.ids.iter().position(|i| *i == rubber).unwrap_or(0);
    assert_eq!(maps.id_rgb[first_rubber * 3..first_rubber * 3 + 3], rubber_colour, "the ID map draws the legend colour");
    assert_eq!(maps.slots[usize::from(rubber)].mask_channel, Some(0), "rubber is tintable and takes R");
    assert_eq!(maps.slots[usize::from(steel)].mask_channel, None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn metallic_is_full_on_the_metal_material_and_nowhere_else() {
    let root = project();
    let maps = bake(&root, Vec::new());
    let steel = index_of(&maps, "steel");
    let mut metal_texels = 0;
    for (idx, id) in maps.ids.iter().enumerate() {
        let metallic = maps.orm_rgb[idx * 3 + 2];
        if *id == steel {
            assert_eq!(metallic, 255, "a steel texel at {idx}");
            metal_texels += 1;
        } else {
            assert_eq!(metallic, 0, "texel {idx} of material {id} is not metal");
        }
    }
    assert!(metal_texels > 500);
    // The tint mask covers the tintable rubber only.
    let rubber = index_of(&maps, "rubber");
    for (idx, id) in maps.ids.iter().enumerate() {
        let r = maps.tint_rgba[idx * 4];
        assert_eq!(r == 255, *id == rubber, "texel {idx}: mask {r}, material {id}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_parameter_change_changes_only_its_materials_texels() {
    let root = project();
    let before = bake(&root, Vec::new());
    let after = bake(&root, vec![("rubber".to_owned(), "tint".to_owned(), ParamValue::Color([0.9, 0.2, 0.1])), ("rubber".to_owned(), "roughness_variation".to_owned(), ParamValue::Scalar(1.0))]);
    assert_eq!(before.ids, after.ids, "a parameter does not move a material");
    let rubber = index_of(&before, "rubber");
    let (mut changed, mut kept) = (0, 0);
    for (idx, id) in before.ids.iter().enumerate() {
        let same = before.albedo_rgb[idx * 3..idx * 3 + 3] == after.albedo_rgb[idx * 3..idx * 3 + 3] && before.orm_rgb[idx * 3..idx * 3 + 3] == after.orm_rgb[idx * 3..idx * 3 + 3];
        if *id == rubber {
            changed += usize::from(!same);
        } else {
            assert!(same, "texel {idx} of material {id} changed");
            kept += 1;
        }
    }
    assert!(changed > 500 && kept > 500, "{changed} {kept}");
    let refused = bake_material_maps(
        &two_quads(),
        &with_parts(two_quads()),
        &BakeOptions { size: 16, ..BakeOptions::default() },
        &MaterialOptions { root: root.clone(), materials_dir: "mats".to_owned(), params: vec![("rubber".to_owned(), "wear".to_owned(), ParamValue::Scalar(2.0))], finish_layers: false },
    );
    assert!(refused.as_ref().err().is_some_and(|e| e.contains("--param rubber.wear: 2 is outside 0 to 1")), "{:?}", refused.err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_missing_recipe_names_the_part_and_the_path() {
    let root = project();
    let mut high = with_parts(two_quads());
    assert!(high.set_part_material("left", Some(MaterialRef::Name("velvet".to_owned()))).is_ok());
    let got = bake_material_maps(&two_quads(), &high, &BakeOptions { size: 16, ..BakeOptions::default() }, &MaterialOptions { root: root.clone(), materials_dir: "mats".to_owned(), params: Vec::new(), finish_layers: false });
    let err = got.err().unwrap_or_default();
    assert!(err.contains("part left: material velvet: mats/velvet.recipe"), "{err}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn genos_mesh_build_writes_the_full_pbr_set_and_the_legend() {
    let root = project();
    let source = root.join("src");
    assert!(with_parts(two_quads()).save_file(&source.join("master.json")).is_ok());
    let out = root.join("built");
    let output = Command::new(env!("CARGO_BIN_EXE_genos-mesh-build"))
        .current_dir(&root)
        .args(["--mode", "cage", "--source", "src", "--out", "built", "--name", "pair", "--size", "32", "--ao-samples", "2", "--materials", "mats", "--param", "rubber.wear=0.5"])
        .output();
    let Ok(output) = output else {
        assert_eq!("run genos-mesh-build", "ok");
        return;
    };
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    for file in ["pair_albedo.png", "pair_normal.png", "pair_orm.png", "pair_ao.png", "pair_curvature.png", "pair_material_id.png", "pair_tint_mask.png", "pair_materials.json", "build_report.json"] {
        assert!(out.join(file).is_file(), "{file}");
    }
    let legend = genos_json::parse(&std::fs::read_to_string(out.join("pair_materials.json")).unwrap_or_default()).unwrap_or(genos_json::Value::Null);
    let rows = legend.get("materials").and_then(genos_json::Value::as_array).map_or(&[][..], |l| l);
    let rubber = rows.iter().find(|r| r.get("name").and_then(genos_json::Value::as_str) == Some("rubber"));
    assert_eq!(rubber.and_then(|r| r.get("params")).and_then(|p| p.get("wear")).and_then(genos_json::Value::as_f64), Some(0.5), "{legend:?}");
    let bad = Command::new(env!("CARGO_BIN_EXE_genos-mesh-build")).current_dir(&root).args(["--source", "src", "--out", "built", "--size", "16", "--materials", "mats", "--param", "rubber.shine=1"]).output();
    let stderr = bad.map_or_default(|o| String::from_utf8_lossy(&o.stderr).into_owned());
    assert!(stderr.contains("shine is not a material parameter"), "{stderr}");
    let _ = std::fs::remove_dir_all(&root);
}
