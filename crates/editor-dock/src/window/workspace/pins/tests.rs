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
fn inspector_filters_follow_the_pinned_solid_after_selection_changes() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.open_demo();
    let mut scene = editor.scene().clone();
    scene.push_solid(scene.solid_at(0).ok_or("solid")?.clone());
    let first = scene.solid_handle(0).ok_or("first solid")?;
    let second = scene.solid_handle(1).ok_or("second solid")?;
    editor.open_scene(scene);
    editor.set_scene_name("room");
    editor.set_solid_ids(&[1, 2]);
    editor.set_viewport([1280., 720.]);
    editor.ui_call(&genos_json::parse(
        r#"{"action":"apply","patch":{"inspectors":{"solid":[
            {"bind":"selection.name","label":"First","when":{"scene":"room","objects":["solid:1"]}},
            {"bind":"selection.name","label":"Second","when":{"scene":"room","objects":["solid:2"]}},
            {"bind":"selection.name","label":"Other scene","when":{"scene":"other","objects":["solid:1"]}}
        ]}}}"#,
    )?)?;
    pin(&mut editor, first)?;
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Inspect)))?;
    editor.select(second)?;
    editor.run("inspect")?;
    let rows = editor.workspace_frame().inspector_rows;
    let labels = |handle| {
        rows.iter()
            .filter(|(h, _, _)| *h == Some(handle))
            .map(|(_, label, _)| label.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(labels(first), ["First"]);
    assert_eq!(labels(second), ["Second"]);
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
        |act| matches!(act, Act::Panel(h,Action::Menu(_)) if *h == a)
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
        click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Menu(_))))?;
        let area = field_area(&editor)?;
        assert!(area.x >= before.x && area.x + area.w <= before.x + before.w);
        assert!(area.y > before.y + 46. && area.y + area.h < before.y + before.h);
        assert!(editor.bill_pixel("Brightness").is_none());
        // Click the parent's close button. Its click must be consumed by the child.
        click(&mut editor, |a| {
            matches!(a, Act::Close | Act::Panel(_, Action::Close))
        })?;
        assert!(field_area(&editor).is_err());
        assert_eq!(editor.selection(), [a]);
        assert_eq!(corner(&editor)?, [before.x, before.y]);
        assert_eq!(card(&editor)?.h, before.h);
        click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Menu(_))))?;
        pointer(&mut editor, 6., 600., true)?;
        pointer(&mut editor, 6., 600., false)?;
        assert!(field_area(&editor).is_err());
        assert_eq!(editor.selection(), [a]);
        click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Menu(_))))?;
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
        |act| matches!(act,Act::Panel(h,Action::Menu(_)) if *h==a),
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
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Menu(_))))?;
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
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Menu(_))))?;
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
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Menu(_))))?;
    let r = field_area(&editor)?;
    pointer(&mut editor, r.x + 10., r.y + 10., true)?;
    assert_ne!(color(&editor)?, original);
    keys(&mut editor, vec![EditorKey::Clear])?;
    assert!(!editor.previewing());
    assert_eq!(color(&editor)?, original);
    assert!(editor.take_scene_edits().is_empty());
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Menu(_))))?;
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
        click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Menu(_))))?;
        field_area(&editor)?;
        for (r, a) in editor.workspace_frame().hits {
            if matches!(a, Act::Panel(_, Action::Pick(_)) | Act::DismissMenu) {
                assert!(r.x >= 0. && r.y >= 0. && r.x + r.w <= size[0] && r.y + r.h <= size[1]);
            }
        }
    }
    Ok(())
}

#[test]
fn either_header_moves_the_attached_picker_and_only_its_parent() -> Result<(), String> {
    for pinned in [false, true] {
        let (mut e, h, other) = two_lights()?;
        e.ui_call(&genos_json::parse(r#"{"action":"apply","patch":{"inspectors":{"light":[{"bind":"light.brightness"},{"bind":"selection.color","submenu":{"mode":"attached"}}]}}}"#)?)?;
        if pinned {
            e.select(other)?;
            drag_to(&mut e, 18., 490.)?;
            pin(&mut e, other)?;
            e.select(h)?;
        }
        drag_to(&mut e, 696., 157.)?;
        if pinned {
            pin(&mut e, h)?;
        }
        let untouched = if pinned {
            Some(panel(&mut e, other)?)
        } else {
            None
        };
        click(&mut e, |a| {
            matches!(a, Act::Show("inspect"))
                || matches!(a,Act::Panel(id,Action::Inspect) if *id==h)
        })?;
        click(
            &mut e,
            |a| matches!(a,Act::Panel(id,Action::Menu(_)) if *id==h),
        )?;
        let mut child = e.workspace_frame().submenu.ok_or("missing picker")?;
        assert_eq!(child.parent.x, child.area.x + child.area.w);
        for (from_child, dx, dy) in [(false, -80., 50.), (true, 60., -31.)] {
            let header = if from_child { child.area } else { child.parent };
            let x = header.x + 92.;
            let y = header.y + 24.;
            pointer(&mut e, x, y, true)?;
            for down in [true, false] {
                pointer(&mut e, x + dx, y + dy, down)?;
                let moved = e
                    .workspace_frame()
                    .submenu
                    .ok_or("lost child during movement")?;
                assert_eq!(moved.parent.x, child.parent.x + dx);
                assert_eq!(moved.parent.y, child.parent.y + dy);
                assert_eq!(moved.area.x, child.area.x + dx);
                assert_eq!(moved.area.y, child.area.y + dy);
            }
            child = e
                .workspace_frame()
                .submenu
                .ok_or("picker closed on release")?;
        }
        if let Some(original) = untouched {
            assert_eq!(panel(&mut e, other)?.get("bounds"), original.get("bounds"));
        }
        // Neither half can slide through the other when the pair hits an edge.
        let grip = [child.parent.x + child.parent.w * 0.5, child.parent.y + 23.];
        pointer(&mut e, grip[0], grip[1], true)?;
        pointer(&mut e, -300., 800., false)?;
        let edge = e
            .workspace_frame()
            .submenu
            .ok_or("child detached at edge")?;
        assert_eq!(edge.area.x + edge.area.w, edge.parent.x);
        assert!(edge.area.x >= 0. && edge.area.y + edge.area.h <= 720.);
        keys(&mut e, vec![EditorKey::Clear])?;
        let parent = hit(
            &e,
            |act| matches!(act, Act::Panel(id,Action::Header | Action::Reposition(_)) if *id==h),
        )?;
        assert_eq!([parent.x, parent.y], [edge.parent.x, edge.parent.y]);
        assert_eq!(e.selection(), [h]);
        assert!(e.take_scene_edits().is_empty());
    }
    Ok(())
}

#[test]
fn a_fixed_child_keeps_its_offset_and_a_live_patch_can_float_it() -> Result<(), String> {
    let (mut e, _, _) = two_lights()?;
    let apply = |editor: &mut Editor, options: &str| -> Result<(), String> {
        let text = format!(
            r#"{{"action":"apply","patch":{{"inspectors":{{"light":[{{"bind":"selection.color","label":"Fill","submenu":{options}}}]}}}}}}"#
        );
        editor.ui_call(&genos_json::parse(&text)?)?;
        Ok(())
    };
    apply(&mut e, r#"{"mode":"fixed","offset":[-340,52]}"#)?;
    drag_to(&mut e, 670., 142.)?;
    click(&mut e, |a| matches!(a, Act::Show("inspect")))?;
    click(&mut e, |a| matches!(a, Act::Panel(_, Action::Menu(_))))?;
    let before = e.workspace_frame().submenu.ok_or("missing child")?;
    assert_eq!(before.area.x, before.parent.x - 340.);
    assert_eq!(before.area.y, before.parent.y + 52.);
    // The step belongs to the menu even when the requested offset leaves a gap.
    for down in [true, false] {
        pointer(&mut e, before.parent.x - 8., before.parent.y + 97., down)?;
    }
    assert!(e.workspace_frame().submenu.is_some());
    let x = before.area.x + 88.;
    let y = before.area.y + 20.;
    pointer(&mut e, x, y, true)?;
    pointer(&mut e, x - 90., y + 56., false)?;
    let moved = e.workspace_frame().submenu.ok_or("missing fixed submenu")?;
    assert_eq!(moved.parent.x, before.parent.x - 90.);
    assert_eq!(moved.area.x, moved.parent.x - 340.);
    assert_eq!(moved.area.y, moved.parent.y + 52.);
    apply(&mut e, r#"{"mode":"floating","side":"left"}"#)?;
    let floating = e.workspace_frame().submenu.ok_or("live placement failed")?;
    assert!(floating.area.x + floating.area.w < floating.parent.x);
    assert_eq!(floating.parent.x, moved.parent.x);
    assert_eq!(floating.parent.y, moved.parent.y);
    assert!(e.take_scene_edits().is_empty());
    Ok(())
}

#[test]
fn configured_viewport_and_settings_color_widgets_anchor_to_their_own_panels() -> Result<(), String>
{
    let (mut e, h, _) = two_lights()?;
    e.ui_call(&genos_json::parse(r#"{"action":"apply","patch":{"components":{
        "tint":{"bind":"selection.color","widget":"color","x":22,"y":142,"width":228,"submenu":{"side":"right"}},
        "tone":{"surface":"settings","bind":"selection.color","widget":"color","label":"Tone","submenu":{"side":"right"}}
    }}}"#)?)?;
    for (surface, owner) in [("viewport", "tint"), ("settings", "tone")] {
        e.run(surface)?;
        click(&mut e, |a| matches!(a, Act::Menu(_)))?;
        let ctx = e.agent_context(&object([]))?;
        let geometry = ctx.get("submenu").ok_or("missing submenu")?;
        assert_eq!(
            geometry.get("component").and_then(Value::as_str),
            Some(owner)
        );
        let layout = e.workspace_frame().submenu.ok_or("missing child")?;
        assert_eq!(layout.area.x, layout.parent.x + layout.parent.w);
        if surface == "settings" {
            assert!(layout.parent.h > layout.row.h);
        }
        let before = e.light_rgb(h)?;
        let field = field_area(&e)?;
        for down in [true, false] {
            pointer(
                &mut e,
                field.x + 30.,
                field.y + if surface == "settings" { 100. } else { 40. },
                down,
            )?;
        }
        assert_ne!(e.light_rgb(h)?, before);
        assert_eq!(e.take_scene_edits().lines().len(), 1);
        keys(&mut e, vec![EditorKey::Clear])?;
        assert!(e.workspace_frame().submenu.is_none());
        assert_eq!(
            e.agent_context(&object([]))?
                .get("panel")
                .and_then(Value::as_str),
            Some(surface)
        );
    }
    Ok(())
}

#[test]
fn choice_menus_follow_the_same_layout_and_dispatch_the_live_choice() -> Result<(), String> {
    use genos_ui::{PanelDropdown, PanelRow, SliderStep};
    let (mut e, _, _) = two_lights()?;
    let view = |id| PanelRow {
        label: "View".into(),
        buttons: vec![],
        checks: vec![],
        slider: None,
        dropdown: Some(PanelDropdown::new(
            id,
            0.,
            vec![
                SliderStep {
                    name: "Day".into(),
                    value: 0.,
                },
                SliderStep {
                    name: "Evening".into(),
                    value: 1.,
                },
            ],
        )),
    };
    e.set_ui_catalog(vec![("view".into(), view(3))], vec![]);
    e.ui_call(&genos_json::parse(
        r#"{"action":"apply","patch":{"inspectors":{"light":[
        {"bind":"setting.view","widget":"choice","submenu":{"mode":"fixed","offset":[-265,28]}}
    ]}}}"#,
    )?)?;
    drag_to(&mut e, 690., 150.)?;
    e.run("inspect")?;
    click(&mut e, |a| matches!(a, Act::Panel(_, Action::Menu(_))))?;
    assert_eq!(e.take_ui_actions(), Vec::new());
    let layout = e.workspace_frame().submenu.ok_or("no child choices")?;
    assert_eq!(layout.area.x, layout.parent.x - 265.);
    assert_eq!(layout.area.y, layout.parent.y + 28.);
    e.refresh_ui_rows(vec![("view".into(), view(9))]);
    click(&mut e, |a| matches!(a,Act::MenuChoice(v) if *v > 0.))?;
    assert_eq!(
        e.take_ui_actions(),
        [genos_ui::Action::Select { id: 9, value: 1. }]
    );
    assert!(e.workspace_frame().submenu.is_none());
    assert!(e.bill_pixel("View").is_some());
    Ok(())
}

#[test]
fn omitted_side_opens_on_the_right_even_when_the_light_is_on_that_side() -> Result<(), String> {
    for options in ["", r#","submenu":{}"#, r#","submenu":{"mode":"floating"}"#] {
        let (mut e, h, _) = two_lights()?;
        let config = format!(
            r#"{{"action":"apply","patch":{{"inspectors":{{"light":[{{"bind":"selection.color"{options}}}]}}}}}}"#
        );
        e.ui_call(&genos_json::parse(&config)?)?;
        drag_to(&mut e, 350., 198.)?;
        click(&mut e, |a| matches!(a, Act::Show("inspect")))?;
        click(&mut e, |a| matches!(a, Act::Panel(_, Action::Menu(_))))?;
        let child = e.workspace_frame().submenu.ok_or("picker")?;
        assert!(e
            .anchor(h)
            .is_some_and(|[x, _]| x > child.parent.x + child.parent.w * 0.5));
        assert!(child.area.x >= child.parent.x + child.parent.w);
        if options.is_empty() {
            assert_eq!(
                child.area.y + child.area.h * 0.5,
                child.row.y + child.row.h * 0.5
            );
        }
        assert_eq!(child.side, crate::window::custom::MenuSide::Right);
    }
    Ok(())
}

#[test]
fn the_light_picker_is_a_page_with_a_live_title_and_a_single_back_step() -> Result<(), String> {
    let (mut e, h, _) = two_lights()?;
    drag_to(&mut e, 400., 139.)?;
    click(&mut e, |a| matches!(a, Act::Show("inspect")))?;
    let before = card(&e)?;
    click(&mut e, |a| matches!(a, Act::Panel(_, Action::Menu(_))))?;
    let page = e.workspace_frame().submenu.ok_or("missing page")?;
    assert_eq!(page.mode, crate::window::custom::MenuMode::Page);
    assert_eq!(
        [page.area.x, page.area.w, page.area.y + page.area.h],
        [before.x, before.w, before.y + before.h]
    );
    assert!(e.bill_pixel("Color").is_none());
    click(&mut e, |a| matches!(a, Act::Panel(_, Action::Pin(_))))?;
    assert!(e.workspace_frame().submenu.is_some());
    let x = before.x + 180.;
    let y = before.y + 22.;
    pointer(&mut e, x, y, true)?;
    pointer(&mut e, x + 48., y + 27., false)?;
    let moved = e.workspace_frame().submenu.ok_or("lost pinned page")?;
    assert_eq!(moved.area.x, before.x + 48.);
    assert_eq!(moved.area.y, page.area.y + 27.);
    click(&mut e, |a| matches!(a, Act::Panel(_, Action::Back)))?;
    assert!(e.workspace_frame().submenu.is_none());
    assert!(e.bill_pixel("Color").is_some());
    assert_eq!(corner(&e)?, [moved.parent.x, moved.parent.y]);
    assert_eq!(e.selection(), [h]);
    assert!(e.take_scene_edits().is_empty());
    Ok(())
}

#[test]
fn embedded_inspection_survives_a_shared_edit_and_opens_ask_on_the_selection() -> Result<(), String> {
    let mut editor = Editor::embedded();
    editor.open_demo();
    let solid = editor.scene().solid_handle(0).ok_or("missing solid")?;
    pin(&mut editor, solid)?;
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Inspect)))?;
    let mut names = genos_scene::saved::Overrides::default();
    names.rename(editor.scene(), solid, "Crossing")?;
    editor.sync_scene(editor.scene().clone(), &names);
    assert_eq!(
        panel(&mut editor, solid)?
            .get("page")
            .and_then(Value::as_str),
        Some("inspect")
    );
    assert_eq!(
        editor.select_json().get("name").and_then(Value::as_str),
        Some("Crossing")
    );
    click(&mut editor, |a| matches!(a, Act::Panel(_, Action::Ask)))?;
    assert!(editor.ask_open());
    assert_eq!(editor.selection().first(), Some(&solid));
    editor.toggle_ask()?;
    assert!(editor.take_scene_edits().is_empty());
    editor.show_find()?;
    assert_eq!(
        editor
            .workspace_context()
            .get("panel")
            .and_then(Value::as_str),
        Some("find")
    );
    editor.run("settings")?;
    assert!(editor.take_settings());
    assert!(!editor.take_settings());
    Ok(())
}

#[test]
fn embedded_gizmo_capture_does_not_start_a_second_drag_and_escape_reverts_it() -> Result<(), String>
{
    let mut editor = Editor::embedded();
    editor.open_demo();
    let light = editor.scene().light_handle(0).ok_or("missing lamp")?;
    editor.look_from(genos_scene::Vec3::new(0., 2., 5.), 0., 0.);
    pointer(&mut editor, 640., 360., true)?;
    assert_eq!(editor.take_picture_press(), Some(light));
    pointer(&mut editor, 640., 360., false)?;
    click(&mut editor, |a| matches!(a, Act::Gizmo("translate")))?;
    assert!(editor.handles_escape());
    let [x, y] = editor
        .gizmo_handle_pixel("translate.x")
        .ok_or("missing X")?;
    let start = editor.scene().local_transform(light);
    pointer(&mut editor, x, y, true)?;
    assert!(editor.pointer_captured());
    assert!(editor.take_picture_press().is_none());
    pointer(&mut editor, x + 45., y, true)?;
    assert_ne!(editor.scene().local_transform(light), start);
    editor.cancel_interaction()?;
    assert_eq!(editor.scene().local_transform(light), start);
    assert!(!editor.pointer_captured());
    assert!(editor.take_scene_edits().is_empty());
    editor.drag_gizmo([x, y], [x + 45., y])?;
    assert!(!editor.take_scene_edits().is_empty());
    let moved = editor.scene().local_transform(light);
    click(&mut editor, |a| matches!(a, Act::Command("undo")))?;
    assert_eq!(editor.take_history(), Some("undo"));
    assert!(editor.take_history().is_none());
    assert_eq!(editor.scene().local_transform(light), moved);
    Ok(())
}
