use super::{Act, Action, Editor, EditorInput, EditorKey, Rect, SceneHandle};
use genos_json::{object, Value};

fn two_lights() -> Result<(Editor, SceneHandle, SceneHandle), String> {
    let mut e = Editor::workspace();
    e.open_demo();
    let mut scene = e.scene().clone();
    let a = scene.light_handle(0).ok_or("light 1")?;
    let mut other = scene.light_at(0).ok_or("lamp")?.clone();
    other.position.x = -2.;
    other.color = [0.25, 0.5, 1.];
    scene.push_light(other);
    let b = scene.light_handle(1).ok_or("light 2")?;
    e.open_scene(scene);
    e.set_viewport([1280., 720.]);
    e.set_camera(genos_scene::Vec3::new(0., 2., 0.), 0., 0., 5.);
    e.select(a)?;
    Ok((e, a, b))
}

fn hit(editor: &Editor, target: impl Fn(&Act) -> bool) -> Result<Rect, String> {
    editor
        .workspace_frame()
        .hits
        .into_iter()
        .rev()
        .find(|(_, a)| target(a))
        .map(|(r, _)| r)
        .ok_or_else(|| "missing panel control".into())
}

fn pointer(editor: &mut Editor, x: f32, y: f32, down: bool) -> Result<(), String> {
    editor.input(&EditorInput {
        x,
        y,
        buttons: [down, false, false],
        ..EditorInput::default()
    })
}

fn click(editor: &mut Editor, target: impl Fn(&Act) -> bool) -> Result<(), String> {
    let r = hit(editor, target)?;
    for down in [true, false] {
        pointer(editor, r.x + r.w / 2., r.y + r.h / 2., down)?;
    }
    Ok(())
}

fn keys(editor: &mut Editor, keys: Vec<EditorKey>) -> Result<(), String> {
    editor.input(&EditorInput {
        keys,
        ..EditorInput::default()
    })
}

fn pin(editor: &mut Editor, h: SceneHandle) -> Result<(), String> {
    editor.select(h)?;
    click(
        editor,
        |a| matches!(a,Act::Panel(t,Action::Pin(_)) if *t==h),
    )
}

fn panel(editor: &mut Editor, h: SceneHandle) -> Result<Value, String> {
    let ctx = editor.agent_context(&object([]))?;
    let id = format!("{}:{}", h.index(), h.generation());
    ctx.get("pinned_panels")
        .and_then(Value::as_array)
        .and_then(|p| {
            p.iter()
                .find(|p| p.get("id").and_then(Value::as_str) == Some(&id))
        })
        .cloned()
        .ok_or("missing pinned panel".into())
}

fn adjust(editor: &mut Editor, h: SceneHandle, field: &str, fraction: f32) -> Result<(), String> {
    let (area, track) = editor
        .workspace_frame()
        .hits
        .into_iter()
        .find_map(|(area, act)| {
            let Act::Panel(handle, Action::Adjust(track)) = act else {
                return None;
            };
            (handle == h && track.field == field).then_some((area, track))
        })
        .ok_or("missing rail")?;
    let y = area.y + area.h / 2.;
    pointer(editor, track.left + track.width * 0.3, y, true)?;
    assert!(editor.previewing());
    assert_eq!(editor.selection(), [h]);
    let x = track.left + track.width * fraction;
    pointer(editor, x, y, true)?;
    pointer(editor, x, y, false)?;
    assert!(!editor.previewing());
    Ok(())
}

#[test]
fn pins_keep_their_own_light_baselines_and_one_undo_per_drag() -> Result<(), String> {
    let (mut editor, a, b) = two_lights()?;
    let colors = |e: &Editor| [0, 1].map(|i| e.scene().light_at(i).map_or([0.; 3], |l| l.color));
    let [first, second] = colors(&editor);
    pin(&mut editor, a)?;
    pin(&mut editor, b)?;
    assert_ne!(
        panel(&mut editor, a)?.get("bounds"),
        panel(&mut editor, b)?.get("bounds")
    );
    adjust(&mut editor, a, "brightness", 0.5)?;
    assert_eq!(colors(&editor), [first.map(|v| v * 2.), second]);
    let edits = editor.take_scene_edits();
    assert_eq!(edits.lines().len(), 1);
    adjust(&mut editor, b, "brightness", 0.75)?;
    let both = [first.map(|v| v * 2.), second.map(|v| v * 3.)];
    assert_eq!(colors(&editor), both);
    adjust(&mut editor, a, "warmth", 1.)?;
    let [r, g, blue] = first;
    assert_eq!(colors(&editor), [[r * 3., g * 2., blue], both[1]]);
    keys(&mut editor, vec![EditorKey::Undo])?;
    assert_eq!(colors(&editor), both);
    keys(&mut editor, vec![EditorKey::Undo])?;
    assert_eq!(colors(&editor), [both[0], second]);
    adjust(&mut editor, b, "warmth", 1.)?;
    assert_eq!(colors(&editor), [both[0], [0.375, 0.5, 0.5]]);
    Ok(())
}

#[test]
fn a_dragged_panel_stays_in_screen_space_when_camera_and_selection_change() -> Result<(), String> {
    let (mut editor, a, b) = two_lights()?;
    pin(&mut editor, a)?;
    let header = hit(&editor, |act| matches!(act, Act::Panel(_, Action::Header)))?;
    pointer(&mut editor, header.x + 15., header.y + 16., true)?;
    pointer(&mut editor, 131., 146., true)?;
    pointer(&mut editor, 131., 146., false)?;
    let placed = panel(&mut editor, a)?;
    let bounds = placed
        .get("bounds")
        .and_then(Value::as_array)
        .ok_or("no bounds")?;
    assert_eq!(bounds[0].as_f64(), Some(116.));
    assert_eq!(bounds[1].as_f64(), Some(130.));
    keys(&mut editor, vec![EditorKey::Clear])?;
    assert_eq!(editor.selection(), Vec::<SceneHandle>::new());
    editor.select(b)?;
    editor.set_camera(genos_scene::Vec3::new(0.25, 2., 0.), 0., 0., 5.);
    let moved = panel(&mut editor, a)?;
    assert_eq!(placed.get("bounds"), moved.get("bounds"));
    assert_ne!(placed.get("anchor"), moved.get("anchor"));
    click(
        &mut editor,
        |act| matches!(act,Act::Panel(h,Action::Close) if *h==a),
    )?;
    assert!(panel(&mut editor, a).is_err());
    assert_eq!(editor.selection(), [b]);
    Ok(())
}

#[test]
fn pinning_an_open_light_tool_keeps_the_adjustment_and_releases_the_preview() -> Result<(), String>
{
    let (mut editor, a, b) = two_lights()?;
    let original = editor.scene().light_at(0).ok_or("lamp")?.color;
    click(&mut editor, |act| matches!(act, Act::Start(_)))?;
    click(
        &mut editor,
        |act| matches!(act, Act::Adjust(t) if t.field=="brightness"),
    )?;
    let adjusted = editor.scene().light_at(0).ok_or("lamp")?.color;
    assert_ne!(adjusted, original);
    click(&mut editor, |act| {
        matches!(act, Act::Panel(_, Action::Pin(_)))
    })?;
    assert!(!editor.previewing());
    assert_eq!(editor.scene().light_at(0).ok_or("lamp")?.color, adjusted);
    editor.select(b)?;
    assert!(panel(&mut editor, a).is_ok());
    click(&mut editor, |act| {
        matches!(act, Act::Panel(_, Action::Unpin))
    })?;
    assert!(panel(&mut editor, a).is_err());
    Ok(())
}

#[test]
fn selection_inspect_and_pinned_name_editing_target_only_the_instance() -> Result<(), String> {
    let (mut editor, a, b) = two_lights()?;
    click(&mut editor, |act| matches!(act, Act::Rename(_)))?;
    keys(
        &mut editor,
        vec![EditorKey::Move, EditorKey::Char('w'), EditorKey::Clear],
    )?;
    assert_eq!(editor.row_name(a)?, "Light 1");
    click(&mut editor, |act| matches!(act, Act::Show("inspect")))?;
    click(&mut editor, |act| matches!(act, Act::Rename(_)))?;
    keys(
        &mut editor,
        "West Lamp".chars().map(EditorKey::Char).collect(),
    )?;
    keys(&mut editor, vec![EditorKey::Enter])?;
    assert_eq!(editor.row_name(a)?, "West Lamp");
    click(&mut editor, |act| {
        matches!(act, Act::Panel(_, Action::Pin(_)))
    })?;
    editor.select(b)?;
    click(&mut editor, |act| matches!(act,Act::Rename(h) if *h==a))?;
    keys(&mut editor, "Side".chars().map(EditorKey::Char).collect())?;
    pointer(&mut editor, 5., 5., true)?;
    pointer(&mut editor, 5., 5., false)?;
    assert_eq!(editor.row_name(a)?, "Side");
    assert_eq!(editor.row_name(b)?, "Light 2");
    keys(&mut editor, vec![EditorKey::Undo])?;
    assert_eq!(editor.row_name(a)?, "West Lamp");
    let edits = editor.take_scene_edits();
    let fresh = editor.scene().clone();
    editor.open_scene_with_overrides(fresh, &edits);
    assert_eq!(editor.row_name(a)?, "West Lamp");
    assert_eq!(editor.row_name(b)?, "Light 2");
    assert!(panel(&mut editor, a).is_err());
    Ok(())
}

#[test]
fn blank_title_space_drags_temporarily_and_pinning_keeps_that_position() -> Result<(), String> {
    let (mut editor, a, b) = two_lights()?;
    let card = |e: &Editor| hit(e, |act| matches!(act, Act::Block));
    let start = card(&editor)?;
    // The space between the pencil and the pin on a short light name.
    let x = start.x + start.w - 98.;
    let y = start.y + 18.;
    pointer(&mut editor, x, y, true)?;
    pointer(&mut editor, x + 1., y + 1., false)?;
    assert_eq!(
        editor
            .agent_context(&object([]))?
            .get("renaming")
            .and_then(Value::as_bool),
        Some(false)
    );
    assert_eq!([card(&editor)?.x, card(&editor)?.y], [start.x, start.y]);
    pointer(&mut editor, x, y, true)?;
    pointer(&mut editor, x - start.x + 115., 149., true)?;
    pointer(&mut editor, x - start.x + 115., 149., false)?;
    let placed = card(&editor)?;
    assert_eq!([placed.x, placed.y], [115., 131.]);
    assert!(panel(&mut editor, a).is_err());
    pin(&mut editor, a)?;
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Unpin)))?;
    let released = card(&editor)?;
    assert_eq!([released.x, released.y], [placed.x, placed.y]);
    pin(&mut editor, a)?;
    editor.select(b)?;
    editor.set_camera(genos_scene::Vec3::new(0.25, 2., 0.), 0., 0., 5.);
    let pinned = panel(&mut editor, a)?;
    let bounds = pinned
        .get("bounds")
        .and_then(Value::as_array)
        .ok_or("no bounds")?;
    assert_eq!(
        [bounds[0].as_f64(), bounds[1].as_f64()],
        [Some(115.), Some(131.)]
    );
    Ok(())
}

#[test]
fn moving_the_camera_releases_a_temporary_card_position() -> Result<(), String> {
    let (mut editor, _, _) = two_lights()?;
    let card = |e: &Editor| hit(e, |act| matches!(act, Act::Block));
    let start = card(&editor)?;
    pointer(&mut editor, start.x + 61., start.y + 18., true)?;
    pointer(&mut editor, 161., 120., false)?;
    let placed = card(&editor)?;
    assert_eq!([placed.x, placed.y], [100., 102.]);
    editor.set_camera(genos_scene::Vec3::new(0.25, 2., 0.), 0., 0., 5.);
    let (mut reference, _, _) = two_lights()?;
    reference.set_camera(genos_scene::Vec3::new(0.25, 2., 0.), 0., 0., 5.);
    let expected = card(&reference)?;
    assert_eq!(
        [card(&editor)?.x, card(&editor)?.y],
        [expected.x, expected.y]
    );
    Ok(())
}

#[test]
fn clicking_another_light_replaces_focus_and_keeps_pins_independent() -> Result<(), String> {
    let (mut editor, a, b) = two_lights()?;
    editor.set_camera(genos_scene::Vec3::new(-1., 2., 0.), 0., 0., 2.5);
    let pick = |editor: &mut Editor, lamp| -> Result<(), String> {
        let [x, y] = editor.icon_pixel(lamp).ok_or("lamp out of view")?;
        pointer(editor, x, y, true)?;
        pointer(editor, x, y, false)?;
        assert_eq!(editor.selection(), [lamp]);
        Ok(())
    };
    pick(&mut editor, b)?;
    pick(&mut editor, a)?;
    pin(&mut editor, a)?;
    pick(&mut editor, b)?;
    assert_eq!(panel(&mut editor, a)?.get("active"), Some(&genos_json::bool(false)));
    click(&mut editor, |act| {
        matches!(act, Act::Panel(h, Action::Pin(_)) if *h == b)
    })?;
    pick(&mut editor, a)?;
    assert_eq!(panel(&mut editor, a)?.get("active"), Some(&genos_json::bool(true)));
    assert_eq!(panel(&mut editor, b)?.get("active"), Some(&genos_json::bool(false)));
    Ok(())
}
