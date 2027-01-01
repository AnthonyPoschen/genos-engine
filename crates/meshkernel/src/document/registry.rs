//! Typed mesh document commands.
//!
//! Each live command declares its name, params, kind, lock rule and one-line
//! doc next to its handler. Dispatch looks the name up here. A culled name
//! errors with `culled; use X`.
//!
//! Group scope is declared as [`SCOPE_KEY`] (`in_groups`) so this registry
//! matches draft #556. Runtime still reads `within` until that rename lands.
//! The lock rule is per command, and per `op` where one command mixes exempt
//! and lock-subject ops, so draft #557 can refuse a fully locked edit from
//! the same declaration.

use genos_json::Value;

use crate::Mesh;

/// The group-scope key. Draft #556 renames the live key from `within` to this.
pub const SCOPE_KEY: &str = "in_groups";

/// What a command does to the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Reads state and changes nothing.
    Read,
    /// Changes the selection only.
    Select,
    /// Changes the mesh, groups, rig or other saved state.
    Edit,
    /// Adds geometry or a named object.
    Create,
}

/// JSON type of one parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamType {
    Bool,
    Number,
    Integer,
    Text,
    Vec3,
    Ids,
    Object,
    /// A value whose type depends on the command (`unwrap_uvs` `within`).
    Any,
}

/// One parameter of a command.
#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub name: &'static str,
    pub ty: ParamType,
    pub required: bool,
}

/// Whether save or load writes the history file beside the path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    None,
    Save,
    Load,
}

/// Whether the group lock and live mirror apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockRule {
    /// Always subject.
    Subject,
    /// Never subject.
    Exempt,
    /// Subject only when `op` is one of these names.
    SubjectWhenOp(&'static [&'static str]),
}

impl LockRule {
    /// True when this command, with this body, is subject to the lock.
    #[must_use]
    pub fn subject(self, command: &Value) -> bool {
        match self {
            Self::Subject => true,
            Self::Exempt => false,
            Self::SubjectWhenOp(ops) => command
                .get("op")
                .and_then(Value::as_str)
                .is_some_and(|op| ops.contains(&op)),
        }
    }
}

/// Lookup of another open document, for commands that read a second mesh.
pub type Lookup<'a> = dyn Fn(&str) -> Option<&'a Mesh> + 'a;

/// Handler: mesh, command name, body, lookup.
pub type Handler = fn(&mut Mesh, &str, &Value, &Lookup<'_>) -> Result<Value, String>;

/// One live command.
#[derive(Clone, Copy)]
pub struct Command {
    pub name: &'static str,
    pub params: &'static [Param],
    pub kind: Kind,
    pub lock: LockRule,
    pub doc: &'static str,
    /// A light edit: selection, save, and the settings and multires reads.
    pub light: bool,
    pub history: History,
    pub handler: Handler,
}

/// An old name and the live command that replaced it.
#[derive(Clone, Copy, Debug)]
pub struct Culled {
    pub name: &'static str,
    pub instead: &'static str,
}

/// Live commands registered so far. Later PRs append each dispatcher family.
fn registered() -> impl Iterator<Item = &'static Command> {
    std::iter::once(&super::groups::COMMAND)
        .chain(super::SURFACE.iter())
        .chain(super::parts::COMMANDS.iter())
        .chain(super::retopo::COMMANDS.iter())
        .chain(super::bake::COMMANDS.iter())
        .chain(super::rig::COMMANDS.iter())
        .chain(super::fit::COMMANDS.iter())
        .chain(super::CLIPS.iter())
        .chain(super::sculpt::COMMANDS.iter())
        .chain(super::INSPECT.iter())
        .chain(super::select_registry::COMMANDS.iter())
        .chain(super::links_registry::COMMANDS.iter())
}

/// Old names. A call with one of these errors `culled; use X`.
pub static CULLED: &[Culled] = &[
    Culled {
        name: "delete_faces",
        instead: "select_delete",
    },
    Culled {
        name: "extrude_faces",
        instead: "select_extrude",
    },
    Culled {
        name: "inset_faces",
        instead: "select_inset",
    },
    Culled {
        name: "loop_cut",
        instead: "select_loop_cut",
    },
    Culled {
        name: "bevel_edges",
        instead: "select_bevel",
    },
    Culled {
        name: "weld",
        instead: "select_weld",
    },
    Culled {
        name: "translate_vertices",
        instead: "select_move",
    },
    Culled {
        name: "mirror",
        instead: "symmetrize",
    },
    Culled {
        name: "brush",
        instead: "brush_stroke",
    },
    Culled {
        name: "thicken_part",
        instead: "inflate_part",
    },
    Culled {
        name: "select_bridge",
        instead: "loop_bridge",
    },
    Culled {
        name: "mask_paint",
        instead: "brush_stroke",
    },
    Culled {
        name: "select_boundary",
        instead: "select",
    },
];

/// The live command named `name`, if it is registered.
#[must_use]
pub fn get(name: &str) -> Option<&'static Command> {
    registered().find(|command| command.name == name)
}

/// The culled entry for `name`, if that name was retired.
#[must_use]
pub fn culled(name: &str) -> Option<&'static Culled> {
    CULLED.iter().find(|entry| entry.name == name)
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Read => "read",
        Kind::Select => "select",
        Kind::Edit => "edit",
        Kind::Create => "create",
    }
}

fn param_type_name(ty: ParamType) -> &'static str {
    match ty {
        ParamType::Bool => "bool",
        ParamType::Number => "number",
        ParamType::Integer => "integer",
        ParamType::Text => "text",
        ParamType::Vec3 => "vec3",
        ParamType::Ids => "ids",
        ParamType::Object => "object",
        ParamType::Any => "any",
    }
}

/// Every live command name, in registration order.
#[must_use]
pub fn names() -> Vec<&'static str> {
    registered().map(|command| command.name).collect()
}

/// One-line schema of every registered command, for tests and later queries.
#[must_use]
pub fn schema() -> Vec<String> {
    registered()
        .map(|command| {
            let params = command
                .params
                .iter()
                .map(|param| {
                    format!(
                        "{}:{}{}",
                        param.name,
                        param_type_name(param.ty),
                        if param.required { "" } else { "?" }
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!(
                "{} {} [{}] {}",
                command.name,
                kind_name(command.kind),
                params,
                command.doc
            )
        })
        .collect()
}

/// True when the lock and live mirror apply to this command body.
#[must_use]
pub fn lock_subject(command: &Value) -> bool {
    let Some(name) = command.get("command").and_then(Value::as_str) else {
        return true;
    };
    get(name).is_none_or(|entry| entry.lock.subject(command))
}

/// True when this command is a light edit (selection, save, settings reads).
#[must_use]
pub fn is_light(name: &str) -> bool {
    get(name).is_some_and(|entry| entry.light)
}

/// True when this command changes only the selection.
#[must_use]
pub fn is_selecting(name: &str) -> bool {
    get(name).is_some_and(|entry| entry.light && entry.kind == Kind::Select)
}
