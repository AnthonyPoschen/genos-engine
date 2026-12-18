use super::{
    bench::pump,
    forest::{self, Inventory, Seed},
    jump,
    ridge::ground,
    Camera, Entry, Layout, Lifecycle, Renderer, Trial, Vec3,
};
use genos_json::{array, encode, int, object, string};
use genos_render::foliage::Plant;
use std::path::Path;

fn strip() -> Vec<Vec<Plant>> {
    let mut batches = vec![Vec::new(); 56];
    let plant = |x, z, height, yaw| Plant {
        root: Vec3::new(x, ground(x, z) - 0.03, z),
        height,
        yaw,
    };
    batches[20].push(plant(-0.42, 2.5, 1.65, 0.35));
    batches[21].push(plant(0.58, 3.4, 1.45, 1.9));
    let mut rng = Seed(0xca71_7a11);
    for i in 0..80 {
        batches[50 + i % 6].push(plant(
            2.2 * rng.next() - 1.1,
            1.5 + 3. * rng.next(),
            0.45 + 0.52 * rng.next(),
            rng.next() * std::f32::consts::TAU,
        ));
    }
    batches
}

fn capture(
    life: &mut Lifecycle<Renderer>,
    trial: &mut Trial,
    camera: &Camera,
    hidden: bool,
    path: &Path,
) -> Result<Vec<u8>, String> {
    for part in &mut trial.world.objects[..trial.subject_count] {
        part.hidden = hidden;
    }
    let scope = life.device.scope().copied();
    life.device.set_scope(None);
    pump(life)?;
    life.device.draw(&trial.world, camera, false)?;
    life.device.set_scope(scope);
    for _ in 0..63 {
        pump(life)?;
        life.device.draw(&trial.world, camera, false)?;
    }
    pump(life)?;
    let pixels = life
        .device
        .draw(&trial.world, camera, true)?
        .ok_or("missing visibility readback")?;
    if !hidden {
        let textures = life.device.stream_probe().textures;
        eprintln!("cover {} {textures:?}", path.display());
        if textures
            .iter()
            .any(|t| t.wanted.is_some() && t.wanted != t.shown)
        {
            return Err(format!(
                "cover texture detail still changing for {}. Increase --settle or check the texture budget",
                path.display()
            ));
        }
    }
    genos_debug::png::write_png(path, life.device.width(), life.device.height(), &pixels)?;
    Ok(pixels)
}

pub(super) fn run(
    life: &mut Lifecycle<Renderer>,
    entry: &Entry,
    trial: &mut Trial,
    settle: u32,
) -> Result<(), String> {
    let camera = jump(
        &mut life.device,
        entry.checkpoint("scope").ok_or("missing scope")?,
        trial.zoom,
    );
    trial.focus(camera.position)?;
    trial.world.set_plant_wind(0., trial.wind);
    trial.select(&camera, &life.device, true)?;
    // Stream the soldier before resetting lens history. Use a fixed count
    // so both renderers capture the same frames, even at different speeds.
    for _ in 0..settle {
        pump(life)?;
        life.device.draw(&trial.world, &camera, false)?;
    }
    let dir = trial.output().join(format!("cover-{}", trial.density));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for name in ["open", "screen", "source"] {
        let start = trial.world.objects.len();
        let mark = trial.world.mark_surfaces();
        if name != "open" {
            let mut cover = Inventory {
                layout: Layout::Botanical,
                ..Inventory::default()
            };
            forest::add_batches(
                &mut trial.world,
                &mut cover,
                strip(),
                name == "screen",
                super::Flora {
                    economy: trial.flora.economy && name == "screen",
                    paired: false,
                    culling: trial.flora.culling,
                },
            )?;
            for lod in cover.stands.iter_mut().filter_map(|s| s.lod.as_mut()) {
                lod.select(
                    &mut trial.world,
                    &camera,
                    life.device.height(),
                    life.device.scope(),
                    true,
                )?;
            }
        }
        let soldier = capture(
            life,
            trial,
            &camera,
            false,
            &dir.join(format!("{name}.png")),
        )?;
        let empty = capture(
            life,
            trial,
            &camera,
            true,
            &dir.join(format!("{name}-empty.png")),
        )?;
        let changed = soldier
            .as_chunks::<4>()
            .0
            .iter()
            .zip(empty.as_chunks::<4>().0.iter())
            .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) >= 12))
            .count();
        rows.push(object([
            ("cover", string(name)),
            ("changed_pixels", genos_debug::foliage::count(changed)),
        ]));
        trial.world.objects.truncate(start);
        trial.world.restore_surfaces(mark);
    }
    let report = encode(&object([
        ("zoom", int(trial.zoom.into())),
        ("settle_frames", int(settle.into())),
        ("lens", string(trial.lens())),
        (
            "native_scope_active",
            genos_json::Value::Bool(life.device.native_scope_active()),
        ),
        (
            "paired_branches",
            genos_json::Value::Bool(trial.flora.paired),
        ),
        ("flora_quality", string(trial.quality())),
        ("wind", genos_json::float(f64::from(trial.wind))),
        ("cases", array(rows)),
    ]));
    println!("{report}");
    std::fs::write(dir.join("visibility.json"), report).map_err(|e| e.to_string())
}
