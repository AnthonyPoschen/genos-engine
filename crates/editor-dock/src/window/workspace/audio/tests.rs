mod walkthrough;

use super::super::controls::Act;
use super::{Editor, EditorInput, Recording};
use crate::EditorKey;
use genos_json::{int, object, parse, Value};
use std::process::Command;
use std::time::{Duration, Instant};

fn live_source() -> Command {
    let mut command = Command::new("/usr/bin/sh");
    command.args([
        "-c",
        r"printf '\001\377\000\001'; /usr/bin/head -c 31996 /dev/zero; exec /usr/bin/tail -f /dev/null",
    ]);
    command
}

fn position(editor: &Editor, target: fn(&Act) -> bool) -> Result<EditorInput, String> {
    let (r, _) = editor
        .workspace_frame()
        .hits
        .into_iter()
        .find(|(_, act)| target(act))
        .ok_or("missing Ask control")?;
    Ok(EditorInput {
        x: r.x + r.w * 0.5,
        y: r.y + r.h * 0.5,
        buttons: [true, false, false],
        ..EditorInput::default()
    })
}

fn click(
    editor: &mut Editor,
    target: fn(&Act) -> bool,
    source: fn() -> Command,
) -> Result<(), String> {
    let mut input = position(editor, target)?;
    let result = editor.input_with_microphone(&input, source);
    input.buttons[0] = false;
    editor.input_with_microphone(&input, source)?;
    result
}

fn key(editor: &mut Editor, key: EditorKey) -> Result<(), String> {
    let input = EditorInput {
        keys: vec![key],
        ..EditorInput::default()
    };
    editor.input_with_microphone(&input, live_source)
}

fn recording(editor: &mut Editor) -> Result<Value, String> {
    editor
        .agent_context(&object([]))?
        .get("recording")
        .cloned()
        .ok_or_else(|| "missing recording state".into())
}

fn wait_for(editor: &mut Editor, field: &str, expected: &Value) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        editor.input_with_microphone(&EditorInput::default(), live_source)?;
        let state = recording(editor)?;
        if state.get(field) == Some(expected) {
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err(format!("expected {field}={expected:?}, got {state:?}"));
        }
        std::thread::yield_now();
    }
}

fn start(editor: &mut Editor) -> Result<u32, String> {
    editor.run("ask")?;
    click(editor, |a| matches!(a, Act::Record), live_source)?;
    wait_for(editor, "duration_ms", &int(1000))?;
    let Recording::Active(capture) = &editor.workspace.recording else {
        return Err("recorder closed early".into());
    };
    Ok(capture.child.id())
}

fn reaped(pid: u32) {
    assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
}

fn read(editor: &mut Editor, args: &str) -> Result<Value, String> {
    editor.agent_context(&parse(args)?)
}

fn first_request(context: &Value) -> Result<&Value, String> {
    context
        .get("requests")
        .and_then(Value::as_array)
        .and_then(|rs| rs.first())
        .ok_or_else(|| "missing request".into())
}

#[test]
fn the_send_arrow_requires_a_draft_and_submits_wrapped_text() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.set_viewport([360., 480.]);
    editor.run("ask")?;
    let arrow = |a: &Act| matches!(a, Act::Send);
    assert!(position(&editor, arrow).is_err());
    let text = "Please move this lamp closer to the window.";
    for ch in text.chars() {
        key(&mut editor, EditorKey::Char(ch))?;
    }
    let mic = position(&editor, |a| matches!(a, Act::Record))?;
    let send = position(&editor, arrow)?;
    assert!(send.x > mic.x && (send.y - mic.y).abs() < 1.);
    click(&mut editor, arrow, live_source)?;
    let context = read(&mut editor, "{}")?;
    let request = first_request(&context)?;
    assert_eq!(request.get("text").and_then(Value::as_str), Some(text));
    assert!(request.get("audio").is_none_or(Value::is_null));
    Ok(())
}

#[test]
fn only_window_clicks_can_record_and_queue_audio() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.run("ask")?;
    let p = position(&editor, |a| matches!(a, Act::Record))?;
    let command = format!(r#"{{"do":"pointer","x":{},"y":{},"down":true}}"#, p.x, p.y);
    assert!(editor.drive(&command).is_err());
    editor.input(&EditorInput::default())?;
    assert_eq!(
        recording(&mut editor)?.get("state"),
        Some(&genos_json::string("idle"))
    );
    let pid = start(&mut editor)?;
    assert!(key(&mut editor, EditorKey::Enter).is_err());
    click(
        &mut editor,
        |a| matches!(a, Act::StopRecording),
        live_source,
    )?;
    reaped(pid);
    assert!(read(&mut editor, r#"{"audio":1}"#).is_err());
    assert!(editor.drive(r#"{"do":"ask","text":"send it"}"#).is_err());
    click(&mut editor, |a| matches!(a, Act::Send), live_source)?;
    let context = read(&mut editor, "{}")?;
    let request = first_request(&context)?;
    assert_eq!(request.get("text").and_then(Value::as_str), Some(""));
    assert_eq!(
        request.get("audio"),
        Some(&parse(
            r#"{"mime_type":"audio/wav","sample_rate_hz":16000,"channels":1,"duration_ms":1000,"bytes":32044}"#
        )?)
    );
    for invalid in [
        r#"{"audio":1,"offset":-1}"#,
        r#"{"audio":1,"offset":32044}"#,
        r#"{"ack":1,"audio":1}"#,
        r#"{"offset":0}"#,
    ] {
        assert!(read(&mut editor, invalid).is_err());
    }
    let first = read(&mut editor, r#"{"audio":1}"#)?;
    let offset = first
        .get("next_offset")
        .and_then(Value::as_i64)
        .ok_or("missing next offset")?;
    let last = editor.agent_context(&object([("audio", int(1)), ("offset", int(offset))]))?;
    assert_eq!(last.get("next_offset"), Some(&Value::Null));
    let mut encoded = String::new();
    for response in [first, last] {
        encoded.push_str(
            response
                .get("data_base64")
                .and_then(Value::as_str)
                .ok_or("missing WAV data")?,
        );
    }
    let header_and_samples = "UklGRiR9AABXQVZFZm10IBAAAAABAAEAgD4AAAB9AAACABAAZGF0YQB9AAAB/wAB";
    assert!(encoded.starts_with(header_and_samples));
    let silence = encoded[header_and_samples.len()..]
        .strip_suffix("==")
        .ok_or("missing padding")?;
    assert_eq!(silence.len(), 42_662);
    assert!(silence.bytes().all(|byte| byte == b'A'));
    read(&mut editor, r#"{"ack":1}"#)?;
    assert!(read(&mut editor, r#"{"audio":1}"#).is_err());
    Ok(())
}

#[test]
fn cancelling_recording_or_removing_an_attachment_preserves_text() -> Result<(), String> {
    let mut editor = Editor::workspace();
    let pid = start(&mut editor)?;
    key(&mut editor, EditorKey::Char('A'))?;
    click(
        &mut editor,
        |a| matches!(a, Act::RemoveRecording),
        live_source,
    )?;
    reaped(pid);
    click(&mut editor, |a| matches!(a, Act::Record), live_source)?;
    wait_for(&mut editor, "duration_ms", &int(1000))?;
    click(
        &mut editor,
        |a| matches!(a, Act::StopRecording),
        live_source,
    )?;
    click(
        &mut editor,
        |a| matches!(a, Act::RemoveRecording),
        live_source,
    )?;
    key(&mut editor, EditorKey::Enter)?;
    let context = read(&mut editor, "{}")?;
    let request = first_request(&context)?;
    assert_eq!(request.get("text").and_then(Value::as_str), Some("A"));
    assert!(request.get("audio").is_none());
    assert!(read(&mut editor, r#"{"audio":1}"#).is_err());
    Ok(())
}

#[test]
fn losing_focus_leaving_ask_and_quitting_reap_the_recorder() -> Result<(), String> {
    let mut editor = Editor::workspace();
    let pid = start(&mut editor)?;
    editor.cancel_recording();
    reaped(pid);
    let pid = start(&mut editor)?;
    key(&mut editor, EditorKey::Clear)?;
    reaped(pid);
    let pid = start(&mut editor)?;
    drop(editor);
    reaped(pid);
    Ok(())
}

#[test]
fn device_failure_allows_retry_and_the_limit_stops_capture_before_queueing() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.run("ask")?;
    click(
        &mut editor,
        |a| matches!(a, Act::Record),
        || Command::new("/usr/bin/false"),
    )?;
    wait_for(&mut editor, "state", &genos_json::string("error"))?;
    key(&mut editor, EditorKey::Char('B'))?;
    click(
        &mut editor,
        |a| matches!(a, Act::Record),
        || Command::new("/usr/bin/yes"),
    )?;
    wait_for(&mut editor, "state", &genos_json::string("ready"))?;
    assert!(read(&mut editor, r#"{"audio":1}"#).is_err());
    key(&mut editor, EditorKey::Enter)?;
    let context = read(&mut editor, "{}")?;
    let request = first_request(&context)?;
    assert_eq!(request.get("text").and_then(Value::as_str), Some("B"));
    let metadata = request.get("audio").ok_or("missing audio")?;
    assert_eq!(metadata.get("duration_ms"), Some(&int(60000)));
    assert_eq!(metadata.get("bytes"), Some(&int(1_920_044)));
    editor.run("ask")?;
    click(&mut editor, |a| matches!(a, Act::Cancel(1)), live_source)?;
    assert!(read(&mut editor, r#"{"audio":1}"#).is_err());
    Ok(())
}

#[test]
fn a_full_audio_queue_frees_only_the_acknowledged_slot() -> Result<(), String> {
    let mut editor = Editor::workspace();
    for _ in 0..4 {
        start(&mut editor)?;
        click(
            &mut editor,
            |a| matches!(a, Act::StopRecording),
            live_source,
        )?;
        key(&mut editor, EditorKey::Enter)?;
    }
    editor.run("ask")?;
    assert!(click(&mut editor, |a| matches!(a, Act::Record), live_source).is_err());
    read(&mut editor, r#"{"ack":2}"#)?;
    assert!(read(&mut editor, r#"{"audio":2}"#).is_err());
    read(&mut editor, r#"{"audio":3}"#)?;
    start(&mut editor)?;
    key(&mut editor, EditorKey::Clear)?;
    Ok(())
}

#[test]
fn embedded_walkthrough_stays_private_until_sent_and_follows_the_project_queue(
) -> Result<(), String> {
    let mut inbox = crate::AskInbox::default();
    let mut editor = Editor::embedded();
    editor.set_viewport([1280., 720.]);
    editor.set_scene_name("studio");
    editor.toggle_ask()?;
    assert!(editor.handles_escape());
    click(&mut editor, |a| matches!(a, Act::Record), live_source)?;
    wait_for(&mut editor, "duration_ms", &int(1000))?;
    assert!(editor.recording_active());
    click(
        &mut editor,
        |a| matches!(a, Act::StopRecording),
        live_source,
    )?;
    editor.swap_inbox(&mut inbox);
    assert!(!inbox.has_audio());
    let audio = object([("audio", int(1))]);
    assert!(inbox.request_context(&audio).is_err());
    editor.swap_inbox(&mut inbox);
    click(&mut editor, |a| matches!(a, Act::Send), live_source)?;
    editor.swap_inbox(&mut inbox);
    editor.close_ask();
    drop(editor);

    assert!(inbox.has_audio());
    let chunk = inbox.request_context(&audio)?;
    assert_eq!(chunk.get("bytes"), Some(&int(32044)));
    let events = object([("events", int(1))]);
    assert_eq!(inbox.request_context(&events)?.get("count"), Some(&int(2)));
    let mut reopened = Editor::embedded();
    reopened.set_viewport([1280., 720.]);
    reopened.swap_inbox(&mut inbox);
    reopened.toggle_ask()?;
    assert_eq!(reopened.ask_count(), 1);
    click(&mut reopened, |a| matches!(a, Act::Cancel(1)), live_source)?;
    reopened.swap_inbox(&mut inbox);
    assert!(!inbox.has_audio());
    assert!(inbox.request_context(&audio).is_err());
    assert!(inbox.request_context(&events).is_err());
    Ok(())
}
