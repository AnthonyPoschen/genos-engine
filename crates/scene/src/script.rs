#![expect(
    clippy::as_conversions,
    reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_precision_loss,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::match_result_ok,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::missing_errors_doc,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::too_many_lines,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use rhai::{Dynamic, Engine, EvalAltResult};

use genos_math::{Quat, Vec3};

use crate::debug_settings::DebugSettings;
use crate::event_loop::EventLoopSettings;
use crate::fog::FogSettings;
use crate::fps_counter::FpsCounterSettings;
use crate::hdr::HdrSettings;
use crate::lighting::LightingSettings;
use crate::menu::MenuSettings;
use crate::particles::ParticleSettings;
use crate::reflections::ReflectionSettings;
use crate::types::{Ceiling, Floor, Light, Scene, Shape, Solid, Wall, MAX_LAMPS, MAX_OCCLUDERS};

/// Load the shipped scene file through the Rhai host.
pub fn load_path(path: &Path) -> Result<Scene, String> {
    let text = std::fs::read_to_string(path).map_err(|err| err.to_string())?;
    load_str(&text)
}

/// Run one script once and return the scene it placed.
///
/// Materials: `wall(x, z, width, depth, height, reflectance, color_mix)` and
/// `solid(shape, x, z, size, r, g, b, reflectance, color_mix)` take `reflectance` as a
/// plain albedo from 0 to 1, the share of arriving light the surface sends back (1 is
/// all of it); the engine divides by π where it needs radiance. A negative value is the
/// default, white paint at 0.8. `color_mix` is how much of the color tints the bounce
/// (negative: all of it). Overloads without them use both defaults.
/// `raised_wall(x, z, width, depth, height, base)` places a wall whose underside is
/// `base` metres above the floor.
/// `rotation(kind, index, x, y, z, w)`, `scale(kind, index, x, y, z)`, and
/// `place(kind, index, x, y, z)` edit the local transform after the objects exist.
/// `kind` is `floor`, `wall`, `solid`, or `light`. `parent(child_kind, child_index,
/// parent_kind, parent_index)` links two of those objects.
pub fn load_str(source: &str) -> Result<Scene, String> {
    let builder = Rc::new(RefCell::new(Builder::default()));
    let mut engine = Engine::new();

    {
        let builder = builder.clone();
        engine.register_fn(
            "floor",
            move |x: Dynamic, z: Dynamic, width: Dynamic, depth: Dynamic| {
                builder.borrow_mut().floor = Some(Floor {
                    position: Vec3::new(num(&x), 0.0, num(&z)),
                    half_x: num(&width).abs() * 0.5,
                    half_z: num(&depth).abs() * 0.5,
                    color: [1.0, 1.0, 1.0],
                });
            },
        );
    }
    {
        let builder = builder.clone();
        // `ceiling` is Rhai's own rounding function, so the roof is `roof`.
        engine.register_fn("roof", move |height: Dynamic| {
            builder.borrow_mut().ceiling = Some(Ceiling {
                height: num(&height),
                color: [1.0, 1.0, 1.0],
            });
        });
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "roof",
            move |height: Dynamic, r: Dynamic, g: Dynamic, b: Dynamic| {
                builder.borrow_mut().ceiling = Some(Ceiling {
                    height: num(&height),
                    color: [num(&r), num(&g), num(&b)],
                });
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "wall",
            move |x: Dynamic, z: Dynamic, width: Dynamic, depth: Dynamic, height: Dynamic| {
                builder.borrow_mut().walls.push(Wall {
                    base: 0.0,
                    position: Vec3::new(num(&x), 0.0, num(&z)),
                    half_x: num(&width).abs() * 0.5,
                    half_z: num(&depth).abs() * 0.5,
                    height: num(&height),
                    color: [1.0, 1.0, 1.0],
                    absorption: 0.0,
                    reflectance: -1.0,
                    color_mix: -1.0,
                });
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "wall",
            move |x: Dynamic,
                  z: Dynamic,
                  width: Dynamic,
                  depth: Dynamic,
                  height: Dynamic,
                  reflectance: Dynamic,
                  color_mix: Dynamic| {
                builder.borrow_mut().walls.push(Wall {
                    base: 0.0,
                    position: Vec3::new(num(&x), 0.0, num(&z)),
                    half_x: num(&width).abs() * 0.5,
                    half_z: num(&depth).abs() * 0.5,
                    height: num(&height),
                    color: [1.0, 1.0, 1.0],
                    absorption: 0.0,
                    reflectance: num(&reflectance),
                    color_mix: num(&color_mix),
                });
            },
        );
    }
    {
        let builder = builder.clone();
        // A box from `base` to `base + height` above the floor: a lintel, a sill, a
        // beam or a roof slab.
        engine.register_fn(
            "raised_wall",
            move |x: Dynamic,
                  z: Dynamic,
                  width: Dynamic,
                  depth: Dynamic,
                  height: Dynamic,
                  base: Dynamic| {
                builder.borrow_mut().walls.push(Wall {
                    position: Vec3::new(num(&x), 0.0, num(&z)),
                    half_x: num(&width).abs() * 0.5,
                    half_z: num(&depth).abs() * 0.5,
                    height: num(&height),
                    base: num(&base).max(0.0),
                    color: [1.0, 1.0, 1.0],
                    absorption: 0.0,
                    reflectance: -1.0,
                    color_mix: -1.0,
                });
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "solid",
            move |shape: String,
                  x: Dynamic,
                  z: Dynamic,
                  size: Dynamic,
                  r: Dynamic,
                  g: Dynamic,
                  b: Dynamic| {
                let shape = match shape.as_str() {
                    "circle" => Shape::Circle,
                    _ => Shape::Square,
                };
                builder.borrow_mut().solids.push(Solid {
                    shape,
                    position: Vec3::new(num(&x), 0.0, num(&z)),
                    size: num(&size),
                    height: 1.2,
                    color: [num(&r), num(&g), num(&b)],
                    absorption: 0.0,
                    reflectance: -1.0,
                    color_mix: -1.0,
                });
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "solid",
            move |shape: String,
                  x: Dynamic,
                  z: Dynamic,
                  size: Dynamic,
                  r: Dynamic,
                  g: Dynamic,
                  b: Dynamic,
                  reflectance: Dynamic,
                  color_mix: Dynamic| {
                let shape = match shape.as_str() {
                    "circle" => Shape::Circle,
                    _ => Shape::Square,
                };
                builder.borrow_mut().solids.push(Solid {
                    shape,
                    position: Vec3::new(num(&x), 0.0, num(&z)),
                    size: num(&size),
                    height: 1.2,
                    color: [num(&r), num(&g), num(&b)],
                    absorption: 0.0,
                    reflectance: num(&reflectance),
                    color_mix: num(&color_mix),
                });
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "light",
            move |x: Dynamic, y: Dynamic, z: Dynamic, r: Dynamic, g: Dynamic, b: Dynamic| {
                builder.borrow_mut().lights.push(Light {
                    position: Vec3::new(num(&x), num(&y), num(&z)),
                    color: [num(&r), num(&g), num(&b)],
                    direction: Vec3::ZERO,
                });
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "sun",
            move |x: Dynamic, y: Dynamic, z: Dynamic, r: Dynamic, g: Dynamic, b: Dynamic| {
                // xyz is the direction the rays travel. (0, -1, 1) is 45 degrees down toward +Z.
                builder.borrow_mut().lights.push(Light {
                    position: Vec3::new(0.0, 7.0, 0.0),
                    color: [num(&r), num(&g), num(&b)],
                    direction: Vec3::new(num(&x), num(&y), num(&z)),
                });
            },
        );
    }

    {
        let builder = builder.clone();
        engine.register_fn(
            "lighting_preset",
            move |name: &str| -> Result<(), Box<EvalAltResult>> {
                let preset = crate::LightingPreset::parse(name)
                    .ok_or_else(|| format!("unknown lighting preset {name}"))?;
                builder.borrow_mut().lighting = LightingSettings::preset(preset);
                Ok(())
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn("time_of_day", move |hours: Dynamic| {
            builder.borrow_mut().lighting.time_of_day = num(&hours);
            builder.borrow_mut().lighting.sanitize();
        });
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "lighting",
            move |text: &str| -> Result<(), Box<EvalAltResult>> {
                let mut settings = builder.borrow().lighting.clone();
                for raw in text.split(['\n', ';']) {
                    let line = raw.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let Some((key, value)) = line.split_once('=') else {
                        return Err(format!("use key=value, got {line}").into());
                    };
                    settings
                        .set_key(key.trim(), value.trim())
                        .map_err(|err| -> Box<EvalAltResult> { err.into() })?;
                }
                builder.borrow_mut().lighting = settings;
                Ok(())
            },
        );
    }
    {
        let builder = builder.clone();
        // `debug` is Rhai's string printer, so the settings call cannot use that name.
        engine.register_fn(
            "debug_settings",
            move |text: &str| -> Result<(), Box<EvalAltResult>> {
                let mut settings = builder.borrow().debug.clone();
                for raw in text.split(['\n', ';']) {
                    let line = raw.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let Some((key, value)) = line.split_once('=') else {
                        return Err(format!("use key=value, got {line}").into());
                    };
                    settings
                        .set_key(key.trim(), value.trim())
                        .map_err(|err| -> Box<EvalAltResult> { err.into() })?;
                }
                builder.borrow_mut().debug = settings;
                Ok(())
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "fps_counter",
            move |text: &str| -> Result<(), Box<EvalAltResult>> {
                let mut settings = builder.borrow().fps_counter;
                for raw in text.split(['\n', ';']) {
                    let line = raw.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let Some((key, value)) = line.split_once('=') else {
                        return Err(format!("use key=value, got {line}").into());
                    };
                    settings
                        .set_key(key.trim(), value.trim())
                        .map_err(|err| -> Box<EvalAltResult> { err.into() })?;
                }
                builder.borrow_mut().fps_counter = settings;
                Ok(())
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "menu",
            move |text: &str| -> Result<(), Box<EvalAltResult>> {
                let mut settings = builder.borrow().menu.clone();
                for raw in text.split(['\n', ';']) {
                    let line = raw.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let Some((key, value)) = line.split_once('=') else {
                        return Err(format!("use key=value, got {line}").into());
                    };
                    settings
                        .set_key(key.trim(), value.trim())
                        .map_err(|err| -> Box<EvalAltResult> { err.into() })?;
                }
                builder.borrow_mut().menu = settings;
                Ok(())
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "rotation",
            move |kind: String, index: i64, x: Dynamic, y: Dynamic, z: Dynamic, w: Dynamic| {
                builder.borrow_mut().edits.push(PoseEdit::Rotation(
                    kind,
                    index,
                    Quat::new(num(&x), num(&y), num(&z), num(&w)),
                ));
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "scale",
            move |kind: String, index: i64, x: Dynamic, y: Dynamic, z: Dynamic| {
                builder.borrow_mut().edits.push(PoseEdit::Scale(
                    kind,
                    index,
                    Vec3::new(num(&x), num(&y), num(&z)),
                ));
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "place",
            move |kind: String, index: i64, x: Dynamic, y: Dynamic, z: Dynamic| {
                builder.borrow_mut().edits.push(PoseEdit::Place(
                    kind,
                    index,
                    Vec3::new(num(&x), num(&y), num(&z)),
                ));
            },
        );
    }
    {
        let builder = builder.clone();
        engine.register_fn(
            "parent",
            move |child_kind: String, child_index: i64, parent_kind: String, parent_index: i64| {
                builder.borrow_mut().edits.push(PoseEdit::Parent(
                    child_kind,
                    child_index,
                    parent_kind,
                    parent_index,
                ));
            },
        );
    }

    engine.run(source).map_err(|err| err.to_string())?;
    let built = builder.borrow();
    let floor = built.floor.clone().ok_or("script placed no floor")?;
    if built.walls.len() < 2 {
        return Err("script placed fewer than two walls".into());
    }
    if built.solids.len() < 3 {
        return Err("script placed fewer than three solids".into());
    }
    if built.lights.is_empty() {
        return Err("script placed no light".into());
    }
    // The renderer has room for this many. Past it a lamp or an occluder would
    // silently drop out of the light.
    if built.lights.len() > MAX_LAMPS {
        return Err(format!(
            "script placed {} lights (lamps and suns); the renderer lights at most {MAX_LAMPS}",
            built.lights.len()
        ));
    }
    let occluders = built.walls.len() + built.solids.len();
    if occluders > MAX_OCCLUDERS {
        return Err(format!(
            "script placed {occluders} walls and solids ({} walls, {} solids); the renderer traces light against at most {MAX_OCCLUDERS}",
            built.walls.len(),
            built.solids.len()
        ));
    }
    if let Some(ceiling) = &built.ceiling {
        let top = built
            .walls
            .iter()
            .map(|wall| wall.height)
            .fold(0.0_f32, f32::max);
        // The baked light volumes cover the first 3 m above the floor.
        if ceiling.height <= 0.5 || ceiling.height > 3.0 {
            return Err("roof height must be above 0.5 m and at most 3 m".into());
        }
        if ceiling.height < top - 1.0e-3 {
            return Err("roof sits below a wall top".into());
        }
    }
    Ok({
        let mut __scene = Scene::from_lists(
            floor,
            built.walls.clone(),
            built.solids.clone(),
            built.lights.clone(),
        );
        __scene.ceiling.clone_from(&built.ceiling);
        __scene.sky = None;
        __scene.lighting = built.lighting.clone();
        __scene.debug = built.debug.clone();
        __scene.fps_counter = built.fps_counter;
        __scene.menu = built.menu.clone();
        __scene.event_loop = built.event_loop;
        __scene.reflections = built.reflections;
        __scene.hdr = built.hdr.clone();
        __scene.fog = built.fog.clone();
        __scene.particles = built.particles.clone();
        apply_pose_edits(&mut __scene, &built.edits)?;
        __scene
    })
}

fn apply_pose_edits(scene: &mut Scene, edits: &[PoseEdit]) -> Result<(), String> {
    for edit in edits {
        match edit {
            PoseEdit::Rotation(kind, index, rotation) => {
                let handle = script_handle(scene, kind, *index)?;
                scene
                    .set_rotation(handle, *rotation)
                    .map_err(|err| err.to_string())?;
            }
            PoseEdit::Scale(kind, index, scale) => {
                let handle = script_handle(scene, kind, *index)?;
                scene
                    .set_scale(handle, *scale)
                    .map_err(|err| err.to_string())?;
            }
            PoseEdit::Place(kind, index, translation) => {
                let handle = script_handle(scene, kind, *index)?;
                scene
                    .move_object(handle, translation.x, translation.y, translation.z)
                    .map_err(|err| err.to_string())?;
            }
            PoseEdit::Parent(child_kind, child_index, parent_kind, parent_index) => {
                let child = script_handle(scene, child_kind, *child_index)?;
                let parent = script_handle(scene, parent_kind, *parent_index)?;
                crate::set_parent(scene, child, parent).map_err(|err| err.to_string())?;
            }
        }
    }
    Ok(())
}

fn script_handle(scene: &Scene, kind: &str, index: i64) -> Result<genos_ecs::SceneHandle, String> {
    let index =
        usize::try_from(index).map_err(|_| format!("{kind} index {index} is out of range"))?;
    let handle = match kind {
        "floor" => Some(scene.floor_handle()),
        "wall" => scene.wall_handle(index),
        "solid" => scene.solid_handle(index),
        "light" => scene.light_handle(index),
        _ => {
            return Err(format!(
                "kind must be floor, wall, solid, or light, got {kind}"
            ))
        }
    };
    handle.ok_or_else(|| format!("{kind} index {index} is not in the scene"))
}

#[derive(Clone)]
enum PoseEdit {
    Rotation(String, i64, Quat),
    Scale(String, i64, Vec3),
    Place(String, i64, Vec3),
    Parent(String, i64, String, i64),
}

fn num(value: &Dynamic) -> f32 {
    if let Some(number) = value.as_float().ok() {
        return number as f32;
    }
    if let Some(number) = value.as_int().ok() {
        return number as f32;
    }
    0.0
}

#[derive(Default)]
struct Builder {
    floor: Option<Floor>,
    walls: Vec<Wall>,
    solids: Vec<Solid>,
    lights: Vec<Light>,
    ceiling: Option<Ceiling>,
    lighting: LightingSettings,
    debug: DebugSettings,
    fps_counter: FpsCounterSettings,
    menu: MenuSettings,
    event_loop: EventLoopSettings,
    reflections: ReflectionSettings,
    hdr: HdrSettings,
    fog: FogSettings,
    particles: ParticleSettings,
    edits: Vec<PoseEdit>,
}
