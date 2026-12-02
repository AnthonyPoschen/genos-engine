#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

//! A cooked `.gmat` round-trips through `load_covered` after the source file
//! and the object cache are gone. A bad record fails at the file boundary.

use std::path::{Path, PathBuf};

use genos_bake::{BakeMode, BakeSettings};
use genos_cook::{cook_asset, load_cooked, package, package_files, Outcome, PackageFile, Threads};
use genos_load::{
    decode_materials, encode_materials, hex, load_covered, load_covered_or_source, load_gltf_file,
    materials_path, primitive_shades, sha256, write_atomic, Package,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../load/fixtures")
        .join(name)
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("genos-gmat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn settings(dir: &Path) -> BakeSettings {
    BakeSettings {
        mode: BakeMode::OnLoad,
        cache_dir: dir.join("bake"),
        ..BakeSettings::default()
    }
}

fn copy_fixture(dir: &Path, names: &[&str]) -> PathBuf {
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    for name in names {
        std::fs::copy(fixture(name), src.join(name)).unwrap();
    }
    src
}

fn stomp_objects(dir: &Path) {
    let objects = dir.join("objects");
    if !objects.is_dir() {
        return;
    }
    for entry in std::fs::read_dir(&objects).unwrap() {
        std::fs::write(entry.unwrap().path(), b"not-a-gltf").unwrap();
    }
}

fn manifest_for(dir: &Path, cooked: &genos_cook::AssetCook) -> genos_cook::Manifest {
    let record = load_cooked(&cooked.record.1).unwrap();
    let gtex = cooked
        .textures
        .as_ref()
        .map(|(_, path)| sha256(&std::fs::read(path).unwrap()));
    let mat = sha256(&std::fs::read(&cooked.materials.1).unwrap());
    let manifest = package_files(&[PackageFile {
        cooked: &record,
        gtex,
        mat: Some(mat),
        skin: None,
    }]);
    write_atomic(&dir.join("package.manifest"), manifest.text().as_bytes()).unwrap();
    manifest
}

#[test]
fn cook_emits_the_material_record_and_the_manifest_names_it() {
    let dir = temp("emit");
    let source = fixture("cube.gltf");
    let scene = load_gltf_file(&source).unwrap();
    let id = sha256(&std::fs::read(&source).unwrap());
    let first = cook_asset(&source, &dir, &settings(&dir), false, Threads::ONE).unwrap();
    assert_eq!(first.materials.0, Outcome::Cooked);
    assert!(first.textures.is_none());
    assert!(first.skin.is_none());
    let bytes = std::fs::read(&first.materials.1).unwrap();
    let record = decode_materials(&bytes).unwrap();
    assert_eq!(record.asset_id, id);
    assert_eq!(record.materials, scene.materials);
    assert_eq!(record.primitive_shade.len(), 1);
    assert_eq!(
        record.primitive_shade[0].mean,
        scene.materials[0].diffuse_albedo()
    );
    assert_eq!(record.primitive_shade[0].emission, [0.0; 3]);
    assert!(record.materials[0].double_sided);
    assert_eq!(
        record.materials[0].alpha_mode,
        scene.materials[0].alpha_mode
    );

    let other = temp("emit-again");
    let again = cook_asset(&source, &other, &settings(&other), false, Threads::ONE).unwrap();
    assert_eq!(std::fs::read(&again.materials.1).unwrap(), bytes);

    let manifest = manifest_for(&dir, &first);
    let line = &manifest.lines[0];
    assert!(
        line.contains(&format!(" mat={}", hex(&sha256(&bytes)))),
        "{line}"
    );
    assert!(!line.contains("gtex="), "{line}");
    assert!(!line.contains("skin="), "{line}");
    assert_eq!(manifest.verify(&dir).unwrap(), 1);
    assert_eq!(Package::open(&dir).unwrap().verify(&dir).unwrap(), 1);

    let second = cook_asset(&source, &dir, &settings(&dir), false, Threads::ONE).unwrap();
    assert_eq!(second.materials.0, Outcome::UpToDate);
    assert_eq!(std::fs::read(&second.materials.1).unwrap(), bytes);

    let mut coarser = settings(&dir);
    coarser.voxels_per_side = 32.0;
    let settings_only = cook_asset(&source, &dir, &coarser, false, Threads::ONE).unwrap();
    assert_eq!(settings_only.record.0, Outcome::Cooked);
    assert_eq!(settings_only.materials.0, Outcome::UpToDate);
    assert_eq!(std::fs::read(&settings_only.materials.1).unwrap(), bytes);

    std::fs::remove_file(&first.materials.1).unwrap();
    assert!(manifest.verify(&dir).is_err());
    let rewritten = cook_asset(&source, &dir, &settings(&dir), false, Threads::ONE).unwrap();
    assert_eq!(rewritten.materials.0, Outcome::Cooked);
    assert_eq!(std::fs::read(&rewritten.materials.1).unwrap(), bytes);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&other);
}

#[test]
fn covered_package_matches_the_import_with_the_source_removed() {
    let dir = temp("tri");
    let src = copy_fixture(&dir, &["tri.gltf", "tri.bin", "quad.png"]);
    let source = src.join("tri.gltf");
    let oracle = load_gltf_file(&source).unwrap();
    let cooked = cook_asset(&source, &dir, &settings(&dir), true, Threads::ONE).unwrap();
    let id = sha256(&std::fs::read(&source).unwrap());
    let manifest = manifest_for(&dir, &cooked);
    let line = &manifest.lines[0];
    let gtex_at = line.find(" gtex=").unwrap();
    let mat_at = line.find(" mat=").unwrap();
    assert!(gtex_at < mat_at, "{line}");
    stomp_objects(&dir);
    for name in ["tri.gltf", "tri.bin", "quad.png"] {
        std::fs::remove_file(src.join(name)).unwrap();
    }
    let loaded = load_covered(&dir, &id).unwrap();
    assert_eq!(loaded.materials, oracle.materials);
    assert_eq!(loaded.meshes, oracle.meshes);
    assert_eq!(loaded.instances, oracle.instances);
    assert_eq!(loaded.primitive_shade, primitive_shades(&oracle));
    assert_eq!(
        loaded.image_size,
        oracle
            .images
            .iter()
            .map(|image| [image.width, image.height])
            .collect::<Vec<_>>()
    );
    assert_ne!(loaded.cooked, Vec::new());
    for image in &loaded.cooked {
        let index = usize::try_from(image.image).unwrap();
        assert_eq!([image.width, image.height], loaded.image_size[index]);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn token_order_is_gtex_then_mat_then_skin() {
    let dir = temp("order");
    let cooked = cook_asset(
        &fixture("cube.gltf"),
        &dir,
        &settings(&dir),
        false,
        Threads::ONE,
    )
    .unwrap();
    let record = load_cooked(&cooked.record.1).unwrap();
    let hash = [9u8; 32];
    let line = &package_files(&[PackageFile {
        cooked: &record,
        gtex: Some(hash),
        mat: Some(hash),
        skin: Some(hash),
    }])
    .lines[0];
    let gtex_at = line.find(" gtex=").unwrap();
    let mat_at = line.find(" mat=").unwrap();
    let skin_at = line.find(" skin=").unwrap();
    assert!(gtex_at < mat_at && mat_at < skin_at, "{line}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_cooked_image_size_that_differs_is_corrupt() {
    let dir = temp("size");
    let src = copy_fixture(&dir, &["tri.gltf", "tri.bin", "quad.png"]);
    let source = src.join("tri.gltf");
    let cooked = cook_asset(&source, &dir, &settings(&dir), true, Threads::ONE).unwrap();
    let id = sha256(&std::fs::read(&source).unwrap());
    manifest_for(&dir, &cooked);
    let path = materials_path(&dir, &id);
    let old = std::fs::read(&path).unwrap();
    let mut record = decode_materials(&old).unwrap();
    record.image_size[0][0] += 4;
    let bytes = encode_materials(&record).unwrap();
    let manifest_path = dir.join("package.manifest");
    let text = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .replace(&hex(&sha256(&old)), &hex(&sha256(&bytes)));
    write_atomic(&path, &bytes).unwrap();
    write_atomic(&manifest_path, text.as_bytes()).unwrap();
    assert!(Package::open(&dir).unwrap().verify(&dir).is_ok());
    let err = load_covered(&dir, &id).unwrap_err();
    assert!(
        err.to_string()
            .contains("image size differs from the cooked texture"),
        "{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_short_shade_list_is_corrupt_and_verify_still_hashes() {
    let dir = temp("shades");
    let source = fixture("cube.gltf");
    let cooked = cook_asset(&source, &dir, &settings(&dir), false, Threads::ONE).unwrap();
    let id = sha256(&std::fs::read(&source).unwrap());
    manifest_for(&dir, &cooked);
    let path = materials_path(&dir, &id);
    let old = std::fs::read(&path).unwrap();
    let mut record = decode_materials(&old).unwrap();
    record.primitive_shade.clear();
    let bytes = encode_materials(&record).unwrap();
    let manifest_path = dir.join("package.manifest");
    let text = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .replace(&hex(&sha256(&old)), &hex(&sha256(&bytes)));
    write_atomic(&path, &bytes).unwrap();
    write_atomic(&manifest_path, text.as_bytes()).unwrap();
    assert!(Package::open(&dir).unwrap().verify(&dir).is_ok());
    let err = load_covered(&dir, &id).unwrap_err();
    assert!(err.to_string().contains("primitive shade count"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_material_asset_id_that_differs_fails_verify() {
    let dir = temp("id");
    let source = fixture("cube.gltf");
    let cooked = cook_asset(&source, &dir, &settings(&dir), false, Threads::ONE).unwrap();
    let id = sha256(&std::fs::read(&source).unwrap());
    manifest_for(&dir, &cooked);
    let path = materials_path(&dir, &id);
    let old = std::fs::read(&path).unwrap();
    let mut record = decode_materials(&old).unwrap();
    record.asset_id = [4; 32];
    let bytes = encode_materials(&record).unwrap();
    let manifest_path = dir.join("package.manifest");
    let text = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .replace(&hex(&sha256(&old)), &hex(&sha256(&bytes)));
    write_atomic(&path, &bytes).unwrap();
    write_atomic(&manifest_path, text.as_bytes()).unwrap();
    let err = Package::open(&dir).unwrap().verify(&dir).unwrap_err();
    assert!(err.to_string().contains("gmat asset id"), "{err}");
    let err = load_covered(&dir, &id).unwrap_err();
    assert!(err.to_string().contains("gmat asset id"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_duplicate_or_unknown_token_is_a_bad_line() {
    let dir = temp("token");
    let source = fixture("cube.gltf");
    let cooked = cook_asset(&source, &dir, &settings(&dir), false, Threads::ONE).unwrap();
    let manifest = manifest_for(&dir, &cooked);
    let line = manifest.lines[0].clone();
    let mat = line
        .split(' ')
        .find(|part| part.starts_with("mat="))
        .unwrap();
    let mut duplicated = manifest.clone();
    duplicated.lines[0] = format!("{line} {mat}");
    let err = duplicated.verify(&dir).unwrap_err();
    assert!(err.to_string().contains("manifest line"), "{err}");
    let mut unknown = manifest;
    unknown.lines[0] = format!("{line} extra=1");
    let err = unknown.verify(&dir).unwrap_err();
    assert!(err.to_string().contains("manifest line"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_line_without_mat_still_verifies_and_does_not_load_covered() {
    let dir = temp("legacy");
    let source = fixture("cube.gltf");
    let cooked = cook_asset(&source, &dir, &settings(&dir), false, Threads::ONE).unwrap();
    let id = sha256(&std::fs::read(&source).unwrap());
    let record = load_cooked(&cooked.record.1).unwrap();
    let manifest = package(&[(&record, None)]);
    assert!(!manifest.lines[0].contains("mat="));
    write_atomic(&dir.join("package.manifest"), manifest.text().as_bytes()).unwrap();
    assert_eq!(manifest.verify(&dir).unwrap(), 1);
    let err = load_covered(&dir, &id).unwrap_err();
    assert!(err.to_string().contains("no material record"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_material_record_falls_back_to_the_source() {
    let dir = temp("fallback");
    let src = copy_fixture(&dir, &["cube.gltf"]);
    let source = src.join("cube.gltf");
    let oracle = load_gltf_file(&source).unwrap();
    let cooked = cook_asset(&source, &dir, &settings(&dir), false, Threads::ONE).unwrap();
    let id = sha256(&std::fs::read(&source).unwrap());
    manifest_for(&dir, &cooked);
    let mat = materials_path(&dir, &id);
    let mut bytes = std::fs::read(&mat).unwrap();
    let at = bytes.len() / 2;
    bytes[at] ^= 0x01;
    std::fs::write(&mat, &bytes).unwrap();
    let err = Package::open(&dir).unwrap().verify(&dir).unwrap_err();
    assert!(
        err.to_string()
            .contains("material hash differs from the manifest"),
        "{err}"
    );
    stomp_objects(&dir);
    let loaded = load_covered_or_source(&dir, &id, &source);
    assert!(loaded.used_source);
    assert!(
        loaded
            .fallback
            .iter()
            .any(|line| line.contains("material hash differs from the manifest")),
        "{:?}",
        loaded.fallback
    );
    assert_eq!(loaded.asset.materials, oracle.materials);
    assert_eq!(loaded.asset.meshes, oracle.meshes);
    assert_eq!(loaded.asset.instances, oracle.instances);
    assert_eq!(loaded.asset.primitive_shade, primitive_shades(&oracle));
    assert_eq!(loaded.asset.cooked, Vec::new());

    std::fs::remove_file(&source).unwrap();
    let missing = load_covered_or_source(&dir, &id, &source);
    assert!(missing.used_source);
    assert_eq!(missing.asset.meshes, Vec::new());
    assert_eq!(missing.asset.materials, Vec::new());
    assert_eq!(missing.fallback.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}
