//! mesh-workbench selection tools.

use super::{spec, CommandSpec};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "mesh_select",
            "Mesh section. One mesh-workbench command for mesh-workbench's own vertex selection, which its move, scale and rotate act on: select and select_*. The person's selection in the viewer is mesh_selection. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
    ]
}

/// The JSON schema text of this family's tool arguments.
pub(super) fn schema(name: &str) -> Option<&'static str> {
    Some(match name {
        "mesh_select" => r#"{"type":"object","properties":{"command":{"type":"string","description":"The mesh-workbench command name."}},"required":["command"],"additionalProperties":true}"#,
        _ => return None,
    })
}
