//! End-to-end tests for `genos-mesh-build` CLI and MCP `build_game_mesh`.

mod common;

use std::process::Command;

use genos_json::{parse, Value};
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
        r#"{{"command":"build_game_mesh","source_dir":"{}","out_dir":"{}","size":64,"ao_samples":8,"format":"json","load_result":true}}"#,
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
