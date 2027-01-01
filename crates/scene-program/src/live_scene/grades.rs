use genos_terrain::grade::{Grades, Modifier};
#[test]
fn fine_kerb_crosses_a_cell_edge_and_disappears_on_refresh(
) -> Result<(), Box<dyn std::error::Error>> {
    use genos_scene::Vec3;
    use genos_terrain::collision::Surface;
    use std::fs;
    let dir = std::env::temp_dir().join(format!("genos-kerb-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let raw = dir.join("flat.r16");
    fs::write(&raw, vec![0; 513 * 257 * 2])?;
    let packed = dir.join("flat.terrain");
    if packed.exists() {
        fs::remove_file(&packed)?;
    }
    genos_terrain::pack(&raw, &packed, [-1, 0], [2, 1], [0., 1.])?;
    fs::write(dir.join("kerb.scene"),"name kerb\nkind terrain\nterrain flat.terrain\nterrain-spacing 20\ncheckpoint start 0 2 201 yaw 0\ncheck start mean 1\n")?;
    let path = dir.join("kerb.grades.json");
    Grades {
        modifiers: vec![Modifier {
            id: "turf".into(),
            points: vec![[-2., 199.75], [2., 199.75], [2., 202.], [-2., 202.]],
            height: 0.15,
            spacing: 0.078_125,
            falloff: 0.25,
            surface: Some(Surface::Grass),
            ..Modifier::default()
        }],
    }
    .save(&path)?;
    let mut live = crate::LiveScene::open_catalog(&dir, "kerb", genos_scene_lib::load_dir(&dir)?)?;
    let at = Vec3::new(0., 0.15, 201.);
    assert_eq!(live.terrain_height(at), Some(0.15));
    assert_eq!(
        live.terrain_obstacles().unwrap().surface_at(at),
        Some(Surface::Grass)
    );
    let mut edges = std::collections::BTreeMap::new();
    let mut checked = 0;
    for o in &live.world().objects {
        if let genos_render::DrawKind::Terrain { patch, .. } = &o.kind {
            let mut corners = patch
                .fine_corners()
                .map(|(p, _)| Vec3::new(p[0], p[1], p[2]));
            while let (Some(a), Some(b), Some(c)) = (corners.next(), corners.next(), corners.next())
            {
                let p = (a + b + c) / 3.;
                if p.x.abs() > 4. || (p.z - 201.).abs() > 4. {
                    continue;
                }
                assert!(
                    (live.terrain_height(p).ok_or("missing grade")? - p.y).abs() < 0.0001,
                    "{p:?}"
                );
                checked += 1;
                for (u, v) in [(a, b), (b, c), (c, a)] {
                    if u.x == 0. && v.x == 0. && (u.z - 200.).abs() < 2. && (v.z - 200.).abs() < 2.
                    {
                        *edges
                            .entry((u.z.min(v.z).to_bits(), u.z.max(v.z).to_bits()))
                            .or_insert(0) += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 10 && edges.len() > 5 && edges.values().all(|&count| count == 2));
    assert_eq!(live.plant_ground(0., 201., 0.3), Some(0.15));
    let mut road = Grades::load(&path)?;
    road.modifiers[0].surface = Some(Surface::Pavement);
    road.save(&path)?;
    live.reload_grades()?;
    assert_eq!(live.plant_ground(0., 201., 0.3), None);
    assert_eq!(live.plant_ground(2.2, 201., 0.3), None);
    assert_eq!(live.plant_ground(3., 201., 0.3), Some(0.));
    fs::remove_file(path)?;
    live.reload_grades()?;
    assert_eq!(live.terrain_height(at), Some(0.));
    assert_eq!(live.terrain_obstacles().unwrap().surface_at(at), None);
    fs::remove_dir_all(dir)?;
    Ok(())
}
