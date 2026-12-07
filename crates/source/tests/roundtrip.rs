//! Round trip: glTF or OBJ into the source directory, then back to the cook input.

#![expect(clippy::expect_used, reason = "a failed test assertion is the failure")]

use std::path::{Path, PathBuf};
use std::process::Command;

use genos_load::{
    import_file, load_material, load_mesh, AlphaMode, Channel, ChannelPath, Clip, GltfMesh,
    GltfScene, Image, Interpolation, Joint, MemorySource, Mesh, MeshInstance, PbrMaterial,
    Primitive, Skin, TextureSlot, Triangle, IDENTITY_BIND,
};
use genos_source::{
    apply_edit, encode_files, from_import, from_scene, from_triangles, read_dir, to_import,
    to_scene, write_dir, Edit, MapSlot, SourceAsset, TEXT_VERTEX_MAX,
};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("genos-source-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch");
    dir
}

fn files_of(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort_by(|left, right| left.0.cmp(&right.0));
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    let entries = std::fs::read_dir(dir).expect("read");
    for entry in entries {
        let entry = entry.expect("entry");
        let path = entry.path();
        if path.is_dir() {
            walk(root, &path, out);
        } else {
            let rel = path
                .strip_prefix(root)
                .expect("prefix")
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, std::fs::read(&path).expect("bytes")));
        }
    }
}

fn stable(asset: &SourceAsset, dir: &Path) {
    let first = encode_files(asset).expect("encode");
    let second = encode_files(asset).expect("encode again");
    assert_eq!(first, second);
    write_dir(dir, asset).expect("write");
    let loaded = read_dir(dir).expect("read");
    let third = encode_files(&loaded).expect("reencode");
    assert_eq!(first, third);
    write_dir(dir, &loaded).expect("rewrite");
    assert_eq!(files_of(dir), {
        let mut listed = first;
        listed.sort_by(|left, right| left.0.cmp(&right.0));
        listed
    });
}

fn ext_is(path: &str, ext: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|have| have.eq_ignore_ascii_case(ext))
}

fn assert_scene(left: &GltfScene, right: &GltfScene) {
    assert_eq!(left.meshes, right.meshes);
    assert_eq!(left.materials, right.materials);
    assert_eq!(left.images, right.images);
    assert_eq!(left.instances, right.instances);
    assert_eq!(left.skins, right.skins);
    assert_eq!(left.clips, right.clips);
    assert_eq!(left.skin_notes, right.skin_notes);
}

#[test]
fn cube_gltf_round_trips_to_the_cook_input() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../load/fixtures/cube.gltf");
    let doc = import_file(&path).expect("cube");
    let asset = from_import(&doc).expect("source");
    let dir = scratch("cube");
    stable(&asset, &dir);
    let scene = doc.scene.expect("scene");
    assert_scene(&to_scene(&asset).expect("scene"), &scene);
    let cook = to_import(&asset).expect("import");
    assert_eq!(cook.asset_id.len(), 32);
    assert!(cook.source.starts_with(b"gsrc 1\n"));
    assert_eq!(cook.scene.expect("cooked scene").meshes, scene.meshes);
    assert_eq!(cook.notes, doc.notes);
    assert_eq!(cook.kept, doc.kept);
    assert!(cook.externals.iter().any(|(path, _)| ext_is(path, "mesh")));
    let summary = Command::new(env!("CARGO_BIN_EXE_genos-source"))
        .args(["check", dir.to_str().expect("utf8")])
        .output()
        .expect("check");
    assert!(
        summary.status.success(),
        "{}",
        String::from_utf8_lossy(&summary.stderr)
    );
    let text = String::from_utf8(summary.stdout).expect("utf8");
    assert!(text.contains("name=cube"), "{text}");
    assert!(text.contains("meshes=1"), "{text}");
    let again = Command::new(env!("CARGO_BIN_EXE_genos-source"))
        .args(["rewrite", dir.to_str().expect("utf8")])
        .output()
        .expect("rewrite");
    assert!(
        again.status.success(),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
    let after = files_of(&dir);
    let _ = Command::new(env!("CARGO_BIN_EXE_genos-source"))
        .args(["rewrite", dir.to_str().expect("utf8")])
        .output()
        .expect("rewrite");
    assert_eq!(files_of(&dir), after);
}

#[test]
fn obj_triangles_become_one_material_per_usemtl() {
    let obj = b"\
v 0 0 0
v 1 0 0
v 0 1 0
v 0 0 1
usemtl red
f 1 2 3
usemtl blue
f 1 3 4
";
    let mesh = load_mesh(&MemorySource::new(obj)).expect("obj");
    let flat = load_material(&MemorySource::new(
        b"color 0.2 0.3 0.4\ntexture paint.png\n",
    ))
    .expect("mat");
    let asset = from_triangles(&mesh, Some(&flat)).expect("source");
    assert_eq!(asset.materials.len(), 2);
    assert_eq!(asset.materials[0].albedo, [0.2, 0.3, 0.4, 1.0]);
    assert_eq!(asset.materials[0].metallic, 0.0);
    assert_eq!(asset.materials[0].roughness, 1.0);
    assert_eq!(asset.materials[0].name.as_deref(), Some("red"));
    assert_eq!(asset.materials[1].name.as_deref(), Some("blue"));
    assert!(asset
        .materials
        .iter()
        .all(|material| material.slots.is_empty()));
    assert_eq!(asset.notes.len(), 1);
    assert_eq!(asset.notes[0].feature, "paint.png");
    let scene = to_scene(&asset).expect("scene");
    assert_eq!(scene.meshes[0].primitives.len(), 2);
    assert_eq!(scene.meshes[0].primitives[0].positions.len(), 3);
    let bare = from_triangles(
        &Mesh {
            triangles: vec![Triangle {
                positions: [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                texcoords: None,
                normals: None,
                material: None,
            }],
        },
        None,
    )
    .expect("bare");
    assert_eq!(bare.materials[0].albedo, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(bare.materials[0].metallic, 0.0);
}

fn rgba(pixels: [u8; 16]) -> Image {
    Image {
        width: 2,
        height: 2,
        pixels: pixels.to_vec(),
    }
}

fn slot(image: usize, scale: f32) -> TextureSlot {
    TextureSlot {
        image,
        texcoord: 0,
        sampler: genos_load::Sampler::default(),
        scale,
    }
}

fn packed_material() -> PbrMaterial {
    PbrMaterial {
        name: Some("packed".to_owned()),
        base_color: [0.5, 0.5, 0.5, 1.0],
        metallic: 0.0,
        roughness: 0.4,
        emissive: [0.1, 0.0, 0.0],
        emissive_strength: 2.0,
        alpha_mode: AlphaMode::Blend,
        double_sided: false,
        base_color_texture: Some(slot(0, 1.0)),
        normal_texture: Some(slot(1, 1.5)),
        metallic_roughness_texture: Some(slot(2, 1.0)),
        occlusion_texture: Some(slot(2, 1.0)),
        emissive_texture: Some(slot(3, 1.0)),
    }
}

fn split_material() -> PbrMaterial {
    PbrMaterial {
        name: Some("split".to_owned()),
        metallic_roughness_texture: Some(slot(4, 1.0)),
        occlusion_texture: Some(slot(4, 0.8)),
        ..PbrMaterial::default()
    }
}

fn leg_joint(name: &str, parent: i32, y: f32, node: usize) -> Joint {
    Joint {
        name: name.to_owned(),
        parent,
        inverse_bind: IDENTITY_BIND,
        translation: [0.0, y, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
        ancestor: IDENTITY_BIND,
        node,
    }
}

fn skinned_scene() -> GltfScene {
    GltfScene {
        images: vec![
            rgba([
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
            ]),
            rgba([128; 16]),
            rgba([
                10, 20, 30, 255, 10, 20, 30, 255, 10, 20, 30, 255, 10, 20, 30, 255,
            ]),
            rgba([1, 2, 3, 255, 1, 2, 3, 255, 1, 2, 3, 255, 1, 2, 3, 255]),
            rgba([4, 5, 6, 255, 4, 5, 6, 255, 4, 5, 6, 255, 4, 5, 6, 255]),
        ],
        materials: vec![packed_material(), split_material()],
        meshes: vec![GltfMesh {
            name: Some("knee".to_owned()),
            primitives: vec![Primitive {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0]; 3],
                texcoords: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                texcoord_sets: vec![
                    vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                    Vec::new(),
                    vec![[0.2, 0.2], [0.3, 0.3], [0.4, 0.4]],
                ],
                indices: vec![0, 1, 2],
                material: Some(0),
                joints: vec![[0, 1, 0, 0]; 3],
                weights: vec![[0.25, 0.75, 0.0, 0.0]; 3],
                ..Primitive::default()
            }],
        }],
        skins: vec![Skin {
            name: Some("leg".to_owned()),
            joints: vec![leg_joint("hip", -1, 1.0, 4), leg_joint("knee", 0, -1.0, 5)],
            notes: vec!["missing inverse bind on extra".to_owned()],
        }],
        clips: vec![Clip {
            name: "walk".to_owned(),
            duration: 1.0,
            skin: 0,
            animation: 3,
            channels: vec![
                Channel {
                    joint: 1,
                    path: ChannelPath::Translation,
                    interpolation: Interpolation::Linear,
                    times: vec![0.0, 1.0],
                    values: vec![0.0, 0.0, 0.0, 0.0, 0.5, 0.0],
                },
                Channel {
                    joint: 1,
                    path: ChannelPath::Rotation,
                    interpolation: Interpolation::Step,
                    times: vec![0.0],
                    values: vec![0.0, 0.0, 0.0, 1.0],
                },
            ],
        }],
        instances: vec![MeshInstance {
            mesh: 0,
            node_name: Some("knee".to_owned()),
            transform: IDENTITY_BIND,
            skin: Some(0),
        }],
        skin_notes: vec!["dropped cubic".to_owned()],
        ..GltfScene::default()
    }
}

#[test]
fn rig_clips_and_pbr_slots_round_trip() {
    let scene = skinned_scene();
    let asset = from_scene(&scene).expect("source");
    assert!(asset.materials[0]
        .slots
        .iter()
        .any(|slot| slot.slot == MapSlot::Orm));
    assert!(asset.materials[1]
        .slots
        .iter()
        .any(|slot| slot.slot == MapSlot::Occlusion && slot.scale.to_bits() == 0.8f32.to_bits()));
    let dir = scratch("rig");
    stable(&asset, &dir);
    assert!(dir.join("weights/m0.gwgt").is_file());
    assert!(dir.join("clips/c0.clip").is_file());
    assert!(dir.join("materials/mat0.pbr").is_file());
    let back = to_scene(&asset).expect("back");
    assert_scene(&back, &scene);
    let cook = to_import(&asset).expect("cook");
    assert!(cook.externals.iter().any(|(path, _)| ext_is(path, "rgba")));
    assert!(cook.externals.iter().any(|(path, _)| ext_is(path, "clip")));
}

#[test]
fn a_directory_written_with_the_older_g_extensions_still_reads() {
    let asset = from_scene(&skinned_scene()).expect("source");
    let dir = scratch("old-extensions");
    stable(&asset, &dir);
    let written = read_dir(&dir).expect("read with the current names");
    let mut manifest = std::fs::read_to_string(dir.join("asset.gsrc")).expect("manifest");
    for (new, old) in [("clips/c0.clip", "clips/c0.gclip"), ("materials/mat0.pbr", "materials/mat0.gpbr"), ("rigs/r0.rig", "rigs/r0.grig"), ("meshes/m0.mesh", "meshes/m0.gmesh")] {
        std::fs::rename(dir.join(new), dir.join(old)).expect("rename");
        manifest = manifest.replace(new, old);
    }
    std::fs::write(dir.join("asset.gsrc"), manifest).expect("manifest");
    let back = read_dir(&dir).expect("the manifest names the files; their extensions are not checked");
    assert_eq!(back, written);
}

#[test]
fn a_large_primitive_is_a_hashed_buffer() {
    let count = TEXT_VERTEX_MAX + 1;
    let mut positions = Vec::new();
    let mut joints = Vec::new();
    let mut weights = Vec::new();
    for _ in 0..count {
        positions.push([0.0, 0.0, 0.0]);
        joints.push([0, 0, 0, 0]);
        weights.push([1.0, 0.0, 0.0, 0.0]);
    }
    let scene = GltfScene {
        meshes: vec![GltfMesh {
            name: Some("cloud".to_owned()),
            primitives: vec![Primitive {
                positions,
                indices: vec![0, 1, 2],
                material: None,
                joints,
                weights,
                ..Primitive::default()
            }],
        }],
        instances: vec![MeshInstance {
            mesh: 0,
            node_name: None,
            transform: IDENTITY_BIND,
            skin: None,
        }],
        ..GltfScene::default()
    };
    let asset = from_scene(&scene).expect("source");
    let dir = scratch("cloud");
    stable(&asset, &dir);
    assert!(dir.join("buffers/m0_p0.bin").is_file());
    assert!(!dir.join("weights/m0.gwgt").exists());
    let manifest = std::fs::read_to_string(dir.join("asset.gsrc")).expect("manifest");
    assert!(manifest
        .lines()
        .any(|line| line.starts_with("buffer buffers/m0_p0.bin ")));
    assert_scene(&to_scene(&asset).expect("back"), &scene);
    let mut bytes = std::fs::read(dir.join("buffers/m0_p0.bin")).expect("gbuf");
    let last = bytes.last_mut().expect("byte");
    *last ^= 0x01;
    std::fs::write(dir.join("buffers/m0_p0.bin"), &bytes).expect("flip");
    let err = read_dir(&dir).expect_err("hash");
    assert!(err.to_string().contains("hash"), "{err}");
}

#[test]
fn set_position_changes_one_vertex() {
    let scene = GltfScene {
        meshes: vec![GltfMesh {
            name: Some("tri".to_owned()),
            primitives: vec![Primitive {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                indices: vec![0, 1, 2],
                ..Primitive::default()
            }],
        }],
        instances: vec![MeshInstance {
            mesh: 0,
            node_name: None,
            transform: IDENTITY_BIND,
            skin: None,
        }],
        ..GltfScene::default()
    };
    let mut asset = from_scene(&scene).expect("source");
    let edit = Edit::SetPosition {
        mesh: "m0".to_owned(),
        primitive: "p0".to_owned(),
        vertex: 1,
        position: [2.0, 3.0, 4.0],
    };
    assert_eq!(edit.command(), "asset_set_position");
    apply_edit(&mut asset, &edit).expect("edit");
    let back = to_scene(&asset).expect("scene");
    assert_eq!(back.meshes[0].primitives[0].positions[1], [2.0, 3.0, 4.0]);
    assert_eq!(back.meshes[0].primitives[0].positions[0], [0.0, 0.0, 0.0]);
    let dir = scratch("edit");
    stable(&asset, &dir);
}

#[test]
fn every_material_names_the_four_pbr_slots() {
    let scene = GltfScene {
        materials: vec![PbrMaterial::default()],
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                indices: vec![0, 1, 2],
                material: Some(0),
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        }],
        instances: vec![MeshInstance {
            mesh: 0,
            node_name: None,
            transform: IDENTITY_BIND,
            skin: None,
        }],
        ..GltfScene::default()
    };
    let asset = from_scene(&scene).expect("source");
    let dir = scratch("factors");
    write_dir(&dir, &asset).expect("write");
    let text = std::fs::read_to_string(dir.join("materials/mat0.pbr")).expect("gpbr");
    for line in [
        "slot albedo factor",
        "slot normal factor",
        "slot orm factor",
        "slot emissive factor",
    ] {
        assert!(text.lines().any(|row| row == line), "{text}");
    }
    let back = to_scene(&read_dir(&dir).expect("read")).expect("scene");
    assert!(back.materials[0].base_color_texture.is_none());
    assert_eq!(back.images.len(), 0);
}
