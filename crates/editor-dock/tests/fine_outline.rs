//! Planning cells join into one outline even across different grid widths.
use genos_editor_dock::Editor;
use genos_scene::Vec3;

#[test]
fn a_runway_and_narrower_access_lanes_have_one_boundary() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("genos-runway-{}", std::process::id()));
    let mut e = Editor::workspace();
    e.open_demo();
    e.set_scene_name("room");
    e.set_assets_root(&dir);
    e.set_viewport([1800., 900.]);
    e.set_camera(Vec3::new(-64., 260., 64.), 0., -1.5, 80.);
    e.set_terrain_cells(Some(5120.));
    e.drive(r#"{"do":"cells"}"#)?;
    for (size, x, z) in [(128, -1, 0), (64, 0, 0), (32, 0, 2), (16, 0, 6)] {
        e.drive(&format!(
            r#"{{"do":"cells","grid":{size},"mark":[{x},{z}]}}"#
        ))?;
    }
    e.drive(r#"{"do":"cells","group":"save","name":"Airfield"}"#)?;
    std::fs::remove_dir_all(dir).map_err(|err| err.to_string())?;
    let strokes = e.paint_on_terrain(&|_| Some(0.)).strokes;
    for (x, z, visible) in [
        (0., 32., false),
        (0., 80., false),
        (0., 104., false),
        (0., 120., true),
        (16., 104., true),
        (32., 80., true),
        (64., 32., true),
    ] {
        let [u, v] = e.project(Vec3::new(x, 0., z)).ok_or("Missing sample")?;
        let edge = strokes.iter().any(|s| {
            s.color.map(f32::to_bits) == [1_f32, 0.78, 0.2].map(f32::to_bits)
                && s.width >= 3.5
                && (s.a[0] - u).hypot(s.a[1] - v) < 0.1
        });
        assert_eq!(edge, visible, "airfield perimeter at {x}, {z}");
    }
    Ok(())
}

#[test]
fn a_planning_grid_follows_the_camera_over_the_pack_boundary() -> Result<(), String> {
    let mut e = Editor::workspace();
    e.open_demo();
    e.set_viewport([1800., 900.]);
    e.set_terrain_cells(Some(5120.));
    e.set_terrain_bounds([([0, 0], [47, 47])]);
    e.drive(r#"{"do":"cells","grid":16}"#)?;
    for x in [0., 120_000.] {
        e.set_camera(Vec3::new(x, 240., 128.), 0., -1.5, 80.);
        let lines = e.paint_on_terrain(&|_| Some(0.)).strokes;
        for (offset, expected) in [(16., true), (-16., x > 0.)] {
            let [u, v] = e
                .project(Vec3::new(x + offset, 0., 136.))
                .ok_or("Missing sample")?;
            let edge = lines.iter().any(|s| {
                s.color.map(f32::to_bits) == [0.88_f32, 0.91, 0.96].map(f32::to_bits)
                    && (s.a[0] - u).hypot(s.a[1] - v) < 0.1
            });
            assert_eq!(edge, expected, "grid at x={}", x + offset);
        }
    }
    Ok(())
}
