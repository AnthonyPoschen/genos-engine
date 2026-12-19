use super::Editor;
use genos_json::{array, bool as flag, int, object, string, Value};
use std::time::{Duration, Instant};

fn register(editor: &mut Editor, name: &str, listening: bool) -> Result<Value, String> {
    editor
        .agent_context(&object([
            ("register", string(name)),
            ("listening", flag(listening)),
        ]))?
        .get("agent")
        .cloned()
        .ok_or("registration returned no agent id".into())
}

fn roster(context: &Value) -> Result<&Value, String> {
    context.get("agents").ok_or("missing roster".into())
}

fn request(context: &Value) -> Result<&Value, String> {
    context
        .get("requests")
        .and_then(Value::as_array)
        .and_then(|queue| queue.first())
        .ok_or("missing request".into())
}

#[test]
fn polling_distinguishes_listeners_from_idle_clients_across_scenes() -> Result<(), String> {
    let mut editor = Editor::workspace();
    let initial = editor.agent_context(&object([]))?;
    assert_eq!(roster(&initial)?.get("connected"), Some(&int(0)));
    let first = register(&mut editor, "Ada", true)?;
    let second = register(&mut editor, "Sky", false)?;
    assert_ne!(first, second);
    editor.open_demo();
    let current = editor.agent_context(&object([("agent", first.clone())]))?;
    let agents = roster(&current)?;
    assert_eq!(agents.get("connected"), Some(&int(2)));
    assert_eq!(agents.get("listening"), Some(&int(1)));
    assert_eq!(
        agents.get("clients"),
        Some(&array(vec![
            object([("name", string("Ada")), ("listening", flag(true))]),
            object([("name", string("Sky")), ("listening", flag(false))]),
        ]))
    );
    assert!(current.get("agent").is_none());
    let resumed = editor.agent_context(&object([("agent", second), ("listening", flag(true))]))?;
    assert_eq!(roster(&resumed)?.get("listening"), Some(&int(2)));
    let gone = editor.agent_context(&object([
        ("agent", first.clone()),
        ("disconnect", flag(true)),
    ]))?;
    assert_eq!(roster(&gone)?.get("connected"), Some(&int(1)));
    assert!(editor.agent_context(&object([("agent", first)])).is_err());
    Ok(())
}

#[test]
fn claim_is_exclusive_until_release_disconnect_or_ack() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.drive(r#"{"do":"ask","text":"Look at this"}"#)?;
    let first = register(&mut editor, "Ada", true)?;
    let second = register(&mut editor, "Sky", true)?;
    let claim = |agent: &Value| object([("agent", agent.clone()), ("claim", int(1))]);
    let held = editor.agent_context(&claim(&first))?;
    assert_eq!(request(&held)?.get("claimed_by"), Some(&string("Ada")));
    for key in ["claim", "release", "ack"] {
        let other = object([("agent", second.clone()), (key, int(1))]);
        assert!(
            editor.agent_context(&other).is_err(),
            "{key} stole Ada's request"
        );
    }
    assert!(editor.agent_context(&object([("ack", int(1))])).is_err());
    let released =
        editor.agent_context(&object([("agent", first.clone()), ("release", int(1))]))?;
    assert_eq!(request(&released)?.get("claimed_by"), Some(&Value::Null));
    let held = editor.agent_context(&claim(&second))?;
    assert_eq!(request(&held)?.get("claimed_by"), Some(&string("Sky")));
    editor.agent_context(&object([("agent", second), ("disconnect", flag(true))]))?;
    let held = editor.agent_context(&claim(&first))?;
    assert_eq!(request(&held)?.get("text"), Some(&string("Look at this")));
    let done = editor.agent_context(&object([("agent", first), ("ack", int(1))]))?;
    assert_eq!(done.get("requests"), Some(&array(vec![])));
    Ok(())
}

#[test]
fn expiry_releases_work_even_before_the_next_poll() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.drive(r#"{"do":"ask","text":"Keep me queued"}"#)?;
    let token = register(&mut editor, "Ada", true)?;
    let held = editor.agent_context(&object([("agent", token.clone()), ("claim", int(1))]))?;
    assert_eq!(request(&held)?.get("claimed_by"), Some(&string("Ada")));
    editor
        .workspace
        .agents
        .expire(Instant::now() + Duration::from_secs(31));
    let idle = editor.workspace_json();
    assert_eq!(roster(&idle)?.get("connected"), Some(&int(0)));
    assert_eq!(request(&idle)?.get("claimed_by"), Some(&Value::Null));
    let stale = object([("agent", token), ("ack", int(1))]);
    assert!(editor.agent_context(&stale).is_err());
    let fresh = register(&mut editor, "Ada", true)?;
    let retry = editor.agent_context(&object([("agent", fresh), ("claim", int(1))]))?;
    assert_eq!(
        request(&retry)?.get("text"),
        Some(&string("Keep me queued"))
    );
    Ok(())
}

#[test]
fn invalid_registration_and_mixed_operations_leave_the_queue_unchanged() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.drive(r#"{"do":"ask","text":"Wait"}"#)?;
    let token = register(&mut editor, "Ada", true)?;
    for name in [
        "",
        " Ada",
        "Bad\nName",
        "ada",
        "This name is over thirty two characters long",
    ] {
        assert!(
            register(&mut editor, name, true).is_err(),
            "accepted {name:?}"
        );
    }
    let both = object([
        ("agent", token),
        ("ack", int(1)),
        ("listening", flag(false)),
    ]);
    assert!(editor.agent_context(&both).is_err());
    let pending = editor.agent_context(&object([]))?;
    assert_eq!(roster(&pending)?.get("connected"), Some(&int(1)));
    assert_eq!(roster(&pending)?.get("listening"), Some(&int(1)));
    assert_eq!(request(&pending)?.get("text"), Some(&string("Wait")));
    Ok(())
}

#[test]
fn narrow_ask_can_page_through_all_clients_without_changing_listening_state() -> Result<(), String>
{
    use super::Act;
    use crate::EditorInput;
    let mut editor = Editor::workspace();
    editor.set_viewport([360., 480.]);
    editor.run("ask")?;
    for i in 1..=16 {
        register(&mut editor, &format!("Designer {i}"), i % 2 == 0)?;
    }
    let mut seen = 0;
    for _ in 0..32 {
        let (area, _) = editor
            .workspace_frame()
            .hits
            .into_iter()
            .find(|(_, a)| matches!(a, Act::AgentPage(_)))
            .ok_or("missing roster pager")?;
        let mut input = EditorInput {
            x: area.x + 12.,
            y: area.y + 12.,
            buttons: [true, false, false],
            ..EditorInput::default()
        };
        editor.input(&input)?;
        input.buttons[0] = false;
        editor.input(&input)?;
        seen += 1;
        if editor.workspace.agent_page == 0 {
            break;
        }
    }
    assert!(seen > 1 && seen < 32);
    let ctx = editor.agent_context(&object([]))?;
    assert_eq!(roster(&ctx)?.get("listening"), Some(&int(8)));
    assert_eq!(roster(&ctx)?.get("connected"), Some(&int(16)));
    Ok(())
}
