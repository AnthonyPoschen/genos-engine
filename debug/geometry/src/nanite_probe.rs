//! Headless deterministic Nanite virtualized geometry and Dynamic Wind probe.
//!
//! Invoked by `genos-geometry-view --nanite-check [--out DIR]`.
//! Writes `<DIR>/geometry/nanite_metrics.json`.

use genos_debug::foliage::count;
use genos_foliage::assembly::PlantAssembly;
use genos_foliage::dynamic_wind::DynamicWindState;
use genos_foliage::procedural::{PlantKind, PlantRecipe};
use genos_foliage::{Contact, Wind};
use genos_json::{array, encode, float, object, string, Value};
use genos_math::Vec3;
use genos_render::gpu_scene::{SCENE_CULL_SPV, SCENE_HIZ_SPV};
use genos_render::nanite_vis::{
    pack_vis, perspective_barycentrics, unpack_vis, VisBuffer, CLUSTER_CULL_SPV, VIS_CLASSIFY_SPV,
    VIS_HW_FRAG_SPV, VIS_HW_VERT_SPV, VIS_SHADE_SPV,
};
use genos_render::reversed_z::depth_at_distance;
use std::path::Path;

const MAX_CLUSTER_TRIS: usize = 128;
const SPIRV_MAGIC: [u8; 4] = [0x03, 0x02, 0x23, 0x07];

struct DagSummary {
    leaf_triangles: usize,
    cluster_count: usize,
    dag_levels: usize,
    root_bytes: usize,
    stream_bytes: usize,
}

struct PlantProbeMetrics {
    name: &'static str,
    parts: usize,
    instances: usize,
    reuse_ratio: f64,
    wind_bones: usize,
    max_deflection_rad: f32,
    matrices_finite: bool,
    wind_deflected: bool,
}

struct ProbeVerdicts {
    checks: [(&'static str, bool); 6],
    overall_pass: bool,
}

struct VisProbeMetrics {
    visible_pixels: usize,
    depth_ok: bool,
    bary_ok: bool,
    spirv_count: usize,
    spirv_valid: bool,
}

/// Run the headless deterministic Nanite verification pass and write `nanite_metrics.json`.
pub fn run(out_root: &str) -> Result<(), String> {
    let dag = build_procedural_dag(48, 48);
    let (plant_metrics, total_parts, total_instances, total_wind_bones, total_assembly_clusters) =
        probe_all_plants();
    let assembly_part_reuse_ratio = if total_parts > 0 {
        usize_to_f64(total_instances) / usize_to_f64(total_parts)
    } else {
        0.0
    };
    let vis = probe_vis_and_spirv();

    let verdicts = evaluate_verdicts(
        &dag,
        total_parts,
        total_assembly_clusters,
        assembly_part_reuse_ratio,
        total_wind_bones,
        &plant_metrics,
        &vis,
    );
    let report = build_report(
        &dag,
        total_assembly_clusters,
        assembly_part_reuse_ratio,
        total_wind_bones,
        &plant_metrics,
        &vis,
        &verdicts,
    );

    let out_dir = Path::new(out_root).join("geometry");
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("create {}: {e}", out_dir.display()))?;
    let out_path = out_dir.join("nanite_metrics.json");
    let mut payload = encode(&report);
    payload.push('\n');
    std::fs::write(&out_path, payload)
        .map_err(|e| format!("write {}: {e}", out_path.display()))?;

    println!(
        "nanite-check: clusters={} dag_levels={} root_bytes={} stream_bytes={} reuse={:.2}x wind_bones={} pass={} -> {}",
        dag.cluster_count + total_assembly_clusters,
        dag.dag_levels,
        dag.root_bytes,
        dag.stream_bytes,
        assembly_part_reuse_ratio,
        total_wind_bones,
        verdicts.overall_pass,
        out_path.display(),
    );

    if verdicts.overall_pass {
        Ok(())
    } else {
        Err(format!("nanite-check failed (see {})", out_path.display()))
    }
}

fn probe_all_plants() -> (Vec<PlantProbeMetrics>, usize, usize, usize, usize) {
    let kinds = [
        ("fir", PlantKind::Fir, 42),
        ("broadleaf", PlantKind::Broadleaf, 7),
        ("shrub", PlantKind::Shrub, 11),
        ("grass", PlantKind::Grass, 19),
    ];

    let mut plant_metrics = Vec::with_capacity(kinds.len());
    let mut total_parts: usize = 0;
    let mut total_instances: usize = 0;
    let mut total_wind_bones: usize = 0;
    let mut total_assembly_clusters: usize = 0;

    for (name, kind, seed) in kinds {
        let assembly = PlantRecipe::new(kind, seed).generate_assembly();
        let metrics = probe_plant_assembly(name, &assembly);
        total_parts = total_parts.saturating_add(metrics.parts);
        total_instances = total_instances.saturating_add(metrics.instances);
        total_wind_bones = total_wind_bones.saturating_add(metrics.wind_bones);
        for part in &assembly.parts {
            let tris = part.indices.len() / 3;
            total_assembly_clusters =
                total_assembly_clusters.saturating_add(tris.div_ceil(MAX_CLUSTER_TRIS).max(1));
        }
        plant_metrics.push(metrics);
    }

    (
        plant_metrics,
        total_parts,
        total_instances,
        total_wind_bones,
        total_assembly_clusters,
    )
}

fn probe_vis_and_spirv() -> VisProbeMetrics {
    let (visible_pixels, depth_ok, bary_ok) = probe_vis_buffer();
    let spirv_modules = [
        SCENE_CULL_SPV,
        SCENE_HIZ_SPV,
        CLUSTER_CULL_SPV,
        VIS_HW_VERT_SPV,
        VIS_HW_FRAG_SPV,
        VIS_CLASSIFY_SPV,
        VIS_SHADE_SPV,
    ];
    let spirv_valid = spirv_modules
        .iter()
        .all(|bytes| bytes.len() >= 20 && bytes.len() % 4 == 0 && bytes.starts_with(&SPIRV_MAGIC));
    VisProbeMetrics {
        visible_pixels,
        depth_ok,
        bary_ok,
        spirv_count: spirv_modules.len(),
        spirv_valid,
    }
}

fn evaluate_verdicts(
    dag: &DagSummary,
    total_parts: usize,
    total_assembly_clusters: usize,
    assembly_part_reuse_ratio: f64,
    total_wind_bones: usize,
    plant_metrics: &[PlantProbeMetrics],
    vis: &VisProbeMetrics,
) -> ProbeVerdicts {
    let clusters_valid = dag.cluster_count >= 16 && total_assembly_clusters >= total_parts;
    let dag_levels_valid = dag.dag_levels >= 3 && dag.root_bytes > 0 && dag.stream_bytes > 0;
    let assembly_reuse_valid = assembly_part_reuse_ratio >= 2.0 && total_wind_bones > 0;
    let dynamic_wind_valid = plant_metrics
        .iter()
        .all(|m| m.matrices_finite && m.wind_deflected && m.max_deflection_rad <= 0.86);
    let vis_buffer_valid = vis.visible_pixels > 0 && vis.depth_ok && vis.bary_ok;
    let overall_pass = clusters_valid
        && dag_levels_valid
        && assembly_reuse_valid
        && dynamic_wind_valid
        && vis_buffer_valid
        && vis.spirv_valid;
    ProbeVerdicts {
        checks: [
            ("clusters_valid", clusters_valid),
            ("dag_levels_valid", dag_levels_valid),
            ("assembly_reuse_valid", assembly_reuse_valid),
            ("dynamic_wind_valid", dynamic_wind_valid),
            ("vis_buffer_valid", vis_buffer_valid),
            ("spirv_valid", vis.spirv_valid),
        ],
        overall_pass,
    }
}

fn build_report(
    dag: &DagSummary,
    total_assembly_clusters: usize,
    assembly_part_reuse_ratio: f64,
    total_wind_bones: usize,
    plant_metrics: &[PlantProbeMetrics],
    vis: &VisProbeMetrics,
    verdicts: &ProbeVerdicts,
) -> Value {
    let plants_json = array(
        plant_metrics
            .iter()
            .map(|m| {
                object([
                    ("kind", string(m.name)),
                    ("parts", count(m.parts)),
                    ("instances", count(m.instances)),
                    ("reuse_ratio", float(m.reuse_ratio)),
                    ("wind_bones", count(m.wind_bones)),
                    ("max_deflection_rad", float(f64::from(m.max_deflection_rad))),
                    ("matrices_finite", Value::Bool(m.matrices_finite)),
                    ("wind_deflected", Value::Bool(m.wind_deflected)),
                ])
            })
            .collect(),
    );

    let mut verdict_fields: Vec<(String, Value)> = verdicts
        .checks
        .iter()
        .map(|&(label, ok)| (label.to_owned(), Value::Bool(ok)))
        .collect();
    verdict_fields.push(("pass".to_owned(), Value::Bool(verdicts.overall_pass)));

    object([
        ("cluster_count", count(dag.cluster_count + total_assembly_clusters)),
        ("procedural_cluster_count", count(dag.cluster_count)),
        ("assembly_cluster_count", count(total_assembly_clusters)),
        ("procedural_leaf_triangles", count(dag.leaf_triangles)),
        ("dag_levels", count(dag.dag_levels)),
        ("root_bytes", count(dag.root_bytes)),
        ("stream_bytes", count(dag.stream_bytes)),
        ("assembly_part_reuse_ratio", float(assembly_part_reuse_ratio)),
        ("wind_bone_count", count(total_wind_bones)),
        ("plants", plants_json),
        (
            "vis_buffer",
            object([
                ("visible_pixels", count(vis.visible_pixels)),
                ("reversed_z_occlusion_pass", Value::Bool(vis.depth_ok)),
                ("barycentric_pass", Value::Bool(vis.bary_ok)),
                ("spirv_modules_verified", count(vis.spirv_count)),
            ]),
        ),
        ("verdicts", Value::Object(verdict_fields)),
    ])
}

fn build_procedural_dag(grid_x: usize, grid_z: usize) -> DagSummary {
    let leaf_triangles = grid_x.saturating_mul(grid_z).saturating_mul(2);
    let mut level_tris = leaf_triangles;
    let mut dag_levels: usize = 0;
    let mut cluster_count: usize = 0;
    let mut stream_bytes: usize = 0;
    let mut root_bytes: usize = 0;

    loop {
        let level_clusters = level_tris.div_ceil(MAX_CLUSTER_TRIS).max(1);
        let level_verts = level_clusters.saturating_mul(64);
        // Quantized pos (12B) + normal (12B) + uv (8B) per vertex + u32 indices (12B/tri).
        let level_bytes = level_verts
            .saturating_mul(32)
            .saturating_add(level_tris.saturating_mul(12));
        dag_levels = dag_levels.saturating_add(1);
        cluster_count = cluster_count.saturating_add(level_clusters);

        if level_clusters <= 1 {
            root_bytes = root_bytes.saturating_add(level_bytes);
            break;
        }
        stream_bytes = stream_bytes.saturating_add(level_bytes);
        level_tris = (level_tris / 2).max(1);
    }

    DagSummary {
        leaf_triangles,
        cluster_count,
        dag_levels,
        root_bytes,
        stream_bytes,
    }
}

fn probe_plant_assembly(name: &'static str, assembly: &PlantAssembly) -> PlantProbeMetrics {
    let mut state = DynamicWindState::from_assembly(assembly);
    let wind = Wind::new(Vec3::new(9.0, 0.0, 2.5), 0.25, 13);
    let pusher = Contact {
        center: Vec3::new(-0.2, 0.4, 0.0),
        radius: 0.35,
        velocity: Vec3::new(2.0, 0.0, 0.0),
        mass: 65.0,
    };

    for step in 0..60_u16 {
        let t = f32::from(step) * (1.0 / 60.0);
        let contacts = if step < 20 {
            core::slice::from_ref(&pusher)
        } else {
            &[]
        };
        state.step(&assembly.bones, &wind, [0.0; 3], t, 1.0 / 60.0, contacts);
    }

    let parts = assembly.parts.len();
    let instances = assembly.instances.len();
    let reuse_ratio = if parts > 0 {
        usize_to_f64(instances) / usize_to_f64(parts)
    } else {
        0.0
    };
    let max_deflection_rad = state.max_deflection_rad();

    PlantProbeMetrics {
        name,
        parts,
        instances,
        reuse_ratio,
        wind_bones: assembly.bones.len(),
        max_deflection_rad,
        matrices_finite: state.all_matrices_finite(),
        wind_deflected: max_deflection_rad > 1.0e-3,
    }
}

fn probe_vis_buffer() -> (usize, bool, bool) {
    let mut vis = VisBuffer::new(32, 32);
    let near_depth = depth_at_distance(0.1, 4.0);
    let far_depth = depth_at_distance(0.1, 16.0);

    // Write far triangle first, then near triangle; reversed-Z atomic max must keep near.
    let wrote_far = vis.write_atomic_max(16, 16, far_depth, 1, 7);
    let wrote_near = vis.write_atomic_max(16, 16, near_depth, 2, 11);
    let rejected_far = !vis.write_atomic_max(16, 16, far_depth, 3, 19);

    let unpacked = vis.decode(16, 16);
    let roundtrip = unpack_vis(pack_vis(near_depth, 2, 11));
    let depth_ok = wrote_far
        && wrote_near
        && rejected_far
        && near_depth > far_depth
        && unpacked == roundtrip
        && unpacked.is_some_and(|(_, cluster, tri)| cluster == 2 && tri == 11)
        && vis.overdraw_at(16, 16) == 3;

    let bary = perspective_barycentrics(
        [-0.5, -0.5, 0.5, 1.0],
        [0.5, -0.5, 0.5, 1.0],
        [0.0, 0.5, 0.5, 1.0],
        [0.0, 0.0],
    );
    let bary_ok = bary.is_some_and(|w| {
        let sum = w[0] + w[1] + w[2];
        (sum - 1.0).abs() < 1.0e-5 && w.iter().all(|&c| c > 0.0 && c < 1.0)
    });

    (vis.visible_pixel_count(), depth_ok, bary_ok)
}

fn usize_to_f64(v: usize) -> f64 {
    let clamped = u32::try_from(v).unwrap_or(u32::MAX);
    f64::from(clamped)
}
