//! Virtualized geometry commands in the MCP catalogue (`docs/plans/nanite-virtualized-geometry-plan.md`).

use super::{spec, CommandSpec};

/// Virtualized geometry settings, probes, and snapshot commands.
pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "get_geometry_settings",
            "Read the active virtualized geometry settings (text form): lod_error_px, lod_bias, hiz, cluster_lod, max_resident_cluster_mb, raster_path (auto, indirect, mesh, software), sw_raster_tri_px, stream_upload_budget_mb, and max_instances. CLI flags win over GENOS_GEOM_* environment mirrors, which win over the scene value.",
        ),
        spec(
            "set_geometry_settings",
            "Partial virtualized geometry update. Keys match the settings text (lod_error_px, lod_bias, hiz, cluster_lod, max_resident_cluster_mb, raster_path, sw_raster_tri_px, stream_upload_budget_mb, max_instances, or preset: low, medium, high). A text field overlays key=value lines. Writes the scene.",
        ),
        spec(
            "geom_metrics",
            "Per-frame virtualized geometry counters: total/visible/culled instances, frustum and Hi-Z rejection counts, shade bin counts, and pass GPU ms.",
        ),
        spec(
            "geom_pick",
            "Inspect the geometry hit under a screen pixel (x, y): stable instance ID, rejection reason, shade bin, pass, selected vs. requested cluster/group ID, projected error, and border flags.",
        ),
        spec(
            "geom_stream_stats",
            "Cluster page streaming counters: resident MB, budget MB, request queue depth, page misses, pinned ancestors, upload ms, and evictions.",
        ),
        spec(
            "geom_raster_stats",
            "Hardware vs. software rasterizer counters: HW and SW cluster and triangle counts, SW atomic contention, shade bin counts, and pass GPU ms.",
        ),
        spec(
            "geom_foliage_stats",
            "Virtualized foliage assembly counters: unique assembly parts, instanced part count, triangle vs. voxel cluster split, skeletal wind ms, and concealment cover delta.",
        ),
        spec(
            "geom_snapshot",
            "Capture the current geometry state (camera, resident page set, and geometry settings) to reproduce a transient streaming or culling fault.",
        ),
        spec(
            "geom_restore",
            "Restore the last captured geometry snapshot (camera, resident page set, and geometry settings).",
        ),
    ]
}
