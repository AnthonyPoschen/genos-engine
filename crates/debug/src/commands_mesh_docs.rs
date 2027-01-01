//! Native mesh document tools in the MCP catalogue.

use super::{spec, CommandSpec};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "mesh_docs",
            "The mesh documents held open, each with its name, revision and kind (a native mesh, or a mesh asset; mesh-workbench workspaces have no kind). A document is a mesh-workbench workspace an agent holds under a name, with its own revision, journal and undo, so several meshes can be edited at once. Works in any scene of genos-mesh; the viewer shows one workspace at a time, and mesh_view workspace chooses it.",
        ),
        spec(
            "mesh_doc_open",
            "Hold a document open as the name and reply with its revision. workspace is a mesh-workbench workspace directory; native opens a mesh edited by the native kernel (an empty one, a primitive, or an import of a project). asset opens a bundled mesh asset ({} is an empty one): parts, levels of detail, material slots, rig, clips and collision shapes in one document. Give one of the three. Refused when the name or the directory is already open. The first mesh_doc_* call starts the set.",
        ),
        spec(
            "mesh_doc_close",
            "Close the document name. Its journal goes with it; the workspace files stay.",
        ),
        spec(
            "mesh_doc_journal",
            "The changes made to the document name since it opened, oldest first: author, command names, and the revision before and after. A command that changed nothing is not listed.",
        ),
        spec(
            "mesh_doc_command",
            "Run command (one native document command object, or a list of up to 1024 that stops at the first refusal; a command with quiet true runs as usual and replies {}) on the document name and reply with the new revision and the command reply. For a native document, command_schema lists every live command (name, kind, params, doc); pass name to read one. A culled name errors culled; use X. skills/mesh-editing/TOOLS.md maps jobs to commands. For a mesh asset the command is one of describe, read, check, set_part, remove_part, set_lod, remove_lod, set_slot, remove_slot, set_rig, clear_rig, set_clip, remove_clip, set_shape and remove_shape. It never reaches another document. author names the change in the journal. expect_revision runs it only if the document is still at that revision.",
        ),
        spec(
            "mesh_doc_place",
            "Draw the open native mesh or mesh asset name in the scene at translation, rotation (a quaternion) and scale, and reply with its scene handle, its source (mesh_doc:name, which the inspector's Open mesh button reads the document from), its triangle count and its box. It is drawn through the normal mesh path and drawn again whenever the document's revision moves, so edits show as they land; it can be picked and selected in the editor, and moving it there moves the drawing. An asset's parts are drawn together, each as the native document it names. Placing a document twice draws two copies. The placement is live only: it is not written into the saved scene or a .gsrc source, so a mesh that exists only in the session never lands in a file. Loading a different scene drops it. Rebuilding the same scene's world puts it back while the document stays open. A mesh-workbench workspace cannot be placed.",
        ),
        spec(
            "mesh_doc_undo",
            "Undo the document name's last change, or steps of them; redo: true steps forward again. A cheap session history, separate from named checkpoints. No other document moves.",
        ),
    ]
}

/// The JSON schema text of this family's tool arguments.
pub(super) fn schema(name: &str) -> Option<&'static str> {
    Some(match name {
        "mesh_docs" => r#"{"type":"object","additionalProperties":false,"properties":{}}"#,
        "mesh_doc_open" => r#"{"type":"object","additionalProperties":false,"properties":{"name":{"type":"string","minLength":1,"description":"The name the document is held under."},"workspace":{"type":"string","description":"The mesh-workbench workspace directory to open."},"native":{"type":"object","additionalProperties":false,"description":"Open a native mesh instead: {} is empty, primitive is {kind: cuboid|cylinder|uv_sphere|grid|lathe|loft|strip|prism, and its sizes}, import is a project directory or project.json to read.","properties":{"primitive":{"type":"object","properties":{"kind":{"type":"string","enum":["cuboid","cylinder","uv_sphere","grid","lathe","loft","strip","prism"]}},"required":["kind"],"additionalProperties":true},"import":{"type":"string"}}},"asset":{"type":"object","additionalProperties":false,"description":"Open a bundled mesh asset instead: {} is an empty one."}},"required":["name"]}"#,
        "mesh_doc_close" | "mesh_doc_journal" => r#"{"type":"object","additionalProperties":false,"properties":{"name":{"type":"string","description":"The open document."}},"required":["name"]}"#,
        "mesh_doc_command" => r#"{"type":"object","additionalProperties":false,"properties":{"name":{"type":"string","description":"The open document the command goes to."},"command":{"description":"One mesh-workbench command object, or a list of up to 1024.","oneOf":[{"type":"object","properties":{"command":{"type":"string"}},"required":["command"],"additionalProperties":true},{"type":"array","items":{"type":"object","properties":{"command":{"type":"string"}},"required":["command"],"additionalProperties":true},"minItems":1,"maxItems":1024}]},"author":{"type":"string","description":"Who the journal names. Default agent."},"expect_revision":{"type":"integer","minimum":0,"description":"Run only if the document is still at this revision."},"timeout_s":{"type":"number","exclusiveMinimum":0,"description":"Seconds to wait for the reply (default 120). A command still running then replies {job, status: running}; job_status collects its reply."}},"required":["name","command"]}"#,
        "mesh_doc_place" => r#"{"type":"object","additionalProperties":false,"properties":{"name":{"type":"string","description":"The open native mesh or mesh asset to draw."},"scene":{"type":"string","description":"The scene it goes in. Only the open one can be named; omit it for that."},"translation":{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"World position x y z. Default 0 0 0."},"rotation":{"type":"array","items":{"type":"number"},"minItems":4,"maxItems":4,"description":"A quaternion x y z w. Default none."},"scale":{"description":"One number, or x y z, above 0. Default 1.","oneOf":[{"type":"number","exclusiveMinimum":0},{"type":"array","items":{"type":"number","exclusiveMinimum":0},"minItems":3,"maxItems":3}]}},"required":["name"]}"#,
        "mesh_doc_undo" => r#"{"type":"object","additionalProperties":false,"properties":{"name":{"type":"string","description":"The open document to undo."},"author":{"type":"string","description":"Who the journal names. Default agent."},"steps":{"type":"integer","minimum":1,"description":"How many edits to step. Default 1."},"redo":{"type":"boolean","description":"Step forward through undone edits instead. A new edit clears them."}},"required":["name"]}"#,
        _ => return None,
    })
}
