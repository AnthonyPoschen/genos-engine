#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

//! GMT1 round-trips the materials a glTF import produced. A bad magic, version,
//! trailer, or image index does not decode.

use std::path::Path;

use genos_load::{
    decode_materials, encode_materials, load_gltf_file, primitive_shades, sha256, AlphaMode,
    CookedMaterials, GltfMesh, GltfScene, Image, PbrMaterial, Primitive, PrimitiveShade, Sampler,
    TextureSlot, MATERIAL_VERSION,
};

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name)
}

fn resign(body: &[u8]) -> Vec<u8> {
    let mut bytes = body.to_vec();
    bytes.extend_from_slice(&sha256(body));
    bytes
}

#[test]
fn material_record_matches_the_gltf_materials() {
    let scene = load_gltf_file(fixture("materials.gltf")).unwrap();
    let record = CookedMaterials {
        asset_id: [7; 32],
        image_size: scene
            .images
            .iter()
            .map(|image| [image.width, image.height])
            .collect(),
        materials: scene.materials.clone(),
        primitive_shade: vec![
            PrimitiveShade {
                mean: [0.1, 0.2, 0.3],
                emission: [0.4, 0.5, 0.6],
            },
            PrimitiveShade {
                mean: [0.0, 1.0, 0.0],
                emission: [2.0, 0.0, 0.0],
            },
        ],
    };
    let loaded = decode_materials(&encode_materials(&record).unwrap()).unwrap();
    assert_eq!(loaded, record);
    assert!(loaded
        .image_size
        .iter()
        .all(|size| size[0] > 0 && size[1] > 0));
    assert!(loaded
        .materials
        .iter()
        .any(|material| matches!(material.alpha_mode, AlphaMode::Mask(_))));
    assert!(loaded
        .materials
        .iter()
        .any(|material| material.alpha_mode == AlphaMode::Blend));
    assert!(loaded
        .materials
        .iter()
        .any(|material| material.double_sided));
}

#[test]
fn a_damaged_material_record_does_not_decode() {
    let record = CookedMaterials {
        asset_id: [3; 32],
        image_size: vec![[4, 4]],
        materials: vec![PbrMaterial {
            name: Some("gold".to_string()),
            ..PbrMaterial::default()
        }],
        primitive_shade: Vec::new(),
    };
    let bytes = encode_materials(&record).unwrap();

    let mut magic = bytes.clone();
    magic[0] ^= 0xff;
    let magic = resign(&magic[..magic.len() - 32]);
    let err = decode_materials(&magic).unwrap_err();
    assert!(err.to_string().contains("gmat magic"), "{err}");

    let mut version = bytes.clone();
    version[4..8].copy_from_slice(&2u32.to_le_bytes());
    let version = resign(&version[..version.len() - 32]);
    let err = decode_materials(&version).unwrap_err();
    assert!(err.to_string().contains("gmat version"), "{err}");
    assert_ne!(MATERIAL_VERSION, 2);

    let mut trailer = bytes.clone();
    let last = trailer.len() - 1;
    trailer[last] ^= 0xff;
    let err = decode_materials(&trailer).unwrap_err();
    assert!(err.to_string().contains("content hash mismatch"), "{err}");

    let err = decode_materials(&bytes[..16]).unwrap_err();
    assert!(err.to_string().contains("short"), "{err}");

    let split = bytes.len() - 32;
    let mut body = bytes[..split].to_vec();
    body.extend_from_slice(&0u32.to_le_bytes());
    let err = decode_materials(&resign(&body)).unwrap_err();
    assert!(err.to_string().contains("gmat trailing"), "{err}");

    let mut utf8 = bytes.clone();
    let name = utf8.iter().position(|byte| *byte == b'g').unwrap();
    utf8[name] = 0xff;
    let err = decode_materials(&resign(&utf8[..utf8.len() - 32])).unwrap_err();
    assert!(err.to_string().contains("utf8"), "{err}");
}

#[test]
fn a_texture_slot_past_the_image_list_does_not_decode() {
    let record = CookedMaterials {
        asset_id: [1; 32],
        image_size: vec![[1, 1]],
        materials: vec![PbrMaterial {
            base_color_texture: Some(TextureSlot {
                image: 3,
                texcoord: 0,
                sampler: Sampler::default(),
                scale: 1.0,
            }),
            ..PbrMaterial::default()
        }],
        primitive_shade: Vec::new(),
    };
    let err = decode_materials(&encode_materials(&record).unwrap()).unwrap_err();
    assert!(err.to_string().contains("image index"), "{err}");
}

#[test]
fn primitive_shades_follow_mesh_order_and_metal() {
    let scene = GltfScene {
        materials: vec![
            PbrMaterial {
                base_color: [0.2, 0.4, 0.6, 1.0],
                metallic: 0.0,
                ..PbrMaterial::default()
            },
            PbrMaterial {
                base_color: [0.0, 1.0, 0.0, 1.0],
                metallic: 0.5,
                emissive: [0.25, 0.0, 0.0],
                emissive_strength: 2.0,
                ..PbrMaterial::default()
            },
        ],
        meshes: vec![
            GltfMesh {
                primitives: vec![prim(0), prim(1), prim(9)],
                ..GltfMesh::default()
            },
            GltfMesh {
                primitives: vec![prim(0)],
                ..GltfMesh::default()
            },
        ],
        ..GltfScene::default()
    };
    let shades = primitive_shades(&scene);
    assert_eq!(shades.len(), 4);
    assert_eq!(shades[0].mean, scene.materials[0].diffuse_albedo());
    assert_eq!(shades[0].emission, [0.0; 3]);
    assert_eq!(shades[1].mean, [0.0, 0.5, 0.0]);
    assert_eq!(shades[1].emission, [0.5, 0.0, 0.0]);
    assert_eq!(
        shades[2],
        PrimitiveShade {
            mean: [1.0; 3],
            emission: [0.0; 3],
        }
    );
    assert_eq!(shades[3], shades[0]);
}

#[test]
fn a_one_texel_image_is_the_sampled_mean() {
    let image = Image {
        width: 1,
        height: 1,
        pixels: vec![255, 0, 0, 255],
    };
    let material = PbrMaterial {
        base_color: [1.0; 4],
        metallic: 0.0,
        base_color_texture: Some(TextureSlot {
            image: 0,
            texcoord: 0,
            sampler: Sampler::default(),
            scale: 1.0,
        }),
        ..PbrMaterial::default()
    };
    let triangle = Primitive {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        indices: vec![0, 1, 2],
        texcoords: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        material: Some(0),
        ..Primitive::default()
    };
    let scene = GltfScene {
        images: vec![image],
        materials: vec![material],
        meshes: vec![GltfMesh {
            primitives: vec![triangle],
            ..GltfMesh::default()
        }],
        ..GltfScene::default()
    };
    let sampled = primitive_shades(&scene);
    assert_eq!(sampled[0].mean, [1.0, 0.0, 0.0]);
    assert_eq!(sampled[0].emission, [0.0; 3]);

    let mut flat = scene.clone();
    flat.meshes[0].primitives[0].texcoords.clear();
    assert_eq!(primitive_shades(&flat)[0].mean, [1.0, 0.0, 0.0]);

    let mut metal = scene;
    metal.materials[0].metallic = 1.0;
    assert_eq!(primitive_shades(&metal)[0].mean, [0.0; 3]);
}

fn prim(material: usize) -> Primitive {
    Primitive {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        indices: vec![0, 1, 2],
        material: Some(material),
        ..Primitive::default()
    }
}
