//! mesh-workbench rig tools.

use super::{spec, CommandSpec};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "mesh_rig",
            "Mesh section. One mesh-workbench command for bones and skin weights: rig_set, rig_clear, rig_display_tails_set, skin_weights_set, query_rig. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
    ]
}

/// The JSON schema text of this family's tool arguments.
pub(super) fn schema(name: &str) -> Option<&'static str> {
    Some(match name {
        "mesh_rig" => r#"{"type":"object","properties":{"command":{"type":"string","description":"The mesh-workbench command name."}},"required":["command"],"additionalProperties":true}"#,
        _ => return None,
    })
}
