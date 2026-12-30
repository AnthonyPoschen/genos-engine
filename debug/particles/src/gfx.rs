use super::{parse_f32, parse_u32, proof_world};
use genos_render::effects::{Emitter, GpuEffects, Wind};
use genos_scene::{Camera, ParticleQuality, ParticleSettings, Vec3, SPAWN_COUNT};

#[derive(Default)]
pub(super) struct Options {
    pub file: Option<String>,
    pub custom: bool,
    pub quality: ParticleQuality,
    burst: Option<u32>,
    rate: f32,
    wind: Wind,
}

impl Options {
    pub fn set(&mut self, flag: &str, value: &str) -> Result<(), String> {
        self.custom = true;
        let number = |text: &str| {
            parse_f32(flag, text).and_then(|n| {
                if n.is_finite() {
                    Ok(n)
                } else {
                    Err(format!("{flag} needs a finite number"))
                }
            })
        };
        match flag {
            "--particle-quality" => self.quality = ParticleQuality::parse(value)?,
            "--wind" => {
                self.wind.velocity = value
                    .split(',')
                    .map(number)
                    .collect::<Result<Vec<_>, _>>()?
                    .try_into()
                    .map_err(|_| "--wind needs X,Y,Z")?;
            }
            "--seed" => self.wind.seed = parse_u32(flag, value)?,
            "--burst" => self.burst = Some(parse_u32(flag, value)?),
            "--gust" => self.wind.gust = number(value)?,
            "--rate" => self.rate = number(value)?,
            "--turbulence" => self.wind.turbulence = number(value)?,
            _ => return Err(format!("unknown effect option {flag}")),
        }
        if self.rate < 0. || !(0.0..=1.0).contains(&self.wind.gust) || self.wind.turbulence < 0. {
            return Err(format!("{flag} outside range"));
        }
        Ok(())
    }
}

pub(super) fn run(
    file: &str,
    opts: &super::Options,
    settings: &ParticleSettings,
    frames: u32,
) -> Result<(), String> {
    if opts.mcp_port.is_some() || opts.checkpoint.is_some() || opts.replay {
        return Err("--gfx does not support MCP, checkpoint or replay".into());
    }
    if !opts.dt.is_finite() || opts.dt <= 0. || opts.dt > 10. {
        return Err("--dt must be positive and at most 10 seconds".into());
    }
    let mut emitter: Emitter = std::fs::read_to_string(file)
        .map_err(|e| format!("{file}: {e}"))?
        .parse()?;
    if let Some(origin) = opts.cli.origin {
        emitter.origin = origin;
    }
    let gfx = &opts.gfx;
    let mut effects =
        GpuEffects::new(usize::try_from(settings.live_cap()).map_err(|e| e.to_string())?);
    effects.wind = gfx.wind;
    let burst = gfx
        .burst
        .unwrap_or(if gfx.rate > 0. { 0 } else { SPAWN_COUNT });
    effects.burst(
        emitter,
        usize::try_from(burst).map_err(|e| e.to_string())?,
        gfx.wind.seed,
    );
    if gfx.rate > 0. {
        effects.start(emitter, gfx.rate, gfx.wind.seed.wrapping_add(1));
    }
    let [x, y, z] = emitter.origin;
    effects.set_ground(emitter.origin, 1., 33, |_| Some(0.));
    let mut world = proof_world(settings);
    world.scene.particles.enabled = false;
    world.scene.lighting.particle_quality = gfx.quality;
    world.scene.push_light(genos_scene::Light {
        position: Vec3::ZERO,
        direction: Vec3::new(0.4, -1., 0.6),
        color: [3., 2.9, 2.8],
    });
    let mut camera = Camera::new(x, z, 0.);
    camera.position = Vec3::new(x, y + 0.45, z) - camera.basis().2 * 3.;
    let mut renderer = genos_render::Renderer::open_offscreen(256, 256)?;
    let mut pixels = None;
    for frame in 0..frames.max(1) {
        effects.step(if settings.freeze || frames == 0 {
            0.
        } else {
            opts.dt
        });
        effects.present(&mut world);
        pixels = renderer.draw(&world, &camera, frame + 1 == frames.max(1))?;
    }
    let particles = renderer.effect_particles()?;
    let stats = renderer.effect_stats();
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for p in &particles {
        for i in 0..3 {
            min[i] = min[i].min(p.center[i]);
            max[i] = max[i].max(p.center[i]);
        }
    }
    let bounds = if particles.is_empty() {
        String::from("empty")
    } else {
        format!("{min:?}..{max:?}")
    };
    println!("fx.alive={} fx.dropped={} fx.visible={} fx.bounds={bounds} fx.wind={:?} fx.burst={burst} fx.rate={} fx.seed={} fx.gust={} fx.turbulence={}",stats.alive,stats.dropped,stats.visible,gfx.wind.velocity,gfx.rate,gfx.wind.seed,gfx.wind.gust,gfx.wind.turbulence);
    println!("fx.shape={:?} fx.density={} fx.spin={}", emitter.shape, emitter.density, emitter.spin);
    println!("fx.particle_quality={}", gfx.quality.name());
    if opts.screenshot {
        let path = std::path::PathBuf::from(&opts.out).join("particles/effect.png");
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        genos_debug::png::write_png(
            &path,
            renderer.width(),
            renderer.height(),
            &pixels.ok_or("missing GPU image")?,
        )?;
        eprintln!("screenshot {}", path.display());
    }
    Ok(())
}
