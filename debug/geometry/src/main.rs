mod bench;
mod cover;
mod flora;
mod forest;
mod nanite_probe;
mod play;
mod ridge;
mod shrubs;
mod subject;

#[allow(
    dead_code,
    reason = "Reuse the scope picture fixture for the benchmark optic"
)]
#[path = "../../../crates/render/tests/scope_fixture/mod.rs"]
mod optic;

use genos_math::Vec3;
use genos_render::{Renderer, World};
use genos_scene::{Camera, Sky};
use genos_scene_lib::{parse_path, repo_root, scenes_dir, Checkpoint, Entry, Kind};
use genos_window::{Lifecycle, Window};
use std::path::PathBuf;

const HELP: &str = "genos-geometry-view [--scene ridge|forest|instanced|nursery|botanical] [--lod source|screen] [--zoom N] [--lens native|screen] [--flora-quality full|economy] [--branch-variants single|paired] [--wind N] [--culling linear|frustum|mask|hierarchy|gpu|hiz] [--cover-test] [--nanite-check] [--density N] [--view NAME] [--height N] [--frames N] [--settle N] [--out DIR] [--play] [--mode MODE]
  Replay the selected checkpoints and save PNGs and timing JSON under ./genos-debug/geometry.
  --scene NAME  ridge (original, default), forest (unique stands) or instanced (20 pines and 30 shrubs)
                nursery (individual plants) or botanical (full source forest).
  --flora-quality full|economy  Botanical and nursery finest meshes, default full.
  --branch-variants single|paired  Screen LOD can share most limbs across two versions per woody plant.
                Default single. The controlled cover strip always uses the original forks.
  --culling linear|frustum|mask|hierarchy|gpu|hiz  Compare per-plant checks with spatial groups.
                Mask adds native lens culling. Hierarchy also tests terrain occlusion.
                GPU (default) tests whole plants and issues indirect draws. Falls back to hierarchy when unsupported.
                HiZ also checks current-frame depth before submitting plants.
  --wind N      Instanced plant sway from 0 to 1. Default 0.2 in play and 0 in replay.
  --lens native|screen  Centred lens raster or screen magnification, default native.
  --cover-test  Botanical screen LOD only. Compare soldier visibility in six fixed scope captures.
  --nanite-check Run headless Nanite cluster/assembly/Dynamic Wind verification and write DIR/geometry/nanite_metrics.json.
  --zoom N      Optic and native detail magnification, powers of two from 8 to 1024 (default 8).
                Above 8, output goes under a zoom subdirectory such as 16x/.
  --lod MODE    source (default) or screen (per-placement levels in botanical and nursery)
  --density N   0..100 percent of optional vegetation (default 100)
  --view NAME   Only ridge, scope, detail, clearing, soldier, kit or rifle (default all)
                All forests add canopy, mountain, mountain-scope, mountain-detail and understory.
                Nursery views: front, quarter, side, rear, needles, leaves, shrub, blades, medium, distant, distant-scope, distant-detail.
  --height N    Requested 16:9 height, 360..2160 pixels (default 720)
  --frames N    Timed frames per view after warmup, 1..10000 (default 60, botanical source 3)
  --settle N    Replay warmup and scope resettle frames, 0..1000 (default 5, scope 64)
                For --cover-test, warm up texture streaming before the six comparisons (default 320).
  --out DIR     Output root instead of ./genos-debug (writes DIR/geometry/MODE or DIR/geometry/SCENE/MODE)
  --mode MODE   baseline (64 MiB), geometry (512 MiB ridge, 2048 MiB for other scenes), or reference
                (same larger budget plus a request for the finest texture mips)
                Default baseline for ridge, forest and instanced. Default geometry for nursery and botanical.
  --play        Interactive review. With --frames N, save review.png and exit.
                Z doubles zoom and wraps at 1024, V cycles views, R resets, 1/2 switch sparse/full, H toggles panel, Escape exits.
  -h, --help    Show this help";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Baseline,
    Geometry,
    Reference,
}
impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Geometry => "geometry",
            Self::Reference => "reference",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Layout {
    #[default]
    Ridge,
    Forest,
    Instanced,
    Botanical,
    Nursery,
}
impl Layout {
    fn detailed(self) -> bool {
        matches!(self, Self::Botanical | Self::Nursery)
    }
    fn batched(self) -> bool {
        self.detailed() || self == Self::Instanced
    }
    fn name(self) -> &'static str {
        match self {
            Self::Ridge => "ridge",
            Self::Forest => "forest",
            Self::Instanced => "instanced",
            Self::Botanical => "botanical",
            Self::Nursery => "nursery",
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Flora {
    culling: genos_render::foliage::PlantCulling,
    economy: bool,
    paired: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lens {
    Native,
    Screen,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NaniteCheck {
    Off,
    Run,
}

struct Options {
    layout: Layout,
    density: u8,
    view: Option<String>,
    height: u32,
    frames: Option<u32>,
    settle: Option<u32>,
    out: String,
    mode: Mode,
    screen: bool,
    play: bool,
    cover: bool,
    nanite_check: NaniteCheck,
    zoom: u16,
    flora: Flora,
    lens: Lens,
    wind: f32,
}

impl Options {
    fn defaults() -> Self {
        Self {
            layout: Layout::Ridge,
            density: 100,
            view: None,
            height: 720,
            frames: None,
            settle: None,
            out: "genos-debug".into(),
            mode: Mode::Baseline,
            screen: false,
            play: false,
            cover: false,
            nanite_check: NaniteCheck::Off,
            zoom: 8,
            flora: Flora {
                culling: genos_render::foliage::PlantCulling::Gpu,
                ..Flora::default()
            },
            lens: Lens::Native,
            wind: 0.,
        }
    }
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut o = Self::defaults();
        let mut wind = None;
        let mut explicit_mode = false;
        while let Some(flag) = args.next() {
            let mut value = || {
                args.next()
                    .filter(|v| !v.trim().is_empty())
                    .ok_or_else(|| format!("missing value for {flag}"))
            };
            match flag.as_str() {
                "--culling" | "--scene" | "--flora-quality" | "--branch-variants" | "--lens"
                | "--wind" => {
                    o.scene_option(&flag, &value()?, &mut wind)?;
                }
                "--zoom" => {
                    o.zoom = value()?
                        .parse::<u16>()
                        .ok()
                        .filter(|n| (8..=1024).contains(n) && n.is_power_of_two())
                        .ok_or("--zoom must be a power of two from 8 to 1024")?;
                }
                "--lod" => {
                    o.screen = match value()?.as_str() {
                        "source" => false,
                        "screen" => true,
                        _ => return Err("expected --lod source or screen".into()),
                    }
                }
                "--density" => {
                    o.density = value()?
                        .parse()
                        .ok()
                        .filter(|&v| v <= 100)
                        .ok_or("density must be 0..100")?;
                }
                "--height" => {
                    o.height = value()?
                        .parse()
                        .ok()
                        .filter(|v| (360..=2160).contains(v))
                        .ok_or("height must be 360..2160")?;
                }
                "--settle" => {
                    o.settle = Some(
                        value()?
                            .parse()
                            .ok()
                            .filter(|&v| v <= 1000)
                            .ok_or("settle must be 0..1000")?,
                    );
                }
                "--frames" => {
                    o.frames = Some(
                        value()?
                            .parse()
                            .ok()
                            .filter(|v| (1..=10000).contains(v))
                            .ok_or("frames must be 1..10000")?,
                    );
                }
                "--out" => o.out = value()?,
                "--view" => o.view = Some(value()?),
                "--mode" => {
                    explicit_mode = true;
                    o.mode = match value()?.as_str() {
                        "baseline" => Mode::Baseline,
                        "geometry" => Mode::Geometry,
                        "reference" => Mode::Reference,
                        _ => return Err("mode must be baseline, geometry or reference".into()),
                    }
                }
                "--cover-test" => o.cover = true,
                "--nanite-check" => o.nanite_check = NaniteCheck::Run,
                "--play" => o.play = true,
                _ => return Err(format!("unknown option {flag}")),
            }
        }
        if o.layout.detailed() && !explicit_mode {
            o.mode = Mode::Geometry;
        }
        o.wind = wind.unwrap_or(if o.play && o.layout.batched() {
            0.2
        } else {
            0.
        });
        o.validate()?;
        Ok(o)
    }
    fn scene_option(
        &mut self,
        flag: &str,
        value: &str,
        wind: &mut Option<f32>,
    ) -> Result<(), String> {
        match flag {
            "--scene" => {
                self.layout = match value {
                    "ridge" => Layout::Ridge,
                    "forest" => Layout::Forest,
                    "instanced" => Layout::Instanced,
                    "botanical" => Layout::Botanical,
                    "nursery" => Layout::Nursery,
                    _ => return Err("unknown scene (see --help)".into()),
                }
            }
            "--flora-quality" => {
                self.flora.economy = match value {
                    "full" => false,
                    "economy" => true,
                    _ => return Err("expected --flora-quality full or economy".into()),
                }
            }
            "--lens" => {
                self.lens = match value {
                    "native" => Lens::Native,
                    "screen" => Lens::Screen,
                    _ => return Err("expected --lens native or screen".into()),
                }
            }
            "--wind" => {
                *wind = Some(
                    value
                        .parse::<f32>()
                        .ok()
                        .filter(|v| (0.0..=1.0).contains(v))
                        .ok_or("expected --wind from 0 to 1")?,
                );
            }
            "--culling" => {
                use genos_render::foliage::PlantCulling;
                self.flora.culling = match value {
                    "linear" => PlantCulling::Linear,
                    "frustum" => PlantCulling::Frustum,
                    "mask" => PlantCulling::Mask,
                    "hierarchy" => PlantCulling::Hierarchy,
                    "gpu" => PlantCulling::Gpu,
                    "hiz" => PlantCulling::HiZ,
                    _ => return Err("expected linear, frustum, mask, hierarchy, gpu or hiz".into()),
                }
            }
            "--branch-variants" => {
                self.flora.paired = match value {
                    "paired" => true,
                    "single" => false,
                    _ => return Err("expected single or paired".into()),
                }
            }
            _ => return Err(format!("unknown option {flag}")),
        }
        Ok(())
    }
    fn validate(&self) -> Result<(), String> {
        if self.flora.paired && !self.screen {
            return Err("paired branches need --lod screen".into());
        }
        if self.flora.economy && !self.layout.detailed() {
            return Err("economy flora needs botanical or nursery".into());
        }
        if self.wind != 0. && !self.layout.batched() {
            return Err("wind needs botanical, nursery or instanced".into());
        }
        if self.screen && !self.layout.detailed() {
            return Err("screen LOD needs botanical or nursery".into());
        }
        if self.cover
            && (!self.screen
                || self.layout != Layout::Botanical
                || self.play
                || self.frames.is_some()
                || self.view.as_deref().is_some_and(|v| v != "scope"))
        {
            return Err("use --cover-test with --scene botanical --lod screen, fixed scope and frame counts".into());
        }
        Ok(())
    }
}

struct Trial {
    world: World,
    forest: Option<forest::Inventory>,
    trees: usize,
    roots: usize,
    subject_count: usize,
    base_draws: usize,
    base_skins: usize,
    base_surfaces: genos_render::SurfaceMark,
    density: u8,
    mode: Mode,
    screen: bool,
    zoom: u16,
    flora: Flora,
    lens: Lens,
    wind: f32,
}
impl Trial {
    fn new(entry: &Entry, options: &Options) -> Result<Self, String> {
        let Kind::Rhai { path } = &entry.kind else {
            return Err("expected a ridge script".into());
        };
        let mut scene = genos_scene::load_path(&repo_root().join(path))?;
        scene.debug.set_key("out", &options.out)?;
        scene = scene.replace_parts(vec![], vec![], scene.lights_cloned());
        scene.ceiling = None;
        scene.hdr = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::Fallback);
        scene.hdr.ev100 = 0.;
        scene.lighting.ambient.mode = genos_scene::AmbientMode::Hemisphere;
        scene.lighting.ambient.ground = [0.46, 0.38, 0.30];
        scene.sky = Some(Sky {
            color: [0.44, 0.68, 0.87],
        });
        scene.lighting.ambient.color = [0.76, 0.81, 0.94];
        scene.lighting.ambient.intensity = 1.15;
        scene.floor.position.y = -100.;
        let mut world = World::from_scene(scene);
        world.objects.clear();
        if options.mode != Mode::Baseline {
            world.frame_budget_bytes = if options.layout == Layout::Ridge {
                512
            } else {
                2048
            } << 20;
        }
        let mut world = if options.layout == Layout::Nursery {
            world
        } else {
            subject::add(world)?
        };
        world.plant_culling = options.flora.culling;
        let subject_count = world.objects.len();
        ridge::landscape(&mut world);
        world.plant_occluder = genos_render::foliage::TerrainOccluder::new(&world, subject_count);
        let base_draws = world.objects.len();
        let base_skins = world.skins.len();
        let base_surfaces = world.mark_surfaces();
        let density = options.density;
        let mut forest = (options.layout != Layout::Ridge).then(|| forest::Inventory {
            layout: options.layout,
            ..forest::Inventory::default()
        });
        let (trees, roots) = Self::plant(
            &mut world,
            density,
            &mut forest,
            options.screen,
            options.flora,
        )?;
        Ok(Self {
            world,
            forest,
            trees,
            roots,
            subject_count,
            base_draws,
            base_skins,
            base_surfaces,
            density,
            mode: options.mode,
            screen: options.screen,
            zoom: options.zoom,
            flora: options.flora,
            lens: options.lens,
            wind: options.wind,
        })
    }
    fn plant(
        world: &mut World,
        density: u8,
        forest: &mut Option<forest::Inventory>,
        screen: bool,
        flora: Flora,
    ) -> Result<(usize, usize), String> {
        if let Some(inventory) = forest {
            let trees = if inventory.layout.detailed() {
                0
            } else {
                ridge::grove(world, 0)
            };
            *inventory = forest::plant(world, density, inventory.layout, screen, flora)?;
            return Ok((
                trees + inventory.stands.iter().map(|s| s.trees).sum::<usize>(),
                0,
            ));
        }
        ridge::plant(world, density)
    }

    fn focus(&mut self, eye: Vec3) -> Result<(), String> {
        if let Some(forest) = &mut self.forest {
            self.roots = forest.focus(&mut self.world, eye, self.density)?;
        }
        Ok(())
    }

    fn configure(&mut self, density: u8) -> Result<(), String> {
        if self.density != density {
            self.world.objects.truncate(self.base_draws);
            self.world.skins.truncate(self.base_skins);
            self.world.restore_surfaces(self.base_surfaces.clone());
            self.world.set_grass_cover(&[]);
            (self.trees, self.roots) = Self::plant(
                &mut self.world,
                density,
                &mut self.forest,
                self.screen,
                self.flora,
            )?;
            self.density = density;
        }
        Ok(())
    }
    fn select(&mut self, camera: &Camera, renderer: &Renderer, reset: bool) -> Result<(), String> {
        if let Some(forest) = &mut self.forest {
            for lod in forest.stands.iter_mut().filter_map(|s| s.lod.as_mut()) {
                lod.select(
                    &mut self.world,
                    camera,
                    renderer.height(),
                    renderer.scope(),
                    reset,
                )?;
            }
        }
        Ok(())
    }
    fn quality(&self) -> &'static str {
        if self.flora.economy {
            "economy"
        } else {
            "full"
        }
    }
    fn lens(&self) -> &'static str {
        if self.lens == Lens::Native {
            "native"
        } else {
            "screen"
        }
    }
    fn output(&self) -> PathBuf {
        let out = PathBuf::from(&self.world.scene.debug.out).join("geometry");
        let out = if let Some(forest) = &self.forest {
            out.join(forest.layout.name())
        } else {
            out
        };
        let out = out.join(self.mode.name());
        let out = if self.screen { out.join("screen") } else { out };
        let out = if self.flora.economy {
            out.join(self.quality())
        } else {
            out
        };
        let out = if self.lens == Lens::Native {
            out
        } else {
            out.join("screen-lens")
        };
        let out = if self.flora.paired {
            out.join("paired")
        } else {
            out
        };
        if self.zoom == 8 {
            out
        } else {
            out.join(format!("{}x", self.zoom))
        }
    }
}

fn benchmark_scope(zoom: u16) -> genos_render::scope::ScopeView {
    let mut scope = optic::acog_view([0.; 3], genos_scene::ScopeSettings::default());
    let field = scope.base_tan * 0.8;
    scope.optic.magnification = f32::from(zoom);
    scope.optic.reticle_moa *= 8. / scope.optic.magnification;
    scope.optic.true_field_deg = 2. * (field / scope.optic.magnification).atan().to_degrees();
    scope.optic.lens_half = [scope.optic.eye_relief * scope.base_tan * 0.86; 2];
    scope
}

fn view(point: &Checkpoint, zoom: u16) -> Camera {
    let mut camera = Camera::opening();
    let [x, y, z] = point.eye;
    camera.set_pose(Vec3::new(x, y, z), point.yaw, point.pitch);
    camera.view_tan = if point.name.ends_with("detail") {
        optic::BASE_TAN / f32::from(zoom)
    } else {
        optic::BASE_TAN
    };
    camera.far = 8000.;
    camera
}
fn jump(device: &mut Renderer, point: &Checkpoint, zoom: u16) -> Camera {
    device.set_scope(point.name.ends_with("scope").then(|| benchmark_scope(zoom)));
    view(point, zoom)
}

fn run() -> Result<(), String> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args
        .iter()
        .any(|flag| matches!(flag.as_str(), "-h" | "--help"))
    {
        println!("{HELP}");
        return Ok(());
    }
    let options = Options::parse(args.into_iter())?;
    if options.nanite_check == NaniteCheck::Run {
        return nanite_probe::run(&options.out);
    }
    let entry = parse_path(&scenes_dir().join(match options.layout {
        Layout::Ridge => "geometry/ridge.scene",
        Layout::Nursery => "geometry/nursery.scene",
        Layout::Forest | Layout::Instanced | Layout::Botanical => "geometry/forest.scene",
    }))?;
    if let Some(name) = &options.view {
        if entry.checkpoint(name).is_none() {
            return Err(format!("unknown checkpoint {name}"));
        }
    }
    let mut trial = Trial::new(&entry, &options)?;
    let mut window = Window::open_named(
        options.height * 16 / 9,
        options.height,
        "genos-geometry-view",
        "Genos Geometry",
    )?;
    let frame = window.pump();
    let (device, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height)?;
    let mut life = Lifecycle::new(window, device, permit);
    life.device.set_native_scope(options.lens == Lens::Native);
    if options.mode == Mode::Reference {
        let mut settings = life.device.material_settings();
        settings.dwell_frames = 0;
        settings.mip_bias = -12.;
        life.device.set_material_settings(settings);
    }
    if options.cover {
        cover::run(&mut life, &entry, &mut trial, options.settle.unwrap_or(320))
    } else if options.play {
        play::run(&mut life, &entry, &options, trial)
    } else {
        bench::run(&mut life, &entry, &options, &mut trial)
    }
}
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("genos-geometry-view: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_freezes_the_same_plants_that_sway_in_play() -> Result<(), String> {
        let parse = |flags: &str| Options::parse(flags.split_whitespace().map(str::to_owned));
        let still = parse("--scene botanical --lod screen")?;
        assert!(still.lens == Lens::Native && !still.flora.economy && !still.flora.paired);
        assert_eq!(still.wind.to_bits(), 0_f32.to_bits());
        let play = parse(
            "--play --scene nursery --lod screen --branch-variants paired --flora-quality economy",
        )?;
        assert!(play.flora.paired && play.flora.economy && play.wind > 0.);
        let control = parse("--scene nursery --wind 0 --lens screen --play")?;
        assert!(control.lens == Lens::Screen && control.wind.to_bits() == 0);
        for invalid in [
            "--wind NaN",
            "--wind 2",
            "--lens bad",
            "--branch-variants paired",
        ] {
            assert!(parse(&format!("--scene nursery {invalid}")).is_err());
        }
        Ok(())
    }

    #[test]
    fn ridge_and_optic_keep_the_same_eye_and_target() -> Result<(), String> {
        let lens = benchmark_scope(8);
        let field = lens.magnification() * (lens.optic.true_field_deg.to_radians() * 0.5).tan();
        assert!((field / lens.base_tan - 0.8).abs() < 1.0e-5);
        assert!(lens.optic.lens_half[1] >= field * lens.pose.lens[2]);
        let entry = parse_path(&scenes_dir().join("geometry/ridge.scene"))?;
        let at = |name: &str| {
            entry
                .checkpoint(name)
                .map(|point| view(point, 8))
                .ok_or_else(|| format!("missing {name}"))
        };
        let base = at("ridge")?;
        for (name, scale) in [("ridge", 1.), ("scope", 1.), ("detail", 8.)] {
            let camera = at(name)?;
            assert_eq!(camera.position, base.position);
            let [x, y] = genos_scene::viewport_uv(&camera, 16. / 9., [0., 1.25, 0.])
                .ok_or("soldier not visible")?;
            assert!((x - 0.5).abs() < 0.0001 && (y - 0.5).abs() < 0.0001);
            assert!((camera.view_tan * scale - base.view_tan).abs() < 1e-5);
        }
        Ok(())
    }

    #[test]
    fn zoom_keeps_the_same_aperture_and_matches_the_control() -> Result<(), String> {
        let entry = parse_path(&scenes_dir().join("geometry/forest.scene"))?;
        for level in 3..=10 {
            let zoom = 1u16 << level;
            let lens = benchmark_scope(zoom);
            let native = view(
                entry
                    .checkpoint("mountain-detail")
                    .ok_or("missing control")?,
                zoom,
            );
            let field = lens.magnification() * (lens.optic.true_field_deg.to_radians() * 0.5).tan();
            assert!((field / lens.base_tan - 0.8).abs() < 1.0e-5);
            assert!((native.view_tan * lens.magnification() - lens.base_tan).abs() < 1.0e-5);
        }
        Ok(())
    }

    #[test]
    fn mountain_optic_and_control_share_the_treeline() -> Result<(), String> {
        let entry = parse_path(&scenes_dir().join("geometry/forest.scene"))?;
        for (name, scale) in [
            ("mountain", 1.),
            ("mountain-scope", 1.),
            ("mountain-detail", 8.),
        ] {
            let camera = view(
                entry
                    .checkpoint(name)
                    .ok_or_else(|| format!("missing {name}"))?,
                8,
            );
            assert_eq!(camera.position, Vec3::new(0., 235., -815.));
            let [x, y] = genos_scene::viewport_uv(&camera, 16. / 9., [0., 375., -1930.])
                .ok_or("missing treeline")?;
            assert!((x - 0.5).abs() < 0.0001 && (y - 0.5).abs() < 0.0001);
            assert!((camera.view_tan * scale - optic::BASE_TAN).abs() < 1e-5);
        }
        Ok(())
    }

    #[test]
    fn cover_warmup_can_change_but_the_capture_count_is_fixed() -> Result<(), String> {
        let args = ["--scene", "botanical", "--lod", "screen", "--cover-test"];
        let parse = |option| Options::parse(args.into_iter().chain([option, "32"]).map(str::to_owned));
        assert_eq!(parse("--settle")?.settle, Some(32));
        assert!(parse("--frames").is_err());
        Ok(())
    }

    #[test]
    fn source_replays_use_the_larger_budget_unless_overridden() -> Result<(), String> {
        for scene in ["nursery", "botanical"] {
            let options = Options::parse(["--scene", scene].map(str::to_owned).into_iter())?;
            assert!(options.mode == Mode::Geometry);
            let baseline = Options::parse(
                ["--mode", "baseline", "--scene", scene, "--settle", "0"]
                    .map(str::to_owned)
                    .into_iter(),
            )?;
            assert!(baseline.mode == Mode::Baseline);
            assert_eq!(baseline.settle, Some(0));
        }
        Ok(())
    }

    #[test]
    fn nursery_distance_views_keep_the_same_aim_point() -> Result<(), String> {
        let entry = parse_path(&scenes_dir().join("geometry/nursery.scene"))?;
        for (name, scale) in [
            ("distant", 1.),
            ("distant-scope", 1.),
            ("distant-detail", 8.),
        ] {
            let camera = view(entry.checkpoint(name).ok_or("missing nursery view")?, 8);
            assert_eq!(camera.position, Vec3::new(0., 6., 150.));
            let [x, y] = genos_scene::viewport_uv(&camera, 16. / 9., [0., 3.3, -3.])
                .ok_or("missing nursery specimens")?;
            assert!((x - 0.5).abs() < 0.0001 && (y - 0.5).abs() < 0.0001);
            assert!((camera.view_tan * scale - optic::BASE_TAN).abs() < 1e-5);
        }
        Ok(())
    }
}
