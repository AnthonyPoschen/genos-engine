#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use std::path::{Path, PathBuf};

use super::*;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A scratch project: one model with a texture, an unused texture, a mesh
/// workspace, a source asset and a scene that names the model.
fn project(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("genos-assets-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let write = |path: &str, text: &str| {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
        std::fs::write(file, text).expect("write");
    };
    write(
        "assets/models/chair.gltf",
        r#"{"images":[{"uri":"tex/chair_albedo.png"}],"buffers":[{"uri":"chair.bin"}]}"#,
    );
    write("assets/models/chair.bin", "");
    write("assets/models/tex/chair_albedo.png", "");
    write("assets/models/tex/unused.png", "");
    write("assets/models/notes.md", "not an asset");
    write("assets/sounds/door.wav", "RIFF");
    write("assets/meshes/crate/project.json", "{}");
    write("assets/meshes/crate/sessions/1.json", "{}");
    write("assets/source/lamp/asset.gsrc", "x");
    write(
        "debug/scenes/office.scene",
        "name office\nkind gltf\ngltf assets/models/chair.gltf\n# assets/sounds/door.wav\n",
    );
    write("debug/scenes/empty.scene", "name empty\n");
    root
}

#[test]
fn assets_are_listed_by_path_and_kind_and_folders_count_once() {
    let root = project("kinds");
    let lib = Library::scan(&root);
    let of = |kind| {
        lib.list(&Query {
            kind: Some(kind),
            ..Query::default()
        })
        .items
        .into_iter()
        .map(|a| a.path)
        .collect::<Vec<_>>()
    };
    assert_eq!(of(Kind::Model), ["assets/models/chair.gltf"]);
    assert_eq!(
        of(Kind::Texture),
        [
            "assets/models/tex/chair_albedo.png",
            "assets/models/tex/unused.png"
        ]
    );
    assert_eq!(of(Kind::Mesh), ["assets/meshes/crate"]);
    assert_eq!(of(Kind::Source), ["assets/source/lamp"]);
    assert_eq!(
        of(Kind::Scene),
        ["debug/scenes/empty.scene", "debug/scenes/office.scene"]
    );
    assert_eq!(of(Kind::Sound), ["assets/sounds/door.wav"]);
    assert_eq!(
        lib.assets().len(),
        8,
        "the bin, the note and the session file are not assets"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn native_mesh_documents_in_assets_and_genos_debug_are_listed_as_meshes() {
    let root = project("native-mesh");
    let write = |path: &str, text: &str| {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
        std::fs::write(file, text).expect("write");
    };
    write("assets/meshes/mannequin.json", r#"{"format":"genos-mesh-document","version":1}"#);
    write("assets/meshes/mannequin.history.json", r#"{"format":"genos-mesh-document"}"#);
    write("assets/meshes/other.json", r#"{"plain":true}"#);
    write("genos-debug/mannequin/m4.json", r#"{"format":"genos-mesh-document","version":1}"#);
    write("genos-debug/mannequin/render.png", "not-listed-debug-png");
    let lib = Library::scan(&root);
    let meshes: Vec<String> = lib
        .list(&Query {
            kind: Some(Kind::Mesh),
            ..Query::default()
        })
        .items
        .into_iter()
        .map(|a| a.path)
        .collect();
    assert_eq!(
        meshes,
        [
            "assets/meshes/crate",
            "assets/meshes/mannequin.json",
            "genos-debug/mannequin/m4.json",
        ]
    );
    assert!(
        lib.assets().iter().all(|a| a.path != "genos-debug/mannequin/render.png"),
        "scratch debug renders stay out of the texture list"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_scene_reaches_what_its_file_names_and_what_those_models_name() {
    let root = project("used");
    let lib = Library::scan(&root);
    let used = lib.used_in("office").expect("scene");
    let used: Vec<&str> = used.iter().map(String::as_str).collect();
    assert_eq!(
        used,
        [
            "assets/models/chair.gltf",
            "assets/models/tex/chair_albedo.png"
        ],
        "a commented path is not used, the unused texture is not"
    );
    assert!(lib.used_in("empty").expect("scene").is_empty());
    let err = lib.used_in("nowhere").expect_err("no such scene");
    assert!(err.contains("no scene named nowhere"), "{err}");
    let page = lib.list(&Query {
        only: Some(lib.used_in("office").expect("scene")),
        kind: Some(Kind::Texture),
        ..Query::default()
    });
    assert_eq!((page.total, page.items.len()), (1, 1));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn text_offset_and_limit_page_the_list_and_total_counts_before_the_page() {
    let root = project("page");
    let lib = Library::scan(&root);
    let page = lib.list(&Query {
        text: Some("TEX/".into()),
        limit: Some(1),
        ..Query::default()
    });
    assert_eq!((page.total, page.items.len()), (2, 1));
    let rest = lib.list(&Query {
        text: Some("tex/".into()),
        offset: 1,
        ..Query::default()
    });
    assert_eq!(rest.items[0].path, "assets/models/tex/unused.png");
    assert!(Kind::parse("texturee")
        .expect_err("typo")
        .contains("the kinds are model"));
    assert_eq!(
        lib.counts()
            .iter()
            .map(|(k, n)| (k.name(), *n))
            .collect::<Vec<_>>()[0],
        ("model", 1)
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_real_project_lists_its_models_scenes_and_mesh_workspace() {
    let lib = Library::scan(&repo());
    let models = lib.list(&Query {
        kind: Some(Kind::Model),
        text: Some("sponza".into()),
        ..Query::default()
    });
    assert!(
        models
            .items
            .iter()
            .any(|a| a.path == "assets/built/sponza/sponza.gltf"),
        "{models:?}"
    );
    let scenes = lib.list(&Query {
        kind: Some(Kind::Scene),
        ..Query::default()
    });
    assert!(scenes
        .items
        .iter()
        .any(|a| a.path == "debug/scenes/mesh.scene"));
    let meshes = lib.list(&Query {
        kind: Some(Kind::Mesh),
        ..Query::default()
    });
    assert!(
        meshes
            .items
            .iter()
            .any(|a| a.path == "debug/scenes/mesh/sample"),
        "{meshes:?}"
    );
    assert!(lib
        .used_in("sponza")
        .expect("sponza scene")
        .contains("assets/built/sponza/sponza.gltf"));
}

/// A PNG of RGB8 rows: stored deflate blocks, as the engine's own writer does.
fn png(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
        out.extend_from_slice(&u32::try_from(data.len()).expect("len").to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        let mut crc = u32::MAX;
        for byte in &body {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        out.extend_from_slice(&body);
        out.extend_from_slice(&(!crc).to_be_bytes());
    }
    let mut raw = Vec::new();
    for row in rgb.chunks(usize::try_from(width * 3).expect("width")) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let (mut a, mut b) = (1_u32, 0_u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    let mut z = vec![0x78, 0x01, 1];
    let len = u16::try_from(raw.len()).expect("small");
    z.extend_from_slice(&len.to_le_bytes());
    z.extend_from_slice(&(!len).to_le_bytes());
    z.extend_from_slice(&raw);
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, *b"IHDR", &header);
    chunk(&mut out, *b"IDAT", &z);
    chunk(&mut out, *b"IEND", &[]);
    out
}

#[test]
fn a_texture_shrinks_to_a_thumbnail_that_keeps_its_shape_and_other_kinds_refuse() {
    let root = project("thumb");
    // 8 by 4: the left half red, the right half blue.
    let pixels: Vec<u8> = (0..4)
        .flat_map(|_| (0..8).flat_map(|x| if x < 4 { [255, 0, 0] } else { [0, 0, 255] }))
        .collect();
    std::fs::write(
        root.join("assets/models/tex/chair_albedo.png"),
        png(8, 4, &pixels),
    )
    .expect("png");
    let lib = Library::scan(&root);
    let thumb = lib
        .thumbnail("assets/models/tex/chair_albedo.png", 4)
        .expect("thumbnail");
    assert_eq!(
        (thumb.width, thumb.height),
        (4, 2),
        "the 2 to 1 shape is kept"
    );
    assert_eq!(&thumb.rgb[0..3], &[255, 0, 0], "left is red");
    assert_eq!(&thumb.rgb[9..12], &[0, 0, 255], "right is blue");
    let err = lib
        .thumbnail("assets/models/chair.gltf", 4)
        .expect_err("a model");
    assert!(err.contains("needs a png or jpg texture"), "{err}");
    let bad = lib
        .thumbnail("assets/models/tex/unused.png", 4)
        .expect_err("not an image");
    assert!(bad.contains("unused.png"), "{bad}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_git_lfs_pointer_under_the_mesh_folders_is_still_a_mesh() {
    // A clone without LFS bytes (CI) holds pointer text in place of each mesh
    // document; a `.weapon` file's mesh reference must still find a mesh.
    let root = project("lfs-pointer");
    let write = |path: &str, text: &str| {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
        std::fs::write(file, text).expect("write");
    };
    let pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:00\nsize 1\n";
    write("assets/meshes/rifle.json", pointer);
    write("assets/test/meshes/test_rifle.json", pointer);
    write("assets/other/pointer.json", pointer);
    let lib = Library::scan(&root);
    let meshes: Vec<String> = lib
        .list(&Query {
            kind: Some(Kind::Mesh),
            ..Query::default()
        })
        .items
        .iter()
        .map(|a| a.path.clone())
        .collect();
    assert!(meshes.contains(&"assets/meshes/rifle.json".to_owned()), "{meshes:?}");
    assert!(meshes.contains(&"assets/test/meshes/test_rifle.json".to_owned()), "{meshes:?}");
    assert!(!meshes.contains(&"assets/other/pointer.json".to_owned()), "only the LFS mesh folders: {meshes:?}");
    let _ = std::fs::remove_dir_all(root);
}
