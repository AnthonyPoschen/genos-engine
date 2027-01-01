//! Predict one frame of travel. The live view never waits for a prediction.
use super::Ground;
use genos_foliage::grass::{Grass, GrassWindow};
use genos_math::Vec3;
use genos_render::{
    foliage::{GrassDraw, GrassGroups},
    World,
};
use std::sync::{
    mpsc::{self, Receiver, SyncSender},
    Arc,
};

struct Request {
    eye: Vec3,
    focal: f32,
    window: GrassWindow,
    ground: Arc<Ground>,
    reply: mpsc::Sender<Prepared>,
}

struct Prepared {
    window: GrassWindow,
    groups: Option<GrassGroups>,
}

struct Worker {
    requests: SyncSender<Request>,
}

impl Worker {
    fn start(field: &Grass, draw: &GrassDraw, world: &World, floor: f32) -> std::io::Result<Self> {
        let (requests, input) = mpsc::sync_channel::<Request>(1);
        let mut field = field.clone();
        let prepare = draw.preparer(world);
        std::thread::Builder::new()
            .name("grass".into())
            .spawn(move || {
                let _ = field.take_window();
                while let Ok(request) = input.recv() {
                    field.install_window(request.window);
                    let start = field.clump_revision();
                    let result = field
                        .follow_parallel(request.eye, |x, z| request.ground.height([x, floor, z]));
                    if result.is_err() {
                        let _ = field.take_window();
                        continue;
                    }
                    let groups =
                        (field.clump_revision() != start).then(|| prepare(&field, request.focal));
                    let window = field.take_window();
                    let _ = request.reply.send(Prepared { window, groups });
                }
            })?;
        Ok(Self { requests })
    }
}

struct Pending {
    eye: Vec3,
    focal: f32,
    ready: Receiver<Prepared>,
}

#[derive(Default)]
pub(super) struct Prefetch {
    worker: Option<Worker>,
    ground: Option<Arc<Ground>>,
    pending: Option<Pending>,
    pub hits: usize,
    pub misses: usize,
}

impl Prefetch {
    pub fn invalidate(&mut self) {
        self.terrain_changed();
        self.worker = None;
    }

    pub fn terrain_changed(&mut self) {
        self.pending = None;
        self.ground = None;
    }

    pub fn follow(
        &mut self,
        field: &mut Grass,
        draw: &GrassDraw,
        ground: &Ground,
        floor: f32,
        [previous, eye]: [Vec3; 2],
        world: &World,
    ) -> Result<Option<GrassGroups>, String> {
        let focal = world.vegetation_focal_px;
        if self
            .ground
            .as_ref()
            .is_some_and(|g| !Arc::ptr_eq(&g.obstacles, &ground.obstacles))
        {
            self.terrain_changed();
        }
        let prepared = self.pending.take().and_then(|p| {
            let result =
                p.ready.try_recv().ok().filter(|_| {
                    p.focal.to_bits() == focal.to_bits() && field.same_window(p.eye, eye)
                });
            if result.is_some() {
                self.hits += 1;
            } else {
                self.misses += 1;
            }
            result
        });
        let groups = if let Some(prepared) = prepared {
            field.install_window(prepared.window);
            prepared.groups
        } else {
            field.follow_parallel(eye, |x, z| ground.height([x, floor, z]))?;
            None
        };
        let delta = eye - previous;
        if delta == Vec3::ZERO || delta.length_squared() > 16. * 16. || field.strokes().is_empty() {
            return Ok(groups);
        }
        let next = eye + delta;
        if field.same_window(eye, next) {
            return Ok(groups);
        }
        if self.worker.is_none() {
            self.worker = Worker::start(field, draw, world, floor)
                .map_err(|err| eprintln!("grass prefetch: {err}"))
                .ok();
        }
        if let Some(worker) = &self.worker {
            let (reply, ready) = mpsc::channel();
            let snapshot = self.ground.get_or_insert_with(|| {
                Arc::new(Ground {
                    obstacles: ground.obstacles.clone(),
                    sources: ground.sources.clone(),
                    grades: ground.grades.clone(),
                    spacing_m: ground.spacing_m,
                    tiles: ground.tiles.clone(),
                    survey: std::collections::BTreeMap::new(),
                })
            });
            let request = Request {
                ground: snapshot.clone(),
                eye: next,
                focal,
                window: field.window(),
                reply,
            };
            match worker.requests.try_send(request) {
                Ok(()) => {
                    self.pending = Some(Pending {
                        eye: next,
                        focal,
                        ready,
                    });
                }
                Err(mpsc::TrySendError::Disconnected(_)) => self.invalidate(),
                Err(mpsc::TrySendError::Full(_)) => {}
            }
        }
        Ok(groups)
    }
}

#[cfg(test)]
mod tests {
    use super::{mpsc, Ground, Pending, Prefetch};
    use crate::terrain::{foliage::Foliage, Grid, Source};
    use genos_foliage::{grass::Stroke, Wind};
    use genos_math::Vec3;
    use genos_scene_lib::TerrainSource;
    use std::{fs, time::Duration};

    fn flat() -> Result<Ground, Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("genos-grass-prefetch-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let raw = dir.join("flat.r16");
        let packed = dir.join("flat.terrain");
        fs::write(&raw, vec![0; 257 * 257 * 2])?;
        genos_terrain::pack(&raw, &packed, [0, 0], [1, 1], [0., 10.])?;
        let source = Source {
            data: genos_terrain::Terrain::open(&packed)?,
            spec: TerrainSource {
                path: "flat.terrain".into(),
                insets: vec![],
                active_y: -1.0..100.0,
                offset_y: 0.,
            }
            .into(),
            inset: None,
        };
        let grid = Grid::load(
            &source,
            [0, 0],
            &Default::default(),
            1.,
            &Default::default(),
        )?;
        fs::remove_dir_all(dir)?;
        Ok(Ground {
            obstacles: Default::default(),
            sources: vec![source].into(),
            grades: Default::default(),
            spacing_m: 1.,
            tiles: [((0, [0, 0]), grid.into())].into(),
            survey: std::collections::BTreeMap::new(),
        })
    }

    // Arrange a completed prediction before moving the camera, regardless
    // of the relative speed of the test thread and the worker.
    fn complete(stream: &mut Prefetch) -> Result<(), Box<dyn std::error::Error>> {
        let pending = stream.pending.take().ok_or("missing forecast")?;
        let result = pending.ready.recv_timeout(Duration::from_secs(10))?;
        let (send, ready) = mpsc::channel();
        send.send(result).map_err(|_| "missing receiver")?;
        stream.pending = Some(Pending { ready, ..pending });
        Ok(())
    }

    #[test]
    fn grass_prefetch_tracks_live_guides_and_rejects_teleports_and_repaint(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let ground = flat()?;
        let mut world = crate::loading_world();
        world.vegetation_focal_px = 800.;
        let mut field = Foliage {
            eye: [32., 2., 32.],
            floor: 2.,
            on_floor: true,
            grass: genos_foliage::grass::Grass::terrain(Vec3::new(32., 2., 32.)),
            ..Foliage::default()
        };
        let brush = Stroke {
            center: [32., 32.],
            radius: 8.,
            density: 160,
            length: [0.2, 0.4],
            width: 0.02,
            seed: 9,
        };
        field.paint(&ground, &mut world, brush, vec![], false)?;
        field.follow([33., 2., 32.], &ground, &mut world)?;
        complete(&mut field.prefetch)?;
        field
            .grass
            .step(0.2, 1., &Wind::new(Vec3::X * 8., 0., 1), &[]);
        let mut reference = field.grass.clone();
        reference.follow(Vec3::new(34., 2., 32.), |_, _| Some(0.))?;
        field.follow([34., 2., 32.], &ground, &mut world)?;
        assert_eq!(field.prefetch.hits, 1);
        assert!(field.grass.clumps().next().is_some());
        assert!(field.grass.clumps().eq(reference.clumps()));
        let guides = |grass: &genos_foliage::grass::Grass| {
            grass
                .batches()
                .map(genos_foliage::strand::Batch::offsets)
                .collect::<Vec<_>>()
        };
        assert!(guides(&reference).iter().any(|g| g[0].x > 0.));
        assert_eq!(guides(&field.grass), guides(&reference));

        complete(&mut field.prefetch)?;
        field.follow([215., 2., 32.], &ground, &mut world)?;
        assert_eq!(field.grass.root_count(), 0);

        field.follow([32., 2., 32.], &ground, &mut world)?;
        field.follow([33., 2., 32.], &ground, &mut world)?;
        complete(&mut field.prefetch)?;
        field.paint(
            &ground,
            &mut world,
            Stroke {
                density: 0,
                ..brush
            },
            vec![],
            false,
        )?;
        field.follow([34., 2., 32.], &ground, &mut world)?;
        assert_eq!(field.grass.root_count(), 0);
        assert!(field.grass.clumps().next().is_none());
        Ok(())
    }
}
