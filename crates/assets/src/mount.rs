//! Mount standards: the interfaces a weapon slot or a body accepts and an
//! attachment, a magazine or a piece of clothing provides.
//!
//! Compatibility is a match of standards, not a list of parts: a slot names
//! the standard it accepts and its room (free rail slots), an item names the
//! standard it provides and its footprint. The record is
//! `docs/systems/asset-organization.md`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use genos_json::{float, string, Value};

/// How a parameter takes part in a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The slot's value is the room; the item's value must not be larger.
    Room,
    /// Like room, measured in discrete positions along a shared strip.
    Span,
    /// The slot's and the item's values must be the same.
    Same,
    /// Both sides must give the same nonblank name.
    RequiredName,
    /// Information only: the match does not read it.
    Info,
}

/// One parameter of a standard.
#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub name: &'static str,
    pub rule: Rule,
    /// What the value means, with its unit.
    pub meaning: &'static str,
}

/// One mount standard.
#[derive(Clone, Copy, Debug)]
pub struct Standard {
    pub id: &'static str,
    /// The kind of interface, such as a rail or socket.
    pub sort: &'static str,
    pub description: &'static str,
    pub params: &'static [Param],
}

const RAIL_SLOTS: Param = Param { name: "rail_slots", rule: Rule::Span, meaning: "slot: free rail slots; item: rail slots its clamp and body cover" };
const HEIGHT: Param = Param { name: "height_over_bore_mm", rule: Rule::Info, meaning: "item: optical or light axis over the bore, mm" };
const THREAD_LENGTH: Param = Param { name: "thread_length_mm", rule: Rule::Info, meaning: "threaded length, mm" };
const DIAMETER: Param = Param { name: "max_diameter_mm", rule: Rule::Room, meaning: "slot: largest body diameter clear of the handguard; item: body diameter, mm" };
const CALIBER: Param = Param { name: "caliber", rule: Rule::Same, meaning: "cartridge, for example 5.56x45 or 7.62x39" };
const ROUNDS: Param = Param { name: "rounds", rule: Rule::Info, meaning: "item: magazine capacity" };

/// Every mount standard the engine knows. A new one is added here and in the record.
pub const STANDARDS: [Standard; 13] = [
    Standard { id: "socket", sort: "socket", description: "Equipment socket requiring the same profile name on both sides", params: &[Param { name: "profile", rule: Rule::RequiredName, meaning: "interface name defined by the project" }] },
    Standard { id: "webbing", sort: "webbing", description: "A strip of load-bearing webbing", params: &[Param { name: "columns", rule: Rule::Span, meaning: "slot: available columns; item: consecutive columns covered" }] },
    Standard { id: "picatinny", sort: "rail", description: "MIL-STD-1913 rail: 10.01 mm slot pitch, 5.23 mm slots, 21.2 mm across the top", params: &[RAIL_SLOTS, HEIGHT] },
    Standard { id: "rmr_footprint", sort: "plate", description: "Trijicon RMR footprint: the screw plate most micro reflex sights share (risers, offset mounts, slides)", params: &[HEIGHT] },
    Standard { id: "m_lok", sort: "rail", description: "M-LOK slots: 32 mm long on a 40 mm pitch, T-nut clamp from inside the handguard", params: &[Param { name: "mlok_slots", rule: Rule::Span, meaning: "slot: free M-LOK slots; item: slots it covers" }] },
    Standard { id: "thread_1_2x28", sort: "thread", description: "1/2-28 UNEF muzzle thread, right hand (5.56 mm AR-15 and M4)", params: &[THREAD_LENGTH, DIAMETER] },
    Standard { id: "thread_5_8x24", sort: "thread", description: "5/8-24 UNEF muzzle thread, right hand (7.62x51 rifles)", params: &[THREAD_LENGTH, DIAMETER] },
    Standard { id: "thread_14x1_lh", sort: "thread", description: "M14x1 left-hand muzzle thread (AKM, 7.62x39)", params: &[THREAD_LENGTH, DIAMETER] },
    Standard { id: "thread_24x1_5", sort: "thread", description: "M24x1.5 right-hand muzzle thread (AK-74, 5.45x39)", params: &[THREAD_LENGTH, DIAMETER] },
    Standard { id: "stanag_well", sort: "magazine_well", description: "STANAG 4179 magazine well: AR-15 and M4 box magazines, straight insert", params: &[CALIBER, ROUNDS] },
    Standard { id: "ak_mag_well", sort: "magazine_well", description: "AK magazine well: rock-in insert, front lug and rear catch", params: &[CALIBER, ROUNDS] },
    Standard { id: "ak_side_dovetail", sort: "dovetail", description: "AK receiver side rail on the left wall (Warsaw Pact optic mount)", params: &[HEIGHT] },
    Standard { id: "humanoid_body", sort: "body", description: "A body on a humanoid skeleton: clothing and kit fit one body type", params: &[Param { name: "body", rule: Rule::Same, meaning: "body type, for example the skeleton name humanoid" }] },
];

/// The standard with this id.
#[must_use]
pub fn standard(id: &str) -> Option<&'static Standard> {
    STANDARDS.iter().find(|s| s.id == id)
}

/// The ids of every standard, for an error message.
#[must_use]
pub fn ids() -> String {
    STANDARDS.iter().map(|s| s.id).collect::<Vec<_>>().join(", ")
}

/// A parameter's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Amount {
    Number(f64),
    Text(String),
}

impl Amount {
    fn to_json(&self) -> Value {
        match self {
            Amount::Number(n) => float(*n),
            Amount::Text(t) => string(t.clone()),
        }
    }

    fn show(&self) -> String {
        match self {
            Amount::Number(n) => format!("{n}"),
            Amount::Text(t) => t.clone(),
        }
    }
}

/// A standard with its values: what a slot accepts or an item provides.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Mount {
    pub id: String,
    pub params: BTreeMap<String, Amount>,
}

impl Mount {
    pub(crate) fn span_param(&self) -> Option<&'static str> {
        standard(&self.id)?.params.iter().find(|p| p.rule == Rule::Span).map(|p| p.name)
    }

    pub(crate) fn span(&self) -> Result<u32, String> {
        let key = self.span_param().ok_or_else(|| format!("{} does not measure a shared space", self.id))?;
        self.params.get(key).and_then(|v| v.to_json().as_u64())
            .and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0)
            .ok_or_else(|| format!("{} needs a positive whole number of {key}", self.id))
    }

    /// Read `{"mount": "picatinny", "rail_slots": 4}`. Unknown standards
    /// and parameters are kept: [`Mount::problems`] names them.
    ///
    /// # Errors
    /// The value is not an object with a `mount` text, or a parameter is not
    /// a number or text.
    pub fn from_json(value: &Value) -> Result<Mount, String> {
        let Value::Object(pairs) = value else {
            return Err("a mount is an object with a mount field".into());
        };
        let id = value.get("mount").and_then(Value::as_str).ok_or("a mount needs mount: the standard's id")?.to_owned();
        let mut params = BTreeMap::new();
        for (name, v) in pairs.iter().filter(|(k, _)| k != "mount") {
            let amount = if let Some(n) = v.as_f64() {
                Amount::Number(n)
            } else if let Some(t) = v.as_str() {
                Amount::Text(t.to_owned())
            } else {
                return Err(format!("mount {id}: {name} is a number or text"));
            };
            params.insert(name.clone(), amount);
        }
        Ok(Mount { id, params })
    }

    /// Read `picatinny,rail_slots=4,caliber=5.56x45` (the command-line form).
    ///
    /// # Errors
    /// The text is empty or a parameter has no `=`.
    pub fn parse(text: &str) -> Result<Mount, String> {
        let mut parts = text.split(',').map(str::trim);
        let id = parts.next().filter(|s| !s.is_empty()).ok_or("a mount is ID[,param=value]...")?.to_owned();
        let mut params = BTreeMap::new();
        for part in parts.filter(|p| !p.is_empty()) {
            let (name, value) = part.split_once('=').ok_or_else(|| format!("mount {id}: {part} is not param=value"))?;
            let amount = value.parse::<f64>().map_or_else(|_| Amount::Text(value.to_owned()), Amount::Number);
            params.insert(name.to_owned(), amount);
        }
        Ok(Mount { id, params })
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut pairs = vec![("mount".to_owned(), string(self.id.clone()))];
        pairs.extend(self.params.iter().map(|(k, v)| (k.clone(), v.to_json())));
        Value::Object(pairs)
    }

    /// `picatinny rail_slots=4`.
    #[must_use]
    pub fn label(&self) -> String {
        let mut out = self.id.clone();
        for (k, v) in &self.params {
            let _ = write!(out, " {k}={}", v.show());
        }
        out
    }

    fn missing_name(&self, param: &Param) -> bool {
        param.rule == Rule::RequiredName
            && !matches!(self.params.get(param.name), Some(Amount::Text(name)) if !name.trim().is_empty())
    }

    /// Unknown standards, unexpected parameters and missing names.
    #[must_use]
    pub fn problems(&self) -> Vec<String> {
        let Some(standard) = standard(&self.id) else {
            return vec![format!("{} is not a mount standard; the standards are {}", self.id, ids())];
        };
        self.params
            .keys()
            .filter(|k| !standard.params.iter().any(|p| p.name == k.as_str()))
            .map(|k| format!("{} has no parameter {k}; it has {}", self.id, standard.params.iter().map(|p| p.name).collect::<Vec<_>>().join(", ")))
            .chain(standard.params.iter().filter(|p| self.missing_name(p))
                .map(|p| format!("{} requires a nonblank {} name", self.id, p.name)))
            .collect()
    }
}

/// Whether an item that provides `item` fits a slot that accepts `slot`:
/// `Ok` or the reasons it does not.
///
/// # Errors
/// The standards differ, the item is larger than the room, or a `Same`
/// parameter differs, or a required name is missing or different.
pub fn fits(slot: &Mount, item: &Mount) -> Result<(), Vec<String>> {
    if slot.id != item.id {
        return Err(vec![format!("provides {}; the slot takes {}", item.id, slot.id)]);
    }
    let Some(standard) = standard(&slot.id) else {
        return Ok(());
    };
    let mut why = Vec::new();
    for param in standard.params {
        for (side, mount) in [("slot", slot), ("item", item)] {
            if mount.missing_name(param) {
                why.push(format!("{side} requires a nonblank {} name", param.name));
            }
        }
        let (Some(room), Some(need)) = (slot.params.get(param.name), item.params.get(param.name)) else {
            continue;
        };
        if let (Rule::Room | Rule::Span, Amount::Number(room), Amount::Number(need)) = (param.rule, room, need) {
            if need > room {
                why.push(format!("{} {need} is more than the slot's {room}", param.name));
            }
        } else if matches!(param.rule, Rule::Same | Rule::RequiredName) && room != need {
            why.push(format!("{} {} differs from the slot's {}", param.name, need.show(), room.show()));
        }
    }
    if why.is_empty() {
        Ok(())
    } else {
        Err(why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(text: &str) -> Mount {
        Mount::parse(text).unwrap_or_default()
    }

    #[test]
    fn a_rail_item_fits_when_its_footprint_is_inside_the_free_slots() {
        assert_eq!(fits(&m("picatinny,rail_slots=10"), &m("picatinny,rail_slots=4,height_over_bore_mm=64")), Ok(()));
        let long = fits(&m("picatinny,rail_slots=10"), &m("picatinny,rail_slots=16")).err().unwrap_or_default();
        assert_eq!(long, ["rail_slots 16 is more than the slot's 10"]);
    }

    #[test]
    fn another_standard_or_another_caliber_does_not_fit() {
        assert!(fits(&m("picatinny"), &m("m_lok")).is_err());
        assert!(fits(&m("stanag_well,caliber=5.56x45"), &m("stanag_well,caliber=5.56x45,rounds=30")).is_ok());
        assert!(fits(&m("ak_mag_well,caliber=7.62x39"), &m("ak_mag_well,caliber=5.45x39")).is_err());
    }

    #[test]
    fn a_socket_requires_the_same_named_profile_on_both_sides() {
        let holster = m("socket,profile=service_pistol");
        assert_eq!(holster.problems(), Vec::<String>::new());
        assert_eq!(fits(&holster, &m("socket,profile=service_pistol")), Ok(()));
        assert!(fits(&holster, &m("socket,profile=compact")).is_err());
        for invalid in [m("socket"), m("socket,profile="), m("socket,profile=1")] {
            assert_ne!(invalid.problems(), Vec::<String>::new());
            assert!(fits(&invalid, &holster).is_err());
            assert!(fits(&holster, &invalid).is_err());
            assert!(fits(&invalid, &invalid).is_err());
        }
    }

    #[test]
    fn an_unknown_standard_or_parameter_is_named() {
        assert_eq!(m("rail9").problems().len(), 1);
        assert_eq!(m("picatinny,slots=4").problems().len(), 1);
        assert_eq!(m("picatinny,rail_slots=4").problems(), Vec::<String>::new());
    }
}
