use genos_scene::{load_str, saved::Overrides, Quat, Shape, Vec3};

const ROOM: &str = r#"
floor(0, 0, 8, 8);
wall(0, 2, 4, 0.2, 2);
wall(0, -2, 4, 0.2, 2);
solid("square", 1, 1, 0.5, 1, 0, 0);
solid("square", -1, 1, 0.5, 0, 1, 0);
solid("circle", 0, -1, 0.4, 0, 0, 1);
light(0, 2, 0, 1, 1, 1);
sun(0, -1, 1, 1, 1, 1);
"#;

#[test]
fn repeated_edits_and_undo_preserve_untouched_and_future_defaults() -> Result<(), String> {
    let defaults = load_str(ROOM)?;
    let mut live = defaults.clone();
    live.light_mut(0).position.z = 99.0;
    let mut edits = Overrides::default();
    let mut changed = live.clone();
    changed.light_mut(0).color = [2.0, 1.8, 1.4];
    changed.light_mut(0).position.x = 4.0;
    edits.update(&live, &changed)?;
    let mut newer = changed.clone();
    newer.light_mut(0).position.x = 8.0;
    newer.wall_mut(1).height = 6.0;
    edits.update(&changed, &newer)?;

    let mut pending = Overrides::parse("override light 0 x 5\noverride solid 1 height 3\n")?;
    pending.extend(&edits);
    let saved = Overrides::parse(&pending.merge_into("# Room\nname room\n"))?;
    let mut rebuilt = load_str(&format!("{ROOM}wall(2, 1, 1, 1, 1);"))?;
    let lamp = rebuilt.light_handle(0).ok_or("lamp")?;
    assert_ne!(Some(lamp), live.light_handle(0));
    rebuilt.light_mut(0).position = Vec3::new(7.0, 5.0, 2.0);
    rebuilt.wall_mut(1).base = 0.75;
    saved.apply(&mut rebuilt)?;
    assert_eq!(
        rebuilt.light(0).color.map(f32::to_bits),
        [2.0, 1.8, 1.4].map(f32::to_bits)
    );
    assert_eq!(rebuilt.light_translation(0), Vec3::new(8.0, 5.0, 2.0));
    assert_eq!(rebuilt.wall(1).base.to_bits(), 0.75_f32.to_bits());
    assert_eq!(rebuilt.wall(1).height.to_bits(), 6.0_f32.to_bits());
    assert_eq!(rebuilt.solid(1).height.to_bits(), 3.0_f32.to_bits());

    edits.update(&newer, &changed)?;
    edits.update(&changed, &live)?;
    let mut restored = saved;
    restored.merge_changes(&edits, &defaults);
    assert_eq!(restored.lines(), ["override solid 1 height 3"]);
    Ok(())
}

#[test]
fn moving_a_solid_after_a_deletion_keeps_its_authored_target() -> Result<(), String> {
    let defaults = load_str(ROOM)?;
    let mut live = defaults.clone();
    live.remove_solid(0);
    let mut moved = live.clone();
    moved.solid_mut(0).position.x = 8.0;
    let mut edits = Overrides::default();
    edits.update(&live, &moved)?;
    let mut reopened = defaults.clone();
    edits.for_source(&moved, &defaults)?.apply(&mut reopened)?;
    assert_eq!(reopened.solid(0), defaults.solid(0));
    assert_eq!(reopened.solid(1), moved.solid(0));
    Ok(())
}

#[test]
fn local_pose_and_inspector_fields_survive_a_rebuild() -> Result<(), String> {
    let room = load_str(&format!(r#"{ROOM}parent("solid", 0, "wall", 0);"#))?;
    let solid = room.solid_handle(0).ok_or("solid")?;
    let wall = room.wall_handle(0).ok_or("wall")?;
    let mut changed = room.clone();
    for (handle, field, text) in [
        (room.floor_handle(), "half_z", "10"),
        (wall, "absorption", "0.125"),
        (wall, "half_x", "4"),
        (solid, "shape", "circle"),
        (solid, "size", "2"),
        (solid, "y", "5"),
        (solid, "rotation", "0.5 -0.5 0.5 0.5"),
        (solid, "scale", "2 1 4"),
    ] {
        changed
            .set_field(handle, field, text)
            .map_err(|err| err.to_string())?;
    }
    let mut edits = Overrides::default();
    edits.update(&room, &changed)?;
    let mut rebuilt = room;
    rebuilt
        .set_field(wall, "x", "7")
        .map_err(|err| err.to_string())?;
    rebuilt
        .set_field(solid, "scale", "1 3 1")
        .map_err(|err| err.to_string())?;
    Overrides::parse(&edits.merge_into(""))?.apply(&mut rebuilt)?;

    assert_eq!(rebuilt.floor.half_z.to_bits(), 10.0_f32.to_bits());
    assert_eq!(rebuilt.wall(0).absorption.to_bits(), 0.125_f32.to_bits());
    assert_eq!(rebuilt.wall(0).half_x.to_bits(), 4.0_f32.to_bits());
    assert_eq!(rebuilt.solid(0).shape, Shape::Circle);
    assert_eq!(rebuilt.solid(0).size.to_bits(), 2.0_f32.to_bits());
    assert_eq!(rebuilt.solid_translation(0), Vec3::new(8.0, 5.0, 3.0));
    let pose = rebuilt.local_transform(solid);
    assert_eq!(pose.rotation, Quat::new(0.5, -0.5, 0.5, 0.5));
    assert_eq!(pose.scale, Vec3::new(2.0, 3.0, 4.0));
    Ok(())
}

#[test]
fn sun_edits_skip_lamps_and_stale_handles() -> Result<(), String> {
    let room = load_str(ROOM)?;
    let sun = room.light_handle(1).ok_or("sun")?;
    let mut changed = room.clone();
    for (field, value) in [
        ("azimuth", "30"),
        ("elevation", "60"),
        ("latitude", "15"),
        ("day_of_year", "90"),
        ("time_of_day", "8"),
        ("follow_clock", "1"),
        ("color", "3 2 1"),
    ] {
        changed
            .set_field(sun, field, value)
            .map_err(|err| err.to_string())?;
    }
    let mut edits = Overrides::default();
    edits.update(&room, &changed)?;
    let edits = Overrides::parse(&edits.merge_into(""))?;
    let mut loaded = room.clone();
    edits.apply(&mut loaded)?;
    assert_eq!(loaded.light(1), changed.light(1));
    assert_eq!(loaded.sun_clock, changed.sun_clock);
    assert_eq!(loaded.lighting.time_of_day.to_bits(), 8.0_f32.to_bits());

    let mut replaced = room.clone();
    replaced.light_mut(1).direction = Vec3::ZERO;
    let lamp = replaced.light(1).clone();
    edits.apply(&mut replaced)?;
    assert_eq!(replaced.light(1), &lamp);
    assert_eq!(replaced.sun_clock, room.sun_clock);
    replaced.remove_light(1);
    edits.apply(&mut replaced)?;
    assert_eq!(replaced.light_len(), 1);
    replaced.push_light(room.light(1).clone());
    assert_ne!(replaced.light_handle(1), Some(sun));
    edits.apply(&mut replaced)?;
    assert_eq!(replaced.light(1), room.light(1));
    Ok(())
}

#[test]
fn malformed_values_and_invalid_edits_cannot_replace_saved_fields() -> Result<(), String> {
    for invalid in [
        "light -1 x 2",
        "floor 1 x 3",
        "sun 1 direction 0 0 0",
        "solid 1 rotation 0 1 0",
        "solid 0 shape triangle",
        "wall 0 height 3 4",
        "light 0 name",
        "model 0 x 5",
        "solid 0 name Front\noverride solid 0 name Back",
        "light 0 x 1\noverride light 0 x 2",
    ] {
        assert!(
            Overrides::parse(&format!("override {invalid}")).is_err(),
            "{invalid}"
        );
    }
    let mut edits = Overrides::parse("override wall 0 height 9")?;
    let before = load_str(ROOM)?;
    let mut changed = before.clone();
    changed.wall_mut(0).height = 3.0;
    changed.light_mut(0).color[0] = f32::INFINITY;
    assert!(edits.update(&before, &changed).is_err());
    assert_eq!(edits.lines(), ["override wall 0 height 9"]);
    Ok(())
}
