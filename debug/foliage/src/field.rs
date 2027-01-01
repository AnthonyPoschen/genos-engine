use super::Options;
use genos_debug::{
    foliage::{count, read_vec, stats, update_wind},
    CheckpointPose, Host,
};
use genos_foliage::{
    grass::{Grass, Stroke},
    tree::Tree,
    Contact, Wind,
};
use genos_json::{encode, float, int, object, parse, Value};
use genos_math::{f32_from_f64, Vec3};
use genos_physics::Body;
use genos_render::{
    foliage::{GrassDraw, TreeDraw},
    World,
};
use genos_scene::{Camera, Scene, Sky};
use genos_scene_lib::{parse_path, repo_root, scenes_dir, Entry, Kind};
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

pub(super) fn read_paint(path: &Path) -> Result<Grass, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Grass::from_json(&parse(&text)?, |_, _| Some(0.0))
}

#[derive(Clone)]
pub(super) struct Field {
    pub grass: Grass,
    pub tree: Tree,
    pub wind: Wind,
    pub tick: u32,
    pub sweep: bool,
}

impl Field {
    pub fn new(scene: &str) -> Result<Self, String> {
        let grass = match scene {
            "meadow" => read_paint(&scenes_dir().join("foliage-grass.json"))?,
            "bare" => Grass::default(),
            _ => return Err(format!("unknown field {scene}")),
        };
        Ok(Self {
            grass,
            tree: Tree::new(Vec3::ZERO, 4.8, 37),
            wind: Wind::new(Vec3::X * 4.0, 0.6, 47),
            tick: 0,
            sweep: false,
        })
    }

    fn seconds(&self) -> f32 {
        f32_from_f64(f64::from(self.tick) / 60.0)
    }

    pub fn tick(&mut self) {
        let time = self.seconds();
        let contact = if self.sweep && time < 3.0 {
            let mut body = Body::sphere(Vec3::new(-4.5 + time * 3.0, 0.43, 1.6), 40.0, 0.43);
            body.velocity = Vec3::X * 3.0;
            Contact::from_body(&body)
        } else {
            None
        };
        self.tree
            .step(1.0 / 60.0, time, &self.wind, contact.as_slice());
        self.grass.step_with_trees(
            1.0 / 60.0,
            time,
            &self.wind,
            contact.as_slice(),
            [&self.tree],
        );
        self.tick += 1;
    }
}

pub(super) struct Trial {
    pub field: Field,
    pub world: World,
    pub entry: Entry,
    initial: Field,
    snapshot: Option<Field>,
    tree: Option<TreeDraw>,
    grass: Option<GrassDraw>,
    step_us: f64,
}

impl Trial {
    pub fn new(options: &Options) -> Result<Self, String> {
        let entry = parse_path(&scenes_dir().join("foliage.scene"))?;
        let Kind::Rhai { path } = &entry.kind else {
            return Err("expected a field scene".into());
        };
        let mut scene = genos_scene::load_path(&repo_root().join(path))?;
        scene.debug.set_key("out", &options.output.out)?;
        scene.sky = Some(Sky {
            color: [0.44, 0.68, 0.87],
        });
        scene.floor.color = [0.108, 0.115, 0.045];
        scene.lighting.ambient.color = [0.76, 0.81, 0.94];
        scene.lighting.ambient.intensity = 1.45;
        let field = options.initial()?;
        Ok(Self {
            initial: field.clone(),
            field,
            world: World::from_scene(scene),
            entry,
            tree: None,
            grass: None,
            snapshot: None,
            step_us: 0.0,
        })
    }

    pub fn bind(&mut self) {
        self.tree = Some(TreeDraw::new(&mut self.world, &self.field.tree));
        self.grass = Some(GrassDraw::new(&mut self.world, &self.field.grass));
    }

    pub fn sync(&mut self) {
        if let (Some(tree), Some(grass)) = (&mut self.tree, &mut self.grass) {
            tree.sync(&mut self.world, &self.field.tree);
            grass.sync(&mut self.world, &self.field.grass);
        }
    }

    pub fn tick(&mut self) {
        let start = Instant::now();
        self.field.tick();
        self.step_us = start.elapsed().as_secs_f64() * 1.0e6;
    }

    pub fn remember(&mut self) {
        self.snapshot = Some(self.field.clone());
    }

    pub fn restore(&mut self) -> bool {
        let Some(field) = self.snapshot.clone() else {
            return false;
        };
        self.field = field;
        self.replant();
        true
    }

    pub fn reset(&mut self) {
        self.field = self.initial.clone();
        self.replant();
    }

    fn replant(&mut self) {
        if let Some(draw) = &mut self.grass {
            draw.replant(&mut self.world, &self.field.grass);
        }
    }

    pub fn paint(&mut self, stroke: Stroke) -> Result<(), String> {
        self.field.grass.apply(stroke, |_, _| Some(0.0))?;
        self.replant();
        Ok(())
    }

    pub fn output(&self) -> Result<PathBuf, String> {
        let path = Path::new(&self.world.scene.debug.out).join("foliage");
        std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn save_paint(&self) -> Result<(), String> {
        let path = self.output()?.join("grass.json");
        std::fs::write(&path, encode(&self.field.grass.to_json())).map_err(|e| e.to_string())?;
        eprintln!("Saved {}", path.display());
        Ok(())
    }

    pub fn stats(&self, dump: bool) -> Value {
        let field = &self.field;
        let mut state = stats(
            &field.grass,
            Some(&field.tree),
            &field.wind,
            field.seconds(),
            dump,
        );
        if let Value::Object(entries) = &mut state {
            entries.push(("exclusions".into(), count(field.grass.exclusion_count())));
            entries.push(("tick".into(), int(field.tick.into())));
            entries.push(("step_us".into(), float(self.step_us)));
        }
        state
    }

    fn command(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "foliage_stats" => {}
            "foliage_wind" => update_wind(&mut self.field.wind, args)?,
            "foliage_paint" => self.paint(Stroke::from_json(args)?)?,
            "foliage_hit" => {
                let index = self
                    .field
                    .tree
                    .hit(read_vec(args, "point")?, read_vec(args, "impulse")?)
                    .ok_or("missed attached tree")?;
                return Ok(object([
                    ("joint", count(index)),
                    ("state", self.stats(false)),
                ]));
            }
            "foliage_snapshot" => self.remember(),
            "foliage_restore" => {
                if !self.restore() {
                    return Err("no foliage snapshot".into());
                }
            }
            _ => return Err(format!("unknown command {name}")),
        }
        Ok(self.stats(args.get("dump").and_then(Value::as_bool).unwrap_or(false)))
    }
}

impl Host for Trial {
    fn scene(&mut self) -> &mut Scene {
        &mut self.world.scene
    }
    fn list_scenes(&self) -> Vec<String> {
        vec!["meadow".into(), "bare".into()]
    }
    fn load_scene(&mut self, name: &str) -> Result<(), String> {
        self.initial = Field::new(name)?;
        self.reset();
        Ok(())
    }
    fn list_checkpoints(&self) -> Vec<String> {
        self.entry
            .checkpoints
            .iter()
            .map(|c| c.name.clone())
            .collect()
    }
    fn jump_checkpoint(&mut self, name: &str) -> Result<CheckpointPose, String> {
        let c = self
            .entry
            .checkpoint(name)
            .ok_or("unknown foliage checkpoint")?;
        Ok(CheckpointPose {
            position: c.eye,
            yaw: c.yaw,
            pitch: c.pitch,
        })
    }
    fn scene_command(
        &mut self,
        name: &str,
        args: &Value,
        _camera: &mut Camera,
        _aspect: f32,
    ) -> Option<Result<Value, String>> {
        name.starts_with("foliage_")
            .then(|| self.command(name, args))
    }
}
