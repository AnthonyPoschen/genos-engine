//! Binary `.gmesh` format round-trip, determinism, size, and error tests.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::binary::{decode_model, encode_model, has_magic, MAGIC};
use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::document::Documents;
use genos_meshkernel::multires::{Level, Stroke};
use genos_meshkernel::surface::Projection;
use genos_meshkernel::{primitives, Key, Limits, Mesh, Track};

fn rich_mesh() -> Mesh {
    let mut mesh = primitives::uv_sphere(1.0, 16, 12).unwrap_or_default();
    let _ = mesh.unwrap_uvs_within(&[], Limits::default());
    let _ = mesh.pack_uvs(0.004);

    let upper: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[1] >= 0.0)
        .map(|(id, _)| *id)
        .collect();
    let lower: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[1] < 0.0)
        .map(|(id, _)| *id)
        .collect();
    let _ = mesh.add_part("upper", None, &upper, &[]);
    let _ = mesh.add_part("lower", Some("upper"), &lower, &[]);
    if let Some(p) = mesh.parts.get_mut("upper") {
        p.color = Some([0.8, 0.3, 0.2]);
    }
    let _ = mesh.set_part_material("upper", Some(genos_meshkernel::MaterialRef::Name("multicam_fabric".to_owned())));
    let _ = mesh.set_part_material("lower", Some(genos_meshkernel::MaterialRef::Recipe(genos_assets::AssetRef::path("assets/materials/rubber.recipe"))));
    // A part texture is its own map set in the viewer: both formats keep it.
    mesh.part_textures.insert("upper".to_owned(), "assets/built/soldier/tex/uniform_albedo.png".to_owned());

    let _ = mesh.add_bone("root", None, [0.0, 0.0, 0.0], Some([0.0, 0.5, 0.0]));
    let _ = mesh.add_bone("head", Some("root"), [0.0, 0.5, 0.0], Some([0.0, 1.0, 0.0]));
    let all: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    let _ = mesh.auto_weights(&all, 2);

    let _ = mesh.set_clip(
        "nod",
        1.0,
        vec![Track {
            bone: "head".to_owned(),
            keys: vec![
                Key {
                    time: 0.0,
                    rotation: [0.0, 0.0, 0.0],
                    offset: [0.0; 3],
                },
                Key {
                    time: 0.5,
                    rotation: [15.0, 0.0, 0.0],
                    offset: [0.0; 3],
                },
                Key {
                    time: 1.0,
                    rotation: [0.0, 0.0, 0.0],
                    offset: [0.0; 3],
                },
            ],
        }],
    );

    mesh.slots.insert(
        "outer".to_owned(),
        genos_meshkernel::layers::Slot::of_parts("outer", 1, &["upper".to_owned()], Some("upper".to_owned())),
    );
    mesh.mask.insert(all[0], 0.75);
    mesh.mark_feature_edges([[all[0], all[1]]]);
    let _ = mesh.multires_add(1);
    let _ = mesh.brush_stroke(&Stroke {
        kind: Brush::Draw,
        path: vec![[-0.2, 0.2, 0.9], [0.2, 0.2, 0.9]],
        radius: 0.25,
        strength: [0.03, 0.0],
        spacing: 0.25,
        jitter: 0.0,
        seed: 42,
        on_surface: true,
        delta: [0.0; 3],
        mirror: None,
        project: None,
        tip: genos_meshkernel::tip::Tip::default(),
        value: None,
    });
    let _ = mesh.multires_level(Level::Low);
    mesh.selection.mode = genos_meshkernel::select::Mode::Vertex;
    mesh.selection.vertices = upper.into_iter().take(4).collect();
    mesh.prune_selection();
    mesh
}

#[test]
fn gmesh_round_trip_preserves_full_document_and_matches_json() {
    let mesh = rich_mesh();
    assert!(!mesh.model.vertices.is_empty());
    assert!(!mesh.model.faces.is_empty());
    assert!(!mesh.model.uvs.is_empty());
    assert_ne!(mesh.model.bones.len(), 0);
    assert!(!mesh.model.weights.is_empty());
    assert!(!mesh.parts.is_empty());
    assert!(!mesh.slots.is_empty());
    assert_ne!(mesh.clips().len(), 0);
    assert!(mesh.multires.is_some());

    let bytes_a = mesh.save_binary();
    let bytes_b = mesh.save_binary();
    assert!(has_magic(&bytes_a));
    assert_eq!(&bytes_a[..MAGIC.len()], &MAGIC);
    assert_eq!(bytes_a, bytes_b, "binary output must be deterministic");

    let decoded = Mesh::load_binary(&bytes_a);
    assert_eq!(decoded.as_ref(), Ok(&mesh));

    // Standalone Model binary round-trip.
    let model_bytes = encode_model(&mesh.model);
    assert!(has_magic(&model_bytes));
    let decoded_model = decode_model(&model_bytes);
    assert_eq!(decoded_model.as_ref(), Ok(&mesh.model));
    let mesh_from_model_file = Mesh::load_binary(&model_bytes);
    assert_eq!(
        mesh_from_model_file.as_ref().map(|m| &m.model),
        Ok(&mesh.model)
    );

    // JSON <-> gmesh equivalence via save_file / load_file.
    let dir = common::unique_temp_dir();
    let gmesh_path = dir.join("hero.gmesh");
    let json_path = dir.join("hero.json");
    assert!(mesh.save_file(&gmesh_path).is_ok());
    assert!(mesh.save_file(&json_path).is_ok());

    // A save gives a file with no key a new one (ADR 0047); the rest matches.
    let unkeyed = |loaded: Result<Mesh, String>| {
        loaded.map(|mut m| {
            assert!(m.links.key.is_some(), "the saved file holds a key");
            m.links.key = None;
            m
        })
    };
    let from_gmesh = unkeyed(Mesh::load_file(&gmesh_path));
    let from_json = unkeyed(Mesh::load_file(&json_path));
    assert_eq!(from_gmesh.as_ref(), Ok(&mesh));
    assert_eq!(from_json.as_ref(), Ok(&mesh));

    // MCP save / load with .gmesh path.
    let mut docs = Documents::new();
    assert!(docs.open("hero", mesh.clone()).is_ok());
    let mcp_path = dir.join("hero.gmesh");
    let save_cmd = parse(&format!(
        r#"{{"command":"save","path":"{}"}}"#,
        mcp_path.display()
    ))
    .unwrap_or(Value::Null);
    assert!(docs.execute("hero", "agent", &save_cmd, None).is_ok());

    let mut fresh = Documents::new();
    assert!(fresh.open("reloaded", Mesh::new()).is_ok());
    let load_cmd = parse(&format!(
        r#"{{"command":"load","path":"{}"}}"#,
        mcp_path.display()
    ))
    .unwrap_or(Value::Null);
    assert!(fresh.execute("reloaded", "agent", &load_cmd, None).is_ok());
    let reloaded = unkeyed(fresh.value("reloaded").cloned().map_err(|e| format!("{e:?}")));
    assert_eq!(reloaded.as_ref(), Ok(&mesh));
}

#[test]
fn gmesh_is_compact_and_fast_on_dense_mesh() {
    let mut dense = primitives::uv_sphere(1.0, 48, 32).unwrap_or_default();
    let _ = dense.subdivide(2, &[]);
    let _ = dense.project_uvs(&[], Projection::Box, 1.0);
    assert!(dense.model.vertices.len() > 20_000);

    let json_text = dense.save_text();
    let t0 = std::time::Instant::now();
    let bin = dense.save_binary();
    let save_ms = t0.elapsed().as_millis();

    let t1 = std::time::Instant::now();
    let back = Mesh::load_binary(&bin);
    let load_ms = t1.elapsed().as_millis();

    assert_eq!(back.as_ref(), Ok(&dense));
    assert!(
        bin.len() * 2 < json_text.len(),
        "expected gmesh ({}) to be much smaller than json ({})",
        bin.len(),
        json_text.len()
    );
    assert!(save_ms < 5_000, "binary save took {save_ms} ms");
    assert!(load_ms < 5_000, "binary load took {load_ms} ms");
}

#[test]
fn gmesh_rejects_corrupt_and_unsupported_inputs() {
    assert!(Mesh::load_binary(b"NOTGMESH").is_err());
    assert!(Mesh::load_binary(b"GMESH001").is_err());

    let mut future = Vec::new();
    future.extend_from_slice(&MAGIC);
    future.extend_from_slice(&99_u32.to_le_bytes());
    future.extend_from_slice(&0_u32.to_le_bytes());
    assert!(Mesh::load_binary(&future).is_err());
}

/// The streamed writer gives the bytes the in-memory encoder gives, and a
/// key given to it is written as if the document held it.
#[test]
fn a_streamed_save_writes_the_encoder_bytes() {
    let mut mesh = rich_mesh();
    let _ = mesh.multires_add(1);
    let mut streamed = Vec::new();
    let written = genos_meshkernel::binary::write_mesh(&mesh, None, &mut streamed);
    assert_eq!(written.ok(), Some(streamed.len()));
    assert!(streamed == genos_meshkernel::binary::encode_mesh(&mesh));
    let Ok(key) = genos_assets::key::Key::mint() else { return };
    let mut keyed = Vec::new();
    assert!(genos_meshkernel::binary::write_mesh(&mesh, Some(&key), &mut keyed).is_ok());
    mesh.links.key = Some(key);
    assert!(keyed == genos_meshkernel::binary::encode_mesh(&mesh));
}
