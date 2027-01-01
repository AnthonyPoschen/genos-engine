//! End-to-end tests for `genos-mesh-build` CLI and MCP `build_game_mesh`.

mod common;

use std::process::Command;

use genos_json::{parse, Value};
use genos_meshcheck::topology;
use genos_meshkernel::build_asset::{build_game_mesh, BuildMode, BuildRequest};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

#[test]
fn genos_mesh_build_help_documents_every_argument() {
    let bin = env!("CARGO_BIN_EXE_genos-mesh-build");
    let output = Command::new(bin).arg("--help").output();
    let Ok(output) = output else {
        assert_eq!("run genos-mesh-build --help", "ok");
        return;
    };
    assert!(output.status.success(), "expected --help to exit 0");
    let stdout = String::from_utf8_lossy(&output.stdout);
    for flag in [
        "--source",
        "--out",
        "--mode",
        "GENOS_MESH_MODE",
        "--size",
        "--cage",
        "--ao-samples",
        "--ao-radius",
        "--cage-offset",
        "--max-distance",
        "--padding",
        "--target-faces",
        "--format",
        "--miss-map",
        "--help",
    ] {
        assert!(stdout.contains(flag), "--help missing {flag}");
    }
}

#[test]
fn genos_mesh_build_cli_and_mcp_end_to_end() {
    let root = common::unique_temp_dir();
    let source_dir = root.join("hero");
    let out_cli = root.join("built_cli");
    let out_mcp = root.join("built_mcp");

    let mut high = primitives::uv_sphere(1.0, 24, 16).unwrap_or_default();
    assert!(high.subdivide(1, &[]).is_ok());
    for pos in high.model.vertices.values_mut() {
        if pos[0] > 0.7 {
            pos[0] += 0.04;
        }
    }
    let cage = primitives::uv_sphere(1.0, 16, 12).unwrap_or_default();

    assert!(high.save_file(&source_dir.join("master.gmesh")).is_ok());
    assert!(cage.save_file(&source_dir.join("cage.gmesh")).is_ok());

    let bin = env!("CARGO_BIN_EXE_genos-mesh-build");
    let status = Command::new(bin)
        .args([
            "--source",
            &source_dir.display().to_string(),
            "--out",
            &out_cli.display().to_string(),
            "--mode",
            "cage",
            "--size",
            "64",
            "--ao-samples",
            "8",
            "--format",
            "gmesh",
            "--miss-map",
        ])
        .output();
    let Ok(output) = status else {
        assert_eq!("run genos-mesh-build", "ok");
        return;
    };
    assert!(
        output.status.success(),
        "genos-mesh-build failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let built_mesh = Mesh::load_file(&out_cli.join("hero.gmesh"));
    assert!(built_mesh.is_ok(), "built hero.gmesh should load");
    if let Ok(m) = built_mesh {
        assert_eq!(m.model.faces.len(), cage.model.faces.len());
        assert_eq!(m.model.uvs.len(), m.model.faces.len());
    }

    for suffix in ["normal", "ao", "curvature", "miss"] {
        let png_path = out_cli.join(format!("hero_{suffix}.png"));
        let bytes = std::fs::read(&png_path).unwrap_or_default();
        let img = genos_load::decode_image(&bytes);
        assert!(img.is_ok(), "{} should decode as PNG", png_path.display());
        if let Ok(decoded) = img {
            assert_eq!((decoded.width, decoded.height), (64, 64));
        }
    }

    let report_text =
        std::fs::read_to_string(out_cli.join("build_report.json")).unwrap_or_default();
    let report = parse(&report_text).unwrap_or(Value::Null);
    assert_eq!(report.get("name").and_then(Value::as_str), Some("hero"));
    assert_eq!(report.get("mode").and_then(Value::as_str), Some("cage"));
    assert_eq!(report.get("format").and_then(Value::as_str), Some("gmesh"));
    assert_eq!(
        report
            .get("bake")
            .and_then(|b| b.get("ray_misses"))
            .and_then(Value::as_u64),
        Some(0)
    );

    // MCP command `build_game_mesh` with JSON output and `load_result: true`.
    let mut docs = Documents::new();
    assert!(docs.open("work", Mesh::new()).is_ok());
    let mcp_cmd = parse(&format!(
        r#"{{"command":"build_game_mesh","source_dir":"{}","out_dir":"{}","mode":"cage","size":64,"ao_samples":8,"format":"json","load_result":true}}"#,
        source_dir.display(),
        out_mcp.display()
    ))
    .unwrap_or(Value::Null);
    let reply = docs.execute("work", "agent", &mcp_cmd, None);
    assert!(reply.is_ok(), "MCP build_game_mesh failed: {reply:?}");
    assert!(out_mcp.join("hero.json").is_file());
    assert!(out_mcp.join("build_report.json").is_file());
    assert_eq!(
        docs.value("work").map(|m| m.model.faces.len()),
        Ok(cage.model.faces.len())
    );
}

#[test]
fn build_game_mesh_works_without_explicit_cage_using_multires_or_auto_uv() {
    let root = common::unique_temp_dir();
    let source_dir = root.join("sculpt_only");
    let out_dir = root.join("built");

    let mut master = primitives::uv_sphere(1.0, 16, 12).unwrap_or_default();
    assert!(master.multires_add(1).is_ok());
    assert!(master.save_file(&source_dir.join("master.gmesh")).is_ok());

    let bin = env!("CARGO_BIN_EXE_genos-mesh-build");
    let output = Command::new(bin)
        .args([
            "--source",
            &source_dir.display().to_string(),
            "--out",
            &out_dir.display().to_string(),
            "--mode",
            "cage",
            "--size",
            "64",
            "--ao-samples",
            "8",
        ])
        .output();
    let Ok(output) = output else {
        assert_eq!("run genos-mesh-build without cage", "ok");
        return;
    };
    assert!(
        output.status.success(),
        "genos-mesh-build failed without cage: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report_text =
        std::fs::read_to_string(out_dir.join("build_report.json")).unwrap_or_default();
    let report = parse(&report_text).unwrap_or(Value::Null);
    assert_eq!(
        report.get("cage_source").and_then(Value::as_str),
        Some("multires")
    );
    assert!(
        matches!(report.get("regions"), Some(Value::Object(_))),
        "the report lists the draw-order regions (none on a mesh without slots)"
    );
    assert_eq!(
        report
            .get("bake")
            .and_then(|b| b.get("ray_misses"))
            .and_then(Value::as_u64),
        Some(0)
    );
}

#[test]
fn genos_mesh_build_virtual_mode_is_default_and_emits_proxies() {
    let root = common::unique_temp_dir();
    let source_dir = root.join("hero_virtual");
    let out_dir = root.join("built_virtual");

    let mut high = primitives::uv_sphere(1.0, 24, 16).unwrap_or_default();
    assert!(high.subdivide(1, &[]).is_ok());
    let high_topo = topology::check(&high.model);
    let cage = primitives::uv_sphere(1.0, 12, 8).unwrap_or_default();

    assert!(high.save_file(&source_dir.join("master.gmesh")).is_ok());
    // Even with a cage file present, default virtual mode keeps the master geometry.
    assert!(cage.save_file(&source_dir.join("cage.gmesh")).is_ok());

    let bin = env!("CARGO_BIN_EXE_genos-mesh-build");
    let output = Command::new(bin)
        .args([
            "--source",
            &source_dir.display().to_string(),
            "--out",
            &out_dir.display().to_string(),
            "--size",
            "64",
            "--ao-samples",
            "4",
            "--format",
            "gmesh",
        ])
        .output();
    let Ok(output) = output else {
        assert_eq!("run genos-mesh-build virtual mode", "ok");
        return;
    };
    assert!(
        output.status.success(),
        "genos-mesh-build virtual mode failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let built_mesh = Mesh::load_file(&out_dir.join("hero_virtual.gmesh"));
    assert!(built_mesh.is_ok(), "built virtual mesh should load");
    if let Ok(m) = built_mesh {
        let built_topo = topology::check(&m.model);
        assert_eq!(m.model.faces.len(), high.model.faces.len());
        assert_eq!(built_topo.triangles, high_topo.triangles);
        assert_eq!(m.model.uvs.len(), m.model.faces.len());
    }

    for suffix in ["albedo", "orm", "material_id", "tint_mask"] {
        let png_path = out_dir.join(format!("hero_virtual_{suffix}.png"));
        let bytes = std::fs::read(&png_path).unwrap_or_default();
        let img = genos_load::decode_image(&bytes);
        assert!(img.is_ok(), "{} should decode as PNG", png_path.display());
        if let Ok(decoded) = img {
            assert_eq!((decoded.width, decoded.height), (64, 64));
        }
    }
    assert!(out_dir.join("hero_virtual_materials.json").is_file());

    for omitted in ["normal", "ao", "curvature", "miss"] {
        assert!(
            !out_dir.join(format!("hero_virtual_{omitted}.png")).exists(),
            "virtual mode should not write high-to-low {omitted} map"
        );
    }

    let collision_mesh = Mesh::load_file(&out_dir.join("hero_virtual_collision.gmesh"));
    assert!(collision_mesh.is_ok(), "collision proxy should load");
    let collision_tris = collision_mesh.map_or(0, |m| topology::check(&m.model).triangles);
    assert!(collision_tris > 0 && collision_tris <= 256);

    let gi_mesh = Mesh::load_file(&out_dir.join("hero_virtual_gi_proxy.gmesh"));
    assert!(gi_mesh.is_ok(), "GI proxy should load");
    let gi_tris = gi_mesh.map_or(0, |m| topology::check(&m.model).triangles);
    assert!(gi_tris > 0 && gi_tris <= 512 && gi_tris < high_topo.triangles);

    let report_text =
        std::fs::read_to_string(out_dir.join("build_report.json")).unwrap_or_default();
    let report = parse(&report_text).unwrap_or(Value::Null);
    assert_eq!(report.get("mode").and_then(Value::as_str), Some("virtual"));
    assert_eq!(
        report.get("cage_source").and_then(Value::as_str),
        Some("none")
    );
    assert_eq!(
        report
            .get("collision_proxy")
            .and_then(|p| p.get("triangles"))
            .and_then(Value::as_u64),
        u64::try_from(collision_tris).ok()
    );
    assert_eq!(
        report
            .get("gi_proxy")
            .and_then(|p| p.get("triangles"))
            .and_then(Value::as_u64),
        u64::try_from(gi_tris).ok()
    );
}

#[test]
fn genos_mesh_build_mode_cli_beats_env_mirror() {
    let root = common::unique_temp_dir();
    let source_dir = root.join("env_test");
    let out_env = root.join("out_env");
    let out_cli = root.join("out_cli");

    let master = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    assert!(master.save_file(&source_dir.join("master.gmesh")).is_ok());

    let bin = env!("CARGO_BIN_EXE_genos-mesh-build");
    let env_run = Command::new(bin)
        .env("GENOS_MESH_MODE", "cage")
        .args([
            "--source",
            &source_dir.display().to_string(),
            "--out",
            &out_env.display().to_string(),
            "--size",
            "32",
            "--ao-samples",
            "4",
        ])
        .output();
    assert!(env_run.is_ok_and(|o| o.status.success()));
    let env_report = parse(
        &std::fs::read_to_string(out_env.join("build_report.json")).unwrap_or_default(),
    )
    .unwrap_or(Value::Null);
    assert_eq!(env_report.get("mode").and_then(Value::as_str), Some("cage"));

    let cli_run = Command::new(bin)
        .env("GENOS_MESH_MODE", "cage")
        .args([
            "--source",
            &source_dir.display().to_string(),
            "--out",
            &out_cli.display().to_string(),
            "--mode",
            "virtual",
            "--size",
            "32",
            "--ao-samples",
            "4",
        ])
        .output();
    assert!(cli_run.is_ok_and(|o| o.status.success()));
    let cli_report = parse(
        &std::fs::read_to_string(out_cli.join("build_report.json")).unwrap_or_default(),
    )
    .unwrap_or(Value::Null);
    assert_eq!(
        cli_report.get("mode").and_then(Value::as_str),
        Some("virtual")
    );
}

#[test]
fn build_request_defaults_to_virtual_and_preserves_existing_uvs() {
    let root = common::unique_temp_dir();
    let source_dir = root.join("uv_keep");
    let out_dir = root.join("built_uv");

    let mut master = primitives::cuboid([2.0, 1.0, 0.5]).unwrap_or_default();
    assert!(master
        .project_uvs(&[], genos_meshkernel::surface::Projection::Box, 1.0)
        .is_ok());
    let expected_uvs = master.model.uvs.clone();
    assert!(master.save_file(&source_dir.join("master.gmesh")).is_ok());

    let mut req = BuildRequest::new(source_dir, out_dir);
    assert_eq!(req.mode, BuildMode::Virtual);
    req.bake.size = 32;
    req.bake.ao_samples = 4;

    let built = build_game_mesh(&req);
    assert!(built.is_ok(), "build_game_mesh failed: {built:?}");
    if let Ok(out) = built {
        assert_eq!(out.report.mode, BuildMode::Virtual);
        assert_eq!(out.low_mesh.model.uvs, expected_uvs);
        assert!(out.report.collision_proxy.is_some());
        assert!(out.report.gi_proxy.is_some());
        assert!(out.report.normal_png.is_none());
    }
}
