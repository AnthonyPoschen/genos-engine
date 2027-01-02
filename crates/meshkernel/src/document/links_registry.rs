//! Links-family command declarations. The handler stays in `crate::links`.

use crate::Mesh;
use genos_json::Value;

fn handle(mesh: &mut Mesh, _name: &str, command: &Value, _lookup: &super::registry::Lookup<'_>) -> Result<Value, String> {
    crate::links::command(mesh, command)
}

const COMMAND_ONLY: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const SET_SKELETON_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "skeleton", ty: super::registry::ParamType::Any, required: false },
];
const SET_ANIM_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "anim", ty: super::registry::ParamType::Any, required: false },
];
const SET_CLIP_SETS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "clip_sets", ty: super::registry::ParamType::Any, required: true },
];
const SET_ACTION_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "mode", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "variants", ty: super::registry::ParamType::Any, required: false },
];
const SET_SOCKET_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "bone", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "position", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "rotation", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "surface", ty: super::registry::ParamType::Any, required: false },
];
const NAME_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: true },
];

/// Links commands.
pub(super) static COMMANDS: &[super::registry::Command] = &[
    super::registry::Command { name: "links", params: COMMAND_ONLY, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "Read the document's asset links.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_skeleton", params: SET_SKELETON_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Set the skeleton asset link.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_anim", params: SET_ANIM_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Set the animation asset link.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_clip_sets", params: SET_CLIP_SETS_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Set the clip-set asset links.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_action", params: SET_ACTION_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Add or replace a named action.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "remove_action", params: NAME_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Remove a named action.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_socket", params: SET_SOCKET_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Add or replace a named socket.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "remove_socket", params: NAME_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Remove a named socket.", light: false, history: super::registry::History::None, handler: handle },
];
