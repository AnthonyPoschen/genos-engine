//! A `gsrc` directory cooks to the same mesh, texture, and skin payloads as the glTF import.

#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

use std::path::{Path, PathBuf};

use genos_bake::{BakeMode, BakeSettings};
use genos_cook::{
    cook_asset, cook_source, cooked_path, decode, decode_textures, load_cooked, textures_path,
    Outcome, Threads,
};
use genos_load::{decode_skin, import_file, sha256, skin_path};
use genos_source::{from_import, write_dir};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../load/fixtures")
        .join(name)
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("genos-cook-source-{name}-{}", std::process::id()));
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

fn payload(bytes: &[u8]) -> Vec<u8> {
    let mut cooked = decode(bytes).unwrap();
    cooked.asset_id = [0; 32];
    cooked.inputs.clear();
    genos_cook::encode(&cooked)
}

fn texture_payload(bytes: &[u8]) -> Vec<u8> {
    let mut cooked = decode_textures(bytes).unwrap();
    cooked.asset_id = [0; 32];
    cooked.inputs.clear();
    genos_cook::encode_textures(&cooked)
}

#[test]
fn gsrc_cook_matches_gltf_payload() {
    let dir = temp("cube");
    let s = settings(&dir);
    let gltf = fixture("cube.gltf");
    let bytes = std::fs::read(&gltf).unwrap();
    let doc = import_file(&gltf).unwrap();
    let source = dir.join("gsrc");
    write_dir(&source, &from_import(&doc).unwrap()).unwrap();
    let gltf_out = dir.join("gltf");
    let src_out = dir.join("src");
    let gltf_cook = cook_asset(&gltf, &gltf_out, &s, true, Threads::all()).unwrap();
    let src_cook = cook_source(&source, &src_out, &s, Threads::all()).unwrap();
    assert_eq!(gltf_cook.record.0, Outcome::Cooked);
    assert_eq!(src_cook.record.0, Outcome::Cooked);
    let gltf_id = sha256(&bytes);
    let manifest = std::fs::read(source.join("asset.gsrc")).unwrap();
    let src_id = sha256(&manifest);
    assert_ne!(gltf_id, src_id);
    assert_eq!(
        payload(&std::fs::read(cooked_path(&gltf_out, &gltf_id)).unwrap()),
        payload(&std::fs::read(cooked_path(&src_out, &src_id)).unwrap())
    );
    assert_eq!(
        texture_payload(&std::fs::read(textures_path(&gltf_out, &gltf_id)).unwrap()),
        texture_payload(&std::fs::read(textures_path(&src_out, &src_id)).unwrap())
    );
    let again = cook_source(&source, &src_out, &s, Threads::all()).unwrap();
    assert_eq!(again.record.0, Outcome::UpToDate);
    let loaded = load_cooked(&again.record.1).unwrap();
    assert_eq!(loaded.asset_id, src_id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gsrc_skin_matches_gltf_skin() {
    let dir = temp("skin");
    let s = settings(&dir);
    let glb = skinned_glb();
    let gltf_file = dir.join("hand.glb");
    std::fs::write(&gltf_file, &glb).unwrap();
    let doc = import_file(&gltf_file).unwrap();
    assert_eq!(doc.scene.as_ref().unwrap().skins.len(), 1);
    let source = dir.join("gsrc");
    write_dir(&source, &from_import(&doc).unwrap()).unwrap();
    let gltf_out = dir.join("gltf");
    let src_out = dir.join("src");
    cook_asset(&gltf_file, &gltf_out, &s, true, Threads::all()).unwrap();
    cook_source(&source, &src_out, &s, Threads::all()).unwrap();
    let gltf_id = sha256(&glb);
    let src_id = sha256(&std::fs::read(source.join("asset.gsrc")).unwrap());
    let mut gltf_skin =
        decode_skin(&std::fs::read(skin_path(&gltf_out, &gltf_id)).unwrap()).unwrap();
    let mut src_skin = decode_skin(&std::fs::read(skin_path(&src_out, &src_id)).unwrap()).unwrap();
    gltf_skin.asset_id = [0; 32];
    src_skin.asset_id = [0; 32];
    gltf_skin.inputs.clear();
    src_skin.inputs.clear();
    assert_eq!(gltf_skin, src_skin);
    let skin_file = skin_path(&src_out, &src_id);
    std::fs::remove_file(&skin_file).unwrap();
    let rebuilt = cook_source(&source, &src_out, &s, Threads::all()).unwrap();
    assert_eq!(rebuilt.record.0, Outcome::UpToDate);
    assert_eq!(
        rebuilt.skin.as_ref().map(|item| item.0),
        Some(Outcome::Cooked)
    );
    let restored = decode_skin(&std::fs::read(&skin_file).unwrap()).unwrap();
    assert_eq!(restored.skins.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

fn skinned_glb() -> Vec<u8> {
    let mut bin = Vec::new();
    let align = |bin: &mut Vec<u8>| {
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
    };
    let push_f32 = |bin: &mut Vec<u8>, values: &[f32]| {
        align(bin);
        let offset = bin.len();
        for value in values {
            bin.extend(value.to_le_bytes());
        }
        offset
    };
    let positions = push_f32(&mut bin, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let joints = {
        align(&mut bin);
        let offset = bin.len();
        for value in [0u16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] {
            bin.extend(value.to_le_bytes());
        }
        offset
    };
    let weights = push_f32(
        &mut bin,
        &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
    );
    let indices = {
        align(&mut bin);
        let offset = bin.len();
        for value in [0u16, 1, 2] {
            bin.extend(value.to_le_bytes());
        }
        offset
    };
    let inverse = push_f32(
        &mut bin,
        &[
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
    );
    let times = push_f32(&mut bin, &[0.0, 1.0]);
    let values = push_f32(&mut bin, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{len}}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{len}}}],"accessors":[{{"bufferView":0,"byteOffset":{positions},"componentType":5126,"count":3,"type":"VEC3"}},{{"bufferView":0,"byteOffset":{joints},"componentType":5123,"count":3,"type":"VEC4"}},{{"bufferView":0,"byteOffset":{weights},"componentType":5126,"count":3,"type":"VEC4"}},{{"bufferView":0,"byteOffset":{indices},"componentType":5123,"count":3,"type":"SCALAR"}},{{"bufferView":0,"byteOffset":{inverse},"componentType":5126,"count":1,"type":"MAT4"}},{{"bufferView":0,"byteOffset":{times},"componentType":5126,"count":2,"type":"SCALAR"}},{{"bufferView":0,"byteOffset":{values},"componentType":5126,"count":2,"type":"VEC3"}}],"skins":[{{"joints":[0],"inverseBindMatrices":4}}],"nodes":[{{"name":"root"}},{{"mesh":0,"skin":0}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"JOINTS_0":1,"WEIGHTS_0":2}},"indices":3}}]}}],"animations":[{{"channels":[{{"sampler":0,"target":{{"node":0,"path":"translation"}}}}],"samplers":[{{"input":5,"output":6,"interpolation":"LINEAR"}}]}}],"scenes":[{{"nodes":[0,1]}}]}}"#,
        len = bin.len()
    );
    glb(&json, &bin)
}

fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
    let mut json = json.as_bytes().to_vec();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut bin = bin.to_vec();
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let total = u32::try_from(12 + 8 + json.len() + 8 + bin.len()).unwrap();
    let mut out = Vec::new();
    out.extend(0x4654_6C67u32.to_le_bytes());
    out.extend(2u32.to_le_bytes());
    out.extend(total.to_le_bytes());
    out.extend(u32::try_from(json.len()).unwrap().to_le_bytes());
    out.extend(0x4E4F_534Au32.to_le_bytes());
    out.extend(json);
    out.extend(u32::try_from(bin.len()).unwrap().to_le_bytes());
    out.extend(0x004E_4942u32.to_le_bytes());
    out.extend(bin);
    out
}
