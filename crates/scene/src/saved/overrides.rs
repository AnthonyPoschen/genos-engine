use std::collections::BTreeMap;

use crate::{is_sun, LocalTransform, Model, Scene, SceneHandle, Vec3};

use super::numbers;

/// Edits to existing objects in one scene. Each line is
/// `override KIND ORDINAL FIELD VALUE...`. The ordinal is zero-based within
/// the draw list except for terrain children, which use their placement key.
/// A sun uses the light list. Reused slots add `:GENERATION`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overrides {
    edits: BTreeMap<(Target, &'static str), String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Target {
    kind: Kind,
    index: usize,
    generation: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Floor,
    Wall,
    Solid,
    Light,
    Sun,
    Model,
    TerrainChild(u64),
}

/// The editor's fallback for an object without a supplied model or instance name.
#[must_use]
pub fn default_instance_name(kind: &str, index: usize) -> String {
    match kind {
        "floor" => "Floor".to_string(),
        "wall" => format!("Wall {}", index + 1),
        "solid" => format!("Solid {}", index + 1),
        "light" | "sun" => format!("Light {}", index + 1),
        "model" => format!("Model {}", index + 1),
        _ => format!("Object {}", index + 1),
    }
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Floor => "floor",
            Self::Wall => "wall",
            Self::Solid => "solid",
            Self::Light => "light",
            Self::Sun => "sun",
            Self::Model => "model",
            Self::TerrainChild(_) => "terrain-child",
        }
    }

    fn fields(self, include_clock: bool) -> impl Iterator<Item = &'static str> {
        let specific: &[&str] = match self {
            Self::Floor => &["half_x", "half_z"],
            Self::Wall => &["half_x", "half_z", "height", "base", "absorption"],
            Self::Solid => &["size", "height", "shape", "absorption"],
            Self::Light | Self::Model | Self::TerrainChild(_) => &[],
            Self::Sun => &["direction"],
        };
        let clock: &[&str] = if self == Self::Sun && include_clock {
            &["latitude", "day_of_year", "time_of_day", "follow_clock", "atmosphere_per_km", "cloud_base_m", "cloud_cover"]
        } else {
            &[]
        };
        [
            "x", "y", "z", "rotation", "scale_x", "scale_y", "scale_z", "color",
        ]
        .into_iter()
        .filter(move |field| *field != "color" || !matches!(self, Self::TerrainChild(_)))
        .chain(specific.iter().copied())
        .chain(clock.iter().copied())
    }
}

impl Target {
    fn child(id: u64) -> Self {
        Self { kind: Kind::TerrainChild(id), index: 0, generation: 1 }
    }

    fn parse(kind: &str, ordinal: &str) -> Result<Self, String> {
        if kind == "terrain-child" {
            return Model::parse_child_id(ordinal)
                .map(Self::child)
                .ok_or_else(|| format!("invalid terrain child key {ordinal}"));
        }
        let kind = [
            Kind::Floor,
            Kind::Wall,
            Kind::Solid,
            Kind::Light,
            Kind::Sun,
            Kind::Model,
        ]
        .into_iter()
        .find(|item| item.name() == kind)
        .ok_or_else(|| format!("unknown override kind {kind}"))?;
        let (index, generation) = ordinal.split_once(':').unwrap_or((ordinal, "1"));
        let index = index
            .parse()
            .map_err(|_| format!("bad override index {index}"))?;
        let generation = generation
            .parse()
            .map_err(|_| format!("bad override generation {generation}"))?;
        if generation == 0 || (kind == Kind::Floor && (index != 0 || generation != 1)) {
            return Err(format!("invalid {} ordinal {ordinal}", kind.name()));
        }
        Ok(Self {
            kind,
            index,
            generation,
        })
    }

    fn handle(self, scene: &Scene) -> Option<SceneHandle> {
        let handle = match self.kind {
            Kind::Floor => scene.floor_handle(),
            Kind::Wall => scene.wall_handle(self.index)?,
            Kind::Solid => scene.solid_handle(self.index)?,
            Kind::TerrainChild(id) => {
                let mut matches = scene.models().filter(|(_, m)| m.terrain_child_id() == Some(id));
                let (handle, _) = matches.next()?;
                return matches.next().is_none().then_some(handle);
            }
            Kind::Model => {
                let h = *scene.model_order.get(self.index)?;
                if scene.objects.get::<Model>(h)?.document().is_some() || scene.terrain_child_id(h).is_some() {
                    return None;
                }
                h
            }
            Kind::Light | Kind::Sun => {
                if is_sun(scene.light_at(self.index)?) != (self.kind == Kind::Sun) {
                    return None;
                }
                scene.light_handle(self.index)?
            }
        };
        (self.generation == handle.generation()).then_some(handle)
    }

    fn locate(scene: &Scene, handle: SceneHandle) -> Option<Self> {
        if let Some(id) = scene.terrain_child_id(handle) {
            let target = Self::child(id);
            return (target.handle(scene) == Some(handle)).then_some(target);
        }
        for (kind, order) in [
            (Kind::Floor, std::slice::from_ref(&scene.floor_handle)),
            (Kind::Wall, scene.wall_order.as_slice()),
            (Kind::Solid, scene.solid_order.as_slice()),
            (Kind::Light, scene.light_order.as_slice()),
            (Kind::Model, scene.model_order.as_slice()),
        ] {
            if let Some(index) = order.iter().position(|&h| h == handle) {
                let kind = if kind == Kind::Light && is_sun(scene.light(index)) {
                    Kind::Sun
                } else {
                    kind
                };
                let target = Self {
                    kind,
                    index,
                    generation: handle.generation(),
                };
                return (target.handle(scene) == Some(handle)).then_some(target);
            }
        }
        None
    }

    fn changed(self, handle: SceneHandle, before: &Scene, after: &Scene) -> bool {
        let geometry = match self.kind {
            Kind::Floor => before.floor != after.floor,
            Kind::Wall => before.wall(self.index) != after.wall(self.index),
            Kind::Solid => before.solid(self.index) != after.solid(self.index),
            Kind::Light | Kind::Sun => before.light(self.index) != after.light(self.index),
            Kind::Model | Kind::TerrainChild(_) => false,
        };
        geometry
            || before.objects.get::<LocalTransform>(handle)
                != after.objects.get::<LocalTransform>(handle)
    }

    fn read(self, scene: &Scene, handle: SceneHandle, field: &str) -> Result<String, String> {
        match field {
            "name" => Ok(scene
                .objects
                .get::<Model>(handle)
                .filter(|model| !model.name.is_empty())
                .map_or_else(
                    || default_instance_name(self.kind.name(), self.index),
                    |m| label_words(&m.name),
                )),
            "direction" => {
                let d = scene.light(self.index).direction;
                Ok(format!("{} {} {}", d.x, d.y, d.z))
            }
            "scale_x" => Ok(scene.local_transform(handle).scale.x.to_string()),
            "scale_y" => Ok(scene.local_transform(handle).scale.y.to_string()),
            "scale_z" => Ok(scene.local_transform(handle).scale.z.to_string()),
            _ => scene
                .get_field(handle, field)
                .map_err(|err| err.to_string()),
        }
    }

    fn write(
        self,
        scene: &mut Scene,
        handle: SceneHandle,
        field: &str,
        text: &str,
    ) -> Result<(), String> {
        match field {
            "direction" => {
                let [x, y, z] = numbers(&text.split_whitespace().collect::<Vec<_>>(), field)?;
                scene.light_mut(self.index).direction = Vec3::new(x, y, z);
            }
            "scale_x" | "scale_y" | "scale_z" => {
                let mut scale = scene.local_transform(handle).scale;
                let [value] = numbers(&[text], field)?;
                match field {
                    "scale_x" => scale.x = value,
                    "scale_y" => scale.y = value,
                    _ => scale.z = value,
                }
                scene
                    .set_scale(handle, scale)
                    .map_err(|err| err.to_string())?;
            }
            _ => {
                scene
                    .set_field(handle, field, text)
                    .map_err(|err| err.to_string())?;
            }
        }
        Ok(())
    }
}

fn label_words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Check a display name and use the same word boundaries as the catalogue reader.
///
/// # Errors
/// The label is blank, contains a control character or exceeds 128 characters.
pub fn instance_label(text: &str) -> Result<String, String> {
    if text.chars().any(char::is_control) {
        return Err("instance name contains a control character".into());
    }
    let name = label_words(text);
    if name.is_empty() || name.chars().count() > 128 {
        return Err("instance name needs 1 to 128 printable characters".into());
    }
    Ok(name)
}

fn checked(field: &str, words: &[&str]) -> Result<String, String> {
    match (field, words) {
        ("name", _) => instance_label(&words.join(" ")),
        ("shape", ["square" | "circle"]) => Ok(words[0].to_owned()),
        ("shape", _) => Err("shape needs square or circle".into()),
        ("rotation", [_, _, _, _]) => {
            let [x, y, z, w] = numbers(words, field)?;
            Ok(format!("{x} {y} {z} {w}"))
        }
        ("color" | "direction", [_, _, _]) => {
            let [x, y, z] = numbers(words, field)?;
            if field == "direction" && Vec3::new(x, y, z).length_squared() <= 1.0e-8 {
                return Err("a sun needs a direction".into());
            }
            Ok(format!("{x} {y} {z}"))
        }
        ("rotation" | "color" | "direction", _) => {
            Err(format!("wrong number of values for {field}"))
        }
        (_, [_]) => {
            let [value] = numbers(words, field)?;
            Ok(value.to_string())
        }
        _ => Err(format!("{field} needs one value")),
    }
}

impl Overrides {
    /// Resolve saved editor labels by instance. Model names and source paths stay intact.
    pub fn instance_names<'a>(
        &'a self,
        scene: &'a Scene,
    ) -> impl Iterator<Item = (SceneHandle, &'a str)> {
        self.edits
            .iter()
            .filter_map(move |(&(target, field), value)| {
                if field != "name" {
                    return None;
                }
                Some((target.handle(scene)?, value.as_str()))
            })
    }

    /// Record a new editor label for one placed object.
    ///
    /// # Errors
    /// The handle is stale, the object is temporary or the name is invalid.
    pub fn rename(&mut self, scene: &Scene, handle: SceneHandle, name: &str) -> Result<(), String> {
        let target = Target::locate(scene, handle).ok_or("object has no saved instance")?;
        // Undo can restore an imported label with spacing or length outside
        // the editor's input rules. merge_changes removes that override.
        let label = if scene
            .objects
            .get::<Model>(handle)
            .is_some_and(|m| m.name == name)
        {
            label_words(name)
        } else {
            instance_label(name)?
        };
        self.edits.insert((target, "name"), label);
        Ok(())
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }

    /// Merge newer edits, replacing only the same field on the same target.
    pub fn extend(&mut self, other: &Self) {
        self.edits
            .extend(other.edits.iter().map(|(&key, value)| (key, value.clone())));
    }

    /// Record the changes across one editor operation. Both scenes must
    /// describe that operation at the same simulation time.
    ///
    /// # Errors
    /// A changed value is invalid. Previous overrides stay intact.
    pub fn update(&mut self, before: &Scene, after: &Scene) -> Result<(), String> {
        let mut edits = BTreeMap::new();
        let clock_changed = before.sun_clock != after.sun_clock
            || before.lighting.atmosphere_per_km.to_bits() != after.lighting.atmosphere_per_km.to_bits()
            || before.lighting.clouds[2].to_bits() != after.lighting.clouds[2].to_bits()
            || before.lighting.clouds[3].to_bits() != after.lighting.clouds[3].to_bits()
            || before.lighting.time_of_day.to_bits() != after.lighting.time_of_day.to_bits();
        let clock_sun = if clock_changed {
            before.lights().position(is_sun)
        } else {
            None
        };
        for (kind, handles) in [
            (Kind::Floor, std::slice::from_ref(&before.floor_handle)),
            (Kind::Wall, before.wall_order.as_slice()),
            (Kind::Solid, before.solid_order.as_slice()),
            (Kind::Light, before.light_order.as_slice()),
            (Kind::Model, before.model_order.as_slice()),
        ] {
            for (index, &handle) in handles.iter().enumerate() {
                let kind = if kind == Kind::Light && is_sun(before.light(index)) {
                    Kind::Sun
                } else {
                    kind
                };
                let clock = kind == Kind::Sun && clock_sun == Some(index);
                let target = if kind == Kind::Model {
                    let Some(id) = before.terrain_child_id(handle) else { continue };
                    Target::child(id)
                } else {
                    Target { kind, index, generation: handle.generation() }
                };
                if kind != Kind::Model && target.handle(after) != Some(handle) {
                    continue;
                }
                if !clock && !target.changed(handle, before, after) {
                    continue;
                }
                if kind == Kind::Model && target.handle(after) != Some(handle) {
                    return Err("missing or ambiguous terrain child placement key".into());
                }
                for field in target.kind.fields(clock) {
                    let next = target.read(after, handle, field)?;
                    if next != target.read(before, handle, field)? {
                        edits.insert(
                            (target, field),
                            checked(field, &next.split_whitespace().collect::<Vec<_>>())?,
                        );
                    }
                }
            }
        }
        self.edits.extend(edits);
        Ok(())
    }

    /// Resolve draw-list positions against the source document. Deleting a
    /// neighbour can change a live object's ordinal while its handle stays put.
    ///
    /// # Errors
    /// A new or deleted object has no matching target in the authored scene.
    pub fn for_source(&self, live: &Scene, defaults: &Scene) -> Result<Self, String> {
        let mut result = Self::default();
        for (&(mut target, field), value) in &self.edits {
            let missing = || {
                format!(
                    "{} {} has no saved source object",
                    target.kind.name(),
                    target.index
                )
            };
            let handle = target.handle(live).ok_or_else(missing)?;
            if matches!(target.kind, Kind::TerrainChild(_)) {
                target.handle(defaults).ok_or_else(missing)?;
            } else if target.handle(defaults) != Some(handle) {
                target = Target::locate(defaults, handle)
                    .filter(|original| original.kind == target.kind)
                    .ok_or_else(missing)?;
            }
            result.edits.insert((target, field), value.clone());
        }
        Ok(result)
    }

    /// Replace only the fields the gesture changed. An edit back to the
    /// authored value restores inheritance, including after undo or discard.
    pub fn merge_changes(&mut self, changes: &Self, defaults: &Scene) {
        for (&(target, field), value) in &changes.edits {
            let key = (target, field);
            let original = target
                .handle(defaults)
                .and_then(|handle| target.read(defaults, handle, field).ok());
            if original.as_ref() == Some(value) {
                self.edits.remove(&key);
            } else {
                self.edits.insert(key, value.clone());
            }
        }
    }

    /// Apply runtime fields. The editor reads its labels with [`Self::instance_names`].
    /// Missing targets and stale generations are skipped.
    ///
    /// # Errors
    /// A live scene object rejects the field write.
    pub fn apply(&self, scene: &mut Scene) -> Result<(), String> {
        for (&(target, field), value) in &self.edits {
            if field == "name" {
                continue;
            }
            if let Some(handle) = target.handle(scene) {
                target.write(scene, handle, field, value)?;
            }
        }
        Ok(())
    }

    /// Read the words after `override` in a scene file.
    ///
    /// # Errors
    /// A target, field, or value is invalid or the same field appears twice.
    pub fn push(&mut self, words: &[&str]) -> Result<(), String> {
        let [kind, ordinal, name, values @ ..] = words else {
            return Err("expected override KIND ORDINAL FIELD VALUE...".into());
        };
        let target = Target::parse(kind, ordinal)?;
        let field = if *name == "name" {
            "name"
        } else {
            target
                .kind
                .fields(true)
                .find(|item| item == name && target.kind != Kind::Model)
                .ok_or_else(|| format!("unknown {kind} override field {name}"))?
        };
        let value = checked(field, values)?;
        if self.edits.contains_key(&(target, field)) {
            return Err(format!("duplicate override {kind} {ordinal} {field}"));
        }
        self.edits.insert((target, field), value);
        Ok(())
    }

    /// Read only the override lines of a scene file.
    ///
    /// # Errors
    /// An invalid override reports its line number.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut result = Self::default();
        for (number, line) in text.lines().enumerate() {
            let mut words = line.split_whitespace();
            if words.next() == Some("override") {
                result
                    .push(&words.collect::<Vec<_>>())
                    .map_err(|err| format!("line {}: {err}", number + 1))?;
            }
        }
        Ok(result)
    }

    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.edits
            .iter()
            .map(|((target, field), value)| {
                let index = if let Kind::TerrainChild(id) = target.kind {
                    format!("{id:016x}")
                } else if target.generation == 1 {
                    target.index.to_string()
                } else {
                    format!("{}:{}", target.index, target.generation)
                };
                format!("override {} {index} {field} {value}", target.kind.name())
            })
            .collect()
    }

    /// Replace only override lines, keeping the launch text and saved objects intact.
    #[must_use]
    pub fn merge_into(&self, text: &str) -> String {
        let mut out: String = text
            .split_inclusive('\n')
            .filter(|line| line.split_whitespace().next() != Some("override"))
            .collect();
        if !self.is_empty() && !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        for line in self.lines() {
            out.push_str(&line);
            out.push('\n');
        }
        out
    }
}
