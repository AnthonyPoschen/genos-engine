//! mesh-workbench edit tools.

use super::{spec, CommandSpec};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "mesh_edit",
            "Mesh section. One mesh-workbench command for geometry edits and generators: move, scale, rotate, extrude, inset, bevel, bridge, split, weld, dissolve, delete_faces, triangulate, bisect_plane, shade_smooth, sweep, revolve, loft, extrude_polygon, and every other command. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
        spec(
            "mesh_command",
            "Run command (one mesh-workbench command object such as {\"command\":\"inspect\"}, or a list of up to 1024 that stops at the first refusal) on the mesh scene's workspace and return mesh-workbench's reply. The engine links mesh-workbench; the first call opens its session on the workspace, which then holds project.json and the recorded sessions. The picture reloads when the mesh changes.",
        ),
    ]
}

/// The JSON schema text of this family's tool arguments.
pub(super) fn schema(name: &str) -> Option<&'static str> {
    Some(match name {
        "mesh_edit" => r#"{"type":"object","properties":{"command":{"type":"string","description":"The mesh-workbench command name."}},"required":["command"],"additionalProperties":true}"#,
        "mesh_command" => r#"{"type":"object","properties":{"command":{"description":"One mesh-workbench command object, or a list of up to 1024.","oneOf":[{"type":"object","properties":{"command":{"type":"string","description":"The mesh-workbench command name."}},"required":["command"],"additionalProperties":true},{"type":"array","items":{"type":"object","properties":{"command":{"type":"string","description":"The mesh-workbench command name."}},"required":["command"],"additionalProperties":true},"minItems":1,"maxItems":1024}]}},"additionalProperties":false,"required":["command"]}"#,
        _ => return None,
    })
}
