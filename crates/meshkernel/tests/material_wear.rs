//! Edge wear, metallic and tint in the material bake, and the texel-to-high
//! ray between separate parts. Each test bakes a small mesh whose UVs map
//! straight to known surface points.
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use genos_assets::recipe::ParamValue;
use genos_meshcheck::Model;
use genos_meshkernel::bake_maps::BakeOptions;
use genos_meshkernel::material_bake::{bake_material_maps, MaterialMaps, MaterialOptions};
use genos_meshkernel::surface::Projection;
use genos_meshkernel::{primitives, MaterialRef, Mesh};

/// A dark dielectric coat over bright bare metal, so a worn texel is metallic.
const COATED: &str = r#"{"format":"genos-material-recipe","version":1,"base_color":[0.05,0.05,0.05],"roughness":0.7,"metallic":0,
  "wear_color":[0.9,0.9,0.9],"wear_roughness":0.3,"wear_metallic":1,"tintable":true,
  "params":[{"name":"wear","default":0.25},{"name":"dirt","default":0}]}"#;
const PLAIN: &str = r#"{"format":"genos-material-recipe","version":1,"base_color":[0.5,0.5,0.5],"roughness":0.5,"metallic":0,
  "params":[{"name":"wear","default":0},{"name":"dirt","default":0}]}"#;

const SIZE: usize = 256;
/// Half the ridge's width in metres: each face is 5 cm wide and 10 cm long.
const WIDTH: f64 = 0.05;

/// A 90 degree convex ridge along y: face 1 lies flat (normal +z) for x from
/// -5 cm to 0, face 2 hangs down (normal +x) for z from 0 to -5 cm. Face 1's
/// UVs run u 0.45 at the ridge to 0.05 at its far side; face 2's run u 0.55 at
/// the ridge to 0.95. v 0.1 to 0.9 is y 0 to 10 cm on both.
fn ridge() -> Mesh {
    let mut model = Model::default();
    let corners_1 = [([-WIDTH, 0.0, 0.0], [0.05, 0.1]), ([0.0, 0.0, 0.0], [0.45, 0.1]), ([0.0, 0.1, 0.0], [0.45, 0.9]), ([-WIDTH, 0.1, 0.0], [0.05, 0.9])];
    let corners_2 = [([0.0, 0.0, 0.0], [0.55, 0.1]), ([0.0, 0.0, -WIDTH], [0.95, 0.1]), ([0.0, 0.1, -WIDTH], [0.95, 0.9]), ([0.0, 0.1, 0.0], [0.55, 0.9])];
    // Vertices 2 and 3 are the ridge; face 2 shares them.
    let ids_1 = [1_u64, 2, 3, 4];
    let ids_2 = [2_u64, 5, 6, 3];
    for (face, ids, corners) in [(1_u64, ids_1, corners_1), (2, ids_2, corners_2)] {
        let mut uvs = BTreeMap::new();
        for (id, (p, uv)) in ids.iter().zip(corners) {
            model.vertices.insert(*id, p);
            uvs.insert(*id, uv);
        }
        model.faces.insert(face, ids.to_vec());
        model.uvs.insert(face, uvs);
    }
    let mut mesh = Mesh::from_model(model);
    assert!(mesh.add_part("ridge", None, &[], &[1, 2]).is_ok());
    assert!(mesh.set_part_material("ridge", Some(MaterialRef::Name("coated".to_owned()))).is_ok());
    mesh
}

fn project() -> PathBuf {
    let root = common::unique_temp_dir();
    let write = |path: &str, text: &str| {
        let file = root.join(path);
        assert!(std::fs::create_dir_all(file.parent().unwrap_or(Path::new("."))).is_ok());
        assert!(std::fs::write(file, text).is_ok());
    };
    write("mats/coated.recipe", COATED);
    write("mats/plain.recipe", PLAIN);
    root
}

fn bake_ridge(root: &Path, wear: f64) -> MaterialMaps {
    let mesh = ridge();
    let opts = MaterialOptions { root: root.to_path_buf(), materials_dir: "mats".to_owned(), params: vec![("coated".to_owned(), "wear".to_owned(), ParamValue::Scalar(wear))], finish_layers: false };
    let bake = BakeOptions { size: SIZE, ao_samples: 4, padding: 2, ..BakeOptions::default() };
    bake_material_maps(&mesh, &mesh, &bake, &opts).expect("the bake runs").1
}

/// The distance in metres from texel `(x, y)` to the ridge, or `None` off the faces.
fn ridge_distance(x: usize, y: usize) -> Option<f64> {
    let size = f64::from(u32::try_from(SIZE).unwrap_or(1));
    let u = (f64::from(u32::try_from(x).unwrap_or(0)) + 0.5) / size;
    let v = (f64::from(u32::try_from(y).unwrap_or(0)) + 0.5) / size;
    if !(0.1..=0.9).contains(&v) {
        return None;
    }
    if (0.05..0.45).contains(&u) {
        Some(WIDTH * (0.45 - u) / 0.4)
    } else if (0.55..0.95).contains(&u) {
        Some(WIDTH * (u - 0.55) / 0.4)
    } else {
        None
    }
}

#[test]
fn edge_wear_follows_the_convex_edge_and_leaves_the_flat_face_clean() {
    let root = project();
    let maps = bake_ridge(&root, 0.25);
    let (mut face, mut face_worn, mut edge, mut edge_worn) = (0, 0, 0, 0);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let Some(d) = ridge_distance(x, y) else {
                continue;
            };
            let idx = y * SIZE + x;
            let worn = maps.orm_rgb[idx * 3 + 2] > 127;
            if d > 0.004 {
                face += 1;
                face_worn += usize::from(worn || maps.tint_rgba[idx * 4] < 255);
            } else if d < 0.0006 {
                edge += 1;
                edge_worn += usize::from(worn);
            }
        }
    }
    assert!(face > 10_000 && edge > 300, "{face} {edge}");
    assert_eq!(face_worn, 0, "flat face texels 4 mm and more from the edge stay clean at the default wear");
    // Chip noise breaks the line: some, not all, of the edge is bare.
    let share = f64::from(u32::try_from(edge_worn).unwrap_or(0)) / f64::from(u32::try_from(edge).unwrap_or(1));
    assert!(share > 0.3 && share < 0.98, "edge texels worn: {edge_worn} of {edge}");
    // Wear 1 is heavy edge wear, not a bare part.
    let heavy = bake_ridge(&root, 1.0);
    let bare = (0..SIZE * SIZE).filter(|i| ridge_distance(i % SIZE, i / SIZE).is_some() && heavy.orm_rgb[i * 3 + 2] > 127).count();
    let edge_heavy = (0..SIZE * SIZE).filter(|i| ridge_distance(i % SIZE, i / SIZE).is_some_and(|d| d < 0.0006) && heavy.orm_rgb[i * 3 + 2] > 127).count();
    assert!(edge_heavy * 10 > edge * 9, "wear 1 bares nearly all of the edge: {edge_heavy} of {edge}");
    assert!(bare * 2 < face, "wear 1 leaves most of the part coated: {bare} bare");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn metallic_is_zero_or_one_except_one_antialiased_texel_at_the_wear_line() {
    let root = project();
    for wear in [0.25, 0.6, 1.0] {
        let maps = bake_ridge(&root, wear);
        let metal = |x: usize, y: usize| maps.orm_rgb[(y * SIZE + x) * 3 + 2];
        let (mut partial, mut full, mut thick) = (0, 0, 0);
        for y in 1..SIZE - 1 {
            for x in 1..SIZE - 1 {
                if ridge_distance(x, y).is_none() {
                    continue;
                }
                let m = metal(x, y);
                if m == 0 || m == 255 {
                    full += 1;
                    continue;
                }
                partial += 1;
                // The ramp is one texel thick: a partial texel touches a full one.
                let around = [(0, 1), (2, 1), (1, 0), (1, 2)].map(|(dx, dy)| metal(x + dx - 1, y + dy - 1));
                thick += usize::from(!around.iter().any(|n| *n == 0 || *n == 255));
            }
        }
        assert!(thick * 50 <= partial, "wear {wear}: {thick} of {partial} partial texels touch no full texel");
        assert!(partial * 20 < full, "wear {wear}: {partial} partial texels of {full}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_tint_changes_the_tintable_polymer_visibly() {
    // The test fixture recipe, from the repository.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut mesh = ridge();
    assert!(mesh.set_part_material("ridge", Some(MaterialRef::Name("test_tintable".to_owned()))).is_ok());
    let bake = |tint: [f64; 3]| {
        let params = vec![("test_tintable".to_owned(), "tint".to_owned(), ParamValue::Color(tint)), ("test_tintable".to_owned(), "wear".to_owned(), ParamValue::Scalar(0.0))];
        let opts = MaterialOptions { root: root.clone(), materials_dir: "assets/test/materials".to_owned(), params, finish_layers: false };
        let maps = bake_material_maps(&mesh, &mesh, &BakeOptions { size: 64, ao_samples: 2, padding: 1, ..BakeOptions::default() }, &opts).expect("the bake runs").1;
        let texel = 32 * 64 + 16;
        [0, 1, 2].map(|c| i32::from(maps.albedo_rgb[texel * 3 + c]))
    };
    let olive = bake([0.35, 0.45, 0.25]);
    let tan = bake([0.8, 0.64, 0.42]);
    assert!(olive[1] > olive[0] && olive[1] > olive[2], "an olive tint is green: {olive:?}");
    assert!(tan[0] > tan[1] && tan[1] > tan[2], "a tan tint is warm: {tan:?}");
    assert!((tan[0] - olive[0]).abs() > 40, "the tint moves the sRGB colour by more than 40 codes: {tan:?} {olive:?}");
}

/// Two 10 cm boxes 1 cm apart, `coated` in u below 0.5 and `plain` above.
fn two_boxes() -> Mesh {
    let mut mesh = Mesh::new();
    for (k, (name, shift)) in [("coated", 0.0), ("plain", 0.5)].into_iter().enumerate() {
        let mut one = primitives::cuboid([0.1, 0.1, 0.1]).expect("a box");
        one.project_uvs(&[], Projection::Box, 1.0).expect("box UVs");
        one.pack_uvs(0.01).expect("packed");
        for uvs in one.model.uvs.values_mut() {
            for uv in uvs.values_mut() {
                *uv = [0.02 + uv[0] * 0.46 + shift, 0.02 + uv[1] * 0.96];
            }
        }
        let all: Vec<u64> = one.model.vertices.keys().copied().collect();
        let x = if k == 0 { 0.0 } else { 0.11 };
        assert!(one.translate_vertices(&all, [x, 0.0, 0.0]).is_ok());
        let change = mesh.append(&one);
        assert!(mesh.add_part(name, None, &change.added_vertices, &[]).is_ok());
        assert!(mesh.set_part_material(name, Some(MaterialRef::Name(name.to_owned()))).is_ok());
    }
    mesh
}

#[test]
fn a_texel_takes_its_own_parts_surface_not_the_next_parts() {
    // The default cage offset is 5% of the mesh's diagonal (1.2 cm here), more
    // than the gap. A ray that started at the cage hit the next box: dotted
    // lines of the other material and its normal inside an island.
    let root = project();
    let mesh = two_boxes();
    let opts = MaterialOptions { root: root.clone(), materials_dir: "mats".to_owned(), params: Vec::new(), finish_layers: false };
    let bake = BakeOptions { size: 256, ao_samples: 2, padding: 4, ..BakeOptions::default() };
    let (result, maps) = bake_material_maps(&mesh, &mesh, &bake, &opts).expect("the bake runs");
    let coated = maps.slots.iter().find(|s| s.name == "coated").map_or(u16::MAX, |s| s.index);
    let plain = maps.slots.iter().find(|s| s.name == "plain").map_or(u16::MAX, |s| s.index);
    let (mut wrong, mut covered, mut tilted) = (0, 0, 0);
    for (idx, id) in maps.ids.iter().enumerate() {
        if !result.filled[idx] {
            continue;
        }
        covered += 1;
        let left = idx % 256 < 128;
        if (left && *id != coated) || (!left && *id != plain) {
            wrong += 1;
        }
        // A flat box face bakes the flat normal (128, 128, 255).
        if result.normal_rgb[idx * 3 + 2] < 250 {
            tilted += 1;
        }
    }
    assert!(covered > 20_000, "{covered}");
    assert_eq!(wrong, 0, "texels showing the other box's material");
    assert_eq!(tilted, 0, "texels whose ray found another surface");
    let _ = std::fs::remove_dir_all(&root);
}

/// A 10 cm coated plate (the low and part of the high) and, on the high, a
/// 4 mm block on its middle with material `block`.
fn plate_and_block(block: &str) -> (Mesh, Mesh) {
    let mut model = Model::default();
    let mut uvs = BTreeMap::new();
    for (k, (x, y)) in [(-0.05, -0.05), (0.05, -0.05), (0.05, 0.05), (-0.05, 0.05)].into_iter().enumerate() {
        let id = u64::try_from(k).unwrap_or(0) + 1;
        model.vertices.insert(id, [x, y, 0.0]);
        uvs.insert(id, [x * 10.0 + 0.5, y * 10.0 + 0.5]);
    }
    model.faces.insert(1, vec![1, 2, 3, 4]);
    model.uvs.insert(1, uvs);
    let mut low = Mesh::from_model(model);
    assert!(low.add_part("plate", None, &[], &[1]).is_ok());
    assert!(low.set_part_material("plate", Some(MaterialRef::Name("coated".to_owned()))).is_ok());
    let mut high = low.clone();
    let mut cube = primitives::cuboid([0.004, 0.004, 0.004]).expect("a block");
    let all: Vec<u64> = cube.model.vertices.keys().copied().collect();
    assert!(cube.translate_vertices(&all, [0.0, 0.0, 0.0]).is_ok());
    let change = high.append(&cube);
    assert!(high.add_part("block", None, &change.added_vertices, &[]).is_ok());
    assert!(high.set_part_material("block", Some(MaterialRef::Name(block.to_owned()))).is_ok());
    (low, high)
}

/// Worn texels (metallic) that show the plate's own material.
fn worn_plate_texels(block: &str) -> usize {
    let root = project();
    let (low, high) = plate_and_block(block);
    // Wear 0.5: edge wear only (over 0.5 noise patches join on open faces).
    let opts = MaterialOptions { root: root.clone(), materials_dir: "mats".to_owned(), params: vec![("coated".to_owned(), "wear".to_owned(), ParamValue::Scalar(0.5))], finish_layers: false };
    let bake = BakeOptions { size: SIZE, ao_samples: 2, padding: 2, ..BakeOptions::default() };
    let maps = bake_material_maps(&low, &high, &bake, &opts).expect("the bake runs").1;
    let coated = maps.slots.iter().find(|s| s.name == "coated").map_or(u16::MAX, |s| s.index);
    let _ = std::fs::remove_dir_all(&root);
    maps.ids.iter().enumerate().filter(|(i, id)| **id == coated && maps.orm_rgb[i * 3 + 2] > 128).count()
}

#[test]
fn a_material_with_no_wear_adds_no_edges_to_the_wear_round_it() {
    // A worn block's edges wear a ring into the plate round it; a marking
    // (no wear) leaves the plate clean.
    let ring = worn_plate_texels("coated");
    let clean = worn_plate_texels("plain");
    assert!(ring > 20, "a worn block wears the plate round it: {ring} texels");
    assert_eq!(clean, 0, "a block of a material with no wear adds no wear to the plate");
}

fn rgba(rgb: &[u8]) -> Vec<u8> {
    rgb.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect()
}

/// The share of covered texels whose metallic (ORM blue) differs by more than half.
fn metallic_mismatch(a: &[u8], b: &[u8], covered: &[u8]) -> f64 {
    let (mut n, mut bad) = (0_u32, 0_u32);
    for ((pa, pb), f) in a.chunks(4).zip(b.chunks(3)).zip(covered.chunks(4)) {
        if f[3] == 0 {
            continue;
        }
        n += 1;
        if pa[2].abs_diff(pb[2]) > 127 {
            bad += 1;
        }
    }
    f64::from(bad) / f64::from(n.max(1))
}

#[test]
fn a_runtime_wear_composed_from_the_finish_layers_matches_a_bake_at_that_wear() {
    let root = project();
    let mesh = ridge();
    let opts = MaterialOptions { root: root.clone(), materials_dir: "mats".to_owned(), params: Vec::new(), finish_layers: true };
    let bake = BakeOptions { size: SIZE, ao_samples: 4, padding: 2, ..BakeOptions::default() };
    let maps = bake_material_maps(&mesh, &mesh, &bake, &opts).expect("the bake runs").1;
    let layers = maps.finish.as_ref().expect("finish layers");
    let legend = genos_json::encode(&maps.legend());
    let materials = genos_meshkernel::finish::legend_materials(&legend).expect("the legend reads");
    let (clean_albedo, clean_orm) = (rgba(&layers.albedo_rgb), rgba(&layers.orm_rgb));
    let compose = |wear: f64| genos_meshkernel::finish::compose(&clean_albedo, &clean_orm, &layers.finish_rgba, &materials, wear, 0.0).expect("compose").1;
    let mut worn_shares = Vec::new();
    for wear in [0.25, 0.6, 1.0] {
        let direct = bake_ridge(&root, wear);
        let miss = metallic_mismatch(&compose(wear), &direct.orm_rgb, &layers.finish_rgba);
        assert!(miss < 0.02, "wear {wear}: {miss:.3} of the texels differ from a bake at that wear");
        worn_shares.push(compose(wear).chunks(4).zip(layers.finish_rgba.chunks(4)).filter(|(o, f)| f[3] > 0 && o[2] > 127).count());
    }
    assert!(worn_shares.windows(2).all(|w| w[0] < w[1]), "more wear bares more texels: {worn_shares:?}");
    // Calibration: the check sees a wrong wear.
    let wrong = metallic_mismatch(&compose(0.25), &bake_ridge(&root, 1.0).orm_rgb, &layers.finish_rgba);
    assert!(wrong > 0.02, "a compose at 0.25 against a bake at 1.0 differs ({wrong:.3})");
    // No wear is the clean bake: nothing bare.
    assert_eq!(compose(0.0), clean_orm);
}
