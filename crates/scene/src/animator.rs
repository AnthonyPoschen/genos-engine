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

use crate::animation::{tick, AnimCharacter, AnimFrame, AnimGraph, AnimationSettings, PoseSource, SIM_HZ};
use crate::pose::{apply_layers, JointTransform, LayerMode, LayerSample};

pub const FORMAT: &str = "genos-anim";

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
    /// Start the layer's graph over each time its weight leaves zero.
    pub restart: bool,
    pub graph: AnimGraph,
}

/// The `.anim` document.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimatorDef {
    pub params: Vec<String>,
    pub defaults: Vec<f32>,
    pub base: AnimGraph,
    pub layers: Vec<LayerDef>,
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
        for p in doc.get("params").and_then(Value::as_array).map_or(&[][..], |l| l) {
            let name = p.get("name").and_then(Value::as_str).ok_or("a parameter needs a name")?;
            if params.iter().any(|q: &String| q == name) {
                return Err(format!("two parameters are named {name}"));
            }
            params.push(name.to_owned());
            defaults.push(finite(p.get("default"), 0.0, &format!("parameter {name} default"))?);
        }
        let base = AnimGraph::parse_with(doc.get("base").ok_or("an animator needs base: a graph")?, &params, clips).map_err(|e| format!("base: {e}"))?;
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
            let graph = AnimGraph::parse_with(l.get("graph").ok_or_else(|| format!("layer {name} needs graph"))?, &params, clips).map_err(|e| format!("layer {name}: {e}"))?;
            layers.push(LayerDef {
                mask: l.get("mask").and_then(Value::as_str).map(str::to_owned),
                mode,
                weight,
                blend_in: finite(l.get("blend_in"), 0.0, "blend_in")?.max(0.0),
                blend_out: finite(l.get("blend_out"), 0.0, "blend_out")?.max(0.0),
                restart: l.get("restart").and_then(Value::as_bool).unwrap_or(false),
                graph,
                name,
            });
        }
        Ok(AnimatorDef { params, defaults, base, layers })
    }
}

#[derive(Clone, Debug)]
struct LayerRun {
    character: AnimCharacter,
    weight: f32,
    mask: Vec<f32>,
    pose: Vec<JointTransform>,
}

/// One character's base graph and layers. [`Animator::bind`] allocates;
/// [`Animator::tick`] does not.
#[derive(Clone, Debug)]
pub struct Animator {
    pub def: AnimatorDef,
    pub params: Vec<f32>,
    base: AnimCharacter,
    layers: Vec<LayerRun>,
    pose: Vec<JointTransform>,
    no_events: Vec<Option<crate::animation::FiredCue>>,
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
            layers.push(LayerRun { character: make(def.params.len()), weight: 0.0, mask, pose: vec![JointTransform::IDENTITY; joints.len()] });
        }
        Ok(Animator {
            params: def.defaults.clone(),
            base: make(def.params.len()),
            layers,
            pose: vec![JointTransform::IDENTITY; joints.len()],
            no_events: Vec::new(),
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

    /// Advance one sim tick and return the pose: the base graph, then each
    /// layer through its mask at its current weight.
    pub fn tick(&mut self, source: &PoseSource<'_>, frame: AnimFrame) -> &[JointTransform] {
        let step = 1.0 / f32::from(u16::try_from(SIM_HZ).unwrap_or(60));
        self.base.params.clone_from(&self.params);
        tick(&self.def.base, source, &mut self.base, frame, None, &mut self.no_events);
        unpack(&self.base.pose, &mut self.pose);
        for (index, run) in self.layers.iter_mut().enumerate() {
            let def = &self.def.layers[index];
            let target = match &def.weight {
                Weight::Fixed(w) => *w,
                Weight::Param(i) => self.params.get(*i).copied().unwrap_or(0.0).clamp(0.0, 1.0),
            };
            if run.weight <= 0.0 && target > 0.0 && def.restart {
                run.character.restart(frame.tick);
            }
            let time = if target > run.weight { def.blend_in } else { def.blend_out };
            run.weight = if time <= 0.0 { target } else if target > run.weight { (run.weight + step / time).min(target) } else { (run.weight - step / time).max(target) };
            if run.weight <= 0.0 {
                continue;
            }
            run.character.params.clone_from(&self.params);
            tick(&def.graph, source, &mut run.character, frame, None, &mut self.no_events);
            unpack(&run.character.pose, &mut run.pose);
            let layer = [LayerSample { mode: def.mode, weight: run.weight, mask: &run.mask, pose: &run.pose }];
            let _ = apply_layers(&mut self.pose, &layer);
        }
        &self.pose
    }

    /// The pose of the last tick.
    #[must_use]
    pub fn pose(&self) -> &[JointTransform] {
        &self.pose
    }

    /// Each layer's name, current weight and target weight.
    #[must_use]
    pub fn layer_weights(&self) -> Vec<(String, f32, f32)> {
        self.def.layers.iter().zip(&self.layers).map(|(d, r)| (d.name.clone(), r.weight, self.target(&d.weight))).collect()
    }

    /// The base state's name, then each layer's.
    #[must_use]
    pub fn states(&self) -> Vec<(String, String)> {
        let mut out = vec![("base".to_owned(), self.base.state_name(&self.def.base).to_owned())];
        for (d, r) in self.def.layers.iter().zip(&self.layers) {
            out.push((d.name.clone(), r.character.state_name(&d.graph).to_owned()));
        }
        out
    }
}
