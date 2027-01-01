use super::{jump, Options, Trial};
use genos_debug::foliage::count;
use genos_json::{array, encode, float, int, object, string, Value};
use genos_render::{pack_frame, FrameMemory, Renderer};
use genos_scene::Camera;
use genos_scene_lib::{Checkpoint, Entry};
use genos_window::Lifecycle;
use std::time::Instant;

fn summary(mut samples: Vec<f64>) -> Result<Value, String> {
    if samples.is_empty() {
        return Err("no timing samples".into());
    }
    samples.sort_by(f64::total_cmp);
    let percentile = |p: usize| float(samples[(p * samples.len()).div_ceil(100) - 1]);
    Ok(object([
        ("samples", count(samples.len())),
        ("median", percentile(50)),
        ("p95", percentile(95)),
        ("p99", percentile(99)),
        ("worst", percentile(100)),
    ]))
}

fn admission(trial: &Trial, camera: &Camera, renderer: &Renderer) -> Value {
    let world = &trial.world;
    let aspect =
        genos_math::f32_from_f64(f64::from(renderer.width()) / f64::from(renderer.height()));
    let vp = genos_scene::view_proj(camera, aspect);
    let mut memory = FrameMemory::with_limit(world.frame_budget_bytes);
    memory.begin_frame();
    let eye = camera.position;
    let pack = pack_frame(world, &vp, [eye.x, eye.y, eye.z], &mut memory);
    let refused = world
        .objects
        .iter()
        .enumerate()
        .filter(|(i, o)| !pack.draw_object.contains(i) && world.object_in_view(o, &vp))
        .map(|(i, _)| count(i))
        .collect();
    let mut clumps = 0;
    let mut batches = 0;
    let mut trees = 0;
    let mut bushes = 0;
    let mut triangles = 0;
    let mut levels = [0; 4];
    let mut original = [0; 3];
    if let Some(forest) = &trial.forest {
        for s in &forest.stands {
            for (level, (index, faces)) in s.levels(world).enumerate() {
                let Some(draw) = pack.draw_object.iter().position(|&id| id == index) else {
                    continue;
                };
                batches += 1;
                if forest.layout.batched() {
                    let copies = usize::try_from(pack.draw_skin[draw].1).unwrap_or_default();
                    levels[level] += copies;
                    if level == 0 {
                        original[if s.trees > 0 {
                            0
                        } else if s.bushes > 0 {
                            1
                        } else {
                            2
                        }] += copies;
                    }
                    if s.trees > 0 {
                        trees += copies;
                    } else if s.clumps > 0 {
                        clumps += copies;
                    } else {
                        bushes += copies;
                    }
                    triangles += copies * (faces - s.extra[level]);
                } else {
                    trees += s.trees;
                    bushes += s.bushes;
                    triangles += faces;
                }
            }
        }
    }
    object([
        (
            "forest_grass_draws",
            count(
                trial
                    .forest
                    .as_ref()
                    .and_then(|f| f.stands.last())
                    .map_or(0, |last| {
                        pack.draw_object
                            .iter()
                            .filter(|&&i| {
                                i > last.lod.as_ref().map_or(last.index, |lod| lod.objects()[3])
                            })
                            .count()
                    }),
            ),
        ),
        ("lod_instances", array(levels.map(count).to_vec())),
        ("source_trees", count(original[0])),
        ("source_shrubs", count(original[1])),
        ("source_clumps", count(original[2])),
        ("clumps", count(clumps)),
        ("plant_draws", count(batches)),
        ("stand_trees", count(trees)),
        ("stand_bushes", count(bushes)),
        ("stand_triangles", count(triangles)),
        ("packed_draws", count(pack.draws.len())),
        (
            "subject_draws",
            count(
                pack.draw_object
                    .iter()
                    .filter(|&&i| i < trial.subject_count)
                    .count(),
            ),
        ),
        ("unpacked_in_view_ids", array(refused)),
        ("accounted_bytes", int(memory.accounted().cast_signed())),
    ])
}

pub(super) fn pump(life: &mut Lifecycle<Renderer>) -> Result<(), String> {
    let frame = life.window.pump();
    if frame.closing || frame.escape {
        return Err("replay interrupted".into());
    }
    if frame.width != life.device.width() || frame.height != life.device.height() {
        return Err("window size changed during replay".into());
    }
    Ok(())
}

fn mips(renderer: &Renderer) -> Vec<Value> {
    let streams = renderer.stream_probe();
    let level = |mip: Option<u32>| mip.map_or(Value::Null, |n| int(n.into()));
    streams
        .textures
        .iter()
        .map(|t| {
            object([
                ("kind", string(if t.color { "color" } else { "normal" })),
                ("max_image_2d", int(t.max_image_2d.into())),
                ("width", int(t.width.into())),
                ("height", int(t.height.into())),
                ("source_width", int(t.original[0].into())),
                ("source_height", int(t.original[1].into())),
                ("wanted", level(t.wanted)),
                ("resident", level(t.resident)),
                ("shown", level(t.shown)),
            ])
        })
        .collect()
}

fn cull_counts(renderer: &Renderer) -> Value {
    let c = renderer.plant_cull_stats();
    object([
        ("hiz_active", Value::Bool(c.hiz_active)),
        ("hiz_early_triangles", int(c.hiz_early_triangles.cast_signed())),
        ("hiz_rejected", count(c.hiz_rejected)),
        ("gpu_candidates", count(c.gpu_candidates)),
        ("gpu_upload_bytes", count(c.gpu_upload_bytes)),
        ("gpu_record_bytes", count(c.gpu_record_bytes)),
        ("indirect_commands", count(c.indirect_commands)),
        ("nodes", count(c.nodes)),
        ("edge_tests", count(c.edge_tests)),
        ("masked", count(c.masked)),
        ("terrain_rejected", count(c.terrain_rejected)),
    ])
}

fn raster_counts(renderer: &Renderer) -> Value {
    let [main, lens] = renderer
        .plant_raster_counts()
        .map(|[draws, placements, triangles]| {
            object([
                ("draws", int(draws.cast_signed())),
                ("placements", int(placements.cast_signed())),
                ("triangles", int(triangles.cast_signed())),
            ])
        });
    object([("main", main), ("lens", lens)])
}

fn capture(
    renderer: &mut Renderer,
    trial: &Trial,
    camera: &Camera,
    point: &Checkpoint,
) -> Result<String, String> {
    let pixels = renderer
        .draw(&trial.world, camera, true)?
        .ok_or("missing readback")?;
    let file = format!("{}-{}.png", point.name, trial.density);
    genos_debug::png::write_png(
        &trial.output().join(&file),
        renderer.width(),
        renderer.height(),
        &pixels,
    )?;
    Ok(file)
}

fn measure(
    life: &mut Lifecycle<Renderer>,
    trial: &mut Trial,
    point: &Checkpoint,
    frames: u32,
    settle: u32,
) -> Result<Value, String> {
    let mut camera = jump(&mut life.device, point, trial.zoom);
    let setup = Instant::now();
    trial.focus(camera.position)?;
    let focus_ms = setup.elapsed().as_secs_f64() * 1000.;
    trial.world.set_plant_wind(0., trial.wind);
    trial.select(&camera, &life.device, true)?;
    let before = life.device.shape_upload_bytes();
    let start = Instant::now();
    pump(life)?;
    life.device.draw(&trial.world, &camera, false)?;
    let first = start.elapsed().as_secs_f64() * 1000.;
    for _ in 0..settle {
        pump(life)?;
        life.device.draw(&trial.world, &camera, false)?;
    }
    let mut gpu = Vec::new();
    let mut wall = Vec::new();
    let mut selection = Vec::new();
    for tick in 0..frames {
        let phase = std::f64::consts::TAU * f64::from(tick) / 60.;
        camera.yaw = point.yaw + genos_math::f32_from_f64(phase.sin() * 0.015);
        let now = Instant::now();
        pump(life)?;
        let start = Instant::now();
        trial
            .world
            .set_plant_wind(genos_math::f32_from_f64(f64::from(tick) / 60.), trial.wind);
        trial.select(&camera, &life.device, false)?;
        selection.push(start.elapsed().as_secs_f64() * 1000.);
        let (_, profile) = life
            .device
            .draw_profiled(&trial.world, &camera, &[], false, false)?;
        gpu.extend(profile.gpu);
        gpu.extend(life.device.poll_gpu_times()?);
        wall.push(now.elapsed().as_secs_f64() * 1000.);
    }
    gpu.extend(life.device.finish_gpu_times()?);
    if gpu.len() != usize::try_from(frames).map_err(|e| e.to_string())? {
        return Err(format!("{} GPU timestamps for {frames} frames", gpu.len()));
    }
    camera.yaw = point.yaw;
    trial.world.set_plant_wind(0., trial.wind);
    trial.select(&camera, &life.device, true)?;
    if point.name.ends_with("scope") {
        for _ in 0..settle {
            pump(life)?;
            life.device.draw(&trial.world, &camera, false)?;
        }
    }
    let renderer = &mut life.device;
    let file = capture(renderer, trial, &camera, point)?;
    Ok(object([
        ("view", string(&point.name)),
        ("plant_raster", raster_counts(renderer)),
        ("plant_culling", cull_counts(renderer)),
        (
            "native_scope_active",
            Value::Bool(renderer.native_scope_active()),
        ),
        ("settle_frames", int(settle.into())),
        ("image", string(file)),
        ("grass_focus_ms", float(focus_ms)),
        ("grass_roots", count(trial.roots)),
        ("eye_m", array(point.eye.map(|n| float(n.into())).to_vec())),
        ("view_tan", float(camera.view_tan.into())),
        (
            "scope_magnification",
            float(
                renderer
                    .scope()
                    .map_or(1., genos_render::scope::ScopeView::magnification)
                    .into(),
            ),
        ),
        (
            "scope_field_deg",
            float(
                renderer
                    .scope()
                    .map_or(0., |s| s.optic.true_field_deg)
                    .into(),
            ),
        ),
        ("first_draw_wall_ms", float(first)),
        ("selection_ms", summary(selection)?),
        ("wall_ms", summary(wall)?),
        (
            "gpu_ms",
            summary(gpu.into_iter().map(|d| d.as_secs_f64() * 1000.).collect())?,
        ),
        ("device_bytes", int(renderer.device_bytes().cast_signed())),
        ("shape_pages", count(renderer.shape_pages().0)),
        ("shape_capacity_bytes", int(renderer.shape_pages().1.cast_signed())),
        (
            "shape_upload_bytes",
            int((renderer.shape_upload_bytes() - before).cast_signed()),
        ),
        ("streamed_atlases", array(mips(renderer))),
        ("fresh_cpu_pack", admission(trial, &camera, renderer)),
    ]))
}

fn record_plants(trial: &Trial, fields: &mut Value) {
    if let Some(forest) = trial.forest.as_ref().filter(|f| f.layout.detailed()) {
        let variants = forest
            .stands
            .iter()
            .filter_map(|s| {
                let i = s.variant?;
                let recipe = genos_foliage::catalogue::RECIPES[i];
                let n = s.instances();
                Some(object([
                    ("id", count(i)),
                    ("kind", string(recipe.kind.name())),
                    ("seed", int(i64::from(recipe.seed))),
                    ("instances", count(n)),
                    ("triangles", count(s.stored_triangles())),
                    ("alternate_triangles", array(s.extra.map(count).to_vec())),
                    (
                        "level_triangles",
                        array(s.levels(&trial.world).map(|(_, n)| count(n)).collect()),
                    ),
                ]))
            })
            .collect();
        if let Value::Object(fields) = fields {
            fields.push(("variants".into(), array(variants)));
        }
    }
    if let Value::Object(pairs) = fields {
        if trial.forest.is_none() {
            pairs.push(("grass_roots".into(), count(trial.roots)));
        }
    }
}

fn replay(
    life: &mut Lifecycle<Renderer>,
    entry: &Entry,
    options: &Options,
    trial: &mut Trial,
) -> Result<Vec<Value>, String> {
    let mut reports = Vec::new();
    for point in &entry.checkpoints {
        if options.view.as_ref().is_some_and(|v| v != &point.name) {
            continue;
        }
        eprintln!("Recording {}", point.name);
        let short = options.layout == super::Layout::Botanical && !options.screen;
        let frames = options.frames.unwrap_or(if short { 3 } else { 60 });
        let settle = options
            .settle
            .unwrap_or(if point.name.ends_with("scope") { 64 } else { 5 });
        reports.push(measure(life, trial, point, frames, settle)?);
    }
    Ok(reports)
}

pub fn run(
    life: &mut Lifecycle<Renderer>,
    entry: &Entry,
    options: &Options,
    trial: &mut Trial,
) -> Result<(), String> {
    let out = trial.output();
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let reports = replay(life, entry, options, trial)?;
    let mut fields = object([
        ("scene", string(options.layout.name())),
        ("zoom", int(trial.zoom.into())),
        ("lens", string(trial.lens())),
        (
            "culling",
            string(format!("{:?}", trial.world.plant_culling).to_lowercase()),
        ),
        ("paired_branches", Value::Bool(trial.flora.paired)),
        ("flora_quality", string(trial.quality())),
        ("wind", float(f64::from(trial.wind))),
        (
            "clumps",
            count(
                trial
                    .forest
                    .as_ref()
                    .map_or(0, |f| f.stands.iter().map(|s| s.clumps).sum()),
            ),
        ),
        (
            "plant_meshes",
            count(
                trial.forest.as_ref().map_or(0, |f| f.stands.len())
                    * if trial.screen { 4 } else { 1 },
            ),
        ),
        (
            "stored_plant_triangles",
            count(trial.forest.as_ref().map_or(0, |f| {
                f.stands
                    .iter()
                    .flat_map(|s| s.levels(&trial.world).map(|(_, n)| n))
                    .sum()
            })),
        ),
        (
            "shape_budget_bytes",
            int(trial.world.frame_budget_bytes.cast_signed()),
        ),
        ("mode", string(trial.mode.name())),
        (
            "lod",
            string(if trial.screen { "screen" } else { "source" }),
        ),
        (
            "mip_bias",
            float(life.device.material_settings().mip_bias.into()),
        ),
        (
            "dwell_frames",
            int(life.device.material_settings().dwell_frames.into()),
        ),
        ("density", int(trial.density.into())),
        ("trees", count(trial.trees)),
        (
            "bushes",
            count(
                trial
                    .forest
                    .as_ref()
                    .map_or(0, |f| f.stands.iter().map(|s| s.bushes).sum()),
            ),
        ),
        (
            "stand_triangles",
            count(trial.forest.as_ref().map_or(0, |f| {
                f.stands
                    .iter()
                    .map(|s| s.triangles - s.extra[0] * s.instances())
                    .sum()
            })),
        ),
        ("subject_objects", count(trial.subject_count)),
        ("width", int(life.device.width().into())),
        ("height", int(life.device.height().into())),
        ("gpu_kind", string(format!("{:?}", life.device.gpu_kind()))),
        ("lighting", string("fallback / hemisphere / fixed AgX")),
        ("views", array(reports)),
    ]);
    record_plants(trial, &mut fields);
    let report = encode(&fields);
    let path = out.join(format!(
        "{}-{}.json",
        options.view.as_deref().unwrap_or("all"),
        trial.density
    ));
    std::fs::write(&path, &report).map_err(|e| e.to_string())?;
    println!("{report}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_hitch_in_twenty_stays_in_the_tail() -> Result<(), String> {
        let mut frames = vec![5.; 20];
        frames[1] = 120.;
        let report = summary(frames)?;
        assert_eq!(report.get("p95").and_then(Value::as_f64), Some(5.));
        assert_eq!(report.get("p99").and_then(Value::as_f64), Some(120.));
        Ok(())
    }
}
