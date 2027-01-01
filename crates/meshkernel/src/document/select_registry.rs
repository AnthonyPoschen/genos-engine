//! Select-family command declarations. Handlers stay in `select.rs`.

#[allow(clippy::wildcard_imports, reason = "handlers share the parent's helpers")]
use super::*;
use super::select::run_select;

fn handle(mesh: &mut Mesh, name: &str, command: &Value, _lookup: &super::registry::Lookup<'_>) -> Result<Value, String> {
    run_select(mesh, name, command)?.ok_or_else(|| format!("{name} is not a native command"))
}

const SELECT_MODE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "mode", ty: super::registry::ParamType::Text, required: false },
];
const SELECT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "by", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "op", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "mode", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "vertices", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "edges", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "faces", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "descendants", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "min", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "max", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "radius", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "direction", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "angle", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "edge", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "face", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "bone", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "min_weight", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "axis", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "tolerance", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "from", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "to", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "points", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "outward", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "corridor", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "snap", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "max_turn", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "outline", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "mirror", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "yaw", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pitch", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "reach", ty: super::registry::ParamType::Number, required: false },
];
const SELECT_SKIN_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "direction", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "angle", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "max_turn", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "min_share", ty: super::registry::ParamType::Number, required: false },
];
const REGION_SET_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "radius", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "yaw", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pitch", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "reference", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "crop", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "details", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "structure_only", ty: super::registry::ParamType::Bool, required: false },
];
const LANDMARK_SET_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "pixel", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "landmarks", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "points", ty: super::registry::ParamType::Any, required: false },
];
const LANDMARK_GET_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "pixel", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "landmarks", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "points", ty: super::registry::ParamType::Any, required: false },
];
const LANDMARK_CLEAR_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "pixel", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "landmarks", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "points", ty: super::registry::ParamType::Any, required: false },
];
const PIXEL_TO_WORLD_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "pixel", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "landmarks", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "points", ty: super::registry::ParamType::Any, required: false },
];
const WORLD_TO_PIXEL_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "pixel", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "landmarks", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "points", ty: super::registry::ParamType::Any, required: false },
];
const SUBJECT_SET_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "age", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "build", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "primary_ref", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "source", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "licence", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "notes", ty: super::registry::ParamType::Text, required: false },
];
const SUBJECT_GET_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const REGION_TICK_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "detail", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "status", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "note", ty: super::registry::ParamType::Text, required: false },
];
const REGION_LIST_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
];
const FOCUS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "radius", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "yaw", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pitch", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "isolate", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "reference", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "crop", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Any, required: false },
];
const SELECT_OUTLINE_LOOP_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "point", ty: super::registry::ParamType::Vec3, required: false },
];
const SELECT_LOOP_PROFILE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "height", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "width", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "start", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "toward", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "reverse", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "falloff", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "relative", ty: super::registry::ParamType::Bool, required: false },
];
const SELECT_SMOOTH_CURVE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "factor", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "repeat", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "boundary", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "carry", ty: super::registry::ParamType::Bool, required: false },
];
const CHECKPOINT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "note", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "score", ty: super::registry::ParamType::Any, required: false },
];
const CHECKPOINT_REVERT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
];
const CHECKPOINT_PRUNE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "keep", ty: super::registry::ParamType::Any, required: false },
];
const CHECKPOINT_LIST_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const SELECT_OUTLINE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const SELECTION_SAVE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
];
const SELECTION_LOAD_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "op", ty: super::registry::ParamType::Text, required: false },
];
const SELECTION_INSPECT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "ids", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Any, required: false },
];
const SELECT_MOVE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "delta", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "proportional", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "follow", ty: super::registry::ParamType::Bool, required: false },
];
const SELECT_SCALE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "factor", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "pivot", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "proportional", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "follow", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "axes", ty: super::registry::ParamType::Text, required: false },
];
const SELECT_TAPER_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "axis", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "from", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "to", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "pivot", ty: super::registry::ParamType::Vec3, required: false },
];
const SELECT_MIRROR_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "axis", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "normal", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "point", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "copy", ty: super::registry::ParamType::Bool, required: false },
];
const SELECT_ROTATE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "axis", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "degrees", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "pivot", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "proportional", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "follow", ty: super::registry::ParamType::Bool, required: false },
];
const SELECT_EXTRUDE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "distance", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "direction", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "round_outline", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "segments", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "taper", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "individual", ty: super::registry::ParamType::Bool, required: false },
];
const SELECT_INSET_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "thickness", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "amount", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "round_outline", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "relief", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "cylinder", ty: super::registry::ParamType::Text, required: false },
];
const SELECT_BEVEL_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "width", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "segments", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "profile", ty: super::registry::ParamType::Number, required: false },
];
const SELECT_LOOP_CUT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "position", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "cuts", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "offset", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "distance", ty: super::registry::ParamType::Number, required: false },
];
const SELECT_FILL_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "grid", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "span", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "offset", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "smooth", ty: super::registry::ParamType::Number, required: false },
];
const SELECT_DELETE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const SYMMETRIZE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "axis", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "keep", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "weld", ty: super::registry::ParamType::Number, required: false },
];
const SELECT_DUPLICATE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const SELECT_SEPARATE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "parent", ty: super::registry::ParamType::Text, required: false },
];
const SELECT_SHRINK_FATTEN_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "distance", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "proportional", ty: super::registry::ParamType::Any, required: false },
];
const SELECT_SMOOTH_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "factor", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "repeat", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "mode", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "scale", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "fade", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "strict", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "low", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "high", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "strength", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "keep", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "tangential", ty: super::registry::ParamType::Bool, required: false },
];
const LID_OPEN_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "ball", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "width", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "height", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "offset", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "falloff", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "corner", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "facing", ty: super::registry::ParamType::Vec3, required: false },
];
const SELECT_PUSH_TOWARD_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "target", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "distance", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "offset", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "proportional", ty: super::registry::ParamType::Any, required: false },
];
const RIM_RINGS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "rings", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "width", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "margin", ty: super::registry::ParamType::Number, required: false },
];
const LOOP_BRIDGE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "segments", ty: super::registry::ParamType::Integer, required: false },
];
const REGION_REMESH_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "length", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "iterations", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "project", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "protect", ty: super::registry::ParamType::Text, required: false },
];
const LOOP_REPORT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "rings", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "exclude_parts", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "jag_limit", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "band_limit", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "top", ty: super::registry::ParamType::Integer, required: false },
];
const JUNK_REPORT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "all", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "sliver_deg", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "fold_deg", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "top", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "skip_intended", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "by_part", ty: super::registry::ParamType::Text, required: false },
];
const SELECT_SUBDIVIDE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const SELECT_WELD_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "distance", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "at", ty: super::registry::ParamType::Vec3, required: false },
];
const SELECT_DISSOLVE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "what", ty: super::registry::ParamType::Text, required: false },
];
const RECALCULATE_NORMALS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const SELECT_TRIANGULATE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const SELECT_TRIS_TO_QUADS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "angle", ty: super::registry::ParamType::Number, required: false },
];
const OUTLINE_PATCH_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "outline", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "parting", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "parting_depth", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "open", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "yaw", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pitch", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "rings", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "bulge", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "depth", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "mirror", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "taper", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "opposite", ty: super::registry::ParamType::Text, required: false },
];
const LOOP_TO_OUTLINE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "points", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "relax", ty: super::registry::ParamType::Integer, required: false },
];
const OUTLINE_TRACE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "outline", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "parting", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "mirror", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "yaw", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pitch", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
];
const OUTLINE_FIT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "outline", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "mirror", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "visible", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "strict", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "radius", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "grid", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "yaw", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pitch", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
];
const OUTLINE_DEVIATION_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "outline", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "mirror", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "visible", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "all", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "radius", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "grid", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "step", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "reach", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "ignore", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "spans", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "tolerance", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "top", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "vertices", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "vertex_reach", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "landmarks", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "landmark_reach", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "unit", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "unit_scale", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "yaw", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pitch", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
];
const OUTLINE_EXTRACT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "path", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "threshold", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "blur", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "open", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "simplify", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "seed", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "crop", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "erase", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "add", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "store", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "ignore", ty: super::registry::ParamType::Text, required: false },
];
const CONFORM_WARP_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "views", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "pins", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "rounds", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "strength", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "tolerance", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "locked", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "locked_part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "ripple_box", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "ripple_tolerance", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "base_window", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "detail_reach", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "pull", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "detail_pull", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "all", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "unit_scale", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "spans", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "scope", ty: super::registry::ParamType::Text, required: false },
];
const RIPPLE_REPORT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "all", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "scales", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "limit", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "top", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "within", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "exclude_intended", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "exclude_openings", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "exclude_parts", ty: super::registry::ParamType::Text, required: false },
];
const OUTLINE_SNAP_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "points", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "search", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "closed", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
];
const POLE_REPORT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "rings", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "reach", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "limit", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "border", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "outline", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "mirror", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "yaw", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pitch", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
];
const FEATURE_MARK_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "edges", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "clear", ty: super::registry::ParamType::Bool, required: false },
];
const NOSTRIL_CUT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "facing", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "width_mm", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "length_mm", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "depth_mm", ty: super::registry::ParamType::Number, required: false },
];
const LAYER_ALONG_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "points", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "height", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "width", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "soft", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "height_mm", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "width_mm", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "shoulder_mm", ty: super::registry::ParamType::Number, required: false },
];
const SELECT_SLIDE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "direction", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "amount", ty: super::registry::ParamType::Number, required: false },
];
const SELECT_KNIFE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "points", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "depth", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "width", ty: super::registry::ParamType::Number, required: false },
];
const SELECT_KNIFE_PROJECT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "outline", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "mirror", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "yaw", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pitch", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "closed", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "spacing", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "depth", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "width", ty: super::registry::ParamType::Number, required: false },
];
const SELECT_BISECT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "point", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "normal", ty: super::registry::ParamType::Vec3, required: false },
];
const SELECT_SHRINKWRAP_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "target", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "offset", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "falloff", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "direction", ty: super::registry::ParamType::Vec3, required: false },
];
const SELECT_CAST_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "shape", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "factor", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "axis", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "radius", ty: super::registry::ParamType::Number, required: false },
];
const SELECT_SOLIDIFY_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "thickness", ty: super::registry::ParamType::Number, required: false },
];
const SELECT_SHEAR_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "factor", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "axis", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "along", ty: super::registry::ParamType::Text, required: false },
];
const SELECT_RANDOMIZE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "amount", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "seed", ty: super::registry::ParamType::Integer, required: false },
];
const SELECT_ARRAY_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "count", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "offset", ty: super::registry::ParamType::Number, required: false },
];
const SURFACE_QUALITY_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "profile", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "rough_degrees", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "p95_degrees", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "max_ridges", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "max_crescents", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "max_bumps", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "lines_allowed", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "band_p95_degrees", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "max_bands", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "band_scale", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "heat", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "selection", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "ball", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "exclude", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "group", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "skip_masked", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "exclude_intended", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "scale", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "filter", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "yaw", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pitch", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "extent", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
];
const MASK_SELECTION_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "value", ty: super::registry::ParamType::Number, required: false },
];
const MASK_INVERT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const MASK_BLUR_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "repeat", ty: super::registry::ParamType::Integer, required: false },
];
const MASK_CLEAR_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const MASK_INFO_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const REFERENCE_SET_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "view", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "path", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "crop", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "tolerance", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "open", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "mirror", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "source", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "licence", ty: super::registry::ParamType::Text, required: false },
];
const REFERENCE_CHECK_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "tolerance", ty: super::registry::ParamType::Number, required: false },
];
const REFERENCE_DETAIL_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "window", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "rows", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "bands", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "top", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "bottom", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "pixels", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "gradient_ncc", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "detail_ratio", ty: super::registry::ParamType::Text, required: false },
];
const REFERENCE_SCORE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "window", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "rows", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "bands", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "top", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "bottom", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "iou", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "reference", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "mesh", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "missing", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "excess", ty: super::registry::ParamType::Text, required: false },
];
const MULTIRES_ADD_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "levels", ty: super::registry::ParamType::Integer, required: false },
];
const MULTIRES_LEVEL_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "level", ty: super::registry::ParamType::Number, required: false },
];
const MULTIRES_INFO_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const MULTIRES_APPLY_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const BRUSH_STROKE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "kind", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "path", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "radius", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "strength", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "height", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "spacing", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "jitter", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "seed", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "on_surface", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "delta", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "mirror", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "project", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "falloff", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "curve", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "feather", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "lock", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "only", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "refine", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "value", ty: super::registry::ParamType::Number, required: false },
];
const SAVE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "path", ty: super::registry::ParamType::Any, required: false },
];
const IMPORT_DOCUMENT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "path", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "parent", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "bone", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "at", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "socket", ty: super::registry::ParamType::Text, required: false },
];
const LOAD_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "path", ty: super::registry::ParamType::Any, required: false },
];
const PROBE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "at", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "yaw", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pitch", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
];
const RENDER_VIEW_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "yaw", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pitch", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "center", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "extent", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "frame", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "normals", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "radius", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "light", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "shading", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "curvature_range", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "light_dir", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "wire", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "groups", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "clip", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "time", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "hide_slots", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "worn", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "hard_edges", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "bones", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "limits", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "skeleton", ty: super::registry::ParamType::Bool, required: false },
];
const SET_SLOT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "order", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "optional", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "default", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "options", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "alternatives", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "active", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "none", ty: super::registry::ParamType::Text, required: false },
];
const REMOVE_SLOT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
];
const SET_ACTIVE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "slot", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "option", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
];
const SLOTS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const SET_OPTION_EFFECTS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "slot", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "option", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "hides", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "shapes", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "sockets", ty: super::registry::ParamType::Any, required: false },
];
const WORN_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "wear", ty: super::registry::ParamType::Any, required: false },
];
const LAYER_CHECK_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "reach", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "poses", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "summary", ty: super::registry::ParamType::Bool, required: false },
];
const PUSH_INSIDE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "inner", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "outer", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "reach", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "gap", ty: super::registry::ParamType::Number, required: false },
];

/// Select, inspect, mask, multires, save and slot commands.
pub(super) static COMMANDS: &[super::registry::Command] = &[
    super::registry::Command { name: "select_mode", params: SELECT_MODE_PARAMS, kind: super::registry::Kind::Select, lock: super::registry::LockRule::Subject, doc: "select mode.", light: true, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select", params: SELECT_PARAMS, kind: super::registry::Kind::Select, lock: super::registry::LockRule::Subject, doc: "select.", light: true, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_skin", params: SELECT_SKIN_PARAMS, kind: super::registry::Kind::Select, lock: super::registry::LockRule::Subject, doc: "select skin.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "region_set", params: REGION_SET_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "region set.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "landmark_set", params: LANDMARK_SET_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "landmark set.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "landmark_get", params: LANDMARK_GET_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "landmark get.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "landmark_clear", params: LANDMARK_CLEAR_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "landmark clear.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "pixel_to_world", params: PIXEL_TO_WORLD_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "pixel to world.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "world_to_pixel", params: WORLD_TO_PIXEL_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "world to pixel.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "subject_set", params: SUBJECT_SET_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "subject set.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "subject_get", params: SUBJECT_GET_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "subject get.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "region_tick", params: REGION_TICK_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "region tick.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "region_list", params: REGION_LIST_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "region list.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "focus", params: FOCUS_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "focus.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_outline_loop", params: SELECT_OUTLINE_LOOP_PARAMS, kind: super::registry::Kind::Select, lock: super::registry::LockRule::Subject, doc: "select outline loop.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_loop_profile", params: SELECT_LOOP_PROFILE_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "select loop profile.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_smooth_curve", params: SELECT_SMOOTH_CURVE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select smooth curve.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "checkpoint", params: CHECKPOINT_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "checkpoint.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "checkpoint_revert", params: CHECKPOINT_REVERT_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "checkpoint revert.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "checkpoint_prune", params: CHECKPOINT_PRUNE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "checkpoint prune.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "checkpoint_list", params: CHECKPOINT_LIST_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "checkpoint list.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_outline", params: SELECT_OUTLINE_PARAMS, kind: super::registry::Kind::Select, lock: super::registry::LockRule::Subject, doc: "select outline.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "selection_save", params: SELECTION_SAVE_PARAMS, kind: super::registry::Kind::Select, lock: super::registry::LockRule::Subject, doc: "selection save.", light: true, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "selection_load", params: SELECTION_LOAD_PARAMS, kind: super::registry::Kind::Select, lock: super::registry::LockRule::Subject, doc: "selection load.", light: true, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "selection_inspect", params: SELECTION_INSPECT_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "selection inspect.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_move", params: SELECT_MOVE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select move.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_scale", params: SELECT_SCALE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select scale.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_taper", params: SELECT_TAPER_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select taper.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_mirror", params: SELECT_MIRROR_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select mirror.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_rotate", params: SELECT_ROTATE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select rotate.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_extrude", params: SELECT_EXTRUDE_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "select extrude.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_inset", params: SELECT_INSET_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select inset.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_bevel", params: SELECT_BEVEL_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select bevel.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_loop_cut", params: SELECT_LOOP_CUT_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select loop cut.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_fill", params: SELECT_FILL_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select fill.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_delete", params: SELECT_DELETE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select delete.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "symmetrize", params: SYMMETRIZE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "symmetrize.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_duplicate", params: SELECT_DUPLICATE_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "select duplicate.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_separate", params: SELECT_SEPARATE_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "select separate.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_shrink_fatten", params: SELECT_SHRINK_FATTEN_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select shrink fatten.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_smooth", params: SELECT_SMOOTH_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select smooth.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "lid_open", params: LID_OPEN_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "lid open.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_push_toward", params: SELECT_PUSH_TOWARD_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select push toward.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "rim_rings", params: RIM_RINGS_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "rim rings.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "loop_bridge", params: LOOP_BRIDGE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "loop bridge.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "region_remesh", params: REGION_REMESH_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "region remesh.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "loop_report", params: LOOP_REPORT_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "loop report.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "junk_report", params: JUNK_REPORT_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "junk report.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_subdivide", params: SELECT_SUBDIVIDE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select subdivide.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_weld", params: SELECT_WELD_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select weld.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_dissolve", params: SELECT_DISSOLVE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select dissolve.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "recalculate_normals", params: RECALCULATE_NORMALS_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "recalculate normals.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_triangulate", params: SELECT_TRIANGULATE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select triangulate.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_tris_to_quads", params: SELECT_TRIS_TO_QUADS_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select tris to quads.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "outline_patch", params: OUTLINE_PATCH_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "outline patch.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "loop_to_outline", params: LOOP_TO_OUTLINE_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "loop to outline.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "outline_trace", params: OUTLINE_TRACE_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "outline trace.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "outline_fit", params: OUTLINE_FIT_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "outline fit.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "outline_deviation", params: OUTLINE_DEVIATION_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "outline deviation.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "outline_extract", params: OUTLINE_EXTRACT_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "outline extract.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "conform_warp", params: CONFORM_WARP_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "conform warp.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "ripple_report", params: RIPPLE_REPORT_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "ripple report.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "outline_snap", params: OUTLINE_SNAP_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "outline snap.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "pole_report", params: POLE_REPORT_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "pole report.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "feature_mark", params: FEATURE_MARK_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "feature mark.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "nostril_cut", params: NOSTRIL_CUT_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "nostril cut.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "layer_along", params: LAYER_ALONG_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "layer along.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_slide", params: SELECT_SLIDE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select slide.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_knife", params: SELECT_KNIFE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select knife.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_knife_project", params: SELECT_KNIFE_PROJECT_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select knife project.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_bisect", params: SELECT_BISECT_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select bisect.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_shrinkwrap", params: SELECT_SHRINKWRAP_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select shrinkwrap.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_cast", params: SELECT_CAST_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select cast.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_solidify", params: SELECT_SOLIDIFY_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select solidify.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_shear", params: SELECT_SHEAR_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select shear.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_randomize", params: SELECT_RANDOMIZE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "select randomize.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "select_array", params: SELECT_ARRAY_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "select array.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "surface_quality", params: SURFACE_QUALITY_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "surface quality.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "mask_selection", params: MASK_SELECTION_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "mask selection.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "mask_invert", params: MASK_INVERT_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "mask invert.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "mask_blur", params: MASK_BLUR_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "mask blur.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "mask_clear", params: MASK_CLEAR_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "mask clear.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "mask_info", params: MASK_INFO_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "mask info.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "reference_set", params: REFERENCE_SET_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "reference set.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "reference_check", params: REFERENCE_CHECK_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "reference check.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "reference_detail", params: REFERENCE_DETAIL_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "reference detail.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "reference_score", params: REFERENCE_SCORE_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "reference score.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "multires_add", params: MULTIRES_ADD_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "multires add.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "multires_level", params: MULTIRES_LEVEL_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "multires level.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "multires_info", params: MULTIRES_INFO_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "multires info.", light: true, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "multires_apply", params: MULTIRES_APPLY_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "multires apply.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "brush_stroke", params: BRUSH_STROKE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "brush stroke.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "save", params: SAVE_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Exempt, doc: "save.", light: true, history: super::registry::History::Save, handler: handle },
    super::registry::Command { name: "import_document", params: IMPORT_DOCUMENT_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "import document.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "load", params: LOAD_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Exempt, doc: "load.", light: false, history: super::registry::History::Load, handler: handle },
    super::registry::Command { name: "probe", params: PROBE_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "probe.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "render_view", params: RENDER_VIEW_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "render view.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_slot", params: SET_SLOT_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "set slot.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "remove_slot", params: REMOVE_SLOT_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "remove slot.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_active", params: SET_ACTIVE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "set active.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "slots", params: SLOTS_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "slots.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_option_effects", params: SET_OPTION_EFFECTS_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "set option effects.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "worn", params: WORN_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "worn.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "layer_check", params: LAYER_CHECK_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "layer check.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "push_inside", params: PUSH_INSIDE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "push inside.", light: false, history: super::registry::History::None, handler: handle },
];
