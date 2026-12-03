//! Live `get`, `set`, and `parent` for a scene that already has handles.
//!
//! The authoring loader builds the room once. This runs against the live
//! scene. Physics replay does not call it, so [`Scene::rhai_calls`] stays put
//! across a step.

use std::cell::RefCell;
use std::rc::Rc;

use rhai::{Dynamic, Engine, EvalAltResult};

use crate::hierarchy::set_parent;
use crate::types::{Floor, Scene};
use crate::EditError;
use crate::SceneHandle;
use crate::Vec3;

/// Run `source` against `scene`.
///
/// `get(index, generation, field)` reads one field. `set(index, generation,
/// field, value)` writes it through [`Scene::set_field`]. `parent(child_index,
/// child_generation, parent_index, parent_generation)` links the two handles.
/// A stale generation is a script error and writes nothing.
///
/// # Errors
///
/// A parse error, a stale handle, a cycle, or a rejected field.
pub fn eval(scene: &mut Scene, source: &str) -> Result<(), String> {
    scene.rhai_calls = scene.rhai_calls.saturating_add(1);
    let parked = std::mem::replace(scene, Scene::empty(blank_floor()));
    let cell = Rc::new(RefCell::new(parked));
    let result = run(&cell, source);
    match Rc::try_unwrap(cell) {
        Ok(cell) => *scene = cell.into_inner(),
        Err(cell) => *scene = cell.borrow().clone(),
    }
    result
}

fn blank_floor() -> Floor {
    Floor {
        position: Vec3::ZERO,
        half_x: 1.0,
        half_z: 1.0,
        color: [1.0, 1.0, 1.0],
    }
}

fn run(cell: &Rc<RefCell<Scene>>, source: &str) -> Result<(), String> {
    let mut engine = Engine::new();
    let get_cell = Rc::clone(cell);
    engine.register_fn(
        "get",
        move |index: i64, generation: i64, field: &str| -> Result<String, Box<EvalAltResult>> {
            let scene = get_cell.borrow();
            let handle = script_handle(index, generation)?;
            scene.get_field(handle, field).map_err(script_error)
        },
    );
    let set_cell = Rc::clone(cell);
    engine.register_fn(
        "set",
        move |index: i64,
              generation: i64,
              field: &str,
              value: Dynamic|
              -> Result<(), Box<EvalAltResult>> {
            let mut scene = set_cell.borrow_mut();
            let handle = script_handle(index, generation)?;
            let text = dynamic_text(value)?;
            scene.set_field(handle, field, &text).map(|_| ()).map_err(script_error)
        },
    );
    let parent_cell = Rc::clone(cell);
    engine.register_fn(
        "parent",
        move |child_index: i64,
              child_generation: i64,
              parent_index: i64,
              parent_generation: i64|
              -> Result<(), Box<EvalAltResult>> {
            let mut scene = parent_cell.borrow_mut();
            let child = script_handle(child_index, child_generation)?;
            let parent = script_handle(parent_index, parent_generation)?;
            set_parent(&mut scene, child, parent).map_err(|error| script_error(error.to_string()))
        },
    );
    engine.run(source).map_err(|error| error.to_string())
}

fn script_handle(index: i64, generation: i64) -> Result<SceneHandle, Box<EvalAltResult>> {
    let index = u32::try_from(index).map_err(|_| script_error(EditError::Stale))?;
    let generation = u32::try_from(generation).map_err(|_| script_error(EditError::Stale))?;
    SceneHandle::new(index, generation).ok_or_else(|| script_error(EditError::Stale))
}

fn dynamic_text(value: Dynamic) -> Result<String, Box<EvalAltResult>> {
    if value.is_string() {
        return value.into_string().map_err(|error| script_error(error.to_string()));
    }
    if let Ok(int) = value.as_int() {
        return Ok(int.to_string());
    }
    if let Ok(float) = value.as_float() {
        return Ok(format!("{float}"));
    }
    Err(script_error(EditError::Value))
}

#[expect(
    clippy::unnecessary_box_returns,
    reason = "Rhai fallible functions return Box<EvalAltResult>"
)]
fn script_error(error: impl std::fmt::Display) -> Box<EvalAltResult> {
    error.to_string().into()
}
