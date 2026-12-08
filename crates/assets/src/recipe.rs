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
}

impl Pattern {
    pub const ALL: [Pattern; 11] = [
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
        }
    }

    /// The period in metres a pattern has when the recipe does not set one.
    #[must_use]
    pub fn default_scale(self) -> f64 {
        match self {
            Pattern::None => 0.01,
            Pattern::FabricWeave => 0.0012,
            Pattern::NylonWebbing => 0.002,
            Pattern::PolymerGrain => 0.0015,
            Pattern::Stipple => 0.003,
            Pattern::Knurling => 0.0015,
            Pattern::BrushedMetal => 0.0008,
            Pattern::Parkerized => 0.0006,
            Pattern::Rubber => 0.002,
            Pattern::Leather => 0.004,
            Pattern::Skin => 0.0015,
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
        ])
    }
}

/// A camouflage macro pattern: colours picked by smooth noise.
#[derive(Clone, Debug, PartialEq)]
pub struct Camo {
    pub colors: Vec<[f64; 3]>,
    /// The blotch period in metres.
    pub scale: f64,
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
    pub tintable: bool,
    pub params: Vec<ParamDef>,
}

const FIELDS: [&str; 15] = [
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
        if let Some(c) = &self.camo {
            pairs.push(("camo".to_owned(), object([("colors", array(c.colors.iter().map(|k| color_json(*k)).collect())), ("scale", float(c.scale))])));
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
    if let Value::Object(pairs) = value {
        if let Some((name, _)) = pairs.iter().find(|(n, _)| n != "colors" && n != "scale") {
            return Err(format!("camo.{name}: camo has colors and scale"));
        }
    }
    let list = value.get("colors").and_then(Value::as_array).ok_or("camo.colors: a list of two to six colours")?;
    if !(2..=6).contains(&list.len()) {
        return Err(format!("camo.colors: two to six colours, not {}", list.len()));
    }
    let colors = list.iter().enumerate().map(|(i, c)| color(c, &format!("camo.colors[{i}]"))).collect::<Result<Vec<_>, _>>()?;
    let scale = value.get("scale").and_then(Value::as_f64).filter(|s| s.is_finite() && *s > 0.0 && *s <= 10.0).ok_or("camo.scale: metres, above 0 and at most 10")?;
    Ok(Camo { colors, scale })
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
