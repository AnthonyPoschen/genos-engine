//! An open group traces only its perimeter, including holes and detail extensions.
use genos_editor_dock::Editor;
use genos_scene::Vec3;

fn group(name: &str, regional: &str, detail: &str) -> Result<Editor, String> {
    let dir = std::env::temp_dir().join(format!("genos-boundary-{name}-{}", std::process::id()));
    let groups = dir.join(".genos/cell-groups");
    std::fs::create_dir_all(&groups).map_err(|e| e.to_string())?;
    std::fs::write(groups.join("room.json"),format!(
        r#"[{{"name":"Site","marks":{{"cell_m":5120,"cells":[{regional}],"detail_cell_m":256,"detail_cells":[{detail}]}}}}]"#
    )).map_err(|e|e.to_string())?;
    let mut e = Editor::workspace();
    e.open_demo();
    e.set_scene_name("room");
    e.set_assets_root(&dir);
    e.set_viewport([1800., 900.]);
    e.set_terrain_cells(Some(5120.));
    e.drive(r#"{"do":"cells","group":"show","name":"Site"}"#)?;
    e.drive(r#"{"do":"cells","group":"recall","name":"Site"}"#)?;
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    Ok(e)
}

fn assert_edge(e: &mut Editor, x: f32, z: f32, expected: bool) -> Result<(), String> {
    let eye = e.camera().eye();
    let y = -genos_scene::curvature::drop_m(x - eye.x, z - eye.z);
    let [screen_x, screen_y] = e.project(Vec3::new(x, y, z)).ok_or("missing test point")?;
    let yellow = [1_f32, 0.78, 0.2].map(f32::to_bits);
    let cyan = [0.08_f32, 0.85, 1.].map(f32::to_bits);
    let mut edge = false;
    for s in e.paint_on_terrain(&|_| Some(0.)).strokes {
        assert_ne!(s.color.map(f32::to_bits), cyan, "duplicate overlay");
        if s.color.map(f32::to_bits) == yellow {
            assert!(s.width >= 3.5);
            edge |= (s.a[0] - screen_x).hypot(s.a[1] - screen_y) < 0.1
                || (s.b[0] - screen_x).hypot(s.b[1] - screen_y) < 0.1;
        }
    }
    assert_eq!(edge, expected, "boundary at {x}, {z}");
    Ok(())
}

#[test]
fn a_hole_keeps_its_rim_without_showing_internal_seams() -> Result<(), String> {
    let mut e = group(
        "ring",
        "[-1,-1],[0,-1],[1,-1],[-1,0],[1,0],[-1,1],[0,1],[1,1]",
        "",
    )?;
    e.set_camera(Vec3::new(-6600., 26000., 2560.), 0., -1.5, 80.);
    assert_edge(&mut e, 2560., 0., true)?;
    assert_edge(&mut e, 2560., -5120., true)?;
    assert_edge(&mut e, 0., -2560., false)
}

#[test]
fn a_detail_extension_replaces_only_its_piece_of_the_regional_boundary() -> Result<(), String> {
    let mut e = group("mixed", "[-1,0]", "[0,9],[0,10]")?;
    e.set_camera(Vec3::new(0., 2600., 2560.), 0., -1.5, 80.);
    assert_edge(&mut e, 256., 2432., true)?;
    assert_edge(&mut e, 0., 2304., true)?;
    assert_edge(&mut e, 0., 2560., false)?;
    assert_edge(&mut e, 0., 2432., false)?;
    assert_edge(&mut e, 128., 2560., false)
}

#[test]
fn browsing_a_parent_shows_the_child_outline_without_its_detail_grid() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("genos-subregion-{}", std::process::id()));
    let groups = root.join(".genos/cell-groups");
    std::fs::create_dir_all(&groups).map_err(|e| e.to_string())?;
    std::fs::write(groups.join("room.json"), r#"[
        {"name":"Island","marks":{"cell_m":5120,"cells":[[-1,0],[0,0]],"detail_cell_m":256,"detail_cells":[]}},
        {"name":"Hills","parent":"Island","marks":{"cell_m":5120,"cells":[[-1,0]],"detail_cell_m":256,"detail_cells":[[0,9],[0,10]]}}
    ]"#).map_err(|e| e.to_string())?;
    let mut e = Editor::workspace();
    e.open_demo();
    e.set_scene_name("room");
    e.set_assets_root(&root);
    e.set_viewport([1800., 900.]);
    e.set_terrain_cells(Some(5120.));
    e.drive(r#"{"do":"cells","group":"recall","name":"Island"}"#)?;
    e.drive(r#"{"do":"cells","group":"show","name":"Hills"}"#)?;
    e.set_camera(Vec3::new(0., 2600., 2560.), 0., -1.5, 80.);
    let strokes = e.paint_on_terrain(&|_| Some(0.)).strokes;
    let eye = e.camera().eye();
    for (x, z, expected) in [(256., 2432., true), (0., 2432., false), (128., 2560., false)] {
        let y = -genos_scene::curvature::drop_m(x - eye.x, z - eye.z);
        let [sx, sy] = e.project(Vec3::new(x, y, z)).ok_or("test point")?;
        let visible = strokes.iter().any(|s| {
            s.color.map(f32::to_bits) == [0.08_f32, 0.85, 1.].map(f32::to_bits)
                && (s.a[0] - sx).hypot(s.a[1] - sy) < 0.1
        });
        assert_eq!(visible, expected, "child boundary at {x},{z}");
    }
    std::fs::remove_dir_all(root).map_err(|e| e.to_string())
}
