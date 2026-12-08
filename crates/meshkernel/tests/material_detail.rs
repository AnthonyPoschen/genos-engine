//! Recipe detail: a pattern's relief tilts the baked normal and nothing else
//! does, and a layered camo covers about the share of the surface it asks for.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use genos_meshcheck::Model;
use genos_meshkernel::bake_maps::{BakeOptions, BakeResult};
use genos_meshkernel::material_bake::{bake_material_maps, MaterialMaps, MaterialOptions};
use genos_meshkernel::{MaterialRef, Mesh};

/// A 0.1 m square facing +z with UVs over the whole map.
fn square() -> Mesh {
    let mut model = Model::default();
    let mut uvs = BTreeMap::new();
    for (k, (x, y)) in [(0.0, 0.0), (0.1, 0.0), (0.1, 0.1), (0.0, 0.1)].into_iter().enumerate() {
        let id = u64::try_from(k).unwrap_or(0) + 1;
        model.vertices.insert(id, [x, y, 0.0]);
        uvs.insert(id, [x * 10.0, y * 10.0]);
    }
    model.faces.insert(1, vec![1, 2, 3, 4]);
    model.uvs.insert(1, uvs);
    Mesh::from_model(model)
}

fn bake(recipe: &str) -> (BakeResult, MaterialMaps) {
    let root = common::unique_temp_dir();
    let file = root.join("mats/cloth.recipe");
    assert!(std::fs::create_dir_all(file.parent().unwrap_or(Path::new("."))).is_ok());
    assert!(std::fs::write(&file, recipe).is_ok());
    let mut high = square();
    assert!(high.add_part("cloth", None, &[], &[1]).is_ok());
    assert!(high.set_part_material("cloth", Some(MaterialRef::Name("cloth".to_owned()))).is_ok());
    let opts = MaterialOptions { root: root.clone(), materials_dir: "mats".to_owned(), params: Vec::new() };
    let out = bake_material_maps(&square(), &high, &BakeOptions { size: 256, ao_samples: 4, padding: 2, ..BakeOptions::default() }, &opts).expect("the bake runs");
    let _ = std::fs::remove_dir_all(&root);
    out
}

fn recipe(relief: f64, camo: &str) -> String {
    format!(
        r#"{{"format":"genos-material-recipe","version":1,"base_color":[0,0,0],"roughness":0.8,"metallic":0,"pattern":"ripstop"{camo},
  "params":[{{"name":"wear","default":0}},{{"name":"dirt","default":0}},{{"name":"pattern_scale","default":0.004}},{{"name":"relief","default":{relief}}}]}}"#
    )
}

/// The share of covered texels whose normal leans more than about 6 degrees off flat.
fn tilted_share(baked: &BakeResult) -> f64 {
    let covered: Vec<usize> = baked.filled.iter().enumerate().filter(|(_, f)| **f).map(|(i, _)| i).collect();
    let tilted = covered.iter().filter(|i| baked.normal_rgb[*i * 3 + 2] < 253).count();
    f64::from(u32::try_from(tilted).unwrap_or(0)) / f64::from(u32::try_from(covered.len().max(1)).unwrap_or(1))
}

#[test]
fn relief_tilts_the_normal_along_the_threads_and_zero_relief_leaves_it_flat() {
    let (flat, _) = bake(&recipe(0.0, ""));
    assert!(tilted_share(&flat) < 0.001, "no relief, flat square: {}", tilted_share(&flat));
    let (raised, _) = bake(&recipe(1.0, ""));
    let share = tilted_share(&raised);
    // Ripstop threads are a narrow grid: their sides are a small share of the square.
    assert!(share > 0.05 && share < 0.6, "relief 1: {share} of the texels tilt");
    // A tilt on a flat square leans both ways: the threads have two sides.
    let xs: Vec<u8> = raised.normal_rgb.chunks(3).zip(&raised.filled).filter(|(_, f)| **f).map(|(n, _)| n[0]).collect();
    assert!(xs.iter().any(|x| *x < 118) && xs.iter().any(|x| *x > 138), "the normal leans both ways across a thread");
}

#[test]
fn a_camo_layer_covers_about_its_share_and_a_later_layer_paints_over_it() {
    let one = r#","camo":{"layers":[{"color":[1,1,1],"scale":0.01,"coverage":0.3}]}"#;
    let (_, maps) = bake(&recipe(0.0, one));
    let covered: Vec<&[u8]> = maps.albedo_rgb.chunks(3).zip(&maps.ids).filter(|(_, id)| **id != u16::MAX && **id != 0).map(|(c, _)| c).collect();
    let light = covered.iter().filter(|c| c[0] > 128).count();
    let share = f64::from(u32::try_from(light).unwrap_or(0)) / f64::from(u32::try_from(covered.len().max(1)).unwrap_or(1));
    assert!((0.18..=0.42).contains(&share), "coverage 0.3 covers {share}");
    let two = r#","camo":{"layers":[{"color":[1,1,1],"scale":0.01,"coverage":0.3},{"color":[1,0,0],"scale":0.01,"coverage":0.999}]}"#;
    let (_, over) = bake(&recipe(0.0, two));
    let red = over.albedo_rgb.chunks(3).zip(&over.ids).filter(|(_, id)| **id != u16::MAX && **id != 0).filter(|(c, _)| c[0] > 128 && c[1] < 64).count();
    assert!(red * 10 > covered.len() * 9, "the second layer, over all of it, hides the first: {red} of {}", covered.len());
}
