use genos_character_outfit::{
    closest, doc::sphere, edges, filters::nearest_pixels, json, plane_normal, save, Result, Vec3,
};
use std::{collections::HashSet, fs, process::Command};

#[test]
fn kit_shell_is_closed_and_outward_facing() {
    let (points, faces) = sphere(4);
    assert_eq!(faces.len(), 96);
    assert_eq!(points.len(), 98);
    let mut directed = HashSet::new();
    for face in faces {
        let start = points[face[0]];
        let normal = (points[face[1]] - start).cross(points[face[2]] - start);
        assert!(normal.dot(start) > 0.);
        for edge in edges(&face) {
            assert!(directed.insert(edge));
        }
    }
    assert!(directed.iter().all(|&(i, j)| directed.contains(&(j, i))));
}
#[test]
fn contact_sign_changes_across_shell_and_reach_is_bounded() {
    let tri = [Vec3::ZERO, Vec3::X, Vec3::Y];
    let point = Vec3::new(0.25, 0.25, 0.);
    for distance in [-0.01, 0.01] {
        let (gap, projected) = closest(point + Vec3::Z * distance, &[tri], 0.02);
        assert!((gap - distance).abs() < 1e-12);
        assert!(projected.distance(point) < 1e-12);
    }
    assert!(closest(Vec3::Z, &[tri], 0.1).0.is_infinite());
    let rotated = tri.map(|p| Vec3::new(p.x, p.y, p.x + p.y));
    let direction = Vec3::new(1., 1., -1.).normalize();
    assert!(plane_normal(&rotated, direction).distance(direction) < 1e-9);
}
#[test]
fn texture_padding_selects_nearest_covered_texel() {
    let mut mask = vec![false; 25];
    mask[0] = true;
    mask[22] = true;
    let owners = nearest_pixels(&mask, 5);
    for (i, &owner) in owners.iter().enumerate() {
        let distance = |j: usize| (i / 5).abs_diff(j / 5).pow(2) + (i % 5).abs_diff(j % 5).pow(2);
        assert!(mask[owner]);
        assert_eq!(distance(owner), distance(0).min(distance(22)));
    }
}
#[test]
fn complete_uvs_skip_reunwrap_and_bake_a_grayscale_roughness_map() -> Result {
    let dir = std::env::temp_dir().join(format!("genos-outfit-bake-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let mesh = dir.join("test.json");
    let albedo = dir.join("albedo.png");
    let rough = dir.join("rough.png");
    save(
        &mesh,
        &json!({"mesh":{
        "vertices":[[1,0,0,0],[3,1,0,0],[5,1,1,0],[7,0,1,0]],
        "faces":[[9,[1,3,5,7]]],"uvs":[[9,1,0,0],[9,3,1,0],[9,5,1,1],[9,7,0,1]],
        "parts":[{"name":"visor","vertices":[1,3,5,7]}]
        }}),
    )?;
    let original = fs::read(&mesh)?;
    let skipped = Command::new(env!("CARGO_BIN_EXE_soldier-tex-seams"))
        .arg(&mesh)
        .arg("--keep-complete")
        .output()?;
    assert_eq!(skipped.status.code(), Some(10));
    assert_eq!(fs::read(&mesh)?, original);
    let result = Command::new(env!("CARGO_BIN_EXE_bake-character-textures"))
        .arg("--mesh")
        .arg(&mesh)
        .args(["--size", "64", "--out-albedo"])
        .arg(&albedo)
        .arg("--out-roughness")
        .arg(&rough)
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("100.0%"));
    let mut reader = png::Decoder::new(fs::File::open(rough)?).read_info()?;
    let mut data = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut data)?;
    assert_eq!(info.color_type, png::ColorType::Grayscale);
    assert_eq!(data, vec![31; 64 * 64]);
    let image = genos_character_outfit::sheet::Sheet::load(albedo)?;
    assert_eq!(image.rgb, [11, 23, 20].repeat(64 * 64));
    fs::remove_dir_all(dir)?;
    Ok(())
}
