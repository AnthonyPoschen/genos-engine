//! Layers over a base graph (animation plan, stage 1).
//!
//! An [`AnimatorDef`] is the `.anim` document: named parameters with defaults,
//! a base graph (locomotion), and layers. A layer is its own graph, a mode
//! (override or additive), a bone group as its mask, and a weight: a fixed
//! number or a parameter, reached over `blend_in` and `blend_out` seconds of
//! sim time. Each graph runs as an [`AnimCharacter`] on the shared parameters;
//! [`Animator::tick`] samples them on the same tick and lays each layer over
//! the base through its mask ([`apply_layers`]). Bones outside a layer's mask
//! keep the base pose bit for bit.
//!
//! ```json
//! {"format": "genos-anim", "version": 1,
//!  "params": [{"name": "speed"}, {"name": "firing", "default": 0}],
//!  "base": {"states": [{"name": "walk", "clip": "walk"}]},
//!  "layers": [{"name": "upper", "mask": "upper_body", "mode": "override",
//!              "weight": "firing", "blend_in": 0.15, "blend_out": 0.25,
//!              "restart": true, "graph": {"states": [{"name": "fire", "clip": "fire"}]}}]}
//! ```

use std::collections::BTreeMap;

use genos_json::Value;

use crate::fade::{ease_from, Ease, Fade};
use crate::animation::{tick, AnimCharacter, AnimFrame, AnimGraph, AnimationSettings, PoseSource, SharedPoses, SIM_HZ};
use crate::pose::{apply_layers, JointTransform, LayerMode, LayerSample};

pub const FORMAT: &str = "genos-anim";

/// An aim offset (plan stage 2): a 3 by 3 grid of single-key poses by aim
/// pitch (rows, down to up) and yaw (columns, right to left), stored as their
/// difference from a reference pose and added over the base, bilinearly.
#[derive(Clone, Debug, PartialEq)]
pub struct AimDef {
    pub pitch: usize,
    pub yaw: usize,
    /// Degrees at the grid's rows and columns, rising.
    pub pitch_steps: [f32; 3],
    pub yaw_steps: [f32; 3],
    pub reference: u16,
    /// `clips[row][column]`.
    pub clips: [[u16; 3]; 3],
}

/// Where a layer's weight comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Weight {
    Fixed(f32),
    /// A parameter, by index, clamped to 0..1.
    Param(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayerDef {
    pub name: String,
    /// A bone group of the skeleton; `None` weights every bone.
    pub mask: Option<String>,
    pub mode: LayerMode,
    pub weight: Weight,
    /// Seconds to reach full weight, and to fall back to none.
    pub blend_in: f32,
    pub blend_out: f32,
    /// The weight curve between targets.
    pub ease: Ease,
    /// A bone whose turn the layer holds in the root's frame (`chest` for a
    /// rifle carry or aim): after the mask blend, the bone turns so its
    /// model-space rotation moves to the layer's own by the layer's weight.
    /// The bones under it follow, so the rifle points where the clip points it
    /// whatever the pelvis and spine of the base do (a diagonal walk turns the
    /// pelvis 25 degrees). It fades out while a turn in place plays.
    pub anchor: Option<String>,
    /// Stances the anchor gives way to: its share times (1 - each one's
    /// weight). A carry's chest then follows a crouch's lean, under the
    /// crouched spine, in place of staying upright over the bent legs.
    pub anchor_yield: Vec<String>,
    /// Start the layer's graph over each time its weight leaves zero.
    pub restart: bool,
    /// An action layer: the host plays one of its states once
    /// ([`Animator::play`]). Its weight rises over `blend_in` from the play,
    /// falls over `blend_out` before the state's clip ends, and is 0 between
    /// plays; `weight` scales it.
    pub one_shot: bool,
    pub graph: AnimGraph,
    /// An aim offset in place of the graph.
    pub aim: Option<AimDef>,
}

/// Directional locomotion (plan stage 3): samples at a movement angle
/// (degrees, 0 forward, rising to the left) and a speed. The two nearest
/// angles at the two nearest speeds blend; every sample plays on one shared
/// normalized phase, so clips that start at the same foot contact stay in step.
///
/// The phase moves so that the blended stride matches the speed: each sample's
/// stride is its speed times its clip's length, and the phase rate is the
/// speed divided by the weighted sum of the strides (a still sample has no
/// stride). With no stride (standing), the phase moves by the samples' mean length.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectionalDef {
    pub angle: usize,
    pub speed: usize,
    /// Angle, speed, clip. A speed of 0 is one sample that plays at any angle.
    pub samples: Vec<(f32, f32, u16)>,
    /// Other sample sets (a crouch, an aim stance), each blended over the ones
    /// before it by its weight, on the same angle, speed and phase.
    pub stances: Vec<StanceDef>,
}

/// A second set of directional samples (a crouch) blended over the base set
/// by `weight`, reached over `blend_in` and `blend_out` seconds of sim time.
/// A stance with no moving samples (only a still one) moves with the base
/// set's moving samples: an aim stance changes how the character stands, not how it walks.
#[derive(Clone, Debug, PartialEq)]
pub struct StanceDef {
    pub name: String,
    pub weight: Weight,
    pub blend_in: f32,
    pub blend_out: f32,
    pub ease: Ease,
    pub samples: Vec<(f32, f32, u16)>,
}

/// A turn in place (plan stage 3): while the `speed` parameter is under
/// `still` and the `angle` parameter (the body's yaw error, degrees, + to the
/// left) is past `threshold`, the `left` or `right` clip plays once over the
/// whole body. It starts from the base pose over `blend_in` seconds. When it
/// ends, the animator gives the host `yaw` degrees (+ left) to turn the body by
/// ([`Animator::take_turn`]); the clip ends in the stance turned by that much,
/// so the pose does not jump when the host turns the body on the same tick.
/// A speed at or over `still` stops the turn: it fades out over `blend_in` and gives no yaw.
#[derive(Clone, Debug, PartialEq)]
pub struct TurnDef {
    pub angle: usize,
    pub speed: usize,
    pub threshold: f32,
    pub still: f32,
    pub left: u16,
    pub right: u16,
    pub yaw: f32,
    pub blend_in: f32,
}

/// Two-bone IK after the layers (plan stage 5): the end of `chain` reaches
/// the socket `target`, which the host places with [`Animator::set_socket`].
/// Its weight reaches the target over `blend_in` and `blend_out` seconds of
/// sim time (0 snaps), so a hand does not jump onto or off its grip.
#[derive(Clone, Debug, PartialEq)]
pub struct IkDef {
    pub name: String,
    pub chain: [String; 3],
    pub target: String,
    pub weight: Weight,
    pub blend_in: f32,
    pub blend_out: f32,
    pub ease: Ease,
    /// Layers this IK gives way to: its weight is multiplied by one less each
    /// one's weight, so a reload moves the off hand to the pouch and back.
    pub yield_to: Vec<String>,
}

/// Feet on the ground (plan stage 6): the pelvis drops by the larger drop
/// under the feet, then each leg's two-bone IK puts its ankle that far up or
/// down from where the clip has it on flat ground.
///
/// Each leg's correction follows its clip's plant curve (`plant`, one curve
/// name per leg: 1 on the ground, 0 in the air; a clip with no curve counts
/// as planted). The foot turns to the ground's normal by the same share. The
/// pelvis drop and each leg's rise ease toward their targets over `ease`
/// seconds of real frame time ([`Animator::set_frame_dt`]); 0 snaps.
#[derive(Clone, Debug, PartialEq)]
pub struct FeetDef {
    pub pelvis: String,
    pub legs: Vec<[String; 3]>,
    pub weight: Weight,
    pub plant: Vec<String>,
    pub ease: f32,
    /// Turn each foot to the ground's normal.
    pub align: bool,
}

/// A joint is reported past its limit beyond this (degrees).
pub const LIMIT_REPORT_DEG: f32 = 0.05;

/// How far the directional phase may run faster or slower than its samples' own rate to match the speed.
const PHASE_WARP: f32 = 1.3;

/// Head look-at (plan stage 6): `bones`, root first, each turn a `share` of
/// what is left between the head's forward (+Z) and the look direction (yaw
/// about +Y, pitch up about -X, degrees, in model space), at most `limit` degrees.
#[derive(Clone, Debug, PartialEq)]
pub struct LookDef {
    pub bones: Vec<(String, f32, f32)>,
    /// A share rule of the skeleton (`chain`): the look's turn spreads over
    /// its bones by the rule's parts, each bone kept inside its limit. When
    /// the skeleton has the rule, it is used in place of `bones`.
    pub chain: Option<String>,
    pub yaw: usize,
    pub pitch: usize,
    pub weight: Weight,
    /// Layers the look gives way to: its weight times (1 - each one's
    /// weight). An aim layer holds the head on the stock (the cheek weld), and
    /// its aim offset already turns the head with the rifle.
    pub yield_to: Vec<String>,
}

/// A clip's named curve: the clip's index in the pose source, the name, and `(time, value)` keys.
type Curve = (u16, String, Vec<(f32, f32)>);

/// A directional pick: clip, weight and the sample's speed.
type Pick = (u16, f32, f32);

/// The ground under a point: its height at `x`, `z` (model space), or `None` for no ground.
pub type Ground = std::sync::Arc<dyn Fn(f32, f32) -> Option<f32> + Send + Sync>;

/// The `.anim` document.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimatorDef {
    pub params: Vec<String>,
    pub defaults: Vec<f32>,
    /// Each parameter's slider range: `min` and `max`, 0 to 1 by default.
    pub ranges: Vec<(f32, f32)>,
    pub base: AnimGraph,
    /// Directional locomotion in place of the base graph.
    pub directional: Option<DirectionalDef>,
    /// A turn in place over the base.
    pub turn: Option<TurnDef>,
    pub layers: Vec<LayerDef>,
    pub ik: Vec<IkDef>,
    pub feet: Option<FeetDef>,
    pub look: Option<LookDef>,
}

fn ik_from(item: &Value, params: &[String]) -> Result<IkDef, String> {
    let name = item.get("name").and_then(Value::as_str).ok_or("an ik needs a name")?.to_owned();
    let chain = item.get("chain").and_then(Value::as_array).filter(|c| c.len() == 3).ok_or_else(|| format!("ik {name}: chain is three bones, root to end"))?;
    let bone = |i: usize| chain[i].as_str().map(str::to_owned).ok_or_else(|| format!("ik {name}: chain is three bone names"));
    let weight = match item.get("weight") {
        None => Weight::Fixed(1.0),
        Some(v) if v.as_str().is_some() => {
            let param = v.as_str().unwrap_or_default();
            Weight::Param(params.iter().position(|p| p == param).ok_or_else(|| format!("ik {name}: unknown parameter {param}"))?)
        }
        Some(v) => Weight::Fixed(finite(Some(v), 1.0, "ik weight")?.clamp(0.0, 1.0)),
    };
    let target = item.get("target").and_then(Value::as_str).ok_or_else(|| format!("ik {name}: target names a socket"))?.to_owned();
    let blend_in = finite(item.get("blend_in"), 0.0, "ik blend_in")?.max(0.0);
    let blend_out = finite(item.get("blend_out"), 0.0, "ik blend_out")?.max(0.0);
    let ease = ease_from(item.get("ease"), &format!("ik {name}"))?;
    let yield_to = item.get("yield_to").and_then(Value::as_array).map_or(&[][..], |l| l).iter().map(|v| v.as_str().map(str::to_owned).ok_or_else(|| format!("ik {name}: yield_to is a list of layer names"))).collect::<Result<Vec<_>, _>>()?;
    Ok(IkDef { chain: [bone(0)?, bone(1)?, bone(2)?], target, weight, blend_in, blend_out, ease, yield_to, name })
}

fn weight_from(value: Option<&Value>, params: &[String], what: &str) -> Result<Weight, String> {
    match value {
        None => Ok(Weight::Fixed(1.0)),
        Some(v) if v.as_str().is_some() => {
            let param = v.as_str().unwrap_or_default();
            Ok(Weight::Param(params.iter().position(|p| p == param).ok_or_else(|| format!("{what}: unknown parameter {param}"))?))
        }
        Some(v) => Ok(Weight::Fixed(finite(Some(v), 1.0, &format!("{what} weight"))?.clamp(0.0, 1.0))),
    }
}

fn look_from(value: &Value, params: &[String]) -> Result<LookDef, String> {
    let param = |field: &str| -> Result<usize, String> {
        let name = value.get(field).and_then(Value::as_str).ok_or_else(|| format!("{field} names a parameter"))?;
        params.iter().position(|p| p == name).ok_or_else(|| format!("unknown parameter {name}"))
    };
    let mut bones = Vec::new();
    let chain = value.get("chain").map(|c| c.as_str().map(str::to_owned).ok_or("chain names a share rule of the skeleton")).transpose()?;
    let listed = match value.get("bones") {
        None if chain.is_some() => &[][..],
        other => other.and_then(Value::as_array).ok_or("bones is a list of {bone, share, limit}")?,
    };
    for b in listed {
        let bone = b.get("bone").and_then(Value::as_str).ok_or("each look bone names its bone")?.to_owned();
        let share = finite(b.get("share"), 1.0, "share")?.clamp(0.0, 1.0);
        let limit = finite(b.get("limit"), 45.0, "limit")?.max(0.0);
        bones.push((bone, share, limit));
    }
    let yield_to = value.get("yield_to").and_then(Value::as_array).map_or(&[][..], |l| l).iter().map(|v| v.as_str().map(str::to_owned).ok_or_else(|| "yield_to is a list of layer names".to_owned())).collect::<Result<Vec<_>, _>>()?;
    Ok(LookDef { bones, chain, yaw: param("yaw")?, pitch: param("pitch")?, weight: weight_from(value.get("weight"), params, "look")?, yield_to })
}

/// The look's `yield_to` names layers and each layer's `anchor_yield` names stances.
fn check_yields(layers: &[LayerDef], look: Option<&LookDef>, directional: Option<&DirectionalDef>) -> Result<(), String> {
    if let Some(name) = look.and_then(|l| l.yield_to.iter().find(|n| !layers.iter().any(|l| &l.name == *n))) {
        return Err(format!("look: yield_to names no layer {name}"));
    }
    let stances: Vec<&str> = directional.map_or(Vec::new(), |d| d.stances.iter().map(|s| s.name.as_str()).collect());
    for layer in layers {
        if let Some(name) = layer.anchor_yield.iter().find(|n| !stances.contains(&n.as_str())) {
            return Err(format!("layer {}: anchor_yield names no stance {name}", layer.name));
        }
    }
    Ok(())
}

fn finite(value: Option<&Value>, default: f32, what: &str) -> Result<f32, String> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v.as_f64().map(genos_math::f32_from_f64).filter(|x| x.is_finite()).ok_or_else(|| format!("{what} is a number")),
    }
}

impl AnimatorDef {
    /// Read the document. A state names its clip by index or by a name in `clips`.
    ///
    /// # Errors
    /// Not a `genos-anim` document, or a field, parameter, state or clip is wrong.
    pub fn parse(text: &str, clips: &[String]) -> Result<AnimatorDef, String> {
        let doc = genos_json::parse(text)?;
        if doc.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err(format!("not a {FORMAT} document"));
        }
        let mut params = Vec::new();
        let mut defaults = Vec::new();
        let mut ranges = Vec::new();
        for p in doc.get("params").and_then(Value::as_array).map_or(&[][..], |l| l) {
            let name = p.get("name").and_then(Value::as_str).ok_or("a parameter needs a name")?;
            if params.iter().any(|q: &String| q == name) {
                return Err(format!("two parameters are named {name}"));
            }
            params.push(name.to_owned());
            defaults.push(finite(p.get("default"), 0.0, &format!("parameter {name} default"))?);
            let (lo, hi) = (finite(p.get("min"), 0.0, "min")?, finite(p.get("max"), 1.0, "max")?);
            if lo >= hi {
                return Err(format!("parameter {name}: min {lo} is not below max {hi}"));
            }
            ranges.push((lo, hi));
        }
        let base_value = doc.get("base").ok_or("an animator needs base: a graph or directional")?;
        let directional = base_value.get("directional").map(|d| directional_from(d, &params, clips).map_err(|e| format!("base directional: {e}"))).transpose()?;
        let base = if directional.is_some() {
            AnimGraph::parse_with(&genos_json::parse(r#"{"states":[{"name":"directional","clip":0}]}"#)?, &params, &[])?
        } else {
            AnimGraph::parse_with(base_value, &params, clips).map_err(|e| format!("base: {e}"))?
        };
        let mut layers = Vec::new();
        for l in doc.get("layers").and_then(Value::as_array).map_or(&[][..], |l| l) {
            let name = l.get("name").and_then(Value::as_str).ok_or("a layer needs a name")?.to_owned();
            let mode = match l.get("mode").and_then(Value::as_str).unwrap_or("override") {
                "override" => LayerMode::Override,
                "additive" => LayerMode::Additive,
                other => return Err(format!("layer {name}: mode {other} is not override or additive")),
            };
            let weight = match l.get("weight") {
                None => Weight::Fixed(1.0),
                Some(v) if v.as_str().is_some() => {
                    let param = v.as_str().unwrap_or_default();
                    Weight::Param(params.iter().position(|p| p == param).ok_or_else(|| format!("layer {name}: unknown parameter {param}"))?)
                }
                Some(v) => Weight::Fixed(finite(Some(v), 1.0, &format!("layer {name} weight"))?.clamp(0.0, 1.0)),
            };
            let aim = l.get("aim").map(|a| aim_from(a, &params, clips).map_err(|e| format!("layer {name} aim: {e}"))).transpose()?;
            let graph = match (l.get("graph"), &aim) {
                (Some(g), _) => AnimGraph::parse_with(g, &params, clips).map_err(|e| format!("layer {name}: {e}"))?,
                (None, Some(_)) => AnimGraph::parse_with(&genos_json::parse(r#"{"states":[{"name":"aim","clip":0}]}"#)?, &params, &[])?,
                (None, None) => return Err(format!("layer {name} needs graph or aim")),
            };
            layers.push(LayerDef {
                mask: l.get("mask").and_then(Value::as_str).map(str::to_owned),
                mode,
                weight,
                blend_in: finite(l.get("blend_in"), 0.0, "blend_in")?.max(0.0),
                blend_out: finite(l.get("blend_out"), 0.0, "blend_out")?.max(0.0),
                ease: ease_from(l.get("ease"), &format!("layer {name}"))?,
                anchor: l.get("anchor").and_then(Value::as_str).map(str::to_owned),
                anchor_yield: l.get("anchor_yield").and_then(Value::as_array).map_or(&[][..], |a| a).iter().map(|v| v.as_str().map(str::to_owned).ok_or_else(|| format!("layer {name}: anchor_yield is a list of stance names"))).collect::<Result<Vec<_>, _>>()?,
                restart: l.get("restart").and_then(Value::as_bool).unwrap_or(false),
                one_shot: l.get("one_shot").and_then(Value::as_bool).unwrap_or(false),
                graph,
                aim,
                name,
            });
        }
        let ik = doc.get("ik").and_then(Value::as_array).map_or(&[][..], |l| l).iter().map(|item| ik_from(item, &params)).collect::<Result<Vec<_>, _>>()?;
        for one in &ik {
            if let Some(name) = one.yield_to.iter().find(|n| !layers.iter().any(|l: &LayerDef| &l.name == *n)) {
                return Err(format!("ik {}: yield_to names no layer {name}", one.name));
            }
        }
        let feet = match doc.get("feet") {
            None | Some(Value::Null) => None,
            Some(f) => {
                let pelvis = f.get("pelvis").and_then(Value::as_str).ok_or("feet needs pelvis: a bone")?.to_owned();
                let mut legs = Vec::new();
                for leg in f.get("legs").and_then(Value::as_array).ok_or("feet needs legs: [thigh, shin, foot] lists")? {
                    let leg = leg.as_array().filter(|l| l.len() == 3).ok_or("a leg is [thigh, shin, foot]")?;
                    let bone = |i: usize| leg[i].as_str().map(str::to_owned).ok_or("a leg is three bone names");
                    legs.push([bone(0)?, bone(1)?, bone(2)?]);
                }
                let weight = weight_from(f.get("weight"), &params, "feet")?;
                let plant: Vec<String> = match f.get("plant") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(p) => p.as_array().filter(|p| p.len() == legs.len()).ok_or("feet plant is one curve name per leg")?.iter().map(|c| c.as_str().map(str::to_owned).ok_or("feet plant is one curve name per leg")).collect::<Result<_, _>>()?,
                };
                let ease = finite(f.get("ease"), 0.0, "feet ease")?.max(0.0);
                let align = f.get("align").and_then(Value::as_bool).unwrap_or(false);
                Some(FeetDef { pelvis, legs, weight, plant, ease, align })
            }
        };
        let look = doc.get("look").filter(|v| !v.is_null()).map(|l| look_from(l, &params).map_err(|e| format!("look: {e}"))).transpose()?;
        check_yields(&layers, look.as_ref(), directional.as_ref())?;
        let turn = doc.get("turn").filter(|v| !v.is_null()).map(|t| turn_from(t, &params, clips).map_err(|e| format!("turn: {e}"))).transpose()?;
        Ok(AnimatorDef { params, defaults, ranges, base, directional, turn, layers, ik, feet, look })
    }
}

/// Step a one-shot layer's play on `tick`: start the state the host asked
/// for, keep the clip's time, end the play at the clip's end. True while
/// the layer should hold its weight (until `blend_out` before the end).
fn one_shot(def: &LayerDef, run: &mut LayerRun, source: &PoseSource<'_>, tick: u32) -> bool {
    if let Some((state, back)) = run.queued.take() {
        let start = tick.saturating_sub(back);
        run.character.restart(start);
        run.character.state = state;
        run.playing = Some((state, start));
    }
    let Some((state, start)) = run.playing else { return false };
    let duration = def.graph.states.get(usize::from(state)).and_then(crate::animation::AnimState::clip).and_then(|c| source.clips.get(usize::from(c))).map_or(0.0, |c| c.duration);
    run.play_time = crate::animation::pose_time(tick.saturating_sub(start));
    if run.play_time >= duration {
        run.playing = None;
        return false;
    }
    run.play_time + def.blend_out < duration
}

#[derive(Clone, Debug)]
struct LayerRun {
    character: AnimCharacter,
    weight: f32,
    fade: Fade,
    /// The anchor bone's slot.
    anchor: Option<usize>,
    mask: Vec<f32>,
    pose: Vec<JointTransform>,
    /// Five sampled poses for an aim offset: the reference and four corners.
    scratch: Vec<Vec<[f32; 10]>>,
    /// A one-shot layer: the state the host asked for, played from the next
    /// tick (and the ticks it started before that one); the state playing,
    /// its start tick, and its time on the last tick.
    queued: Option<(u16, u32)>,
    playing: Option<(u16, u32)>,
    play_time: f32,
}

/// One character's base graph and layers. [`Animator::bind`] allocates;
/// [`Animator::tick`] does not.
#[derive(Clone)]
pub struct Animator {
    pub def: AnimatorDef,
    pub params: Vec<f32>,
    base: AnimCharacter,
    base_rate: f32,
    base_tick: u32,
    base_fraction: f64,
    last_tick: u32,
    layers: Vec<LayerRun>,
    pose: Vec<JointTransform>,
    no_events: Vec<Option<crate::animation::FiredCue>>,
    /// The directional blend's shared phase, 0 to 1, and its last samples:
    /// four (clip, weight) for the base set and four for each stance, and each sample's speed.
    phase: f32,
    active: Vec<(u16, f32)>,
    active_speed: Vec<f32>,
    walk: Vec<Vec<[f32; 10]>>,
    /// Each stance's current weight.
    stance_weight: Vec<f32>,
    stance_fade: Vec<Fade>,
    /// The turn in place: its clip, time and weight, the pose it samples, and the yaw the host has not taken.
    turning: Option<(u16, f32)>,
    turn_weight: f32,
    turn_pose: Vec<[f32; 10]>,
    turned: f32,
    /// The still samples' own clock, seconds.
    still_time: f32,
    /// The skeleton IK needs, the IK chains by slot, the sockets the host set
    /// (bone slot and offset from its rest head, in the rest frame), the last miss of each IK.
    skeleton: Option<crate::pose::Skeleton>,
    chains: Vec<Option<[usize; 3]>>,
    sockets: BTreeMap<String, Vec<(usize, genos_math::Vec3, f32)>>,
    /// A socket's turn for the end joint of the IK that reaches it: the bone
    /// slot, the turn in that bone's frame, and how far the end turns to it.
    socket_turns: BTreeMap<String, (usize, genos_math::Quat, f32)>,
    world: Vec<(genos_math::Quat, genos_math::Vec3)>,
    ik_miss: Vec<f32>,
    /// Each IK's current weight.
    ik_weight: Vec<f32>,
    ik_fade: Vec<Fade>,
    ground: Option<Ground>,
    /// The pelvis slot and each leg's slots, and the last pelvis drop and ankle misses.
    feet: Option<(usize, Vec<[usize; 3]>)>,
    pub pelvis_offset: f32,
    feet_miss: Vec<f32>,
    /// Each leg's eased rise, its plant share on the last tick, and whether easing has started.
    eased: Vec<f32>,
    plants: Vec<f32>,
    eased_ready: bool,
    /// The real frame time the host gave for the next tick's easing.
    frame_dt: f32,
    /// Named curves of the clips (clip, name, (time, value) keys), as the host set them.
    curves: Vec<Curve>,
    /// The look bones' slots.
    look: Vec<usize>,
    /// The skeleton's joint limits and share rules, whether the pose is
    /// pulled inside them, and on the last tick each joint's largest excess
    /// as asked (by the layers, the look and the IK) and as kept.
    limits: crate::limits::Limits,
    clamp: bool,
    asked: Vec<f32>,
    kept: Vec<f32>,
}

impl std::fmt::Debug for Animator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Animator").field("params", &self.def.params).field("values", &self.params).field("layers", &self.layer_weights()).finish_non_exhaustive()
    }
}

fn unpack(packed: &[[f32; 10]], out: &mut [JointTransform]) {
    for (slot, v) in out.iter_mut().zip(packed) {
        *slot = JointTransform::from_parts([v[0], v[1], v[2]], [v[3], v[4], v[5], v[6]], [v[7], v[8], v[9]]);
    }
}

impl Animator {
    /// Bind `def` to a skeleton whose joints are `joints` (slot order) and
    /// whose bone groups are `groups` (group name to bone name to weight).
    ///
    /// # Errors
    /// A layer names a group the skeleton does not have.
    pub fn bind(def: AnimatorDef, joints: &[String], groups: &BTreeMap<String, BTreeMap<String, f32>>, settings: AnimationSettings) -> Result<Animator, String> {
        let make = |count: usize| {
            let mut c = AnimCharacter::bind(joints.len(), settings);
            c.params = vec![0.0; count];
            c
        };
        let mut layers = Vec::new();
        for layer in &def.layers {
            let mask = match &layer.mask {
                None => Vec::new(),
                Some(group) => {
                    let weights = groups.get(group).ok_or_else(|| format!("layer {}: the skeleton has no bone group {group}", layer.name))?;
                    joints.iter().map(|j| weights.get(j).copied().unwrap_or(0.0).clamp(0.0, 1.0)).collect()
                }
            };
            let scratch = if layer.aim.is_some() { vec![vec![[0.0; 10]; joints.len()]; 5] } else { Vec::new() };
            let anchor = layer.anchor.as_ref().map(|a| joints.iter().position(|j| j == a).ok_or_else(|| format!("layer {}: the skeleton has no bone {a}", layer.name))).transpose()?;
            layers.push(LayerRun { character: make(def.params.len()), weight: 0.0, fade: Fade::new(0.0), anchor, mask, pose: vec![JointTransform::IDENTITY; joints.len()], scratch, queued: None, playing: None, play_time: 0.0 });
        }
        let look = def.look.as_ref().map_or_else(|| Ok(Vec::new()), |l| l.bones.iter().map(|(b, _, _)| joints.iter().position(|j| j == b).ok_or_else(|| format!("look: the skeleton has no bone {b}"))).collect::<Result<Vec<usize>, String>>())?;
        // The base sample set and each stance's; none without directional locomotion.
        let sets = def.directional.as_ref().map_or(0, |d| 1 + d.stances.len());
        Ok(Animator {
            params: def.defaults.clone(),
            base: make(def.params.len()),
            base_rate: 1.0,
            base_tick: 0,
            base_fraction: 0.0,
            last_tick: 0,
            layers,
            pose: vec![JointTransform::IDENTITY; joints.len()],
            no_events: Vec::new(),
            phase: 0.0,
            active: vec![(0, 0.0); sets * 4],
            active_speed: vec![0.0; sets * 4],
            walk: vec![vec![[0.0; 10]; joints.len()]; sets * 4],
            stance_weight: vec![0.0; sets.saturating_sub(1)],
            stance_fade: vec![Fade::new(0.0); sets.saturating_sub(1)],
            turning: None,
            turn_weight: 0.0,
            turn_pose: if def.turn.is_some() { vec![[0.0; 10]; joints.len()] } else { Vec::new() },
            turned: 0.0,
            still_time: 0.0,
            skeleton: None,
            chains: def.ik.iter().map(|ik| {
                let slot = |n: &str| joints.iter().position(|j| j == n);
                Some([slot(&ik.chain[0])?, slot(&ik.chain[1])?, slot(&ik.chain[2])?])
            }).collect(),
            sockets: BTreeMap::new(),
            socket_turns: BTreeMap::new(),
            world: Vec::with_capacity(joints.len()),
            ik_miss: vec![f32::NAN; def.ik.len()],
            ik_weight: def.ik.iter().map(|ik| if ik.blend_in > 0.0 { 0.0 } else { 1.0 }).collect(),
            ik_fade: def.ik.iter().map(|ik| Fade::new(if ik.blend_in > 0.0 { 0.0 } else { 1.0 })).collect(),
            ground: None,
            feet: def.feet.as_ref().and_then(|f| {
                let slot = |n: &str| joints.iter().position(|j| j == n);
                let legs: Option<Vec<[usize; 3]>> = f.legs.iter().map(|l| Some([slot(&l[0])?, slot(&l[1])?, slot(&l[2])?])).collect();
                Some((slot(&f.pelvis)?, legs?))
            }),
            pelvis_offset: 0.0,
            feet_miss: def.feet.as_ref().map_or_else(Vec::new, |f| vec![f32::NAN; f.legs.len()]),
            eased: def.feet.as_ref().map_or_else(Vec::new, |f| vec![0.0; f.legs.len()]),
            plants: def.feet.as_ref().map_or_else(Vec::new, |f| vec![1.0; f.legs.len()]),
            eased_ready: false,
            frame_dt: 0.0,
            curves: Vec::new(),
            look,
            limits: crate::limits::Limits::default(),
            clamp: settings.limits,
            asked: vec![0.0; joints.len()],
            kept: vec![0.0; joints.len()],
            def,
        })
    }

    /// Set parameter `name`.
    ///
    /// # Errors
    /// No parameter has that name, or the value is not finite.
    pub fn set(&mut self, name: &str, value: f32) -> Result<(), String> {
        if !value.is_finite() {
            return Err(format!("{name}: {value} is not finite"));
        }
        let index = self.def.params.iter().position(|p| p == name).ok_or_else(|| format!("no parameter {name}; the parameters are {}", self.def.params.join(", ")))?;
        self.params[index] = value;
        Ok(())
    }

    fn target(&self, weight: &Weight) -> f32 {
        match weight {
            Weight::Fixed(w) => *w,
            Weight::Param(i) => self.params.get(*i).copied().unwrap_or(0.0).clamp(0.0, 1.0),
        }
    }

    /// Set playback speed for the non-directional base graph. A rate of
    /// zero pauses it. The default is 1 and the maximum is 4. Layers, turns
    /// and directional locomotion always use the original simulation clock.
    pub fn set_base_rate(&mut self, rate: f32) {
        self.base_rate = if rate.is_finite() { rate.clamp(0.0, 4.0) } else { 1.0 };
    }

    fn base_frame(&mut self, frame: AnimFrame) -> AnimFrame {
        // Accumulate elapsed ticks so changing speed never rescales the
        // clip's history. Keep the fractional remainder across changes.
        let elapsed = frame.tick.wrapping_sub(self.last_tick);
        self.last_tick = frame.tick;
        let advance = if self.base_rate.to_bits() == 1.0_f32.to_bits() {
            elapsed
        } else {
            let due = self.base_fraction + f64::from(elapsed) * f64::from(self.base_rate);
            self.base_fraction = due.fract();
            u32::try_from(genos_math::floor_i32(due)).unwrap_or_default()
        };
        self.base_tick = self.base_tick.wrapping_add(advance);
        AnimFrame { tick: self.base_tick, ..frame }
    }

    /// Advance one sim tick and return the pose: the base graph, then each
    /// layer through its mask at its current weight.
    pub fn tick(&mut self, source: &PoseSource<'_>, frame: AnimFrame) -> &[JointTransform] {
        self.evaluate(source, frame, None)
    }

    /// Evaluate a shared asset at this actor's own gait and action times.
    /// The first request for a clip phase initializes its immutable pose.
    pub fn tick_shared(&mut self, shared: &SharedPoses, frame: AnimFrame) -> &[JointTransform] {
        self.evaluate(&shared.source(), frame, Some(shared))
    }

    fn evaluate(&mut self, source: &PoseSource<'_>, frame: AnimFrame, shared: Option<&SharedPoses>) -> &[JointTransform] {
        let step = 1.0 / f32::from(u16::try_from(SIM_HZ).unwrap_or(60));
        if let Some(directional) = &self.def.directional {
            let angle = self.params.get(directional.angle).copied().unwrap_or(0.0);
            let speed = self.params.get(directional.speed).copied().unwrap_or(0.0).max(0.0);
            // Each stance's weight steps toward its target on the sim tick.
            for ((stance, weight), fade) in directional.stances.iter().zip(self.stance_weight.iter_mut()).zip(self.stance_fade.iter_mut()) {
                let target = match &stance.weight {
                    Weight::Fixed(w) => *w,
                    Weight::Param(i) => self.params.get(*i).copied().unwrap_or(0.0).clamp(0.0, 1.0),
                };
                *weight = fade.step(target, stance.blend_in, stance.blend_out, step, stance.ease);
            }
            // The base set's share is what the stances over it leave; each stance's, its weight times what the later ones leave.
            let sets = 1 + directional.stances.len();
            for set in 0..sets {
                let samples = if set == 0 { &directional.samples } else { &directional.stances[set - 1].samples };
                let own = if set == 0 { 1.0 } else { self.stance_weight[set - 1] };
                let left: f32 = self.stance_weight[set..].iter().map(|w| 1.0 - w).product();
                for (k, (clip, weight, sample_speed)) in directional_weights(samples, angle, speed).into_iter().enumerate() {
                    self.active[set * 4 + k] = (clip, weight * own * left);
                    self.active_speed[set * 4 + k] = sample_speed;
                }
            }
            // The moving samples' natural rate (cycles a second) and blended stride (metres). Joint
            // turns blend by slerp, which keeps a swing's size, so two strides along different
            // angles blend to the weighted sum of their lengths (not of their vectors).
            let (mut total, mut duration, mut stride) = (0.0, 0.0, 0.0_f32);
            for ((clip, weight), sample_speed) in self.active.iter().zip(&self.active_speed) {
                if *sample_speed <= 1e-4 {
                    continue;
                }
                let length = source.clips.get(usize::from(*clip)).map_or(0.0, |c| c.duration);
                total += weight;
                duration += weight * length;
                stride += weight * sample_speed * length;
            }
            let natural = if duration > 1e-6 { total / duration } else { 0.0 };
            // The phase moves so the blend's summed stride covers the ground at `speed`,
            // within PHASE_WARP of the samples' own rate (past it the feet slide).
            let rate = if stride > 1e-5 && speed > 1e-4 { (speed / stride).clamp(natural / PHASE_WARP, natural * PHASE_WARP) } else { natural };
            self.phase = (self.phase + step * rate).fract();
            // Wrapped at an hour (a whole number of 2, 2.4 and 3.2 s stands), so the clock keeps its precision.
            self.still_time = (self.still_time + step) % 3600.0;
            for (((clip, weight), sample_speed), slot) in self.active.iter().zip(&self.active_speed).zip(self.walk.iter_mut()) {
                if *weight <= 0.0 {
                    continue;
                }
                if let Some(clip) = source.clips.get(usize::from(*clip)) {
                    let n = slot.len().min(source.rest_t.len());
                    // A still sample (a stand) keeps its own clock; the moving ones share the phase.
                    let time = if *sample_speed <= 1e-4 { self.still_time.rem_euclid(clip.duration.max(1e-6)) } else { self.phase * clip.duration };
                    genos_load::sample_clip(clip, &source.rest_t[..n], &source.rest_r[..n], &source.rest_s[..n], time, &mut slot[..n]);
                }
            }
            blend_weighted(&self.active, &self.walk, &mut self.pose);
        } else {
            self.base.params.clone_from(&self.params);
            let base_frame = self.base_frame(frame);
            if !shared.is_some_and(|bank| bank.sample(&self.def.base, &mut self.base, base_frame)) {
                tick(&self.def.base, source, &mut self.base, base_frame, None, &mut self.no_events);
            }
            unpack(&self.base.pose, &mut self.pose);
        }
        self.turn_in_place(source, step);
        for (index, run) in self.layers.iter_mut().enumerate() {
            let def = &self.def.layers[index];
            let mut target = match &def.weight {
                Weight::Fixed(w) => *w,
                Weight::Param(i) => self.params.get(*i).copied().unwrap_or(0.0).clamp(0.0, 1.0),
            };
            if def.one_shot {
                if !one_shot(def, run, source, frame.tick) {
                    target = 0.0;
                }
            } else if run.weight <= 0.0 && target > 0.0 && def.restart {
                run.character.restart(frame.tick);
            }
            run.weight = run.fade.step(target, def.blend_in, def.blend_out, step, def.ease);
            if run.weight <= 0.0 {
                continue;
            }
            if let Some(aim) = &def.aim {
                aim_delta(aim, &self.params, source, &mut run.scratch, &mut run.pose);
            } else {
                run.character.params.clone_from(&self.params);
                if !shared.is_some_and(|bank| bank.sample(&def.graph, &mut run.character, frame)) {
                    tick(&def.graph, source, &mut run.character, frame, None, &mut self.no_events);
                }
                unpack(&run.character.pose, &mut run.pose);
            }
            let layer = [LayerSample { mode: def.mode, weight: run.weight, mask: &run.mask, pose: &run.pose }];
            let _ = apply_layers(&mut self.pose, &layer);
            if let (Some(slot), Some(skeleton)) = (run.anchor, &self.skeleton) {
                let stances = self.def.directional.as_ref().map_or(&[][..], |d| &d.stances[..]);
                let given: f32 = def.anchor_yield.iter().filter_map(|n| stances.iter().position(|s| &s.name == n)).map(|i| 1.0 - self.stance_weight.get(i).copied().unwrap_or(0.0)).product();
                hold_anchor(skeleton, &mut self.pose, &run.pose, slot, run.weight * (1.0 - self.turn_weight) * given, &mut self.world);
            }
        }
        self.asked.iter_mut().for_each(|a| *a = 0.0);
        self.hold_limits(None);
        self.look_at();
        self.place_feet(source);
        self.reach(step);
        if let Some(skeleton) = &self.skeleton {
            self.kept = self.limits.excess(skeleton, &self.pose);
        }
        &self.pose
    }

    /// Record how far joints are past their limits (all, or only `slots`) and pull them in when the clamp is on.
    fn hold_limits(&mut self, slots: Option<&[usize]>) {
        let Some(skeleton) = &self.skeleton else { return };
        if self.limits.is_empty() {
            return;
        }
        let all: Vec<usize> = (0..self.pose.len()).collect();
        for &slot in slots.unwrap_or(&all) {
            hold(&self.limits, self.clamp, skeleton, &mut self.pose, &mut self.asked, slot);
        }
    }

    /// The skeleton's joint limits and share rules (`limits::Limits::bind`).
    pub fn set_limits(&mut self, limits: crate::limits::Limits) {
        self.limits = limits;
    }

    /// The joint limits and share rules it holds the pose inside.
    #[must_use]
    pub fn limits(&self) -> &crate::limits::Limits {
        &self.limits
    }

    /// Pull the pose inside the limits (on), or only report (off): `AnimationSettings::limits`.
    pub fn set_clamp(&mut self, on: bool) {
        self.clamp = on;
    }

    /// The joints past their limits on the last tick: as the layers, the look
    /// and the IK asked, and as kept (0 with the clamp on). `joints` names the slots.
    #[must_use]
    pub fn past_limits(&self, joints: &[String]) -> Vec<crate::limits::PastLimit> {
        joints
            .iter()
            .zip(self.asked.iter().zip(&self.kept))
            .filter(|(_, (a, k))| **a > LIMIT_REPORT_DEG || **k > LIMIT_REPORT_DEG)
            .map(|(bone, (a, k))| crate::limits::PastLimit { bone: bone.clone(), asked: *a, kept: *k })
            .collect()
    }

    /// The IK chains after the layers, each at its eased weight times what the layers it yields to leave.
    fn reach(&mut self, step: f32) {
        if let Some(skeleton) = &self.skeleton {
            for (index, ik) in self.def.ik.iter().enumerate() {
                let target = match &ik.weight {
                    Weight::Fixed(w) => *w,
                    Weight::Param(i) => self.params.get(*i).copied().unwrap_or(0.0).clamp(0.0, 1.0),
                };
                // The weight steps toward its target on the sim tick, as a layer's does.
                let (Some(weight), Some(fade)) = (self.ik_weight.get_mut(index), self.ik_fade.get_mut(index)) else { continue };
                *weight = fade.step(target, ik.blend_in, ik.blend_out, step, ik.ease);
                let given: f32 = ik.yield_to.iter().filter_map(|n| self.def.layers.iter().position(|l| &l.name == n)).map(|i| 1.0 - self.layers.get(i).map_or(0.0, |r| r.weight)).product();
                let weight = *weight * given;
                let (Some(Some(chain)), Some(binding)) = (self.chains.get(index), self.sockets.get(&ik.target)) else { continue };
                if weight <= 0.0 {
                    continue;
                }
                crate::ik::world(skeleton, &self.pose, &mut self.world);
                // A surface socket is skinned by several bones, as its anchor is.
                let mut target = genos_math::Vec3::new(0.0, 0.0, 0.0);
                let mut total = 0.0;
                for (bone, offset, w) in binding {
                    let Some((q, t)) = self.world.get(*bone).copied() else { continue };
                    target += (t + q.rotate(*offset)) * *w;
                    total += *w;
                }
                if total <= 0.0 {
                    continue;
                }
                let target = target * (1.0 / total);
                // An arm's elbow passes down when the arm is nearly straight.
                self.ik_miss[index] = crate::ik::two_bone_toward(skeleton, &mut self.pose, *chain, target, weight, genos_math::Vec3::new(0.0, -1.0, 0.0), &mut self.world);
                // A socket with a turn: the end joint turns toward it by the IK's weight.
                if let Some((bone, turn, share)) = self.socket_turns.get(&ik.target).copied() {
                    if let Some((q, _)) = self.world.get(bone).copied() {
                        crate::ik::turn_end(skeleton, &mut self.pose, chain[2], crate::ik::mul(q, turn).normalize(), weight * share.clamp(0.0, 1.0), &mut self.world);
                    }
                }
                // The chain inside its limits; the miss is then what is left after the clamp.
                if !self.limits.is_empty() {
                    for &slot in chain {
                        if self.clamp && slot == chain[2] && self.socket_turns.contains_key(&ik.target) {
                            let excess = self.limits.clamp_grip(skeleton, &mut self.pose, slot);
                            self.asked[slot] = self.asked[slot].max(excess);
                        } else {
                            hold(&self.limits, self.clamp, skeleton, &mut self.pose, &mut self.asked, slot);
                        }
                    }
                    if self.clamp {
                        crate::ik::world(skeleton, &self.pose, &mut self.world);
                        if let Some((_, end)) = self.world.get(chain[2]).copied() {
                            self.ik_miss[index] = (end - target).length();
                        }
                    }
                }
            }
        }
    }

    /// Start, play or end the turn in place over the base pose.
    fn turn_in_place(&mut self, source: &PoseSource<'_>, step: f32) {
        let Some(def) = &self.def.turn else { return };
        let error = self.params.get(def.angle).copied().unwrap_or(0.0);
        let still = self.params.get(def.speed).copied().unwrap_or(0.0).abs() < def.still;
        if self.turning.is_none() && self.turn_weight <= 0.0 && still && error.abs() > def.threshold {
            self.turning = Some((if error > 0.0 { def.left } else { def.right }, 0.0));
        }
        let Some((clip_index, time)) = self.turning else { return };
        let Some(clip) = source.clips.get(usize::from(clip_index)) else {
            self.turning = None;
            return;
        };
        let fade = if def.blend_in > 0.0 { step / def.blend_in } else { 1.0 };
        if still {
            if time + step >= clip.duration {
                // The clip ends turned by the yaw: the host turns the body, and the base pose carries on.
                self.turned += if clip_index == def.left { def.yaw } else { -def.yaw };
                self.turning = None;
                self.turn_weight = 0.0;
                return;
            }
            self.turn_weight = (self.turn_weight + fade).min(1.0);
        } else {
            self.turn_weight = (self.turn_weight - fade).max(0.0);
            if self.turn_weight <= 0.0 {
                self.turning = None;
                return;
            }
        }
        let time = (time + step).min(clip.duration);
        self.turning = Some((clip_index, time));
        let n = self.turn_pose.len().min(source.rest_t.len());
        genos_load::sample_clip(clip, &source.rest_t[..n], &source.rest_r[..n], &source.rest_s[..n], time, &mut self.turn_pose[..n]);
        let w = self.turn_weight;
        for (slot, v) in self.pose.iter_mut().zip(&self.turn_pose) {
            let next = JointTransform::from_parts([v[0], v[1], v[2]], [v[3], v[4], v[5], v[6]], [v[7], v[8], v[9]]);
            *slot = JointTransform { translation: slot.translation + (next.translation - slot.translation) * w, rotation: slot.rotation.slerp(next.rotation, w), scale: slot.scale + (next.scale - slot.scale) * w };
        }
    }

    /// Play state `state` of the one-shot layer `layer` once, from the next
    /// tick: the layer blends in, plays the state's clip from its start, and
    /// blends out before the clip ends. A play while another plays starts the
    /// new one at once.
    ///
    /// # Errors
    /// No one-shot layer has that name, or it has no such state.
    pub fn play(&mut self, layer: &str, state: &str) -> Result<(), String> {
        self.play_from(layer, state, 0.0)
    }

    /// [`Animator::play`], the clip started `seconds` before the next tick
    /// (a replicated action that started before this client saw it). The
    /// layer still blends in from that tick.
    ///
    /// # Errors
    /// As [`Animator::play`].
    pub fn play_from(&mut self, layer: &str, state: &str, seconds: f32) -> Result<(), String> {
        let index = self.def.layers.iter().position(|l| l.name == layer && l.one_shot).ok_or_else(|| format!("no one-shot layer {layer}"))?;
        let states = &self.def.layers[index].graph.states;
        let at = states.iter().position(|s| s.name == state).and_then(|i| u16::try_from(i).ok()).ok_or_else(|| format!("layer {layer} has no state {state}; it has {}", states.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")))?;
        let back = (seconds.max(0.0) * f32::from(u16::try_from(crate::animation::SIM_HZ).unwrap_or(60))).round();
        let back = if back >= 1.0 { format!("{back:.0}").parse().unwrap_or(0) } else { 0 };
        if let Some(run) = self.layers.get_mut(index) {
            run.queued = Some((at, back));
        }
        Ok(())
    }

    /// The state the one-shot layer `layer` plays, its clip and its time
    /// (seconds since it started, on the last tick); `None` between plays.
    #[must_use]
    pub fn playing(&self, layer: &str) -> Option<(String, u16, f32)> {
        let index = self.def.layers.iter().position(|l| l.name == layer)?;
        let run = self.layers.get(index)?;
        let (state, _) = run.playing?;
        let s = self.def.layers[index].graph.states.get(usize::from(state))?;
        Some((s.name.clone(), s.clip()?, run.play_time))
    }

    /// A play of `layer` is asked for or plays.
    #[must_use]
    pub fn busy(&self, layer: &str) -> bool {
        self.def.layers.iter().position(|l| l.name == layer).and_then(|i| self.layers.get(i)).is_some_and(|r| r.queued.is_some() || r.playing.is_some())
    }

    /// The yaw (degrees, + left) the turns in place finished since the last
    /// call. The host turns the body by it and lowers its yaw error by it.
    pub fn take_turn(&mut self) -> f32 {
        std::mem::take(&mut self.turned)
    }

    /// The turn in place playing now: its clip and time.
    #[must_use]
    pub fn turning(&self) -> Option<(u16, f32)> {
        self.turning
    }

    /// The skeleton IK works on (the one the pose's slots index).
    pub fn set_skeleton(&mut self, skeleton: crate::pose::Skeleton) {
        self.skeleton = Some(skeleton);
    }

    /// Socket `name` as the host set it: its bone slot and its offset from
    /// the bone's rest head (for a skinned socket, its heaviest bone's).
    #[must_use]
    pub fn socket(&self, name: &str) -> Option<(usize, genos_math::Vec3)> {
        self.sockets.get(name).and_then(|b| b.first()).map(|(bone, offset, _)| (*bone, *offset))
    }

    /// Socket `name` as the host set it: each bone slot, the offset from its
    /// rest head in the rest frame, and its weight.
    #[must_use]
    pub fn socket_binding(&self, name: &str) -> Option<&[(usize, genos_math::Vec3, f32)]> {
        self.sockets.get(name).map(Vec::as_slice)
    }

    /// Place socket `name` on joint slot `bone`, `offset` from its rest head in the rest frame.
    pub fn set_socket(&mut self, name: &str, bone: usize, offset: genos_math::Vec3) {
        self.sockets.insert(name.to_owned(), vec![(bone, offset, 1.0)]);
    }

    /// Turn the end joint of the IK that reaches socket `name` toward
    /// `turn` in joint slot `bone`'s frame, by `share` of the IK's weight
    /// (the IK otherwise keeps the end joint's turn); `None` removes it.
    pub fn set_socket_turn(&mut self, name: &str, turn: Option<(usize, genos_math::Quat, f32)>) {
        match turn {
            Some(t) => {
                self.socket_turns.insert(name.to_owned(), t);
            }
            None => {
                self.socket_turns.remove(name);
            }
        }
    }

    /// Place socket `name` on several bones, as a surface socket's anchor is
    /// skinned: each joint slot, the offset from its rest head in the rest
    /// frame, and its weight, heaviest first. The target is the weighted
    /// mean of where each bone carries its offset. An empty list removes it.
    pub fn set_socket_skinned(&mut self, name: &str, binding: Vec<(usize, genos_math::Vec3, f32)>) {
        if binding.is_empty() {
            self.sockets.remove(name);
        } else {
            self.sockets.insert(name.to_owned(), binding);
        }
    }

    /// The ground the feet stand on; `None` is flat ground at the clip's floor.
    pub fn set_ground(&mut self, ground: Option<Ground>) {
        self.ground = ground;
    }

    /// The real time since the last frame, seconds: the next tick eases the
    /// feet by it (cosmetic time, not the sim tick). A host that draws calls
    /// it once a frame; without it the feet hold their eased place.
    pub fn set_frame_dt(&mut self, dt: f32) {
        self.frame_dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
    }

    /// Give clip `clip` (an index into the pose source's clips) the curve
    /// `name`: `(time, value)` keys, time rising. A foot's plant curve is one.
    pub fn set_curve(&mut self, clip: u16, name: &str, keys: Vec<(f32, f32)>) {
        self.curves.retain(|(c, n, _)| !(*c == clip && n == name));
        self.curves.push((clip, name.to_owned(), keys));
    }

    /// Each leg's plant share on the last tick (1 on the ground, 0 in the air).
    #[must_use]
    pub fn plants(&self) -> &[f32] {
        &self.plants
    }

    /// Feet on the ground (after the look, before the hands): the pelvis drop,
    /// each leg by its plant share, and each planted foot turned to the ground.
    fn place_feet(&mut self, source: &PoseSource<'_>) {
    // Cosmetic easing steps by the real frame time the host gave, once a frame.
    let dt = std::mem::take(&mut self.frame_dt);
    if let (Some(skeleton), Some(ground), Some(def), Some((pelvis, legs))) = (&self.skeleton, &self.ground, &self.def.feet, &self.feet) {
        let weight = match &def.weight {
            Weight::Fixed(w) => *w,
            Weight::Param(i) => self.params.get(*i).copied().unwrap_or(0.0).clamp(0.0, 1.0),
        };
        if weight > 0.0 {
            for (index, slot) in self.plants.iter_mut().enumerate() {
                *slot = def.plant.get(index).map_or(1.0, |name| {
                    let base = plant_value(&self.curves, &self.active, self.phase, self.def.directional.is_some(), source, name);
                    // A turn in place follows its own clip's curve by its weight.
                    match self.turning {
                        Some((clip, time)) => base + (curve_at(&self.curves, clip, name, time).unwrap_or(1.0).clamp(0.0, 1.0) - base) * self.turn_weight,
                        None => base,
                    }
                });
            }
            crate::ik::world(skeleton, &self.pose, &mut self.world);
            // The ground's rise under each ankle, against the flat ground the clip was made on.
            let mut drops = [0.0_f32; 4];
            for (slot, leg) in drops.iter_mut().zip(legs) {
                let ankle = self.world.get(leg[2]).map_or(genos_math::Vec3::ZERO, |w| w.1);
                *slot = ground(ankle.x, ankle.z).unwrap_or(0.0) * weight;
            }
            let lowest = drops[..legs.len().min(4)].iter().copied().fold(f32::INFINITY, f32::min);
            let lowest = if lowest.is_finite() { lowest } else { 0.0 };
            // Ease toward the targets by real time; the first frame, or no easing, snaps.
            let share = if self.eased_ready && def.ease > 0.0 { 1.0 - (-dt / def.ease).exp() } else { 1.0 };
            self.eased_ready = true;
            self.pelvis_offset += (lowest - self.pelvis_offset) * share;
            for (eased, drop) in self.eased.iter_mut().zip(drops) {
                *eased += (drop - *eased) * share;
            }
            if let Some(joint) = self.pose.get_mut(*pelvis) {
                joint.translation.y += self.pelvis_offset;
            }
            for (index, leg) in legs.iter().enumerate() {
                crate::ik::world(skeleton, &self.pose, &mut self.world);
                let ankle = self.world.get(leg[2]).map_or(genos_math::Vec3::ZERO, |w| w.1);
                // A planted foot stands on its ground; a lifted one keeps the clip's height over the pelvis.
                let plant = self.plants.get(index).copied().unwrap_or(1.0);
                let rise = self.eased.get(index).copied().unwrap_or(0.0) * plant + self.pelvis_offset * (1.0 - plant);
                let target = ankle + genos_math::Vec3::new(0.0, rise - self.pelvis_offset, 0.0);
                self.feet_miss[index] = crate::ik::two_bone(skeleton, &mut self.pose, *leg, target, 1.0, &mut self.world);
                if def.align {
                    crate::ik::world(skeleton, &self.pose, &mut self.world);
                    let ankle = self.world.get(leg[2]).map_or(genos_math::Vec3::ZERO, |w| w.1);
                    let normal = ground_normal(ground, ankle.x, ankle.z);
                    let turn = genos_math::Quat::IDENTITY.slerp(crate::ik::between(genos_math::Vec3::new(0.0, 1.0, 0.0), normal), weight * plant);
                    turn_in_world(skeleton, &mut self.pose, &self.world, leg[2], turn);
                }
            }
        }
    }
    }

    /// Turn the look bones toward the look direction (after the layers, before the feet).
    fn look_at(&mut self) {
        let (Some(skeleton), Some(def)) = (&self.skeleton, &self.def.look) else { return };
        let weight = match &def.weight {
            Weight::Fixed(w) => *w,
            Weight::Param(i) => self.params.get(*i).copied().unwrap_or(0.0).clamp(0.0, 1.0),
        };
        let given: f32 = def.yield_to.iter().filter_map(|n| self.def.layers.iter().position(|l| &l.name == n)).map(|i| 1.0 - self.layers.get(i).map_or(0.0, |r| r.weight)).product();
        let weight = weight * given;
        if weight <= 0.0 {
            return;
        }
        let (yaw, pitch) = (self.params.get(def.yaw).copied().unwrap_or(0.0), self.params.get(def.pitch).copied().unwrap_or(0.0));
        let turn = crate::ik::mul(genos_math::Quat::from_axis_angle(genos_math::Vec3::new(0.0, 1.0, 0.0), yaw.to_radians()), genos_math::Quat::from_axis_angle(genos_math::Vec3::new(-1.0, 0.0, 0.0), pitch.to_radians()));
        let want = turn.rotate(genos_math::Vec3::new(0.0, 0.0, 1.0));
        if let Some((rule, slots)) = def.chain.as_deref().and_then(|c| self.limits.share(c)).cloned() {
            let Some(&end) = slots.last() else { return };
            for (index, &slot) in slots.iter().enumerate() {
                crate::ik::world(skeleton, &self.pose, &mut self.world);
                let Some((head, _)) = self.world.get(end).copied() else { return };
                let full = crate::ik::between(head.rotate(genos_math::Vec3::new(0.0, 0.0, 1.0)), want);
                let parent = skeleton.joints().get(slot).and_then(|j| j.parent).and_then(|p| self.world.get(p.as_usize())).map_or(genos_math::Quat::IDENTITY, |w| w.0);
                let axes = self.limits.joints.get(slot).copied().flatten().map_or_else(|| genos_math::joint_limit::JointAxes::of(genos_math::Vec3::new(0.0, 1.0, 0.0)), |(_, a)| a);
                let part = genos_math::Quat::IDENTITY.slerp(crate::limits::share_part(&rule, index, axes, parent, full), weight);
                if let Some(joint) = self.pose.get_mut(slot) {
                    joint.rotation = crate::ik::mul(part, joint.rotation).normalize();
                }
                hold(&self.limits, self.clamp, skeleton, &mut self.pose, &mut self.asked, slot);
            }
            return;
        }
        let Some(&last) = self.look.last() else { return };
        for (slot, (_, share, limit)) in self.look.iter().zip(&def.bones) {
            crate::ik::world(skeleton, &self.pose, &mut self.world);
            let Some((head, _)) = self.world.get(last).copied() else { return };
            let facing = head.rotate(genos_math::Vec3::new(0.0, 0.0, 1.0));
            let full = crate::ik::between(facing, want);
            // The share of what is left, at most the bone's limit.
            let angle = 2.0 * full.w.clamp(-1.0, 1.0).acos();
            let step = (angle * share).min(limit.to_radians());
            let part = if angle > 1e-6 { genos_math::Quat::IDENTITY.slerp(full, (step / angle) * weight) } else { genos_math::Quat::IDENTITY };
            turn_in_world(skeleton, &mut self.pose, &self.world, *slot, part);
            hold(&self.limits, self.clamp, skeleton, &mut self.pose, &mut self.asked, *slot);
        }
    }

    /// The last pelvis drop and each leg's distance left from ankle to target.
    #[must_use]
    pub fn feet_state(&self) -> (f32, Vec<f32>) {
        (self.pelvis_offset, self.feet_miss.clone())
    }

    /// Each IK's name and its last distance left from the end joint to the target (NaN before it ran).
    #[must_use]
    pub fn ik_misses(&self) -> Vec<(String, f32)> {
        self.def.ik.iter().zip(&self.ik_miss).map(|(ik, m)| (ik.name.clone(), *m)).collect()
    }

    /// The directional blend's phase (0 to 1) and its clips with their weights.
    #[must_use]
    pub fn locomotion(&self) -> (f32, &[(u16, f32)]) {
        (self.phase, &self.active)
    }

    /// The pose of the last tick.
    #[must_use]
    pub fn pose(&self) -> &[JointTransform] {
        &self.pose
    }

    /// Local transforms in joint order, after the animator's IK and limits.
    /// Returns `None` until the host binds a skeleton.
    pub fn pose_mut(&mut self) -> Option<(&crate::pose::Skeleton, &mut [JointTransform])> {
        Some((self.skeleton.as_ref()?, &mut self.pose))
    }

    /// The active override layer's local pose before masking or blending.
    /// An inactive layer has no current sample.
    #[must_use]
    pub fn layer_pose(&self, name: &str) -> Option<&[JointTransform]> {
        let index = self.def.layers.iter().position(|l| l.name == name && matches!(l.mode, LayerMode::Override))?;
        let run = self.layers.get(index)?;
        (run.weight > 0.0).then_some(run.pose.as_slice())
    }

    /// Each layer's name, current weight and target weight.
    #[must_use]
    pub fn layer_weights(&self) -> Vec<(String, f32, f32)> {
        self.def.layers.iter().zip(&self.layers).map(|(d, r)| (d.name.clone(), r.weight, self.target(&d.weight))).collect()
    }

    /// The base state's name, then each layer's.
    #[must_use]
    pub fn states(&self) -> Vec<(String, String)> {
        let base = match (self.turning, &self.def.turn) {
            (Some((clip, _)), Some(turn)) => if clip == turn.left { "turn_left" } else { "turn_right" },
            _ => self.base.state_name(&self.def.base),
        };
        let mut out = vec![("base".to_owned(), base.to_owned())];
        for (d, r) in self.def.layers.iter().zip(&self.layers) {
            out.push((d.name.clone(), r.character.state_name(&d.graph).to_owned()));
        }
        out
    }
}

fn aim_from(value: &Value, params: &[String], clips: &[String]) -> Result<AimDef, String> {
    let param = |key: &str| -> Result<usize, String> {
        let name = value.get(key).and_then(Value::as_str).ok_or_else(|| format!("needs {key}: a parameter"))?;
        params.iter().position(|p| p == name).ok_or_else(|| format!("unknown parameter {name}"))
    };
    let clip = |v: Option<&Value>| -> Result<u16, String> {
        let name = v.and_then(Value::as_str).ok_or("a clip is named")?;
        clips.iter().position(|c| c == name).and_then(|i| u16::try_from(i).ok()).ok_or_else(|| format!("unknown clip {name}"))
    };
    let steps = |key: &str| -> Result<[f32; 3], String> {
        let list = value.get(key).and_then(Value::as_array).filter(|l| l.len() == 3).ok_or_else(|| format!("{key} is three rising degrees"))?;
        let mut out = [0.0; 3];
        for (slot, v) in out.iter_mut().zip(list) {
            *slot = finite(Some(v), 0.0, key)?;
        }
        if !(out[0] < out[1] && out[1] < out[2]) {
            return Err(format!("{key} is three rising degrees"));
        }
        Ok(out)
    };
    let rows = value.get("clips").and_then(Value::as_array).filter(|r| r.len() == 3).ok_or("clips is three rows (pitch down, level, up) of three clips (yaw right, centre, left)")?;
    let mut grid = [[0_u16; 3]; 3];
    for (r, row) in rows.iter().enumerate() {
        let row = row.as_array().filter(|c| c.len() == 3).ok_or("each clips row has three clips")?;
        for (c, cell) in row.iter().enumerate() {
            grid[r][c] = clip(Some(cell))?;
        }
    }
    Ok(AimDef { pitch: param("pitch")?, yaw: param("yaw")?, pitch_steps: steps("pitch_steps")?, yaw_steps: steps("yaw_steps")?, reference: clip(value.get("reference"))?, clips: grid })
}

/// Where `value` falls on three rising steps: the lower index and the weight toward the next.
fn cell(value: f32, steps: [f32; 3]) -> (usize, f32) {
    let v = value.clamp(steps[0], steps[2]);
    let i = usize::from(v > steps[1]);
    let span = steps[i + 1] - steps[i];
    (i, if span > 0.0 { (v - steps[i]) / span } else { 0.0 })
}

fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// The aim offset's delta pose: the four grid poses around the aim, each as
/// its difference from the reference, blended bilinearly.
fn aim_delta(aim: &AimDef, params: &[f32], source: &PoseSource<'_>, scratch: &mut [Vec<[f32; 10]>], out: &mut [JointTransform]) {
    let (row, ty) = cell(params.get(aim.pitch).copied().unwrap_or(0.0), aim.pitch_steps);
    let (col, tx) = cell(params.get(aim.yaw).copied().unwrap_or(0.0), aim.yaw_steps);
    let picks = [aim.reference, aim.clips[row][col], aim.clips[row][col + 1], aim.clips[row + 1][col], aim.clips[row + 1][col + 1]];
    for (slot, clip) in scratch.iter_mut().zip(picks) {
        if let Some(clip) = source.clips.get(usize::from(clip)) {
            let n = slot.len().min(source.rest_t.len());
            genos_load::sample_clip(clip, &source.rest_t[..n], &source.rest_r[..n], &source.rest_s[..n], 0.0, &mut slot[..n]);
        }
    }
    let delta = |pose: &[f32; 10], reference: &[f32; 10]| -> [f32; 10] {
        let r = quat_mul([-reference[3], -reference[4], -reference[5], reference[6]], [pose[3], pose[4], pose[5], pose[6]]);
        let ratio = |a: f32, b: f32| if b.abs() > 1e-6 { a / b } else { 1.0 };
        [pose[0] - reference[0], pose[1] - reference[1], pose[2] - reference[2], r[0], r[1], r[2], r[3], ratio(pose[7], reference[7]), ratio(pose[8], reference[8]), ratio(pose[9], reference[9])]
    };
    let to_transform = |v: [f32; 10]| JointTransform::from_parts([v[0], v[1], v[2]], [v[3], v[4], v[5], v[6]], [v[7], v[8], v[9]]);
    let (reference, corners) = scratch.split_at(1);
    for (j, slot) in out.iter_mut().enumerate() {
        let Some(base) = reference[0].get(j) else { continue };
        let d: [JointTransform; 4] = std::array::from_fn(|k| corners.get(k).and_then(|c| c.get(j)).map_or(JointTransform::IDENTITY, |pose| to_transform(delta(pose, base))));
        let lerp = |a: JointTransform, b: JointTransform, t: f32| JointTransform {
            translation: a.translation + (b.translation - a.translation) * t,
            rotation: a.rotation.slerp(b.rotation, t),
            scale: a.scale + (b.scale - a.scale) * t,
        };
        *slot = lerp(lerp(d[0], d[1], tx), lerp(d[2], d[3], tx), ty);
    }
}

fn directional_from(value: &Value, params: &[String], clips: &[String]) -> Result<DirectionalDef, String> {
    let param = |key: &str| -> Result<usize, String> {
        let name = value.get(key).and_then(Value::as_str).ok_or_else(|| format!("needs {key}: a parameter"))?;
        params.iter().position(|p| p == name).ok_or_else(|| format!("unknown parameter {name}"))
    };
    let samples = samples_from(value, clips)?;
    let mut stances = Vec::new();
    for s in value.get("stances").and_then(Value::as_array).map_or(&[][..], |l| l) {
        let name = s.get("name").and_then(Value::as_str).ok_or("a stance needs a name")?.to_owned();
        let mut own = samples_from(s, clips).map_err(|e| format!("stance {name}: {e}"))?;
        if own.iter().all(|(_, speed, _)| *speed <= 1e-4) {
            own.extend(samples.iter().copied().filter(|(_, speed, _)| *speed > 1e-4));
        }
        stances.push(StanceDef {
            weight: weight_from(s.get("weight"), params, &format!("stance {name}"))?,
            blend_in: finite(s.get("blend_in"), 0.0, "blend_in")?.max(0.0),
            blend_out: finite(s.get("blend_out"), 0.0, "blend_out")?.max(0.0),
            ease: ease_from(s.get("ease"), &format!("stance {name}"))?,
            samples: own,
            name,
        });
    }
    Ok(DirectionalDef { angle: param("angle")?, speed: param("speed")?, samples, stances })
}

fn samples_from(value: &Value, clips: &[String]) -> Result<Vec<(f32, f32, u16)>, String> {
    let mut samples = Vec::new();
    for row in value.get("samples").and_then(Value::as_array).ok_or("needs samples: [angle, speed, clip] rows")? {
        let row = row.as_array().filter(|r| r.len() == 3).ok_or("a sample is [angle, speed, clip]")?;
        let name = row[2].as_str().ok_or("a sample names its clip")?;
        let clip = clips.iter().position(|c| c == name).and_then(|i| u16::try_from(i).ok()).ok_or_else(|| format!("unknown clip {name}"))?;
        samples.push((finite(Some(&row[0]), 0.0, "angle")?, finite(Some(&row[1]), 0.0, "speed")?.max(0.0), clip));
    }
    if samples.is_empty() {
        return Err("needs at least one sample".into());
    }
    Ok(samples)
}

fn turn_from(value: &Value, params: &[String], clips: &[String]) -> Result<TurnDef, String> {
    let param = |key: &str| -> Result<usize, String> {
        let name = value.get(key).and_then(Value::as_str).ok_or_else(|| format!("needs {key}: a parameter"))?;
        params.iter().position(|p| p == name).ok_or_else(|| format!("unknown parameter {name}"))
    };
    let clip = |key: &str| -> Result<u16, String> {
        let name = value.get(key).and_then(Value::as_str).ok_or_else(|| format!("needs {key}: a clip"))?;
        clips.iter().position(|c| c == name).and_then(|i| u16::try_from(i).ok()).ok_or_else(|| format!("unknown clip {name}"))
    };
    Ok(TurnDef {
        angle: param("angle")?,
        speed: param("speed")?,
        threshold: finite(value.get("threshold"), 70.0, "threshold")?.abs(),
        still: finite(value.get("still"), 0.1, "still")?.max(0.0),
        left: clip("left")?,
        right: clip("right")?,
        yaw: finite(value.get("yaw"), 90.0, "yaw")?,
        blend_in: finite(value.get("blend_in"), 0.1, "blend_in")?.max(0.0),
    })
}

/// Degrees from `a` to `b` the short way, -180 to 180.
fn arc(a: f32, b: f32) -> f32 {
    (b - a + 540.0).rem_euclid(360.0) - 180.0
}

/// The (up to) four samples and weights for the movement `angle` and `speed`.
///
/// The samples at one angle, in speed order, are that direction's gaits: the
/// first is its walk, the next its run, and so on. Each direction can have its
/// own speeds (a side-step is slower than a forward walk). At `angle` each gait
/// blends its two neighbouring directions, and its speed is the same blend of
/// their speeds; a direction with fewer gaits repeats its fastest. Then the two
/// gaits around `speed` blend. A speed-0 sample is the gait below the walk and
/// plays at any angle. Each pick is (clip, weight, the sample's speed).
///
/// Joint turns blend by slerp, which keeps a swing's size: two clips at
/// different angles blend to a stride along about the shares' mean angle, of
/// about the shares' mean length. (Shares that point the vector sum of the
/// strides at `angle` were tried: on the soldier half `walk_f` and half
/// `walk_fl` then drift 0.09 m/s, and next to a quick side-step the shares
/// swing 9 % a degree, which jumps the legs 3 degrees a tick.)
fn directional_weights(samples: &[(f32, f32, u16)], angle: f32, speed: f32) -> [Pick; 4] {
    let still = samples.iter().find(|(_, s, _)| *s <= 1e-4).map(|(_, _, c)| *c);
    let mut before: Option<(f32, f32)> = None;
    let mut after: Option<(f32, f32)> = None;
    for (a, s, _) in samples {
        if *s <= 1e-4 {
            continue;
        }
        let d = arc(angle, *a);
        if d <= 0.0 && before.is_none_or(|(b, _)| d > b) {
            before = Some((d, *a));
        }
        if d >= 0.0 && after.is_none_or(|(b, _)| d < b) {
            after = Some((d, *a));
        }
    }
    // The two directions and how far `angle` is from each (degrees).
    let sides: [(f32, f32); 2] = match (before, after) {
        (Some((db, ab)), Some((da, aa))) if da - db > 1e-4 => [(ab, -db), (aa, da)],
        (Some((_, a)), _) | (None, Some((_, a))) => [(a, 0.0), (a, 0.0)],
        (None, None) => return [(still.unwrap_or(0), 1.0, 0.0), (0, 0.0, 0.0), (0, 0.0, 0.0), (0, 0.0, 0.0)],
    };
    // A direction's gaits in speed order.
    let gaits = |at: f32| -> ([(f32, u16); 8], usize) {
        let mut list = [(0.0, 0_u16); 8];
        let mut count = 0;
        for (a, s, c) in samples {
            if *s > 1e-4 && arc(at, *a).abs() < 1e-4 && count < list.len() {
                list[count] = (*s, *c);
                count += 1;
            }
        }
        list[..count].sort_by(|x, y| x.0.total_cmp(&y.0));
        (list, count)
    };
    let (first, first_count) = gaits(sides[0].0);
    let (second, second_count) = gaits(sides[1].0);
    let rungs = first_count.max(second_count);
    let offset = usize::from(still.is_some());
    // Gait `i` (0 is the still sample when there is one): its speed and its two picks.
    let gait = |i: usize| -> (f32, [Pick; 2]) {
        if i < offset {
            let c = still.unwrap_or(0);
            return (0.0, [(c, 1.0, 0.0), (c, 0.0, 0.0)]);
        }
        let k = i - offset;
        let x = first[k.min(first_count.saturating_sub(1))];
        let y = second[k.min(second_count.saturating_sub(1))];
        // The shares by angle: the nearer direction weighs more.
        let span = sides[0].1 + sides[1].1;
        let wy = if span > 1e-6 { sides[0].1 / span } else { 0.0 };
        let wx = 1.0 - wy;
        (x.0 * wx + y.0 * wy, [(x.1, wx, x.0), (y.1, wy, y.0)])
    };
    let count = rungs + offset;
    let mut hi = count.saturating_sub(1);
    for i in 0..count {
        if gait(i).0 >= speed {
            hi = i;
            break;
        }
    }
    let lo = if hi > 0 && gait(hi).0 > speed { hi - 1 } else { hi };
    let (low, high) = (gait(lo), gait(hi));
    let t = if high.0 - low.0 > 1e-4 { ((speed - low.0) / (high.0 - low.0)).clamp(0.0, 1.0) } else { 0.0 };
    let share = |g: [Pick; 2], w: f32| -> [Pick; 2] { if g[0].0 == g[1].0 { [(g[0].0, w, g[0].2), (g[1].0, 0.0, g[1].2)] } else { [(g[0].0, g[0].1 * w, g[0].2), (g[1].0, g[1].1 * w, g[1].2)] } };
    let low = share(low.1, 1.0 - t);
    let high = share(high.1, t);
    [low[0], low[1], high[0], high[1]]
}



/// Blend the sampled poses by their weights: a running slerp, so the weights need not sum to one.
fn blend_weighted(active: &[(u16, f32)], poses: &[Vec<[f32; 10]>], out: &mut [JointTransform]) {
    let mut total = 0.0;
    for ((_, w), pose) in active.iter().zip(poses) {
        if *w <= 0.0 {
            continue;
        }
        let t = w / (total + w);
        total += w;
        for (slot, v) in out.iter_mut().zip(pose) {
            let next = JointTransform::from_parts([v[0], v[1], v[2]], [v[3], v[4], v[5], v[6]], [v[7], v[8], v[9]]);
            *slot = if t >= 1.0 {
                next
            } else {
                JointTransform { translation: slot.translation + (next.translation - slot.translation) * t, rotation: slot.rotation.slerp(next.rotation, t), scale: slot.scale + (next.scale - slot.scale) * t }
            };
        }
    }
}

/// A clip curve's value at `time`, held past its ends; `None` when the clip has no such curve.
fn curve_at(curves: &[Curve], clip: u16, name: &str, time: f32) -> Option<f32> {
    let keys = &curves.iter().find(|(c, n, _)| *c == clip && n == name)?.2;
    let first = keys.first()?;
    if time <= first.0 {
        return Some(first.1);
    }
    for pair in keys.windows(2) {
        let ((t0, v0), (t1, v1)) = (pair[0], pair[1]);
        if time <= t1 {
            let span = t1 - t0;
            return Some(if span > 0.0 { v0 + (v1 - v0) * (time - t0) / span } else { v1 });
        }
    }
    keys.last().map(|k| k.1)
}

/// A leg's plant share now: the directional samples' curves at the shared phase,
/// by their weights. A sample with no such curve, and a base that is not
/// directional, count as planted.
fn plant_value(curves: &[Curve], active: &[(u16, f32)], phase: f32, directional: bool, source: &PoseSource<'_>, name: &str) -> f32 {
    if !directional {
        return 1.0;
    }
    let (mut sum, mut total) = (0.0, 0.0);
    for (clip, weight) in active.iter().filter(|(_, w)| *w > 0.0) {
        let duration = source.clips.get(usize::from(*clip)).map_or(0.0, |c| c.duration);
        sum += weight * curve_at(curves, *clip, name, phase * duration).unwrap_or(1.0).clamp(0.0, 1.0);
        total += weight;
    }
    if total > 0.0 { sum / total } else { 1.0 }
}

/// The ground's normal at `x`, `z`, from its heights 5 cm either side, tilted at most 35 degrees.
fn ground_normal(ground: &Ground, x: f32, z: f32) -> genos_math::Vec3 {
    const SIDE: f32 = 0.05;
    let at = |x: f32, z: f32| ground(x, z).unwrap_or(0.0);
    let dx = (at(x + SIDE, z) - at(x - SIDE, z)) / (2.0 * SIDE);
    let dz = (at(x, z + SIDE) - at(x, z - SIDE)) / (2.0 * SIDE);
    let most = 35f32.to_radians().tan();
    let (dx, dz) = (dx.clamp(-most, most), dz.clamp(-most, most));
    let length = (dx * dx + 1.0 + dz * dz).sqrt();
    genos_math::Vec3::new(-dx / length, 1.0 / length, -dz / length)
}

/// Turn joint `slot` by `turn` in model space, keeping its children's local
/// transforms. `world` is the pose's model-space frames before the turn.
/// Turn `slot` in `pose` so its model-space rotation moves toward its
/// rotation in `layer` by `weight`; the bones under it follow.
fn hold_anchor(skeleton: &crate::pose::Skeleton, pose: &mut [JointTransform], layer: &[JointTransform], slot: usize, weight: f32, world: &mut Vec<(genos_math::Quat, genos_math::Vec3)>) {
    if weight <= 0.0 {
        return;
    }
    crate::ik::world(skeleton, layer, world);
    let Some((want, _)) = world.get(slot).copied() else { return };
    crate::ik::world(skeleton, pose, world);
    let Some((now, _)) = world.get(slot).copied() else { return };
    let parent = skeleton.joints().get(slot).and_then(|j| j.parent).map_or(genos_math::Quat::IDENTITY, |p| world.get(p.as_usize()).map_or(genos_math::Quat::IDENTITY, |w| w.0));
    let target = now.slerp(want, weight.min(1.0));
    if let Some(joint) = pose.get_mut(slot) {
        joint.rotation = crate::ik::mul(crate::ik::conj(parent), target).normalize();
    }
}

/// Record how far joint `slot` is past its limit in `asked` and, with `clamp`, pull it in.
fn hold(limits: &crate::limits::Limits, clamp: bool, skeleton: &crate::pose::Skeleton, pose: &mut [JointTransform], asked: &mut [f32], slot: usize) {
    let past = if clamp { limits.clamp_joint(skeleton, pose, slot) } else { limits.joint_excess(skeleton, pose, slot) };
    if let Some(a) = asked.get_mut(slot) {
        *a = a.max(past);
    }
}

fn turn_in_world(skeleton: &crate::pose::Skeleton, pose: &mut [JointTransform], world: &[(genos_math::Quat, genos_math::Vec3)], slot: usize, turn: genos_math::Quat) {
    let Some((rotation, _)) = world.get(slot).copied() else { return };
    let parent = skeleton.joints().get(slot).and_then(|j| j.parent).and_then(|p| world.get(p.as_usize())).map_or(genos_math::Quat::IDENTITY, |w| w.0);
    let wanted = crate::ik::mul(turn, rotation).normalize();
    if let Some(joint) = pose.get_mut(slot) {
        joint.rotation = crate::ik::mul(crate::ik::conj(parent), wanted).normalize();
    }
}
