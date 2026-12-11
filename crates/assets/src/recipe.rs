//! Material recipes (`.recipe`, `genos-material-recipe`).
//!
//! A recipe is the clean surface of a material (base colour, roughness,
//! metallic), a detail pattern, what edge wear and dirt show, and named
//! material parameters with defaults and ranges. The mesh build turns a
//! recipe into baked maps (`genos_meshkernel::material_bake`). The record is
//! `docs/systems/material-recipes.md`.

use genos_json::{array, bool as json_bool, float, int, object, string, Value};

use crate::key::Key;

pub const FORMAT: &str = "genos-material-recipe";
pub const VERSION: i64 = 1;

/// The procedural fine surface of a material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    None,
    FabricWeave,
    NylonWebbing,
    PolymerGrain,
    Stipple,
    Knurling,
    BrushedMetal,
    Parkerized,
    Rubber,
    Leather,
    Skin,
    Ripstop,
    BasketWeave,
    MeshFabric,
    RibbedKnit,
    LoopPile,
    Hair,
    OrangePeel,
    /// MOLLE rows: horizontal webbing bands with bar tacks, on the
    /// upright faces only (the period is the row pitch).
    Molle,
    /// Boot sole lugs on the faces that look down, ribs on the sole's sides.
    LugTread,
    /// Solid wood: growth rings round an axis along +Z (the grain runs along
    /// a weapon's length), fibre streaks along it (the period is the ring
    /// spacing).
    WoodGrain,
    /// Laminated wood: plies stacked along X (glued veneers parallel to a
    /// stock's sides), each ply a little lighter or darker; a curved face
    /// cuts them into contour stripes (the period is the ply thickness).
    WoodLaminate,
}

impl Pattern {
    pub const ALL: [Pattern; 22] = [
        Pattern::None,
        Pattern::FabricWeave,
        Pattern::NylonWebbing,
        Pattern::PolymerGrain,
        Pattern::Stipple,
        Pattern::Knurling,
        Pattern::BrushedMetal,
        Pattern::Parkerized,
        Pattern::Rubber,
        Pattern::Leather,
        Pattern::Skin,
        Pattern::Ripstop,
        Pattern::BasketWeave,
        Pattern::MeshFabric,
        Pattern::RibbedKnit,
        Pattern::LoopPile,
        Pattern::Hair,
        Pattern::OrangePeel,
        Pattern::Molle,
        Pattern::LugTread,
        Pattern::WoodGrain,
        Pattern::WoodLaminate,
    ];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Pattern::None => "none",
            Pattern::FabricWeave => "fabric_weave",
            Pattern::NylonWebbing => "nylon_webbing",
            Pattern::PolymerGrain => "polymer_grain",
            Pattern::Stipple => "stipple",
            Pattern::Knurling => "knurling",
            Pattern::BrushedMetal => "brushed_metal",
            Pattern::Parkerized => "parkerized",
            Pattern::Rubber => "rubber",
            Pattern::Leather => "leather",
            Pattern::Skin => "skin",
            Pattern::Ripstop => "ripstop",
            Pattern::BasketWeave => "basket_weave",
            Pattern::MeshFabric => "mesh_fabric",
            Pattern::RibbedKnit => "ribbed_knit",
            Pattern::LoopPile => "loop_pile",
            Pattern::Hair => "hair",
            Pattern::OrangePeel => "orange_peel",
            Pattern::Molle => "molle",
            Pattern::LugTread => "lug_tread",
            Pattern::WoodGrain => "wood_grain",
            Pattern::WoodLaminate => "wood_laminate",
        }
    }

    /// The period in metres a pattern has when the recipe does not set one.
    #[must_use]
    pub fn default_scale(self) -> f64 {
        match self {
            Pattern::None => 0.01,
            Pattern::FabricWeave => 0.0012,
            Pattern::NylonWebbing | Pattern::Rubber | Pattern::WoodGrain => 0.002,
            Pattern::PolymerGrain | Pattern::Knurling | Pattern::Skin | Pattern::WoodLaminate => 0.0015,
            Pattern::Stipple | Pattern::MeshFabric => 0.003,
            Pattern::BrushedMetal => 0.0008,
            Pattern::Parkerized | Pattern::Hair => 0.0006,
            Pattern::Leather => 0.004,
            Pattern::Ripstop => 0.005,
            Pattern::BasketWeave => 0.0025,
            Pattern::RibbedKnit => 0.0018,
            Pattern::LoopPile | Pattern::OrangePeel => 0.001,
            Pattern::Molle => 0.0381,
            Pattern::LugTread => 0.012,
        }
    }

    /// # Errors
    /// `text` is not a pattern; the error lists the patterns.
    pub fn parse(text: &str) -> Result<Pattern, String> {
        Pattern::ALL.into_iter().find(|p| p.name() == text).ok_or_else(|| {
            let names: Vec<&str> = Pattern::ALL.iter().map(|p| p.name()).collect();
            format!("{text:?} is not a pattern; the patterns are {}", names.join(", "))
        })
    }
}

/// A parameter value: a number, or a colour (linear RGB, each 0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamValue {
    Scalar(f64),
    Color([f64; 3]),
}

impl ParamValue {
    #[must_use]
    pub fn to_json(self) -> Value {
        match self {
            ParamValue::Scalar(v) => float(v),
            ParamValue::Color(c) => color_json(c),
        }
    }

    /// Read `0.5` or `0.5,0.4,0.3` (a command-line override).
    ///
    /// # Errors
    /// The text is not one number or three numbers.
    pub fn parse_text(text: &str) -> Result<ParamValue, String> {
        let parts: Vec<&str> = text.split(',').map(str::trim).collect();
        let number = |t: &str| t.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("{t:?} is not a number"));
        match parts.as_slice() {
            [one] => Ok(ParamValue::Scalar(number(one)?)),
            [r, g, b] => Ok(ParamValue::Color([number(r)?, number(g)?, number(b)?])),
            _ => Err(format!("{text:?} is one number or three numbers r,g,b")),
        }
    }
}

/// One material parameter: its name, default and range.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamDef {
    pub name: &'static str,
    pub default: ParamValue,
    pub min: f64,
    pub max: f64,
}

/// The material parameters every recipe has, with built-in defaults and ranges.
#[must_use]
pub fn builtin_params(pattern: Pattern) -> Vec<ParamDef> {
    vec![
        ParamDef { name: "tint", default: ParamValue::Color([1.0; 3]), min: 0.0, max: 1.0 },
        ParamDef { name: "wear", default: ParamValue::Scalar(0.25), min: 0.0, max: 1.0 },
        ParamDef { name: "dirt", default: ParamValue::Scalar(0.3), min: 0.0, max: 1.0 },
        ParamDef { name: "roughness_variation", default: ParamValue::Scalar(0.3), min: 0.0, max: 1.0 },
        ParamDef { name: "pattern_scale", default: ParamValue::Scalar(pattern.default_scale()), min: 0.0002, max: 1.0 },
        ParamDef { name: "pattern_strength", default: ParamValue::Scalar(0.5), min: 0.0, max: 1.0 },
        ParamDef { name: "relief", default: ParamValue::Scalar(0.0), min: 0.0, max: 1.0 },
    ]
}

/// The parameter values one bake uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Values {
    pub tint: [f64; 3],
    pub wear: f64,
    pub dirt: f64,
    pub roughness_variation: f64,
    pub pattern_scale: f64,
    pub pattern_strength: f64,
    /// How far the pattern tilts the baked normal: 0 is flat, 1 is a slope of about 0.6.
    pub relief: f64,
}

impl Values {
    #[must_use]
    pub fn to_json(&self) -> Value {
        object([
            ("tint", color_json(self.tint)),
            ("wear", float(self.wear)),
            ("dirt", float(self.dirt)),
            ("roughness_variation", float(self.roughness_variation)),
            ("pattern_scale", float(self.pattern_scale)),
            ("pattern_strength", float(self.pattern_strength)),
            ("relief", float(self.relief)),
        ])
    }
}

/// A camouflage macro pattern.
#[derive(Clone, Debug, PartialEq)]
pub enum Camo {
    /// Colours picked by bands of one smooth noise of period `scale` (metres).
    Bands { colors: Vec<[f64; 3]>, scale: f64 },
    /// Shapes painted over the base colour: each layer over the ones before it.
    Layers(Vec<CamoLayer>),
}

/// One layer of a layered camouflage: irregular shapes of one colour.
#[derive(Clone, Debug, PartialEq)]
pub struct CamoLayer {
    pub color: [f64; 3],
    /// The shape period in metres.
    pub scale: f64,
    /// The share of the surface the layer covers, 0 to 1.
    pub coverage: f64,
    /// How far the shape outlines are pushed about, as a share of `scale`, 0 to 2.
    pub warp: f64,
    /// The shape size along x, y and z as a multiple of `scale`: `[1, 2, 1]` makes shapes twice as tall as wide.
    pub stretch: [f64; 3],
    /// How soft the outline is, 0 to 1: 0 is a printed edge; near 1 the
    /// colour fades over most of a shape (a gradient between two fields).
    pub edge: f64,
    /// Filled blobs, or bands along the blob outlines (hooked strokes).
    pub shape: CamoShape,
}

/// The kind of shape a camo layer paints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CamoShape {
    /// Filled organic shapes (the default).
    Blob,
    /// Curved strokes: the strip along a blob field's middle contour, so the
    /// shapes are hooks, rings and branches of about even width.
    Band,
}

impl CamoShape {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            CamoShape::Blob => "blob",
            CamoShape::Band => "band",
        }
    }
}

/// The default [`CamoLayer::edge`]: a printed edge, about one texel wide.
pub const CAMO_HARD_EDGE: f64 = 0.04;

/// A second detail pattern at its own scale, over the main pattern.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detail {
    pub pattern: Pattern,
    /// The period in metres.
    pub scale: f64,
    /// How much it moves the base colour, 0 to 2 (as `pattern_strength`).
    pub strength: f64,
    /// How far it tilts the baked normal, 0 to 1 (as `relief`).
    pub relief: f64,
}

/// A material recipe document.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub key: Option<Key>,
    pub base_color: [f64; 3],
    pub roughness: f64,
    pub metallic: f64,
    pub pattern: Pattern,
    pub wear_color: [f64; 3],
    pub wear_roughness: f64,
    pub wear_metallic: f64,
    pub dirt_color: [f64; 3],
    pub camo: Option<Camo>,
    pub detail: Option<Detail>,
    /// More pattern layers after `detail`, each at its own scale (MOLLE
    /// rows, sole lugs). At most [`MAX_FEATURES`].
    pub features: Vec<Detail>,
    pub tintable: bool,
    pub params: Vec<ParamDef>,
}

/// The most `features` a recipe has.
pub const MAX_FEATURES: usize = 4;

const FIELDS: [&str; 17] = [
    "format",
    "version",
    "key",
    "base_color",
    "roughness",
    "metallic",
    "pattern",
    "wear_color",
    "wear_roughness",
    "wear_metallic",
    "dirt_color",
    "camo",
    "detail",
    "features",
    "tintable",
    "params",
    "description",
];

impl Recipe {
    /// A plain recipe: this colour, roughness and metallic, no pattern.
    #[must_use]
    pub fn plain(base_color: [f64; 3], roughness: f64, metallic: f64) -> Recipe {
        Recipe {
            key: None,
            base_color,
            roughness,
            metallic,
            pattern: Pattern::None,
            wear_color: lighter(base_color),
            wear_roughness: roughness,
            wear_metallic: metallic,
            dirt_color: [0.1, 0.085, 0.07],
            camo: None,
            detail: None,
            features: Vec::new(),
            tintable: false,
            params: builtin_params(Pattern::None),
        }
    }

    /// Read a recipe document.
    ///
    /// # Errors
    /// The text is not JSON, not a recipe, or a field is wrong. The error
    /// names the field.
    pub fn parse(text: &str) -> Result<Recipe, String> {
        Recipe::from_json(&genos_json::parse(text)?)
    }

    /// Read a parsed recipe document.
    ///
    /// # Errors
    /// See [`Recipe::parse`].
    pub fn from_json(doc: &Value) -> Result<Recipe, String> {
        let Value::Object(pairs) = doc else {
            return Err("a recipe is a JSON object".into());
        };
        if let Some((name, _)) = pairs.iter().find(|(name, _)| !FIELDS.contains(&name.as_str())) {
            return Err(format!("{name}: a recipe has no field {name}; it takes {}", FIELDS.join(", ")));
        }
        if doc.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err(format!("format: a recipe has format {FORMAT:?}"));
        }
        match doc.get("version") {
            None => {}
            Some(v) if v.as_i64() == Some(VERSION) => {}
            Some(_) => return Err(format!("version: this build reads version {VERSION}")),
        }
        let key = match doc.get("key") {
            None | Some(Value::Null) => None,
            Some(k) => Some(Key::parse(k.as_str().ok_or("key: a key is text")?).map_err(|e| format!("key: {e}"))?),
        };
        let base_color = color(doc.get("base_color").ok_or("base_color: a recipe needs base_color [r, g, b]")?, "base_color")?;
        let roughness = unit(doc.get("roughness").ok_or("roughness: a recipe needs roughness, 0 to 1")?, "roughness")?;
        let metallic = unit(doc.get("metallic").ok_or("metallic: a recipe needs metallic, 0 to 1")?, "metallic")?;
        let pattern = match doc.get("pattern") {
            None | Some(Value::Null) => Pattern::None,
            Some(p) => Pattern::parse(p.as_str().ok_or("pattern: a pattern is a name")?).map_err(|e| format!("pattern: {e}"))?,
        };
        let opt_color = |field: &str, fallback: [f64; 3]| doc.get(field).filter(|v| !v.is_null()).map_or(Ok(fallback), |v| color(v, field));
        let opt_unit = |field: &str, fallback: f64| doc.get(field).filter(|v| !v.is_null()).map_or(Ok(fallback), |v| unit(v, field));
        let camo = match doc.get("camo") {
            None | Some(Value::Null) => None,
            Some(c) => Some(camo(c)?),
        };
        let detail = match doc.get("detail") {
            None | Some(Value::Null) => None,
            Some(d) => Some(parse_detail(d, "detail")?),
        };
        let features = match doc.get("features") {
            None | Some(Value::Null) => Vec::new(),
            Some(v) => {
                let list = v.as_array().ok_or("features: a list of {pattern, scale, strength, relief}")?;
                if list.len() > MAX_FEATURES {
                    return Err(format!("features: at most {MAX_FEATURES}"));
                }
                list.iter().enumerate().map(|(i, d)| parse_detail(d, &format!("features[{i}]"))).collect::<Result<Vec<_>, _>>()?
            }
        };
        let tintable = match doc.get("tintable") {
            None | Some(Value::Null) => false,
            Some(v) => v.as_bool().ok_or("tintable: true or false")?,
        };
        if let Some(d) = doc.get("description") {
            d.as_str().ok_or("description: a description is text")?;
        }
        let mut params = builtin_params(pattern);
        let list = match doc.get("params") {
            None | Some(Value::Null) => &[][..],
            Some(v) => v.as_array().ok_or("params: a list of {name, default, min, max}")?,
        };
        for (i, item) in list.iter().enumerate() {
            override_param(&mut params, item, &format!("params[{i}]"))?;
        }
        Ok(Recipe {
            key,
            base_color,
            roughness,
            metallic,
            pattern,
            wear_color: opt_color("wear_color", lighter(base_color))?,
            wear_roughness: opt_unit("wear_roughness", roughness)?,
            wear_metallic: opt_unit("wear_metallic", metallic)?,
            dirt_color: opt_color("dirt_color", [0.1, 0.085, 0.07])?,
            camo,
            detail,
            features,
            tintable,
            params,
        })
    }

    /// The parameter values with `overrides` applied over the defaults.
    ///
    /// # Errors
    /// An override names no parameter, has the wrong shape, or is outside the range.
    pub fn values(&self, overrides: &[(String, ParamValue)]) -> Result<Values, String> {
        let mut current: Vec<(&ParamDef, ParamValue)> = self.params.iter().map(|p| (p, p.default)).collect();
        for (name, value) in overrides {
            let slot = current.iter_mut().find(|(p, _)| p.name == name.as_str()).ok_or_else(|| format!("{name} is not a material parameter; the parameters are {}", names(&self.params)))?;
            check_value(slot.0, *value, name)?;
            slot.1 = *value;
        }
        let scalar = |name: &str| current.iter().find(|(p, _)| p.name == name).map_or(0.0, |(_, v)| if let ParamValue::Scalar(s) = v { *s } else { 0.0 });
        let tint = current.iter().find(|(p, _)| p.name == "tint").map_or([1.0; 3], |(_, v)| if let ParamValue::Color(c) = v { *c } else { [1.0; 3] });
        Ok(Values {
            tint,
            wear: scalar("wear"),
            dirt: scalar("dirt"),
            roughness_variation: scalar("roughness_variation"),
            pattern_scale: scalar("pattern_scale"),
            pattern_strength: scalar("pattern_strength"),
            relief: scalar("relief"),
        })
    }

    /// The document as JSON, as a save writes it.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut pairs = vec![
            ("format".to_owned(), string(FORMAT)),
            ("version".to_owned(), int(VERSION)),
        ];
        if let Some(key) = &self.key {
            pairs.push(("key".to_owned(), string(key.as_str())));
        }
        pairs.extend([
            ("base_color".to_owned(), color_json(self.base_color)),
            ("roughness".to_owned(), float(self.roughness)),
            ("metallic".to_owned(), float(self.metallic)),
            ("pattern".to_owned(), string(self.pattern.name())),
            ("wear_color".to_owned(), color_json(self.wear_color)),
            ("wear_roughness".to_owned(), float(self.wear_roughness)),
            ("wear_metallic".to_owned(), float(self.wear_metallic)),
            ("dirt_color".to_owned(), color_json(self.dirt_color)),
            ("tintable".to_owned(), json_bool(self.tintable)),
            (
                "params".to_owned(),
                array(self.params.iter().map(|p| object([("name", string(p.name)), ("default", p.default.to_json()), ("min", float(p.min)), ("max", float(p.max))])).collect()),
            ),
        ]);
        match &self.camo {
            None => {}
            Some(Camo::Bands { colors, scale }) => pairs.push(("camo".to_owned(), object([("colors", array(colors.iter().map(|k| color_json(*k)).collect())), ("scale", float(*scale))]))),
            Some(Camo::Layers(layers)) => {
                let rows = layers.iter().map(|l| {
                    object([("color", color_json(l.color)), ("scale", float(l.scale)), ("coverage", float(l.coverage)), ("warp", float(l.warp)), ("stretch", array(l.stretch.iter().map(|v| float(*v)).collect())), ("edge", float(l.edge)), ("shape", string(l.shape.name()))])
                });
                pairs.push(("camo".to_owned(), object([("layers", array(rows.collect()))])));
            }
        }
        let detail_json = |d: &Detail| object([("pattern", string(d.pattern.name())), ("scale", float(d.scale)), ("strength", float(d.strength)), ("relief", float(d.relief))]);
        if let Some(d) = &self.detail {
            pairs.push(("detail".to_owned(), detail_json(d)));
        }
        if !self.features.is_empty() {
            pairs.push(("features".to_owned(), array(self.features.iter().map(detail_json).collect())));
        }
        Value::Object(pairs)
    }
}

fn names(params: &[ParamDef]) -> String {
    params.iter().map(|p| p.name).collect::<Vec<_>>().join(", ")
}

fn check_value(def: &ParamDef, value: ParamValue, at: &str) -> Result<(), String> {
    let inside = |v: f64| v >= def.min && v <= def.max;
    match (def.default, value) {
        (ParamValue::Scalar(_), ParamValue::Scalar(v)) if inside(v) => Ok(()),
        (ParamValue::Color(_), ParamValue::Color(c)) if c.iter().all(|v| inside(*v)) => Ok(()),
        (ParamValue::Scalar(_), ParamValue::Scalar(v)) => Err(format!("{at}: {v} is outside {} to {}", def.min, def.max)),
        (ParamValue::Color(_), ParamValue::Color(c)) => Err(format!("{at}: {c:?} has a channel outside {} to {}", def.min, def.max)),
        (ParamValue::Scalar(_), ParamValue::Color(_)) => Err(format!("{at}: {} is a number", def.name)),
        (ParamValue::Color(_), ParamValue::Scalar(_)) => Err(format!("{at}: {} is a colour [r, g, b]", def.name)),
    }
}

fn override_param(params: &mut [ParamDef], item: &Value, at: &str) -> Result<(), String> {
    if let Value::Object(pairs) = item {
        if let Some((name, _)) = pairs.iter().find(|(n, _)| !["name", "default", "min", "max"].contains(&n.as_str())) {
            return Err(format!("{at}.{name}: a parameter has name, default, min and max"));
        }
    } else {
        return Err(format!("{at}: a parameter is {{name, default, min, max}}"));
    }
    let name = item.get("name").and_then(Value::as_str).ok_or_else(|| format!("{at}.name: a parameter needs a name"))?;
    let all = names(params);
    let def = params.iter_mut().find(|p| p.name == name).ok_or_else(|| format!("{at}.name: {name} is not a material parameter; the parameters are {all}"))?;
    let bound = |field: &str, fallback: f64| -> Result<f64, String> {
        match item.get(field) {
            None | Some(Value::Null) => Ok(fallback),
            Some(v) => v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("{at}.{field}: a number")),
        }
    };
    let (min, max) = (bound("min", def.min)?, bound("max", def.max)?);
    if min >= max {
        return Err(format!("{at}.min: {min} is not below max {max}"));
    }
    if matches!(def.default, ParamValue::Color(_)) && (min < 0.0 || max > 1.0) {
        return Err(format!("{at}.min: a colour range stays inside 0 to 1"));
    }
    def.min = min;
    def.max = max;
    if let Some(v) = item.get("default").filter(|v| !v.is_null()) {
        let value = match def.default {
            ParamValue::Scalar(_) => ParamValue::Scalar(v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("{at}.default: {name} is a number"))?),
            ParamValue::Color(_) => ParamValue::Color(color(v, &format!("{at}.default")).map_err(|_| format!("{at}.default: {name} is a colour [r, g, b], each 0 to 1"))?),
        };
        check_value(def, value, &format!("{at}.default"))?;
        def.default = value;
    } else {
        check_value(def, def.default, &format!("{at}.default"))?;
    }
    Ok(())
}

fn camo(value: &Value) -> Result<Camo, String> {
    let Value::Object(pairs) = value else {
        return Err("camo: {colors, scale} or {layers}".into());
    };
    if pairs.iter().any(|(n, _)| n == "layers") {
        if let Some((name, _)) = pairs.iter().find(|(n, _)| n != "layers") {
            return Err(format!("camo.{name}: a layered camo has only layers"));
        }
        let list = value.get("layers").and_then(Value::as_array).ok_or("camo.layers: a list of one to eight layers")?;
        if !(1..=8).contains(&list.len()) {
            return Err(format!("camo.layers: one to eight layers, not {}", list.len()));
        }
        let layers = list.iter().enumerate().map(|(i, l)| camo_layer(l, &format!("camo.layers[{i}]"))).collect::<Result<Vec<_>, _>>()?;
        return Ok(Camo::Layers(layers));
    }
    if let Some((name, _)) = pairs.iter().find(|(n, _)| n != "colors" && n != "scale") {
        return Err(format!("camo.{name}: camo has colors and scale, or layers"));
    }
    let list = value.get("colors").and_then(Value::as_array).ok_or("camo.colors: a list of two to six colours")?;
    if !(2..=6).contains(&list.len()) {
        return Err(format!("camo.colors: two to six colours, not {}", list.len()));
    }
    let colors = list.iter().enumerate().map(|(i, c)| color(c, &format!("camo.colors[{i}]"))).collect::<Result<Vec<_>, _>>()?;
    let scale = metres(value.get("scale"), "camo.scale")?;
    Ok(Camo::Bands { colors, scale })
}

fn camo_layer(value: &Value, at: &str) -> Result<CamoLayer, String> {
    let Value::Object(pairs) = value else {
        return Err(format!("{at}: a layer is {{color, scale, coverage, warp, stretch}}"));
    };
    if let Some((name, _)) = pairs.iter().find(|(n, _)| !["color", "scale", "coverage", "warp", "stretch", "edge", "shape"].contains(&n.as_str())) {
        return Err(format!("{at}.{name}: a layer has color, scale, coverage, warp, stretch, edge and shape"));
    }
    let color = color(value.get("color").ok_or_else(|| format!("{at}.color: a layer needs a colour"))?, &format!("{at}.color"))?;
    let scale = metres(value.get("scale"), &format!("{at}.scale"))?;
    let coverage = unit(value.get("coverage").ok_or_else(|| format!("{at}.coverage: a layer needs coverage, 0 to 1"))?, &format!("{at}.coverage"))?;
    let warp = match value.get("warp") {
        None | Some(Value::Null) => 0.6,
        Some(v) => v.as_f64().filter(|w| (0.0..=2.0).contains(w)).ok_or_else(|| format!("{at}.warp: a number, 0 to 2"))?,
    };
    let stretch = match value.get("stretch") {
        None | Some(Value::Null) => [1.0; 3],
        Some(v) => {
            let list = v.as_array().filter(|l| l.len() == 3).ok_or_else(|| format!("{at}.stretch: [x, y, z], each 0.1 to 10"))?;
            let mut out = [1.0; 3];
            for (i, (slot, k)) in out.iter_mut().zip(list).enumerate() {
                *slot = k.as_f64().filter(|k| (0.1..=10.0).contains(k)).ok_or_else(|| format!("{at}.stretch[{i}]: a number, 0.1 to 10"))?;
            }
            out
        }
    };
    let edge = match value.get("edge") {
        None | Some(Value::Null) => CAMO_HARD_EDGE,
        Some(v) => v.as_f64().filter(|e| (0.0..=1.0).contains(e)).ok_or_else(|| format!("{at}.edge: a number, 0 to 1"))?,
    };
    let shape = match value.get("shape") {
        None | Some(Value::Null) => CamoShape::Blob,
        Some(v) => match v.as_str() {
            Some("blob") => CamoShape::Blob,
            Some("band") => CamoShape::Band,
            _ => return Err(format!("{at}.shape: blob or band")),
        },
    };
    Ok(CamoLayer { color, scale, coverage, warp, stretch, edge, shape })
}

fn parse_detail(value: &Value, field: &str) -> Result<Detail, String> {
    let Value::Object(pairs) = value else {
        return Err(format!("{field}: {{pattern, scale, strength, relief}}"));
    };
    if let Some((name, _)) = pairs.iter().find(|(n, _)| !["pattern", "scale", "strength", "relief"].contains(&n.as_str())) {
        return Err(format!("{field}.{name}: a detail has pattern, scale, strength and relief"));
    }
    let pattern = Pattern::parse(value.get("pattern").and_then(Value::as_str).ok_or_else(|| format!("{field}.pattern: a pattern name"))?).map_err(|e| format!("{field}.pattern: {e}"))?;
    let scale = match value.get("scale") {
        None | Some(Value::Null) => pattern.default_scale(),
        Some(v) => v.as_f64().filter(|s| (0.0002..=1.0).contains(s)).ok_or_else(|| format!("{field}.scale: metres, 0.0002 to 1"))?,
    };
    let strength = match value.get("strength") {
        None | Some(Value::Null) => 0.5,
        Some(v) => v.as_f64().filter(|s| (0.0..=2.0).contains(s)).ok_or_else(|| format!("{field}.strength: a number, 0 to 2"))?,
    };
    let relief = match value.get("relief") {
        None | Some(Value::Null) => 0.0,
        Some(v) => unit(v, &format!("{field}.relief"))?,
    };
    Ok(Detail { pattern, scale, strength, relief })
}

fn metres(value: Option<&Value>, field: &str) -> Result<f64, String> {
    value.and_then(Value::as_f64).filter(|s| s.is_finite() && *s > 0.0 && *s <= 10.0).ok_or_else(|| format!("{field}: metres, above 0 and at most 10"))
}

fn unit(value: &Value, field: &str) -> Result<f64, String> {
    let v = value.as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("{field}: a number, 0 to 1"))?;
    if (0.0..=1.0).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{field}: {v} is outside 0 to 1"))
    }
}

fn color(value: &Value, field: &str) -> Result<[f64; 3], String> {
    let list = value.as_array().filter(|l| l.len() == 3).ok_or_else(|| format!("{field}: a colour [r, g, b], each 0 to 1"))?;
    let mut out = [0.0; 3];
    for (i, (slot, v)) in out.iter_mut().zip(list).enumerate() {
        *slot = unit(v, &format!("{field}[{i}]"))?;
    }
    Ok(out)
}

fn color_json(c: [f64; 3]) -> Value {
    array(c.iter().map(|v| float(*v)).collect())
}

fn lighter(c: [f64; 3]) -> [f64; 3] {
    c.map(|v| (v * 1.6 + 0.08).min(1.0))
}

/// What a mesh part names as its material.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MaterialRef {
    /// A word the build finds as `<materials dir>/<name>.recipe`.
    Name(String),
    /// A material recipe file (ADR 0047).
    Recipe(crate::AssetRef),
}

impl MaterialRef {
    /// A word of letters, digits, `_` and `-` is a name; anything else is a reference.
    ///
    /// # Errors
    /// The value is neither a name nor a reference.
    pub fn from_json(value: &Value) -> Result<MaterialRef, String> {
        if let Some(text) = value.as_str() {
            let word = !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            if word {
                return Ok(MaterialRef::Name(text.to_owned()));
            }
        }
        crate::AssetRef::from_json(value)
            .map(MaterialRef::Recipe)
            .map_err(|e| format!("a material is a name (letters, digits, _ and -) or a reference to a .recipe file: {e}"))
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        match self {
            MaterialRef::Name(name) => string(name.clone()),
            MaterialRef::Recipe(r) => r.to_json(),
        }
    }

    /// The name a legend shows: the name, or the file stem of the recipe.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            MaterialRef::Name(name) => name.clone(),
            MaterialRef::Recipe(r) => std::path::Path::new(&r.path).file_stem().and_then(|s| s.to_str()).unwrap_or(&r.path).to_owned(),
        }
    }

    /// The recipe file this names, from the project root: the reference's
    /// path, or `<materials>/<name>.recipe`.
    #[must_use]
    pub fn path(&self, materials: &str) -> String {
        match self {
            MaterialRef::Name(name) => format!("{}/{name}.recipe", materials.trim_end_matches('/')),
            MaterialRef::Recipe(r) => r.path.clone(),
        }
    }
}
