//! mesh-workbench material, UV and texture tools.

use super::{spec, CommandSpec};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "mesh_material",
            "Mesh section. One mesh-workbench command for UVs, textures and vertex colours (materials): uv_*, texture_* (import, create, assign, layers, masks, bake, maps), vertex_color_*, capture_uv, and their query_ and inspect_ commands. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
    ]
}

/// The JSON schema text of this family's tool arguments.
pub(super) fn schema(name: &str) -> Option<&'static str> {
    Some(match name {
        "mesh_material" => r#"{"type":"object","properties":{"command":{"type":"string","description":"The mesh-workbench command name."}},"required":["command"],"additionalProperties":true}"#,
        _ => return None,
    })
}
