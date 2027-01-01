//! mesh-workbench query and help tools.

use super::{spec, CommandSpec};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "mesh_query",
            "Mesh section. One mesh-workbench command for reading the mesh without changing it: inspect, inspect_*, query_*, measure_clearance, capture (a rendered PNG), and help. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
        spec(
            "mesh_help",
            "Mesh section. mesh-workbench's own help: with no field, the task index; all: true lists every topic; topic reads one (for example rigging-and-animation, uv-editing-and-vertex-painting, command-api); offset and limit page a long topic. Needs a mesh scene.",
        ),
        spec(
            "mesh_commands",
            "The mesh-workbench commands as its own help documents them. With no field: each command, the tool it goes to (mesh_object, mesh_edit, ...) and the names of its fields; family lists one tool's commands. command: NAME gives that command's reference text (each field's form and what it does) and a JSON schema that names its fields. Read from mesh-workbench's built-in reference, so it follows the linked version; field types are in the text. Needs a mesh scene in genos-mesh.",
        ),
    ]
}

/// The JSON schema text of this family's tool arguments.
pub(super) fn schema(name: &str) -> Option<&'static str> {
    Some(match name {
        "mesh_query" => r#"{"type":"object","properties":{"command":{"type":"string","description":"The mesh-workbench command name."}},"required":["command"],"additionalProperties":true}"#,
        "mesh_help" => r#"{"type":"object","properties":{"topic":{"type":"string","description":"A help topic, for example command-api."},"all":{"type":"boolean","description":"true lists every topic."},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1}},"additionalProperties":false}"#,
        "mesh_commands" => r#"{"type":"object","additionalProperties":false,"properties":{"command":{"type":"string","description":"One mesh-workbench command name: reply with its fields, its reference text and a schema."},"family":{"type":"string","enum":["mesh_object","mesh_select","mesh_material","mesh_rig","mesh_animation","mesh_query","mesh_document","mesh_edit"],"description":"List only that tool's commands."}}}"#,
        _ => return None,
    })
}
