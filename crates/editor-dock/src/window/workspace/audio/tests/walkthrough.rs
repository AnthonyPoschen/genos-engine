use super::{
    click, first_request, key, live_source, read, recording, wait_for, Act, Command, Editor,
    EditorInput, EditorKey, Value,
};
use genos_json::{int, string};
use std::{fs, path::PathBuf};

fn demo() -> Editor {
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_scene_name("room");
    editor.set_viewport([1280., 720.]);
    editor.set_camera(genos_scene::Vec3::new(0., 2., 0.), 0., 0., 5.);
    editor
}

fn toolbar(editor: &mut Editor, source: fn() -> Command) -> Result<(), String> {
    click(editor, |a| matches!(a, Act::AskScene), source)?;
    click(editor, |a| matches!(a, Act::Record), source)?;
    assert_eq!(read(editor, "{}")?.get("panel"), Some(&string("viewport")));
    Ok(())
}

#[test]
fn settings_keep_the_recorder_visible_and_a_new_scene_drops_the_draft() -> Result<(), String> {
    let mut editor = demo();
    toolbar(&mut editor, live_source)?;
    wait_for(&mut editor, "duration_ms", &int(1000))?;
    click(
        &mut editor,
        |a| matches!(a, Act::Show("settings")),
        live_source,
    )?;
    let hits = editor.workspace_frame().hits;
    assert!(hits.iter().any(|(_, a)| matches!(a, Act::StopRecording)));
    assert!(!hits
        .iter()
        .any(|(_, a)| matches!(a, Act::Meshes)));
    editor.open_demo();
    assert_eq!(recording(&mut editor)?.get("state"), Some(&string("idle")));
    assert!(read(&mut editor, r#"{"events":1}"#).is_err());
    Ok(())
}

fn center(editor: &mut Editor) -> Result<(), String> {
    for down in [true, false] {
        editor.input_with_microphone(
            &EditorInput {
                x: 640.,
                y: 360.,
                buttons: [down, false, false],
                ..EditorInput::default()
            },
            live_source,
        )?;
    }
    Ok(())
}

fn events(page: &Value) -> Result<&[Value], String> {
    page.get("events")
        .and_then(Value::as_array)
        .ok_or_else(|| "no events".into())
}

// The fixture delivers 250 ms of PCM, waits for the first selection, then delivers another 750 ms.
fn signal_file() -> PathBuf {
    std::env::temp_dir().join(format!("genos-walkthrough-{}", std::process::id()))
}
fn stepped_source() -> Command {
    let mut cmd = Command::new("/usr/bin/sh");
    cmd.args([
        "-c",
        r#"/usr/bin/head -c 8000 /dev/zero
        until test -f "$1"; do /usr/bin/sleep 0.01; done
        /usr/bin/head -c 24000 /dev/zero
        exec /usr/bin/tail -f /dev/null"#,
        "test",
    ])
    .arg(signal_file());
    cmd
}

fn drag_source() -> Command {
    let mut cmd = Command::new("/usr/bin/tail");
    cmd.args(["-c", "+1", "-f", "-s", "0.01"])
        .arg(signal_file().with_extension("pcm"));
    cmd
}

#[test]
fn a_held_gizmo_reports_its_position_each_second_until_release() -> Result<(), String> {
    let mut editor = demo();
    editor.set_camera(genos_scene::Vec3::new(0., 2., 0.), -1.5, 0., 5.);
    let path = signal_file().with_extension("pcm");
    let pcm = fs::File::create_new(&path).map_err(|e| e.to_string())?;
    let advance = |ms: u64| pcm.set_len(ms * 32).map_err(|e| e.to_string());
    advance(250)?;
    toolbar(&mut editor, drag_source)?;
    wait_for(&mut editor, "duration_ms", &int(250))?;
    fs::remove_file(path).map_err(|e| e.to_string())?;
    center(&mut editor)?;
    key(&mut editor, EditorKey::Move)?;
    let light = editor.scene().light_handle(0).ok_or("light")?;
    let id = string(format!("{}:{}", light.index(), light.generation()));
    let [x, y] = editor.gizmo_handle_pixel("translate.z").ok_or("Z handle")?;
    let mut input = EditorInput {
        x,
        y,
        buttons: [true, false, false],
        ..EditorInput::default()
    };
    editor.input_with_microphone(&input, live_source)?;
    let mut positions = vec![0.0];
    for (ms, dx) in [(1240, 20.), (1250, 60.), (2250, -40.), (3250, -40.)] {
        advance(ms)?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while recording(&mut editor)?.get("duration_ms").and_then(Value::as_u64) != Some(ms) {
            if std::time::Instant::now() > deadline {
                return Err(format!("microphone never reached {ms} ms"));
            }
            std::thread::yield_now();
        }
        input.x = x + dx;
        for _ in 0..4 {
            editor.input_with_microphone(&input, live_source)?;
        }
        assert!(editor.take_scene_edits().is_empty());
        if ms != 1240 {
            positions.push(f64::from(editor.scene().light_translation(0).z));
        }
    }
    assert!(positions[1] * positions[2] < 0.0, "expected a reversal {positions:?}");
    input.x = x + 10.;
    editor.input_with_microphone(&input, live_source)?;
    positions.push(f64::from(editor.scene().light_translation(0).z));
    input.buttons[0] = false;
    editor.input_with_microphone(&input, live_source)?;
    assert_eq!(editor.take_scene_edits().lines().len(), 1);
    click(&mut editor, |a| matches!(a, Act::StopRecording), live_source)?;
    click(&mut editor, |a| matches!(a, Act::Send), live_source)?;
    let page = read(&mut editor, r#"{"events":1}"#)?;
    let rows = events(&page)?;
    let drag: Vec<_> = rows.iter().filter(|e| e.get("drag").is_some()).collect();
    assert_eq!(drag.len(), 5);
    for (event, (ms, phase)) in drag.iter().zip([
        (250, "start"),
        (1250, "held"),
        (2250, "held"),
        (3250, "held"),
        (3250, "end"),
    ]) {
        assert_eq!(event.get("at_ms"), Some(&int(ms)));
        assert_eq!(event.get("drag"), Some(&string(phase)));
        assert_eq!(event.get("action"), Some(&string("translate.z")));
        assert_eq!(event.get("target_id"), Some(&id));
    }
    for (event, z) in drag.iter().zip(positions) {
        let xyz = event.get("position").and_then(Value::as_array).ok_or("no position")?;
        assert_eq!(xyz.iter().filter_map(Value::as_f64).collect::<Vec<_>>(), [0., 2., z]);
    }
    assert_eq!(rows.iter().filter(|e| e.get("changes").is_some()).count(), 1);
    assert_eq!(drag[4].get("type"), Some(&string("edit")));
    editor.run("undo")?;
    assert_eq!(editor.scene().light_translation(0).z.to_bits(), 0.0_f32.to_bits());
    Ok(())
}

#[test]
fn clicks_are_ordered_by_audio_samples_and_only_sent_with_the_clip() -> Result<(), String> {
    let mut editor = demo();
    toolbar(&mut editor, stepped_source)?;
    assert_eq!(
        recording(&mut editor)?.get("scope"),
        Some(&string("walkthrough"))
    );
    wait_for(&mut editor, "duration_ms", &int(250))?;
    center(&mut editor)?;
    click(
        &mut editor,
        |a| matches!(a, Act::Show("inspect")),
        live_source,
    )?;
    fs::write(signal_file(), []).map_err(|e| e.to_string())?;
    let result = wait_for(&mut editor, "duration_ms", &int(1000));
    fs::remove_file(signal_file()).map_err(|e| e.to_string())?;
    result?;
    key(&mut editor, EditorKey::Clear)?;
    key(&mut editor, EditorKey::Clear)?;
    assert_eq!(editor.selection(), vec![]);
    click(&mut editor, |a| matches!(a, Act::Show("find")), live_source)?;
    for ch in "wall".chars() {
        key(&mut editor, EditorKey::Char(ch))?;
    }
    key(&mut editor, EditorKey::Enter)?;
    assert_eq!(
        editor.selection(),
        [editor.scene().wall_handle(0).ok_or("wall")?]
    );
    assert!(read(&mut editor, r#"{"events":1}"#).is_err());
    click(
        &mut editor,
        |a| matches!(a, Act::StopRecording),
        live_source,
    )?;
    assert_eq!(read(&mut editor, "{}")?.get("panel"), Some(&string("ask")));
    assert!(read(&mut editor, r#"{"events":1}"#).is_err());
    click(&mut editor, |a| matches!(a, Act::Send), live_source)?;
    let context = read(&mut editor, "{}")?;
    let request = first_request(&context)?;
    assert_eq!(request.get("selection"), Some(&Value::Array(vec![])));
    assert_eq!(
        request.get("audio").and_then(|a| a.get("duration_ms")),
        Some(&int(1000))
    );
    let query = request
        .get("timeline")
        .and_then(|t| t.get("read"))
        .ok_or("missing timeline")?;
    let page = editor.agent_context(query)?;
    let records = events(&page)?;
    assert_eq!(records[0].get("at_ms"), Some(&int(0)));
    let subjects = records
        .iter()
        .filter(|r| r.get("type") == Some(&string("selection")))
        .map(|r| {
            (
                r.get("at_ms").and_then(Value::as_i64),
                r.get("selection")
                    .and_then(Value::as_array)
                    .and_then(|s| s.first())
                    .and_then(|s| s.get("name"))
                    .and_then(Value::as_str),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        subjects,
        [
            (Some(250), Some("Light 1")),
            (Some(1000), None),
            (Some(1000), Some("Wall 1"))
        ]
    );
    assert!(records
        .iter()
        .any(|r| r.get("panel") == Some(&string("inspect")) && r.get("at_ms") == Some(&int(250))));
    assert_eq!(
        records.last().and_then(|r| r.get("type")),
        Some(&string("stop"))
    );
    assert_eq!(
        records.last().and_then(|r| r.get("at_ms")),
        Some(&int(1000))
    );
    assert!(!genos_json::encode(&page).contains("\"query\""));
    for bad in [
        r#"{"events":1,"audio":1}"#,
        r#"{"events":1,"offset":-1}"#,
        r#"{"events":1,"offset":999}"#,
    ] {
        assert!(read(&mut editor, bad).is_err());
    }
    read(&mut editor, r#"{"ack":1}"#)?;
    assert!(editor.agent_context(query).is_err());
    assert!(read(&mut editor, r#"{"audio":1}"#).is_err());
    Ok(())
}

#[test]
fn selection_card_mic_stays_bound_and_does_not_collect_interactions() -> Result<(), String> {
    use super::super::super::pins::Action;
    let mut editor = demo();
    editor.drive(r#"{"do":"select_name","name":"Wall 1"}"#)?;
    click(
        &mut editor,
        |a| matches!(a, Act::Panel(_, Action::Pin(_))),
        live_source,
    )?;
    center(&mut editor)?;
    click(&mut editor, |a| matches!(a, Act::Show("ask")), live_source)?;
    click(&mut editor, |a| matches!(a, Act::Record), live_source)?;
    assert_eq!(
        recording(&mut editor)?.get("scope"),
        Some(&string("subject"))
    );
    wait_for(&mut editor, "duration_ms", &int(1000))?;
    assert_eq!(read(&mut editor, "{}")?.get("panel"), Some(&string("ask")));
    assert!(editor
        .drive(r#"{"do":"select_name","name":"Wall 1"}"#)
        .is_err());
    click(
        &mut editor,
        |a| matches!(a, Act::StopRecording),
        live_source,
    )?;
    click(&mut editor, |a| matches!(a, Act::Send), live_source)?;
    let ctx = read(&mut editor, "{}")?;
    let request = first_request(&ctx)?;
    assert_eq!(request.get("selection"), ctx.get("selection"));
    let pins = request
        .get("pinned_panels")
        .and_then(Value::as_array)
        .ok_or("missing comparison group")?;
    assert_eq!(pins.len(), 1);
    assert_eq!(pins[0].get("name"), Some(&string("Wall 1")));
    assert!(request.get("timeline").is_none());
    assert!(read(&mut editor, r#"{"events":1}"#).is_err());
    Ok(())
}

#[test]
fn stopping_during_a_preview_waits_for_the_author_then_offers_the_draft() -> Result<(), String> {
    let mut editor = demo();
    center(&mut editor)?;
    toolbar(&mut editor, live_source)?;
    wait_for(&mut editor, "duration_ms", &int(1000))?;
    click(&mut editor, |a| matches!(a, Act::Start(_)), live_source)?;
    click(&mut editor, |a| matches!(a, Act::Adjust(_)), live_source)?;
    click(
        &mut editor,
        |a| matches!(a, Act::StopRecording),
        live_source,
    )?;
    assert!(editor.previewing());
    assert_eq!(recording(&mut editor)?.get("state"), Some(&string("ready")));
    click(
        &mut editor,
        |a| matches!(a, Act::Finish(false)),
        live_source,
    )?;
    assert_eq!(read(&mut editor, "{}")?.get("panel"), Some(&string("ask")));
    click(&mut editor, |a| matches!(a, Act::Send), live_source)?;
    let page = read(&mut editor, r#"{"events":1}"#)?;
    assert!(events(&page)?
        .iter()
        .any(|e| e.get("action") == Some(&string("brightness"))));
    assert!(events(&page)?.iter().any(|e| e
        .get("changes")
        .and_then(Value::as_array)
        .is_some_and(|lines| !lines.is_empty())));
    assert_eq!(
        events(&page)?.last().and_then(|e| e.get("panel")),
        Some(&string("preview"))
    );
    Ok(())
}

#[test]
fn choosing_an_asset_records_its_path_independently_of_scene_objects() -> Result<(), String> {
    let mut editor = demo();
    let root = std::env::temp_dir().join(format!("genos-audio-assets-{}", std::process::id()));
    fs::create_dir(&root).map_err(|e| e.to_string())?;
    fs::create_dir(root.join("assets")).map_err(|e| e.to_string())?;
    fs::write(root.join("assets/tree.glb"), []).map_err(|e| e.to_string())?;
    editor.set_assets_root(&root);
    toolbar(&mut editor, live_source)?;
    wait_for(&mut editor, "duration_ms", &int(1000))?;
    key(&mut editor, EditorKey::Find)?;
    key(&mut editor, EditorKey::Right)?;
    key(&mut editor, EditorKey::Enter)?;
    fs::remove_dir_all(root).map_err(|e| e.to_string())?;
    click(
        &mut editor,
        |a| matches!(a, Act::StopRecording),
        live_source,
    )?;
    key(&mut editor, EditorKey::Enter)?;
    let context = read(&mut editor, "{}")?;
    assert_eq!(first_request(&context)?.get("asset"), Some(&Value::Null));
    let page = read(&mut editor, r#"{"events":1}"#)?;
    assert!(events(&page)?.iter().any(|e| {
        e.get("type") == Some(&string("selection"))
            && e.get("panel") == Some(&string("inspect"))
            && e.get("asset") == Some(&string("assets/tree.glb"))
            && e.get("selection") == Some(&Value::Array(vec![]))
    }));
    Ok(())
}

#[test]
fn discard_and_focus_loss_drop_the_timeline_before_a_text_request() -> Result<(), String> {
    let mut editor = demo();
    toolbar(&mut editor, live_source)?;
    center(&mut editor)?;
    editor.cancel_recording();
    assert_eq!(recording(&mut editor)?.get("state"), Some(&string("idle")));
    key(&mut editor, EditorKey::Char('a'))?;
    key(&mut editor, EditorKey::Enter)?;
    let ctx = read(&mut editor, "{}")?;
    let request = first_request(&ctx)?;
    assert!(request.get("timeline").is_none() && request.get("audio").is_none());
    assert_eq!(request.get("selection"), ctx.get("selection"));
    toolbar(&mut editor, live_source)?;
    click(
        &mut editor,
        |a| matches!(a, Act::RemoveRecording),
        live_source,
    )?;
    assert_eq!(recording(&mut editor)?.get("state"), Some(&string("idle")));
    Ok(())
}

#[test]
fn long_walkthrough_pages_preserve_camera_order_and_final_selection() -> Result<(), String> {
    let mut editor = demo();
    toolbar(&mut editor, live_source)?;
    wait_for(&mut editor, "duration_ms", &int(1000))?;
    editor.input_with_microphone(
        &EditorInput {
            x: 640.,
            y: 360.,
            wheel: 1.,
            ..EditorInput::default()
        },
        live_source,
    )?;
    for _ in 0..520 {
        key(&mut editor, EditorKey::Find)?;
    }
    center(&mut editor)?;
    assert_eq!(
        editor.selection(),
        [editor.scene().light_handle(0).ok_or("light")?]
    );
    click(
        &mut editor,
        |a| matches!(a, Act::StopRecording),
        live_source,
    )?;
    key(&mut editor, EditorKey::Enter)?;
    let mut offset = 0;
    loop {
        let page = read(&mut editor, &format!(r#"{{"events":1,"offset":{offset}}}"#))?;
        let rows = events(&page)?;
        assert_eq!(page.get("offset"), Some(&int(offset)));
        assert_eq!(page.get("count"), Some(&int(512)));
        assert!(page
            .get("omitted")
            .and_then(Value::as_i64)
            .is_some_and(|n| n > 0));
        if offset == 0 {
            assert_eq!(rows[1].get("type"), Some(&string("camera")));
            assert_ne!(rows[0].get("camera"), rows[1].get("camera"));
        }
        offset += i64::try_from(rows.len()).map_err(|e| e.to_string())?;
        if page.get("next_offset") == Some(&Value::Null) {
            let end = rows.last().ok_or("missing stop")?;
            assert_eq!(end.get("type"), Some(&string("stop")));
            assert_eq!(
                end.get("selection"),
                read(&mut editor, "{}")?.get("selection")
            );
            assert_eq!(offset, 512);
            break;
        }
        assert_eq!(page.get("next_offset"), Some(&int(offset)));
    }
    Ok(())
}

#[test]
fn automatic_stop_returns_a_private_draft_and_cancellation_removes_both_parts() -> Result<(), String>
{
    let mut editor = demo();
    click(&mut editor, |a| matches!(a, Act::AskScene), live_source)?;
    key(&mut editor, EditorKey::Char('A'))?;
    click(
        &mut editor,
        |a| matches!(a, Act::Record),
        || Command::new("/usr/bin/yes"),
    )?;
    wait_for(&mut editor, "state", &string("ready"))?;
    assert_eq!(read(&mut editor, "{}")?.get("panel"), Some(&string("ask")));
    assert!(read(&mut editor, r#"{"events":1}"#).is_err());
    key(&mut editor, EditorKey::Enter)?;
    let ctx = read(&mut editor, "{}")?;
    assert_eq!(first_request(&ctx)?.get("text"), Some(&string("A")));
    let page = read(&mut editor, r#"{"events":1}"#)?;
    assert_eq!(
        events(&page)?.last().and_then(|e| e.get("at_ms")),
        Some(&int(60000))
    );
    click(&mut editor, |a| matches!(a, Act::AskScene), live_source)?;
    click(&mut editor, |a| matches!(a, Act::Cancel(1)), live_source)?;
    assert!(read(&mut editor, r#"{"events":1}"#).is_err());
    assert!(read(&mut editor, r#"{"audio":1}"#).is_err());
    Ok(())
}

#[test]
fn toolbar_capture_keeps_the_composer_and_selection_controls_in_place() -> Result<(), String> {
    let mut editor = demo();
    center(&mut editor)?;
    let controls = |e: &Editor| -> Result<_, String> {
        let pos = super::position(e, |a| matches!(a, Act::Start(_)))?;
        let r = e.toolbar_ask_rect();
        Ok(([pos.x, pos.y], [r.x, r.y, r.w, r.h]))
    };
    let initial = controls(&editor)?;
    click(&mut editor, |a| matches!(a, Act::AskScene), live_source)?;
    let open = controls(&editor)?;
    assert_eq!(initial.0, open.0);
    let bar = super::position(&editor, |a| matches!(a, Act::AskScene))?;
    assert!(open.1[0] < bar.x && open.1[1] > bar.y && open.1[1] < bar.y + 60.);
    click(&mut editor, |a| matches!(a, Act::Record), live_source)?;
    wait_for(&mut editor, "duration_ms", &int(1000))?;
    assert_eq!(open, controls(&editor)?);
    let stop = super::position(&editor, |a| matches!(a, Act::StopRecording))?;
    assert!(editor.toolbar_ask_rect().contains(stop.x, stop.y));
    click(
        &mut editor,
        |a| matches!(a, Act::StopRecording),
        live_source,
    )?;
    assert_eq!(open, controls(&editor)?);
    let send = super::position(&editor, |a| matches!(a, Act::Send))?;
    assert_eq!([send.x, send.y], [stop.x, stop.y]);
    Ok(())
}

#[test]
fn moving_a_temporary_card_does_not_report_a_pin_change() -> Result<(), String> {
    use super::super::super::pins::Action;
    let mut editor = demo();
    center(&mut editor)?;
    toolbar(&mut editor, live_source)?;
    wait_for(&mut editor, "duration_ms", &int(1000))?;
    let mut press = super::position(&editor, |a| matches!(a, Act::Panel(_, Action::Reposition(..))))?;
    editor.input_with_microphone(&press, live_source)?;
    press.x += 100.;
    press.buttons[0] = false;
    editor.input_with_microphone(&press, live_source)?;
    click(&mut editor, |a| matches!(a, Act::StopRecording), live_source)?;
    click(&mut editor, |a| matches!(a, Act::Send), live_source)?;
    let page = read(&mut editor, r#"{"events":1}"#)?;
    let records = events(&page)?;
    assert!(records.iter().any(|item| item.get("action") == Some(&string("position panel"))));
    assert!(!records.iter().any(|item| item.get("type") == Some(&string("pins"))));
    Ok(())
}

#[test]
fn walkthrough_preserves_all_open_pins_and_identifies_the_adjusted_light() -> Result<(), String> {
    use super::super::super::pins::Action;
    let mut editor = demo();
    let mut scene = editor.scene().clone();
    let mut second = scene.light_at(0).ok_or("missing lamp")?.clone();
    second.position.x = -2.;
    scene.push_light(second);
    editor.open_scene(scene);
    for i in 0..2 {
        editor.select(editor.scene().light_handle(i).ok_or("lamp")?)?;
        click(
            &mut editor,
            |a| matches!(a, Act::Panel(_, Action::Pin(_))),
            live_source,
        )?;
    }
    toolbar(&mut editor, live_source)?;
    wait_for(&mut editor, "duration_ms", &int(1000))?;
    click(
        &mut editor,
        |a| matches!(a, Act::Panel(_, Action::Start(_))),
        live_source,
    )?;
    click(
        &mut editor,
        |a| matches!(a,Act::Panel(_,Action::Adjust(t)) if t.field=="brightness"),
        live_source,
    )?;
    let _ = editor.take_scene_edits();
    click(
        &mut editor,
        |a| matches!(a, Act::Panel(_, Action::Unpin)),
        live_source,
    )?;
    click(
        &mut editor,
        |a| matches!(a, Act::StopRecording),
        live_source,
    )?;
    click(&mut editor, |a| matches!(a, Act::Send), live_source)?;
    click(
        &mut editor,
        |a| matches!(a, Act::Panel(_, Action::Close)),
        live_source,
    )?;
    let page = read(&mut editor, r#"{"events":1}"#)?;
    let records = events(&page)?;
    let pins = |i: usize| {
        records[i]
            .get("pinned_panels")
            .and_then(Value::as_array)
            .ok_or("missing pins")
    };
    let start = pins(0)?;
    assert_eq!(start.len(), 2);
    assert_eq!(start[0].get("name"), Some(&string("Light 1")));
    assert_eq!(start[1].get("name"), Some(&string("Light 2")));
    let turn = records
        .iter()
        .position(|item| item.get("action") == Some(&string("brightness")))
        .ok_or("no adjustment")?;
    assert_eq!(records[turn].get("target_id"), start[0].get("id"));
    assert_eq!(records[turn].get("selection_count"), Some(&int(1)));
    assert_eq!(pins(turn)?.len(), 2);
    assert_eq!(pins(records.len() - 1)?.len(), 1);
    assert_eq!(pins(records.len() - 1)?[0].get("id"), start[0].get("id"));
    assert!(records
        .iter()
        .any(|item| item.get("action") == Some(&string("unpin panel"))
            && item.get("target_id") == start[1].get("id")));
    Ok(())
}
