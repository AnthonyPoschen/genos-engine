//! The report as JSON. Id lists show the first 20, with the full count beside them.

use genos_json::{array, float, int, object, string, Value};

use crate::{budget, fit, nanite, skin, topology, uv};

pub(crate) fn num(n: usize) -> Value {
    int(i64::try_from(n).unwrap_or(i64::MAX))
}

pub(crate) fn ids(list: &[u64]) -> Value {
    array(
        list.iter()
            .take(20)
            .map(|&id| int(i64::try_from(id).unwrap_or(i64::MAX)))
            .collect(),
    )
}

pub(crate) fn pairs(list: &[[u64; 2]]) -> Value {
    array(list.iter().take(20).map(|p| ids(p)).collect())
}

pub(crate) fn topology(t: &topology::Topology) -> Value {
    object([
        ("vertices", num(t.vertices)),
        ("faces", num(t.faces)),
        ("triangles", num(t.triangles)),
        ("boundary_loops", num(t.boundary_loops)),
        ("boundary_edges", num(t.boundary_edges)),
        ("non_manifold_edges", num(t.non_manifold_edges.len())),
        ("non_manifold_sample", pairs(&t.non_manifold_edges)),
        ("inconsistent_winding", num(t.inconsistent_winding.len())),
        (
            "inconsistent_winding_sample",
            pairs(&t.inconsistent_winding),
        ),
        ("degenerate_faces", num(t.degenerate_faces.len())),
        ("degenerate_sample", ids(&t.degenerate_faces)),
        ("duplicate_faces", num(t.duplicate_faces.len())),
        ("loose_vertices", num(t.loose_vertices.len())),
        ("loose_sample", ids(&t.loose_vertices)),
        ("missing_vertex_faces", num(t.missing_vertex_faces.len())),
    ])
}

pub(crate) fn uv(u: &uv::Uv) -> Value {
    let density = u.density.as_ref().map_or(Value::Null, |d| {
        object([
            ("min", float(d.min)),
            ("median", float(d.median)),
            ("max", float(d.max)),
            ("ratio", float(d.ratio)),
        ])
    });
    object([
        ("unmapped", genos_json::bool(u.unmapped)),
        ("mapped_faces", num(u.mapped_faces)),
        ("incomplete_faces", num(u.incomplete_faces.len())),
        ("degenerate_faces", num(u.degenerate_faces.len())),
        ("mirrored_faces", num(u.mirrored_faces)),
        ("out_of_range_faces", num(u.out_of_range_faces)),
        ("stretch_mean", float(u.stretch_mean)),
        ("stretch_p95", float(u.stretch_p95)),
        (
            "worst",
            array(
                u.worst
                    .iter()
                    .map(|w| {
                        object([
                            ("face", int(i64::try_from(w.face).unwrap_or(i64::MAX))),
                            ("stretch", float(w.stretch)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("texel_density_px_per_unit", density),
    ])
}

pub(crate) fn skin(s: &skin::Skin) -> Value {
    object([
        ("bones", num(s.bones)),
        ("weighted_vertices", num(s.weighted_vertices)),
        ("unweighted_vertices", num(s.unweighted_vertices.len())),
        ("unweighted_sample", ids(&s.unweighted_vertices)),
        ("off_sum_vertices", num(s.off_sum_vertices.len())),
        ("over_four_influences", num(s.over_influence_vertices)),
        ("unknown_bone_references", num(s.unknown_bone_references)),
        (
            "unused_bones",
            array(s.unused_bones.iter().map(|n| string(n.clone())).collect()),
        ),
        (
            "bones_outside_bounds",
            array(
                s.bones_outside_bounds
                    .iter()
                    .map(|n| string(n.clone()))
                    .collect(),
            ),
        ),
        (
            "mirror_error",
            s.mirror_error.as_ref().map_or(Value::Null, |(e, a, b)| {
                object([
                    ("distance", float(*e)),
                    ("left", string(a.clone())),
                    ("right", string(b.clone())),
                ])
            }),
        ),
        ("nearest_bone_mismatches", num(s.mismatches.len())),
        (
            "mismatch_sample",
            array(
                s.mismatches
                    .iter()
                    .take(10)
                    .map(|m| {
                        object([
                            ("vertex", int(i64::try_from(m.vertex).unwrap_or(i64::MAX))),
                            ("dominant", string(m.dominant.clone())),
                            (
                                "nearest",
                                array(m.nearest.iter().map(|n| string(n.clone())).collect()),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "per_bone",
            array(
                s.per_bone
                    .iter()
                    .map(|b| {
                        object([
                            ("bone", string(b.name.clone())),
                            ("vertices", num(b.vertices)),
                            ("peak", float(b.peak)),
                            ("above_half", num(b.above_half)),
                            ("far_dominated", num(b.far_dominated)),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

pub(crate) fn pose(p: &skin::Pose) -> Value {
    object([
        ("poses", num(p.poses)),
        ("limit", float(p.limit)),
        ("edges_over_limit", num(p.edges_over_limit)),
        (
            "worst_per_bone",
            array(
                p.worst_per_bone
                    .iter()
                    .take(10)
                    .map(|w| {
                        object([
                            ("bone", string(w.bone.clone())),
                            ("pose", string(w.pose.clone())),
                            ("edge", ids(&w.edge)),
                            ("ratio", float(w.ratio)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("volume_rest", float(p.volume_rest)),
        ("volume_limit", float(p.volume_limit)),
        (
            "worst_volume",
            p.worst_volume.as_ref().map_or(Value::Null, |v| {
                object([
                    ("bone", string(v.bone.clone())),
                    ("pose", string(v.pose.clone())),
                    ("ratio", float(v.ratio)),
                ])
            }),
        ),
        ("twist_limit", float(p.twist_limit)),
        (
            "worst_twist",
            p.worst_twist.as_ref().map_or(Value::Null, |t| {
                object([
                    ("bone", string(t.bone.clone())),
                    ("ratio", float(t.ratio)),
                    ("vertices", num(t.vertices)),
                ])
            }),
        ),
        (
            "joint_volume",
            array(
                p.joint_volume
                    .iter()
                    .map(|j| {
                        object([
                            ("bone", string(j.bone.clone())),
                            ("volume_retention", float(j.volume_retention)),
                            (
                                "twist_retention",
                                j.twist_retention.map_or(Value::Null, float),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("joint_loops", joint_loops(&p.joint_loops)),
        ("over_limit_vertices", ids(&p.over_limit_vertices)),
        (
            "hint",
            p.hint
                .as_ref()
                .map_or(Value::Null, |hint| string(hint.clone())),
        ),
    ])
}

pub(crate) fn joint_loops(list: &[skin::JointLoop]) -> Value {
    array(
        list.iter()
            .map(|j| {
                object([
                    ("bone", string(j.bone.clone())),
                    ("loops", num(j.loops)),
                    ("adequate", crate_bool(j.adequate)),
                ])
            })
            .collect(),
    )
}

pub(crate) fn budget(b: &budget::Budget) -> Value {
    object([
        ("budget", b.budget.map_or(Value::Null, num)),
        (
            "levels",
            array(
                b.levels
                    .iter()
                    .map(|l| {
                        object([
                            ("lod", int(i64::from(l.lod))),
                            ("objects", num(l.objects)),
                            ("triangles", num(l.triangles)),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

pub(crate) fn fit(f: &fit::Fit) -> Value {
    object([
        ("closed", crate_bool(f.closed)),
        ("outside_fraction_limit", float(f.outside_fraction_limit)),
        ("outside_distance_limit", float(f.outside_distance_limit)),
        ("centroid_ratio_limit", float(f.centroid_ratio_limit)),
        (
            "bones",
            array(
                f.bones
                    .iter()
                    .map(|b| {
                        object([
                            ("name", string(b.name.clone())),
                            ("outside_fraction", float(b.outside_fraction)),
                            ("max_outside", float(b.max_outside)),
                            (
                                "centroid_offset",
                                b.centroid_offset.map_or(Value::Null, float),
                            ),
                            (
                                "section_radius",
                                b.section_radius.map_or(Value::Null, float),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

fn crate_bool(value: bool) -> Value {
    genos_json::bool(value)
}

pub(crate) fn nanite(n: &nanite::Nanite) -> Value {
    let foliage = n.foliage.as_ref().map_or(Value::Null, |f| {
        object([
            ("alpha_card_faces", num(f.alpha_card_faces.len())),
            ("alpha_card_sample", ids(&f.alpha_card_faces)),
            ("assembly_parts", num(f.assembly_parts)),
            ("has_skeleton", crate_bool(f.has_skeleton)),
            ("assembly_ready", crate_bool(f.assembly_ready)),
        ])
    });
    object([
        ("role", string(n.role.as_str().to_owned())),
        ("render_triangles", num(n.render_triangles)),
        ("estimated_clusters", num(n.estimated_clusters)),
        ("surface_area_m2", float(n.surface_area_m2)),
        ("triangles_per_m2", float(n.triangles_per_m2)),
        ("density_limit_per_m2", float(n.density_limit_per_m2)),
        ("degenerate_area", crate_bool(n.degenerate_area)),
        ("worst_aspect_ratio", float(n.worst_aspect_ratio)),
        ("min_angle_deg", float(n.min_angle_deg)),
        ("sliver_faces", num(n.sliver_faces.len())),
        (
            "sliver_sample",
            array(
                n.sliver_faces
                    .iter()
                    .take(20)
                    .map(|s| {
                        object([
                            ("face", int(i64::try_from(s.face).unwrap_or(i64::MAX))),
                            ("aspect_ratio", float(s.aspect_ratio)),
                            ("min_angle_deg", float(s.min_angle_deg)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("overlapping_faces", num(n.overlapping_faces.len())),
        ("overlapping_sample", pairs(&n.overlapping_faces)),
        ("bounds_diagonal_m", float(n.bounds_diagonal_m)),
        ("non_finite_bounds", crate_bool(n.non_finite_bounds)),
        ("max_part_diagonal_m", float(n.max_part_diagonal_m)),
        ("part_diagonal_limit_m", float(n.part_diagonal_limit_m)),
        (
            "oversized_parts",
            array(
                n.oversized_parts
                    .iter()
                    .take(20)
                    .map(|p| {
                        object([
                            ("name", string(p.name.clone())),
                            ("diagonal_m", float(p.diagonal_m)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("uv_unmapped", crate_bool(n.uv_unmapped)),
        ("uv_incomplete_faces", num(n.uv_incomplete_faces.len())),
        ("uv_degenerate_faces", num(n.uv_degenerate_faces.len())),
        ("uv_stretch_p95", float(n.uv_stretch_p95)),
        ("uv_stretch_limit", float(n.uv_stretch_limit)),
        ("collision_shapes", num(n.collision_shapes)),
        ("collision_proxy_triangles", num(n.collision_proxy_triangles)),
        ("foliage", foliage),
    ])
}
