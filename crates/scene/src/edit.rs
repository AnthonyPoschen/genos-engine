//! One-field edits and the undo ring.
//!
//! A patch stores the handle, the field, and the `f32` bits (or the shape)
//! from before and after the write. Undo writes the before bits when the
//! generation is still live. A dead generation writes nothing. The ring does
//! not clone the scene, so [`Scene::full_compares`] stays 0.

use std::collections::VecDeque;

use genos_ecs::SceneHandle;
use genos_math::{Quat, Vec3};

use crate::hierarchy::HierarchyError;
use crate::transform::LocalTransform;
use crate::types::{Floor, Light, Scene, Shape, Solid, Wall};

/// Patches kept. The oldest drops off the front.
const RING: usize = 32;

/// Why a field edit did not write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditError {
    /// The handle's generation is not the live object.
    Stale,
    /// The object has no such field.
    Unknown,
    /// The text is not a finite value for that field.
    Value,
    /// Undo or redo has no patch.
    Empty,
}

impl std::fmt::Display for EditError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stale => formatter.write_str("scene handle is stale"),
            Self::Unknown => formatter.write_str("unknown field"),
            Self::Value => formatter.write_str("field value is not finite"),
            Self::Empty => formatter.write_str("undo ring is empty"),
        }
    }
}

impl std::error::Error for EditError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Floor,
    Wall(usize),
    Solid(usize),
    Light(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Saved {
    Num(u32),
    Color([u32; 3]),
    Shape(Shape),
    /// Translation, quaternion, and scale, in that order.
    Pose([u32; 10]),
}

#[derive(Clone, Debug)]
struct Patch {
    handle: SceneHandle,
    field: String,
    before: Saved,
    after: Saved,
}

/// Undo and redo patches. Not part of scene equality.
#[derive(Clone, Debug, Default)]
pub(crate) struct UndoRing {
    undo: VecDeque<Patch>,
    redo: Vec<Patch>,
}

impl Scene {
    /// Read one field as decimal text. A color is three numbers separated by
    /// spaces. A shape is `square` or `circle`.
    ///
    /// # Errors
    ///
    /// [`EditError::Stale`] when the generation is not live.
    /// [`EditError::Unknown`] when the object has no such field.
    pub fn get_field(&self, handle: SceneHandle, field: &str) -> Result<String, EditError> {
        let place = self.place(handle)?;
        if let Some(text) = pose_text(self, handle, field) {
            return Ok(text);
        }
        if let Some(saved) = read_saved(self, place, field)? {
            return Ok(text_of(saved));
        }
        Err(EditError::Unknown)
    }

    /// Write one field from decimal text. An equal bit pattern pushes no patch.
    /// Returns whether a patch was stored.
    ///
    /// # Errors
    ///
    /// [`EditError::Stale`] when the generation is not live.
    /// [`EditError::Unknown`] when the object has no such field.
    /// [`EditError::Value`] when the text is not a finite value for the field.
    pub fn set_field(
        &mut self,
        handle: SceneHandle,
        field: &str,
        value: &str,
    ) -> Result<bool, EditError> {
        let place = self.place(handle)?;
        if pose_field(field) {
            return self.set_pose_field(handle, field, value);
        }
        let next = parse_saved(field, value)?;
        let before = read_saved(self, place, field)?.ok_or(EditError::Unknown)?;
        if before == next {
            return Ok(false);
        }
        write_saved(self, place, next, field)?;
        self.push_patch(Patch {
            handle,
            field: field.to_string(),
            before,
            after: next,
        });
        Ok(true)
    }

    /// Apply the newest patch's before bits. A dead generation writes nothing
    /// and leaves the patch on the ring.
    ///
    /// # Errors
    ///
    /// [`EditError::Empty`] when the ring has no patch.
    /// [`EditError::Stale`] when the recorded generation is not live.
    pub fn undo(&mut self) -> Result<(), EditError> {
        let Some(patch) = self.edits.undo.pop_back() else {
            return Err(EditError::Empty);
        };
        if self.place(patch.handle).is_err() {
            self.edits.undo.push_back(patch);
            return Err(EditError::Stale);
        }
        write_saved_at(self, patch.handle, &patch.field, patch.before)?;
        self.edits.redo.push(patch);
        Ok(())
    }

    /// Apply the newest undone patch's after bits.
    ///
    /// # Errors
    ///
    /// [`EditError::Empty`] when nothing has been undone.
    /// [`EditError::Stale`] when the recorded generation is not live.
    pub fn redo(&mut self) -> Result<(), EditError> {
        let Some(patch) = self.edits.redo.pop() else {
            return Err(EditError::Empty);
        };
        if self.place(patch.handle).is_err() {
            self.edits.redo.push(patch);
            return Err(EditError::Stale);
        }
        write_saved_at(self, patch.handle, &patch.field, patch.after)?;
        self.edits.undo.push_back(patch);
        Ok(())
    }

    #[must_use]
    pub fn undo_len(&self) -> usize {
        self.edits.undo.len()
    }

    #[must_use]
    pub fn redo_len(&self) -> usize {
        self.edits.redo.len()
    }

    fn place(&self, handle: SceneHandle) -> Result<Place, EditError> {
        if !self.objects.alive(handle) {
            return Err(EditError::Stale);
        }
        if handle == self.floor_handle {
            return Ok(Place::Floor);
        }
        if let Some(index) = self.wall_order.iter().position(|item| *item == handle) {
            return Ok(Place::Wall(index));
        }
        if let Some(index) = self.solid_order.iter().position(|item| *item == handle) {
            return Ok(Place::Solid(index));
        }
        if let Some(index) = self.light_order.iter().position(|item| *item == handle) {
            return Ok(Place::Light(index));
        }
        Err(EditError::Stale)
    }

    fn push_patch(&mut self, patch: Patch) {
        if self.edits.undo.len() == RING {
            let _ = self.edits.undo.pop_front();
        }
        self.edits.undo.push_back(patch);
        self.edits.redo.clear();
    }

    fn set_pose_field(
        &mut self,
        handle: SceneHandle,
        field: &str,
        value: &str,
    ) -> Result<bool, EditError> {
        let before = pose_bits(self.local_transform(handle));
        match field {
            "x" | "y" | "z" => {
                let mut translation = self.local_transform(handle).translation;
                let parsed = parse_finite(value)?;
                match field {
                    "x" => translation.x = parsed,
                    "y" => translation.y = parsed,
                    "z" => translation.z = parsed,
                    _ => return Err(EditError::Unknown),
                }
                self.move_object(handle, translation.x, translation.y, translation.z)
                    .map_err(|_| EditError::Stale)?;
            }
            "rotation" => {
                let rotation = parse_quat(value)?;
                self.set_rotation(handle, rotation).map_err(edit_error)?;
            }
            "scale" => {
                let scale = parse_vec3(value)?;
                self.set_scale(handle, scale).map_err(edit_error)?;
            }
            _ => return Err(EditError::Unknown),
        }
        let after = pose_bits(self.local_transform(handle));
        if before == after {
            return Ok(false);
        }
        self.push_patch(Patch {
            handle,
            field: field.to_string(),
            before: Saved::Pose(before),
            after: Saved::Pose(after),
        });
        Ok(true)
    }
}

fn write_saved_at(
    scene: &mut Scene,
    handle: SceneHandle,
    field: &str,
    saved: Saved,
) -> Result<(), EditError> {
    if let Saved::Pose(bits) = saved {
        return scene.set_local(handle, pose_from_bits(bits)).map_err(edit_error);
    }
    let place = scene.place(handle)?;
    write_saved(scene, place, saved, field)
}

fn read_saved(scene: &Scene, place: Place, field: &str) -> Result<Option<Saved>, EditError> {
    if field == "color" {
        return Ok(Some(Saved::Color(color_bits(color_of(scene, place)?))));
    }
    if field == "shape" {
        return match place {
            Place::Solid(index) => {
                let solid = scene.solid_at(index).ok_or(EditError::Stale)?;
                Ok(Some(Saved::Shape(solid.shape)))
            }
            Place::Floor | Place::Wall(_) | Place::Light(_) => Ok(None),
        };
    }
    match read_num(scene, place, field)? {
        Some(value) => Ok(Some(Saved::Num(value.to_bits()))),
        None => Ok(None),
    }
}

fn write_saved(scene: &mut Scene, place: Place, saved: Saved, field: &str) -> Result<(), EditError> {
    match saved {
        Saved::Num(bits) => write_num(scene, place, field, f32::from_bits(bits)),
        Saved::Color(bits) => {
            let color = [
                f32::from_bits(bits[0]),
                f32::from_bits(bits[1]),
                f32::from_bits(bits[2]),
            ];
            write_color(scene, place, color)
        }
        Saved::Shape(shape) => write_shape(scene, place, shape),
        Saved::Pose(_) => Err(EditError::Unknown),
    }
}

fn parse_saved(field: &str, value: &str) -> Result<Saved, EditError> {
    if field == "color" {
        return Ok(Saved::Color(color_bits(parse_color(value)?)));
    }
    if field == "shape" {
        return Ok(Saved::Shape(parse_shape(value)?));
    }
    Ok(Saved::Num(parse_finite(value)?.to_bits()))
}

fn text_of(saved: Saved) -> String {
    match saved {
        Saved::Num(bits) => format!("{}", f32::from_bits(bits)),
        Saved::Color(bits) => format!(
            "{} {} {}",
            f32::from_bits(bits[0]),
            f32::from_bits(bits[1]),
            f32::from_bits(bits[2])
        ),
        Saved::Shape(Shape::Square) => "square".to_string(),
        Saved::Shape(Shape::Circle) => "circle".to_string(),
        Saved::Pose(bits) => pose_text_of(pose_from_bits(bits), "rotation"),
    }
}

fn pose_field(field: &str) -> bool {
    matches!(field, "x" | "y" | "z" | "rotation" | "scale")
}

fn pose_text(scene: &Scene, handle: SceneHandle, field: &str) -> Option<String> {
    if !pose_field(field) {
        return None;
    }
    Some(pose_text_of(scene.local_transform(handle), field))
}

fn pose_text_of(pose: LocalTransform, field: &str) -> String {
    match field {
        "x" => format!("{}", pose.translation.x),
        "y" => format!("{}", pose.translation.y),
        "z" => format!("{}", pose.translation.z),
        "scale" => format!("{} {} {}", pose.scale.x, pose.scale.y, pose.scale.z),
        _ => format!(
            "{} {} {} {}",
            pose.rotation.x, pose.rotation.y, pose.rotation.z, pose.rotation.w
        ),
    }
}

fn pose_bits(pose: LocalTransform) -> [u32; 10] {
    [
        pose.translation.x.to_bits(),
        pose.translation.y.to_bits(),
        pose.translation.z.to_bits(),
        pose.rotation.x.to_bits(),
        pose.rotation.y.to_bits(),
        pose.rotation.z.to_bits(),
        pose.rotation.w.to_bits(),
        pose.scale.x.to_bits(),
        pose.scale.y.to_bits(),
        pose.scale.z.to_bits(),
    ]
}

fn pose_from_bits(bits: [u32; 10]) -> LocalTransform {
    LocalTransform {
        translation: Vec3::new(
            f32::from_bits(bits[0]),
            f32::from_bits(bits[1]),
            f32::from_bits(bits[2]),
        ),
        rotation: Quat::new(
            f32::from_bits(bits[3]),
            f32::from_bits(bits[4]),
            f32::from_bits(bits[5]),
            f32::from_bits(bits[6]),
        ),
        scale: Vec3::new(
            f32::from_bits(bits[7]),
            f32::from_bits(bits[8]),
            f32::from_bits(bits[9]),
        ),
    }
}

fn parse_quat(value: &str) -> Result<Quat, EditError> {
    let parsed = parse_vec_n::<4>(value)?;
    Ok(Quat::new(parsed[0], parsed[1], parsed[2], parsed[3]))
}

fn parse_vec3(value: &str) -> Result<Vec3, EditError> {
    let parsed = parse_vec_n::<3>(value)?;
    Ok(Vec3::new(parsed[0], parsed[1], parsed[2]))
}

fn parse_vec_n<const N: usize>(value: &str) -> Result<[f32; N], EditError> {
    let mut out = [0.0; N];
    let mut parts = value.split_whitespace();
    for slot in &mut out {
        *slot = parse_finite(parts.next().ok_or(EditError::Value)?)?;
    }
    if parts.next().is_some() {
        return Err(EditError::Value);
    }
    Ok(out)
}

fn edit_error(error: HierarchyError) -> EditError {
    match error {
        HierarchyError::Stale | HierarchyError::Cycle => EditError::Stale,
    }
}

fn color_bits(color: [f32; 3]) -> [u32; 3] {
    [color[0].to_bits(), color[1].to_bits(), color[2].to_bits()]
}

fn parse_finite(value: &str) -> Result<f32, EditError> {
    let parsed = value.parse::<f32>().map_err(|_| EditError::Value)?;
    if parsed.is_finite() {
        Ok(parsed)
    } else {
        Err(EditError::Value)
    }
}

fn parse_color(value: &str) -> Result<[f32; 3], EditError> {
    let mut parts = value.split_whitespace();
    let first = parse_finite(parts.next().ok_or(EditError::Value)?)?;
    let second = parse_finite(parts.next().ok_or(EditError::Value)?)?;
    let third = parse_finite(parts.next().ok_or(EditError::Value)?)?;
    if parts.next().is_some() {
        return Err(EditError::Value);
    }
    Ok([first, second, third])
}

fn parse_shape(value: &str) -> Result<Shape, EditError> {
    match value {
        "square" => Ok(Shape::Square),
        "circle" => Ok(Shape::Circle),
        _ => Err(EditError::Value),
    }
}

fn color_of(scene: &Scene, place: Place) -> Result<[f32; 3], EditError> {
    Ok(match place {
        Place::Floor => scene.floor.color,
        Place::Wall(index) => scene.wall_at(index).ok_or(EditError::Stale)?.color,
        Place::Solid(index) => scene.solid_at(index).ok_or(EditError::Stale)?.color,
        Place::Light(index) => scene.light_at(index).ok_or(EditError::Stale)?.color,
    })
}

fn read_num(scene: &Scene, place: Place, field: &str) -> Result<Option<f32>, EditError> {
    Ok(Some(match place {
        Place::Floor => floor_num(&scene.floor, field)?,
        Place::Wall(index) => wall_num(scene.wall_at(index).ok_or(EditError::Stale)?, field)?,
        Place::Solid(index) => solid_num(scene.solid_at(index).ok_or(EditError::Stale)?, field)?,
        Place::Light(index) => light_num(scene.light_at(index).ok_or(EditError::Stale)?, field)?,
    }))
}

fn floor_num(floor: &Floor, field: &str) -> Result<f32, EditError> {
    Ok(match field {
        "half_x" => floor.half_x,
        "half_z" => floor.half_z,
        _ => return Err(EditError::Unknown),
    })
}

fn wall_num(wall: &Wall, field: &str) -> Result<f32, EditError> {
    Ok(match field {
        "half_x" => wall.half_x,
        "half_z" => wall.half_z,
        "height" => wall.height,
        "base" => wall.base,
        "absorption" => wall.absorption,
        _ => return Err(EditError::Unknown),
    })
}

fn solid_num(solid: &Solid, field: &str) -> Result<f32, EditError> {
    Ok(match field {
        "size" => solid.size,
        "height" => solid.height,
        "absorption" => solid.absorption,
        _ => return Err(EditError::Unknown),
    })
}

fn light_num(_light: &Light, _field: &str) -> Result<f32, EditError> {
    Err(EditError::Unknown)
}

fn write_num(scene: &mut Scene, place: Place, field: &str, value: f32) -> Result<(), EditError> {
    match place {
        Place::Floor => {
            let slot = floor_num_mut(&mut scene.floor, field)?;
            *slot = value;
            scene.sync_floor();
        }
        Place::Wall(index) => {
            let wall = scene.wall_at_mut(index).ok_or(EditError::Stale)?;
            *wall_num_mut(wall, field)? = value;
        }
        Place::Solid(index) => {
            let solid = scene.solid_at_mut(index).ok_or(EditError::Stale)?;
            *solid_num_mut(solid, field)? = value;
        }
        Place::Light(_) => return Err(EditError::Unknown),
    }
    Ok(())
}

fn floor_num_mut<'a>(floor: &'a mut Floor, field: &str) -> Result<&'a mut f32, EditError> {
    Ok(match field {
        "half_x" => &mut floor.half_x,
        "half_z" => &mut floor.half_z,
        _ => return Err(EditError::Unknown),
    })
}

fn wall_num_mut<'a>(wall: &'a mut Wall, field: &str) -> Result<&'a mut f32, EditError> {
    Ok(match field {
        "half_x" => &mut wall.half_x,
        "half_z" => &mut wall.half_z,
        "height" => &mut wall.height,
        "base" => &mut wall.base,
        "absorption" => &mut wall.absorption,
        _ => return Err(EditError::Unknown),
    })
}

fn solid_num_mut<'a>(solid: &'a mut Solid, field: &str) -> Result<&'a mut f32, EditError> {
    Ok(match field {
        "size" => &mut solid.size,
        "height" => &mut solid.height,
        "absorption" => &mut solid.absorption,
        _ => return Err(EditError::Unknown),
    })
}

fn write_color(scene: &mut Scene, place: Place, color: [f32; 3]) -> Result<(), EditError> {
    match place {
        Place::Floor => {
            scene.floor.color = color;
            scene.sync_floor();
        }
        Place::Wall(index) => scene.wall_at_mut(index).ok_or(EditError::Stale)?.color = color,
        Place::Solid(index) => scene.solid_at_mut(index).ok_or(EditError::Stale)?.color = color,
        Place::Light(index) => scene.light_at_mut(index).ok_or(EditError::Stale)?.color = color,
    }
    Ok(())
}

fn write_shape(scene: &mut Scene, place: Place, shape: Shape) -> Result<(), EditError> {
    match place {
        Place::Solid(index) => scene.solid_at_mut(index).ok_or(EditError::Stale)?.shape = shape,
        Place::Floor | Place::Wall(_) | Place::Light(_) => return Err(EditError::Unknown),
    }
    Ok(())
}

