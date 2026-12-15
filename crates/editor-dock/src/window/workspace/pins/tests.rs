use super::{Act, Action, Editor, EditorInput, EditorKey, LightMode, Rect, SceneHandle};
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

fn mode(editor: &mut Editor, h: SceneHandle, mode: LightMode) -> Result<(), String> {
    let before = editor.light_rgb(h)?;
    click(
        editor,
        |a| matches!(a,Act::Panel(handle,Action::Mode(m)) if *handle == h && *m == mode),
    )?;
    assert_eq!(editor.light_rgb(h)?, before);
    assert_eq!(editor.light_mode(h), mode);
    Ok(())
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
    for lamp in [a, b] {
        click(
            &mut editor,
            |a| matches!(a, Act::Panel(h, Action::Inspect) if *h == lamp),
        )?;
    }
    adjust(&mut editor, a, "brightness", 0.5)?;
    assert_eq!(colors(&editor), [first.map(|v| v * 2.), second]);
    let edits = editor.take_scene_edits();
    assert_eq!(edits.lines().len(), 1);
    adjust(&mut editor, b, "brightness", 0.75)?;
    let both = [first.map(|v| v * 2.), second.map(|v| v * 3.)];
    assert_eq!(colors(&editor), both);
    mode(&mut editor, a, LightMode::White)?;
    assert_eq!(
        panel(&mut editor, b)?
            .get("light_mode")
            .and_then(Value::as_str),
        Some("rgb")
    );
    adjust(&mut editor, a, "warmth", 1.)?;
    assert_eq!(colors(&editor), [[3., 2., 1.], both[1]]);
    keys(&mut editor, vec![EditorKey::Undo])?;
    assert_eq!(colors(&editor), both);
    keys(&mut editor, vec![EditorKey::Undo])?;
    assert_eq!(colors(&editor), [both[0], second]);
    mode(&mut editor, b, LightMode::White)?;
    adjust(&mut editor, b, "warmth", 1.)?;
    assert_eq!(colors(&editor), [both[0], [1.5, 1., 0.5]]);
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
    editor.drive(r#"{"do":"open","label":"Light settings"}"#)?;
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
    assert_eq!(
        panel(&mut editor, a)?.get("active"),
        Some(&genos_json::bool(false))
    );
    click(
        &mut editor,
        |act| matches!(act, Act::Panel(h, Action::Pin(_)) if *h == b),
    )?;
    pick(&mut editor, a)?;
    assert_eq!(
        panel(&mut editor, a)?.get("active"),
        Some(&genos_json::bool(true))
    );
    assert_eq!(
        panel(&mut editor, b)?.get("active"),
        Some(&genos_json::bool(false))
    );
    Ok(())
}

fn card(editor: &Editor) -> Result<Rect, String> {
    // Find the card behind its draggable header, ignoring the toolbar and toasts.
    let frame = editor.workspace_frame();
    let mut area = None;
    for (r, act) in frame.hits {
        if matches!(act, Act::Block) {
            area = Some(r);
        } else if matches!(act, Act::Panel(_, Action::Header | Action::Reposition(_))) {
            return area.ok_or("missing panel behind pin".into());
        }
    }
    Err("missing object panel".into())
}

fn corner(editor: &Editor) -> Result<[f32; 2], String> {
    let r = card(editor)?;
    Ok([r.x, r.y])
}

fn drag_to(editor: &mut Editor, x: f32, y: f32) -> Result<(), String> {
    let r = hit(editor, |act| {
        matches!(act, Act::Panel(_, Action::Reposition(_)))
    })?;
    pointer(editor, r.x + 15., r.y + 15., true)?;
    pointer(editor, x + 15., y + 15., false)
}

#[test]
fn pinning_keeps_the_current_page_and_back_retraces_the_light_path() -> Result<(), String> {
    let (mut editor, a, _) = two_lights()?;
    drag_to(&mut editor, 111., 105.)?;
    let start = card(&editor)?;
    pin(&mut editor, a)?;
    assert_eq!(
        panel(&mut editor, a)?.get("page"),
        Some(&genos_json::string("selection"))
    );
    assert!(hit(&editor, |a| matches!(a, Act::Panel(_, Action::Adjust(_)))).is_err());
    let pinned = card(&editor)?;
    assert_eq!(
        [start.x, start.y, start.w, start.h],
        [pinned.x, pinned.y, pinned.w, pinned.h]
    );
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Inspect)))?;
    assert_eq!(corner(&editor)?, [111., 105.]);
    let inspect = card(&editor)?;
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Unpin)))?;
    assert_eq!(card(&editor)?.h, inspect.h);
    assert_eq!(corner(&editor)?, [111., 105.]);
    pin(&mut editor, a)?;
    assert_eq!(card(&editor)?.h, inspect.h);
    assert_eq!(corner(&editor)?, [111., 105.]);
    assert!(editor.bill_pixel("Light settings").is_none());
    assert!(editor.bill_pixel("Color").is_some());
    adjust(&mut editor, a, "brightness", 0.5)?;
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Back)))?;
    assert_eq!(card(&editor)?.h, start.h);
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Inspect)))?;
    assert!(editor.bill_pixel("Warmth").is_none());
    mode(&mut editor, a, LightMode::White)?;
    assert!(editor.bill_pixel("Warmth").is_some());
    assert!(editor.bill_pixel("Color").is_none());
    assert_eq!(card(&editor)?.h, inspect.h);
    assert_eq!(corner(&editor)?, [111., 105.]);
    keys(&mut editor, vec![EditorKey::Clear])?;
    assert_eq!(card(&editor)?.h, start.h);
    assert_eq!(corner(&editor)?, [111., 105.]);
    Ok(())
}

#[test]
fn unpinned_pages_grow_in_place_and_back_keeps_the_last_visible_corner() -> Result<(), String> {
    let (mut editor, _, _) = two_lights()?;
    drag_to(&mut editor, 117., 92.)?;
    click(&mut editor, |a| matches!(a, Act::Show("inspect")))?;
    assert_eq!(corner(&editor)?, [117., 92.]);
    click(&mut editor, |a| matches!(a, Act::Show("ask")))?;
    assert_eq!(corner(&editor)?, [117., 92.]);
    click(&mut editor, |a| matches!(a, Act::Back))?;
    assert_eq!(corner(&editor)?, [117., 92.]);
    assert!(editor.bill_pixel("Color").is_some());
    click(
        &mut editor,
        |a| matches!(a, Act::Panel(_, Action::Adjust(t)) if t.field=="brightness"),
    )?;
    let edited = editor.scene().light_at(0).ok_or("lamp")?.color;
    click(&mut editor, |a| matches!(a, Act::Back))?;
    assert_eq!(editor.scene().light_at(0).ok_or("lamp")?.color, edited);
    assert_eq!(corner(&editor)?, [117., 92.]);
    click(&mut editor, |a| matches!(a, Act::Show("inspect")))?;
    assert_eq!(corner(&editor)?, [117., 92.]);
    keys(&mut editor, vec![EditorKey::Clear])?;
    assert_eq!(corner(&editor)?, [117., 92.]);
    assert!(hit(&editor, |a| matches!(a, Act::Show("inspect"))).is_ok());
    Ok(())
}

#[test]
fn only_the_overflowing_axes_shift_when_a_card_expands() -> Result<(), String> {
    for pinned in [false, true] {
        for [x, y] in [[860., 110.], [110., 560.], [955., 560.]] {
            let (mut editor, a, _) = two_lights()?;
            drag_to(&mut editor, x, y)?;
            if pinned {
                pin(&mut editor, a)?;
            }
            assert_eq!(corner(&editor)?, [x, y]);
            click(&mut editor, |act| {
                matches!(act, Act::Panel(_, Action::Inspect) | Act::Show("inspect"))
            })?;
            let r = card(&editor)?;
            let origin = [
                x.min(1280. - r.w - super::GAP),
                y.min(720. - r.h - super::GAP),
            ];
            assert_eq!([r.x, r.y], origin);
            click(&mut editor, |act| {
                matches!(act, Act::Panel(_, Action::Back) | Act::Back)
            })?;
            assert_eq!(corner(&editor)?, origin);
        }
    }
    Ok(())
}

#[test]
fn other_pins_keep_their_page_and_scroll_when_focus_changes() -> Result<(), String> {
    let (mut editor, a, b) = two_lights()?;
    editor.set_viewport([1280., 450.]);
    editor.ui_call(&genos_json::parse(r#"{"action":"apply","patch":{"inspectors":{"light":[{"bind":"selection.color"},{"bind":"object.details"}]}}}"#)?)?;
    drag_to(&mut editor, 80., 83.)?;
    pin(&mut editor, a)?;
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Inspect)))?;
    editor.select(b)?;
    drag_to(&mut editor, 740., 83.)?;
    pin(&mut editor, b)?;
    click(
        &mut editor,
        |act| matches!(act, Act::Panel(h, Action::Inspect) if *h == b),
    )?;
    editor.input(&EditorInput {
        x: 150.,
        y: 165.,
        wheel: -1.,
        ..EditorInput::default()
    })?;
    assert!(hit(
        &editor,
        |act| matches!(act, Act::Panel(h,Action::Color) if *h == a)
    )
    .is_err());
    assert!(hit(
        &editor,
        |act| matches!(act, Act::Panel(h,Action::Bill(1)) if *h == a)
    )
    .is_ok());
    assert_eq!(editor.selection(), [b]);
    click(
        &mut editor,
        |act| matches!(act, Act::Panel(h,Action::Back) if *h == a),
    )?;
    assert_eq!(editor.selection(), [a]);
    assert_eq!(
        panel(&mut editor, a)?.get("page"),
        Some(&genos_json::string("selection"))
    );
    assert_eq!(
        panel(&mut editor, b)?.get("page"),
        Some(&genos_json::string("inspect"))
    );
    Ok(())
}

#[test]
fn back_on_a_pin_leaves_another_lights_preview_open() -> Result<(), String> {
    let (mut editor, a, b) = two_lights()?;
    drag_to(&mut editor, 72., 92.)?;
    pin(&mut editor, a)?;
    click(&mut editor, |act| {
        matches!(act, Act::Panel(_, Action::Inspect))
    })?;
    editor.select(b)?;
    drag_to(&mut editor, 750., 100.)?;
    editor.drive(r#"{"do":"open","label":"Light settings"}"#)?;
    click(
        &mut editor,
        |act| matches!(act, Act::Panel(h, Action::Back) if *h == a),
    )?;
    assert!(editor.previewing());
    assert_eq!(editor.selection(), [b]);
    assert!(hit(
        &editor,
        |act| matches!(act, Act::Panel(h, Action::Inspect) if *h == a)
    )
    .is_ok());
    click(&mut editor, |act| matches!(act, Act::Back))?;
    assert!(!editor.previewing());
    assert_eq!(editor.selection(), [b]);
    Ok(())
}

fn field_area(e: &Editor) -> Result<Rect, String> {
    e.workspace_frame()
        .hits
        .into_iter()
        .find_map(|(r, a)| {
            (matches!(a, Act::Panel(_, Action::Pick(_))) && r.w > 150. && r.h > 28.).then_some(r)
        })
        .ok_or_else(|| "missing color field".into())
}

fn color(e: &Editor) -> Result<[f32; 3], String> {
    Ok(e.scene().light_at(0).ok_or("no lamp")?.color)
}

#[test]
fn outside_click_and_escape_only_dismiss_the_picker() -> Result<(), String> {
    for pinned in [false, true] {
        let (mut editor, a, _) = two_lights()?;
        drag_to(&mut editor, 740., 121.)?;
        if pinned {
            pin(&mut editor, a)?;
        }
        click(&mut editor, |a| {
            matches!(a, Act::Panel(_, Action::Inspect) | Act::Show("inspect"))
        })?;
        let before = card(&editor)?;
        click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Color)))?;
        let area = field_area(&editor)?;
        assert!(area.x + area.w < before.x);
        // Click the parent's close button. Its click must be consumed by the child.
        click(&mut editor, |a| {
            matches!(a, Act::Close | Act::Panel(_, Action::Close))
        })?;
        assert!(field_area(&editor).is_err());
        assert_eq!(editor.selection(), [a]);
        assert_eq!(corner(&editor)?, [before.x, before.y]);
        assert_eq!(card(&editor)?.h, before.h);
        click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Color)))?;
        pointer(&mut editor, 6., 600., true)?;
        pointer(&mut editor, 6., 600., false)?;
        assert!(field_area(&editor).is_err());
        assert_eq!(editor.selection(), [a]);
        click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Color)))?;
        keys(&mut editor, vec![EditorKey::Clear])?;
        assert!(field_area(&editor).is_err());
        assert!(editor.bill_pixel("Color").is_some());
        assert!(editor.take_scene_edits().is_empty());
        keys(&mut editor, vec![EditorKey::Clear])?;
        assert!(editor.bill_pixel("Color").is_none());
        assert_eq!(editor.selection(), [a]);
    }
    Ok(())
}

#[test]
fn live_color_drag_saves_once_and_sets_the_next_brightness_reference() -> Result<(), String> {
    let (mut editor, a, b) = two_lights()?;
    drag_to(&mut editor, 66., 96.)?;
    pin(&mut editor, a)?;
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Inspect)))?;
    editor.select(b)?;
    drag_to(&mut editor, 820., 140.)?;
    pin(&mut editor, b)?;
    let mut saved = editor.scene().clone();
    let original = color(&editor)?;
    click(
        &mut editor,
        |act| matches!(act,Act::Panel(h,Action::Color) if *h==a),
    )?;
    let area = field_area(&editor)?;
    assert_eq!(editor.selection(), [a]);
    pointer(&mut editor, area.x + 40., area.y + 15., true)?;
    let interim = color(&editor)?;
    assert_ne!(interim, original);
    pointer(&mut editor, area.x + area.w + 36., area.y + 36., true)?;
    let edited = color(&editor)?;
    assert_ne!(edited, interim);
    assert!(editor.take_scene_edits().is_empty());
    pointer(&mut editor, area.x + area.w + 36., area.y + 36., false)?;
    assert!(!editor.previewing());
    assert!(field_area(&editor).is_ok());
    let edits = editor.take_scene_edits();
    assert_eq!(edits.lines().len(), 1);
    edits.apply(&mut saved)?;
    assert_eq!(saved.light_at(0).ok_or("lamp")?.color, edited);
    assert_eq!(saved.light_at(1), editor.scene().light_at(1));
    keys(&mut editor, vec![EditorKey::Clear])?;
    adjust(&mut editor, a, "brightness", 0.5)?;
    assert_eq!(color(&editor)?, edited.map(|c| c * 2.));
    keys(&mut editor, vec![EditorKey::Undo])?;
    assert_eq!(color(&editor)?, edited);
    keys(&mut editor, vec![EditorKey::Undo])?;
    assert_eq!(color(&editor)?, original);
    keys(&mut editor, vec![EditorKey::Redo])?;
    assert_eq!(color(&editor)?, edited);
    editor.open_scene(saved);
    assert_eq!(color(&editor)?, edited);
    assert!(field_area(&editor).is_err());
    Ok(())
}

#[test]
fn switching_modes_keeps_brightness_and_only_edits_persist() -> Result<(), String> {
    let (mut editor, h, _) = two_lights()?;
    let mut saved = editor.scene().clone();
    click(&mut editor, |a| matches!(a, Act::Show("inspect")))?;
    let brightness = editor.bill_pixel("Brightness");
    mode(&mut editor, h, LightMode::White)?;
    assert_eq!(editor.bill_pixel("Brightness"), brightness);
    assert!(editor.take_scene_edits().is_empty());
    adjust(&mut editor, h, "warmth", 0.75)?;
    let white = color(&editor)?;
    assert_eq!(white, [1.25, 1., 0.75]);
    editor.take_scene_edits().apply(&mut saved)?;
    mode(&mut editor, h, LightMode::Rgb)?;
    assert!(editor.take_scene_edits().is_empty());
    editor.open_scene(saved);
    editor.select(h)?;
    assert_eq!(editor.light_mode(h), LightMode::White);
    assert_eq!(color(&editor)?, white);
    click(&mut editor, |a| matches!(a, Act::Show("inspect")))?;
    adjust(&mut editor, h, "brightness", 0.5)?;
    assert_eq!(color(&editor)?, white.map(|c| c * 2.));
    mode(&mut editor, h, LightMode::Rgb)?;
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Color)))?;
    let field = field_area(&editor)?;
    pointer(&mut editor, field.x, field.y + field.h - 1., true)?;
    assert_eq!(color(&editor)?, [0.; 3]);
    pointer(&mut editor, field.x, field.y, true)?;
    pointer(&mut editor, field.x, field.y, false)?;
    assert_eq!(color(&editor)?, [2.5; 3]);
    keys(&mut editor, vec![EditorKey::Clear])?;
    assert!(editor.bill_pixel("Color").is_some());
    assert!(editor.bill_pixel("Warmth").is_none());
    keys(&mut editor, vec![EditorKey::Undo])?;
    assert_eq!(color(&editor)?, white.map(|c| c * 2.));
    Ok(())
}

#[test]
fn reconfiguring_inspect_during_a_color_drag_releases_the_light() -> Result<(), String> {
    let (mut editor, h, _) = two_lights()?;
    let before = color(&editor)?;
    click(&mut editor, |a| matches!(a, Act::Show("inspect")))?;
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Color)))?;
    let r = field_area(&editor)?;
    pointer(&mut editor, r.x + 10., r.y + 10., true)?;
    assert_ne!(color(&editor)?, before);
    editor.ui_call(&genos_json::parse(
        r#"{"action":"apply","patch":{"inspectors":{"light":[{"bind":"light.brightness"}]}}}"#,
    )?)?;
    pointer(&mut editor, r.x, r.y, false)?;
    assert!(field_area(&editor).is_err());
    assert_eq!(color(&editor)?, before);
    assert!(editor.take_scene_edits().is_empty());
    adjust(&mut editor, h, "brightness", 0.5)?;
    assert_eq!(color(&editor)?, before.map(|c| c * 2.));
    Ok(())
}

#[test]
fn a_picker_drag_can_be_cancelled_and_reset_uses_the_opening_color() -> Result<(), String> {
    let (mut editor, _, _) = two_lights()?;
    let original = color(&editor)?;
    click(&mut editor, |a| matches!(a, Act::Show("inspect")))?;
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Color)))?;
    let r = field_area(&editor)?;
    pointer(&mut editor, r.x + 10., r.y + 10., true)?;
    assert_ne!(color(&editor)?, original);
    keys(&mut editor, vec![EditorKey::Clear])?;
    assert!(!editor.previewing());
    assert_eq!(color(&editor)?, original);
    assert!(editor.take_scene_edits().is_empty());
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Color)))?;
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Pick(_))))?;
    assert_ne!(color(&editor)?, original);
    let reset = editor
        .workspace_frame()
        .hits
        .into_iter()
        .find_map(|(r, a)| matches!(a, Act::Panel(_, Action::Pick(_))).then_some(r))
        .ok_or("reset")?;
    for down in [true, false] {
        pointer(&mut editor, reset.x + 20., reset.y + 10., down)?;
    }
    assert_eq!(color(&editor)?, original);
    keys(&mut editor, vec![EditorKey::Clear])?;
    assert!(editor.bill_pixel("Brightness").is_some());
    Ok(())
}

#[test]
fn compact_palette_and_all_its_targets_fit_within_the_window() -> Result<(), String> {
    for size in [[640., 360.], [448., 620.], [320., 300.]] {
        let (mut editor, _, _) = two_lights()?;
        editor.set_viewport(size);
        click(&mut editor, |a| matches!(a, Act::Show("inspect")))?;
        if editor.bill_pixel("Color").is_none() {
            let [x, y] = editor
                .bill_pixel("Brightness")
                .ok_or("missing brightness")?;
            editor.input(&EditorInput {
                x,
                y,
                wheel: -1.,
                ..EditorInput::default()
            })?;
        }
        click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Color)))?;
        field_area(&editor)?;
        for (r, a) in editor.workspace_frame().hits {
            if matches!(a, Act::Panel(_, Action::Pick(_) | Action::CloseColor)) {
                assert!(r.x >= 0. && r.y >= 0. && r.x + r.w <= size[0] && r.y + r.h <= size[1]);
            }
        }
    }
    Ok(())
}
