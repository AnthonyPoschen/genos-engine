//! High-to-low ray-cast map baker tests (normal, AO, curvature, padding, MCP).

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::bake_maps::{bake_maps, BakeOptions};
use genos_meshkernel::document::{bake_maps_in_store, Documents};
use genos_meshkernel::{primitives, Limits, Mesh};

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit3(v: [f64; 3]) -> [f64; 3] {
    let len = dot3(v, v).sqrt().max(1.0e-12);
    [v[0] / len, v[1] / len, v[2] / len]
}

/// Build a UV-mapped low-poly unit sphere and a dense high-poly sphere with a
/// convex bump at +X and a concave pit at -X.
fn bumpy_sphere_pair() -> (Mesh, Mesh) {
    let mut low = primitives::uv_sphere(1.0, 24, 16).unwrap_or_default();
    assert!(low.unwrap_uvs_within(&[], Limits::default()).is_ok());
    assert!(low.pack_uvs(0.01).is_ok());

    let mut high = primitives::uv_sphere(1.0, 40, 28).unwrap_or_default();
    assert!(high.subdivide(1, &[]).is_ok());

    let bump_dir = [1.0, 0.0, 0.0];
    let pit_dir = [-1.0, 0.0, 0.0];
    let bump_radius = 0.35_f64;
    let pit_radius = 0.28_f64;

    for pos in high.model.vertices.values_mut() {
        let dir = unit3(*pos);
        let mut r = 1.0_f64;

        let ang_bump = dot3(dir, bump_dir).clamp(-1.0, 1.0).acos();
        if ang_bump < bump_radius {
            let t = std::f64::consts::FRAC_PI_2 * (ang_bump / bump_radius);
            let h = t.cos();
            r += 0.10 * h * h;
        }

        let ang_pit = dot3(dir, pit_dir).clamp(-1.0, 1.0).acos();
        if ang_pit < pit_radius {
            let t = std::f64::consts::FRAC_PI_2 * (ang_pit / pit_radius);
            let h = t.cos();
            r -= 0.22 * h * h;
        }

        *pos = [dir[0] * r, dir[1] * r, dir[2] * r];
    }

    (low, high)
}

/// Find a UV pixel index on `low` right at the vertex closest to `target_dir`
/// (nudged slightly inside an incident face so it lands on a covered texel).
fn uv_pixel_for_direction(low: &Mesh, target_dir: [f64; 3], size: usize) -> usize {
    let target = unit3(target_dir);
    let target_vertex = low
        .model
        .vertices
        .iter()
        .max_by(|(_, a), (_, b)| dot3(unit3(**a), target).total_cmp(&dot3(unit3(**b), target)))
        .map_or(0, |(id, _)| *id);

    let mut chosen_uv = [0.5, 0.5];
    for (face_id, corners) in &low.model.faces {
        if !corners.contains(&target_vertex) {
            continue;
        }
        let Some(uvs) = low.model.uvs.get(face_id) else {
            continue;
        };
        let Some(&v_uv) = uvs.get(&target_vertex) else {
            continue;
        };
        let mut uv_sum = [0.0; 2];
        let mut n = 0_u32;
        for c in corners {
            if let Some(&uv) = uvs.get(c) {
                uv_sum[0] += uv[0];
                uv_sum[1] += uv[1];
                n += 1;
            }
        }
        if n > 0 {
            let center = [uv_sum[0] / f64::from(n), uv_sum[1] / f64::from(n)];
            chosen_uv = [
                v_uv[0] * 0.85 + center[0] * 0.15,
                v_uv[1] * 0.85 + center[1] * 0.15,
            ];
            break;
        }
    }

    let max_i = size - 1;
    let to_idx = |coord: f64| -> usize {
        let scaled = (coord * f64::from(u32::try_from(size).unwrap_or(1))).floor();
        (0..=max_i)
            .rev()
            .find(|&i| f64::from(u32::try_from(i).unwrap_or(0)) <= scaled)
            .unwrap_or(0)
    };
    let x = to_idx(chosen_uv[0]);
    let y = to_idx(chosen_uv[1]);
    y * size + x
}

#[test]
fn bake_maps_captures_normal_ao_curvature_padding_and_zero_misses() {
    let (low, high) = bumpy_sphere_pair();
    let size = 128;
    let opts = BakeOptions {
        size,
        cage_offset: Some(0.18),
        max_distance: Some(0.35),
        ao_samples: 32,
        ao_radius: Some(0.60),
        padding: 6,
        write_miss_map: true,
    };

    let result = bake_maps(&low, &high, &opts);
    let Ok(baked) = result else {
        assert_eq!("bake_maps", "ok");
        return;
    };

    assert!(baked.texels_baked > size * size / 4);
    assert_eq!(baked.ray_misses, 0, "expected zero ray misses");
    assert!(baked.max_distance_hit > 0.05);
    assert!(baked.miss_rgb.is_some());

    // Normal map deviates meaningfully from neutral (128, 128, 255) on bump/pit slopes.
    let mut max_normal_dev = 0_u8;
    for (idx, &is_filled) in baked.filled.iter().enumerate() {
        if !is_filled {
            continue;
        }
        let p = idx * 3;
        let dr = baked.normal_rgb[p].abs_diff(128);
        let dg = baked.normal_rgb[p + 1].abs_diff(128);
        max_normal_dev = max_normal_dev.max(dr).max(dg);
    }
    assert!(
        max_normal_dev >= 25,
        "expected bump/pit slopes to tilt normal map strongly, max_dev={max_normal_dev}"
    );

    // Compare concave pit (-X) vs convex crest (+X).
    let crest_px = uv_pixel_for_direction(&low, [1.0, 0.0, 0.0], size);
    let pit_px = uv_pixel_for_direction(&low, [-1.0, 0.0, 0.0], size);
    let crest_ao = baked.ao_rgb[crest_px * 3];
    let pit_ao = baked.ao_rgb[pit_px * 3];
    assert!(
        u16::from(pit_ao) + 15 < u16::from(crest_ao),
        "expected concave pit AO ({pit_ao}) to be darker than convex crest AO ({crest_ao})"
    );

    let crest_curv = baked.curvature_rgb[crest_px * 3];
    let pit_curv = baked.curvature_rgb[pit_px * 3];
    assert!(
        crest_curv > 128,
        "expected convex crest curvature ({crest_curv}) > 128"
    );
    assert!(
        pit_curv < 128,
        "expected concave pit curvature ({pit_curv}) < 128"
    );
    assert!(
        crest_curv > pit_curv.saturating_add(30),
        "expected clear curvature separation: crest={crest_curv}, pit={pit_curv}"
    );

    // Edge padding fills pixels outside the UV border that are untouched when padding=0.
    let unpadded = bake_maps(
        &low,
        &high,
        &BakeOptions {
            padding: 0,
            ..opts.clone()
        },
    );
    let Ok(unpadded) = unpadded else {
        assert_eq!("unpadded", "ok");
        return;
    };
    let mut padded_outside_diff = 0_usize;
    for (idx, &is_filled) in baked.filled.iter().enumerate() {
        if is_filled {
            continue;
        }
        let p = idx * 3;
        if baked.normal_rgb[p..p + 3] != unpadded.normal_rgb[p..p + 3]
            || baked.curvature_rgb[p..p + 3] != unpadded.curvature_rgb[p..p + 3]
        {
            padded_outside_diff += 1;
        }
    }
    assert!(
        padded_outside_diff > 0,
        "expected UV edge padding to dilate pixels outside UV island borders"
    );

    // Determinism: running again gives byte-exact identical output.
    let again = bake_maps(&low, &high, &opts);
    let Ok(again) = again else {
        assert_eq!("again", "ok");
        return;
    };
    assert_eq!(baked.normal_rgb, again.normal_rgb);
    assert_eq!(baked.ao_rgb, again.ao_rgb);
    assert_eq!(baked.curvature_rgb, again.curvature_rgb);
    assert_eq!(baked.miss_rgb, again.miss_rgb);
}

#[test]
fn bake_maps_mcp_command_supports_high_path_and_high_doc() {
    let (low, high) = bumpy_sphere_pair();
    let dir = common::unique_temp_dir();
    let high_path = dir.join("sculpt.gmesh");
    assert!(high.save_file(&high_path).is_ok());

    let out_dir = dir.join("out");
    let miss_path = out_dir.join("sphere_miss.png");
    let mut docs = Documents::new();
    assert!(docs.open("low", low).is_ok());
    assert!(docs.open("high", high).is_ok());

    let cmd = parse(&format!(
        r#"{{"command":"bake_maps","high_path":"{}","size":64,"ao_samples":8,"padding":4,"out_dir":"{}","prefix":"sphere","miss_png":"{}"}}"#,
        high_path.display(),
        out_dir.display(),
        miss_path.display()
    ))
    .unwrap_or(Value::Null);
    let reply = docs.execute("low", "agent", &cmd, None);
    let Ok(reply) = reply else {
        assert_eq!("mcp bake_maps", "ok");
        return;
    };
    assert_eq!(reply.get("size").and_then(Value::as_u64), Some(64));
    assert_eq!(reply.get("ray_misses").and_then(Value::as_u64), Some(0));
    assert!(reply.get("texels_baked").and_then(Value::as_u64).unwrap_or(0) > 0);
    assert!(reply.get("elapsed_ms").and_then(Value::as_u64).is_some());

    for key in ["normal_png", "ao_png", "curvature_png", "miss_png"] {
        let path = reply.get(key).and_then(Value::as_str).unwrap_or("");
        let bytes = std::fs::read(path).unwrap_or_default();
        let img = genos_load::decode_image(&bytes);
        assert!(img.is_ok(), "{key} at {path} should decode as PNG");
        if let Ok(decoded) = img {
            assert_eq!((decoded.width, decoded.height), (64, 64));
        }
    }

    // Also test high_doc resolution through bake_maps_in_store.
    let doc_out = dir.join("out_doc");
    let doc_cmd = parse(&format!(
        r#"{{"command":"bake_maps","high_doc":"high","size":64,"ao_samples":8,"out_dir":"{}","prefix":"doc"}}"#,
        doc_out.display()
    ))
    .unwrap_or(Value::Null);
    let doc_reply = bake_maps_in_store(&docs, "low", &doc_cmd);
    assert!(doc_reply.is_ok());
    if let Ok(r) = doc_reply {
        assert_eq!(r.get("ray_misses").and_then(Value::as_u64), Some(0));
    }
}
