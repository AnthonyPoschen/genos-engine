//! Placed objects are rows in the scene store.
//!
//! [`crate::Scene`] owns the walls, solids, and lights. `walls()`, `solids()`,
//! and `lights()` read those rows in handle order. A menu or lighting setting
//! is not a row. There is no second copy of the world.
//!
//! `FixedPart` ordinals are positions in that handle order. The renderer
//! rebuilds them from the lists. The ordinal is not a second copy of the row.

use genos_ecs::{
    push_f32, push_u32, read_f32, read_u32, Component, DecodeError, SceneHandle, StoreError,
};
use genos_math::Vec3;

use crate::transform::LocalTransform;
use crate::types::{Floor, Light, Scene, Shape, Solid, Wall};

impl Component for Floor {
    fn component_name() -> &'static str {
        "floor"
    }

    fn encode(&self, out: &mut Vec<u8>) {
        push_vec3(out, self.position);
        push_f32(out, self.half_x);
        push_f32(out, self.half_z);
        push_color(out, self.color);
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut input = bytes;
        let position = read_vec3(&mut input)?;
        let half_x = read_f32(&mut input)?;
        let half_z = read_f32(&mut input)?;
        let color = read_color(&mut input)?;
        finish(
            input,
            Self {
                position,
                half_x,
                half_z,
                color,
            },
        )
    }
}

impl Component for Wall {
    fn component_name() -> &'static str {
        "wall"
    }

    fn encode(&self, out: &mut Vec<u8>) {
        push_vec3(out, self.position);
        push_f32(out, self.half_x);
        push_f32(out, self.half_z);
        push_f32(out, self.height);
        push_f32(out, self.base);
        push_color(out, self.color);
        push_f32(out, self.absorption);
        push_f32(out, self.reflectance);
        push_f32(out, self.color_mix);
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut input = bytes;
        let position = read_vec3(&mut input)?;
        let half_x = read_f32(&mut input)?;
        let half_z = read_f32(&mut input)?;
        let height = read_f32(&mut input)?;
        let base = read_f32(&mut input)?;
        let color = read_color(&mut input)?;
        let absorption = read_f32(&mut input)?;
        let reflectance = read_f32(&mut input)?;
        let color_mix = read_f32(&mut input)?;
        finish(
            input,
            Self {
                position,
                half_x,
                half_z,
                height,
                base,
                color,
                absorption,
                reflectance,
                color_mix,
            },
        )
    }
}

impl Component for Solid {
    fn component_name() -> &'static str {
        "solid"
    }

    fn encode(&self, out: &mut Vec<u8>) {
        push_u32(out, shape_code(self.shape));
        push_vec3(out, self.position);
        push_f32(out, self.size);
        push_f32(out, self.height);
        push_color(out, self.color);
        push_f32(out, self.absorption);
        push_f32(out, self.reflectance);
        push_f32(out, self.color_mix);
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut input = bytes;
        let shape = read_shape(&mut input)?;
        let position = read_vec3(&mut input)?;
        let size = read_f32(&mut input)?;
        let height = read_f32(&mut input)?;
        let color = read_color(&mut input)?;
        let absorption = read_f32(&mut input)?;
        let reflectance = read_f32(&mut input)?;
        let color_mix = read_f32(&mut input)?;
        finish(
            input,
            Self {
                shape,
                position,
                size,
                height,
                color,
                absorption,
                reflectance,
                color_mix,
            },
        )
    }
}

impl Component for Light {
    fn component_name() -> &'static str {
        "light"
    }

    fn encode(&self, out: &mut Vec<u8>) {
        push_vec3(out, self.position);
        push_color(out, self.color);
        push_vec3(out, self.direction);
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut input = bytes;
        let position = read_vec3(&mut input)?;
        let color = read_color(&mut input)?;
        let direction = read_vec3(&mut input)?;
        finish(
            input,
            Self {
                position,
                color,
                direction,
            },
        )
    }
}

impl Scene {
    pub(crate) fn terrain_child_id(&self, handle: SceneHandle) -> Option<u64> {
        self.objects.get::<crate::Model>(handle)?.terrain_child_id()
    }

    /// Write a new position on the live row and on the transform component.
    ///
    /// An unchanged position does not write, so it emits no delta. The floor
    /// field tracks the floor row. A stale handle increments
    /// [`genos_ecs::Stats::stale_rejects`] and writes nothing.
    ///
    /// # Errors
    ///
    /// [`StoreError::Stale`] when `handle` is not live. [`StoreError::Missing`]
    /// when the row is not a floor, wall, solid, light, or terrain child.
    pub fn move_object(
        &mut self,
        handle: SceneHandle,
        x: f32,
        y: f32,
        z: f32,
    ) -> Result<(), StoreError> {
        let next = Vec3::new(x, y, z);
        if self.terrain_child_id(handle).is_some() {
            let pose = LocalTransform { translation: next, ..self.local_transform(handle) };
            return self.set_local(handle, pose).map_err(|_| StoreError::Stale);
        }
        let placed = if try_move::<Floor>(self, handle, next)? {
            self.floor.position = next;
            true
        } else {
            try_move::<Wall>(self, handle, next)?
                || try_move::<Solid>(self, handle, next)?
                || try_move::<Light>(self, handle, next)?
        };
        if !placed {
            return Err(StoreError::Missing);
        }
        write_transform_translation(self, handle, next)
    }
}

fn write_transform_translation(
    scene: &mut Scene,
    handle: SceneHandle,
    translation: Vec3,
) -> Result<(), StoreError> {
    match scene.objects.get::<LocalTransform>(handle) {
        Some(pose) if same_vec(pose.translation, translation) => Ok(()),
        Some(pose) => {
            let mut pose = *pose;
            pose.translation = translation;
            scene.objects.insert(handle, pose)
        }
        None => Ok(()),
    }
}

fn try_move<T>(scene: &mut Scene, handle: SceneHandle, next: Vec3) -> Result<bool, StoreError>
where
    T: Component + Positioned,
{
    match scene.objects.get_mut::<T>(handle) {
        Err(StoreError::Missing) => Ok(false),
        Err(err) => Err(err),
        Ok(mut value) => {
            if same_vec(value.position(), next) {
                return Ok(true);
            }
            value.set_position(next);
            Ok(true)
        }
    }
}

pub(crate) trait Positioned {
    fn position(&self) -> Vec3;
    fn set_position(&mut self, position: Vec3);
}

impl Positioned for Floor {
    fn position(&self) -> Vec3 {
        self.position
    }
    fn set_position(&mut self, position: Vec3) {
        self.position = position;
    }
}

impl Positioned for Wall {
    fn position(&self) -> Vec3 {
        self.position
    }
    fn set_position(&mut self, position: Vec3) {
        self.position = position;
    }
}

impl Positioned for Solid {
    fn position(&self) -> Vec3 {
        self.position
    }
    fn set_position(&mut self, position: Vec3) {
        self.position = position;
    }
}

impl Positioned for Light {
    fn position(&self) -> Vec3 {
        self.position
    }
    fn set_position(&mut self, position: Vec3) {
        self.position = position;
    }
}

fn same_vec(left: Vec3, right: Vec3) -> bool {
    left.x.to_bits() == right.x.to_bits()
        && left.y.to_bits() == right.y.to_bits()
        && left.z.to_bits() == right.z.to_bits()
}

fn push_vec3(out: &mut Vec<u8>, value: Vec3) {
    push_f32(out, value.x);
    push_f32(out, value.y);
    push_f32(out, value.z);
}

fn push_color(out: &mut Vec<u8>, color: [f32; 3]) {
    push_f32(out, color[0]);
    push_f32(out, color[1]);
    push_f32(out, color[2]);
}

fn read_vec3(input: &mut &[u8]) -> Result<Vec3, DecodeError> {
    Ok(Vec3::new(
        read_f32(input)?,
        read_f32(input)?,
        read_f32(input)?,
    ))
}

fn read_color(input: &mut &[u8]) -> Result<[f32; 3], DecodeError> {
    Ok([read_f32(input)?, read_f32(input)?, read_f32(input)?])
}

fn shape_code(shape: Shape) -> u32 {
    match shape {
        Shape::Square => 1,
        Shape::Circle => 2,
    }
}

fn read_shape(input: &mut &[u8]) -> Result<Shape, DecodeError> {
    match read_u32(input)? {
        1 => Ok(Shape::Square),
        2 => Ok(Shape::Circle),
        _ => Err(DecodeError::Truncated),
    }
}

fn finish<T>(input: &[u8], value: T) -> Result<T, DecodeError> {
    if input.is_empty() {
        Ok(value)
    } else {
        Err(DecodeError::Trailing)
    }
}
