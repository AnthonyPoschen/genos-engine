//! Additive planning batches scoped to a selected project's saved terrain groups.
use super::{json, object, string, wire, Project, Value};
use genos_editor_dock::Editor;

pub(super) fn call(project: &Project, params: &Value) -> Result<Value, String> {
    project.verify()?;
    let args = params.get("arguments").ok_or("Missing cell plan")?;
    let scene = wire::text(args, "scene")?;
    let (path, groups) = Editor::saved_cell_plan(&project.root, &scene)?;
    let action = wire::text(args, "action")?;
    if action == "read" {
        return Ok(object([("scene", string(scene)), ("groups", groups)]));
    }
    let apply = match action.as_str() {
        "preview" => false,
        "apply" => true,
        _ => return Err("Expected read, preview or apply".into()),
    };
    let changes = args
        .get("changes")
        .ok_or("Missing subgroup or note changes")?;
    let previous = json::encode(&groups);
    let request = json::encode(&json::array(vec![string(&scene), groups, changes.clone()]));
    let preview = genos_load::hex(&genos_load::sha256(request.as_bytes()));
    if apply && args.get("preview").and_then(Value::as_str) != Some(preview.as_str()) {
        return Err("Plan or saved groups changed. Preview again before applying".into());
    }
    let touched = Editor::plan_cells(&path, changes, apply, &previous)?;
    Ok(object([
        ("scene", string(scene)),
        ("applied", json::bool(apply)),
        ("preview", string(preview)),
        ("groups", touched),
    ]))
}
