//! Pack the next unseen rigid mesh off the render thread. Keep only one
//! request or result alive. Visible batches borrow their inputs separately.
use crate::pack::rigid_vertices;
use crate::pool::PackedVertices;
use crate::world::{DrawKind, MeshOcclusion};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};

pub(super) struct Job {
    pub key: u64,
    pub index: usize,
    pub kind: DrawKind,
    pub shade: f32,
    pub occlusion: Option<MeshOcclusion>,
}

pub(super) struct Ready {
    pub key: u64,
    pub index: usize,
    pub packed: PackedVertices,
}

#[derive(Default)]
pub(super) struct Worker {
    queues: Option<(SyncSender<Job>, Receiver<Ready>)>,
    busy: bool,
}

impl Worker {
    pub fn send(&mut self, job: Job) {
        if self.queues.is_none() {
            let (tx, requests) = sync_channel::<Job>(1);
            let (results, rx) = sync_channel(1);
            if std::thread::Builder::new()
                .name("scenery".into())
                .spawn(move || {
                    while let Ok(job) = requests.recv() {
                        let corners = rigid_vertices(&job.kind, job.shade, job.occlusion.as_ref());
                        let packed = PackedVertices::new(corners);
                        if results
                            .send(Ready {
                                key: job.key,
                                index: job.index,
                                packed,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .is_err()
            {
                return;
            }
            self.queues = Some((tx, rx));
        }
        if let Some((tx, _)) = &self.queues {
            self.busy = tx.try_send(job).is_ok();
        }
    }

    pub fn poll(&mut self) -> Result<Option<Ready>, ()> {
        if !self.busy {
            return Ok(None);
        }
        let Some((_, rx)) = &self.queues else {
            return Ok(None);
        };
        match rx.try_recv() {
            Ok(mesh) => {
                self.busy = false;
                Ok(Some(mesh))
            }
            Err(TryRecvError::Empty) => Err(()),
            Err(TryRecvError::Disconnected) => {
                *self = Self::default();
                Ok(None)
            }
        }
    }
}

#[test]
fn prepared_mesh_keeps_corner_colors_normals_and_occlusion_mapping() {
    let mut worker = Worker::default();
    let triangle = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
    let kind = DrawKind::Mesh {
        vertices: triangle.repeat(10).into(),
        normals: vec![[0., 0., 1.]; 30].into(),
        texcoords: vec![[0.5, 0.25]; 30].into(),
        colors: triangle.repeat(10).into(),
        color: [1.; 3],
        emission: [0.; 3],
        pose: crate::world::identity_pose(),
        surface: Some(1),
    };
    worker.send(Job {
        key: 19,
        index: 4,
        kind,
        shade: 1.2,
        occlusion: Some(MeshOcclusion {
            rect: [7, 8, 9, 10],
            texcoords: vec![[0.75, 0.5]; 30],
            strength: 3,
            vertex_key: 5,
        }),
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mesh = loop {
        match worker.poll() {
            Ok(Some(mesh)) => break mesh,
            Ok(None) => panic!("the mesh was lost"),
            Err(()) => {
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
        }
    };
    assert_eq!((mesh.index, mesh.key, mesh.packed.len()), (4, 19, 30));
    for (corner, point) in mesh.packed.corners().zip(triangle.repeat(10)) {
        assert_eq!(corner.pos, point);
        assert_eq!(corner.normal, [0., 0., 1.]);
        assert_eq!(corner.albedo, point);
        assert_eq!(corner.shade, 1.2);
        assert_eq!(corner.uv, [0.5, 0.25]);
        assert_eq!(corner.joints, [7, 8, 9, 10]);
        assert_eq!(corner.weights, [0, 0x3f40, 0, 0x3f00]);
    }
}

// Draw order and page allocation stay serial. Borrow visible input arrays for
// the duration of one draw and prepare a bounded batch on the first miss.
struct Input<'a> {
    key: u64,
    kind: &'a DrawKind,
    shade: f32,
    occlusion: Option<&'a MeshOcclusion>,
    bytes: usize,
}

#[derive(Default)]
pub(in crate::gpu) struct Visible<'a> {
    jobs: std::collections::VecDeque<Input<'a>>,
    prepared: std::collections::HashMap<u64, PackedVertices>,
    threads: usize,
}

impl super::Renderer {
    pub(in crate::gpu) fn prepare_visible<'a>(
        &mut self,
        world: &'a crate::World,
        draws: &[crate::pack::PackedDraw],
        nanite_rigid: bool,
    ) -> Visible<'a> {
        use crate::pack::{PackedDraw, ShapeSource};
        let mut batch = Visible {
            threads: self.warmup.threads().saturating_sub(1).clamp(1, 6),
            ..Visible::default()
        };
        if batch.threads < 2 {
            return batch;
        }
        let mut seen = std::collections::HashSet::new();
        for draw in draws {
            let PackedDraw::Shape {
                key,
                cutoff,
                material_flags,
                source:
                    ShapeSource::MeshRef {
                        object_index,
                        shade,
                    },
                ..
            } = draw
            else {
                continue;
            };
            if nanite_rigid
                && crate::nanite_world::packed_shape_is_nanite_eligible(*material_flags, *cutoff)
            {
                continue;
            }
            let Some(object) = world.objects.get(*object_index) else {
                continue;
            };
            let DrawKind::Mesh {
                vertices, surface, ..
            } = &object.kind
            else {
                continue;
            };
            if vertices.len() < 96
                || self.shapes.contains(*key)
                || !self.memory.contains_shape(*key)
                || surface.is_some_and(|slot| world.plants.contains_key(&slot))
                || !seen.insert(*key)
            {
                continue;
            }
            batch.jobs.push_back(Input {
                key: *key,
                kind: &object.kind,
                shade: *shade,
                occlusion: world.mesh_occlusion(&object.kind),
                bytes: vertices.len() * std::mem::size_of::<super::GpuVertex>(),
            });
        }
        batch
    }
}

impl Visible<'_> {
    pub(super) fn take(&mut self, key: u64) -> Option<PackedVertices> {
        if self.jobs.front().is_some_and(|job| job.key == key) {
            let mut size = 0;
            let count = self
                .jobs
                .iter()
                .take_while(|job| {
                    size += job.bytes;
                    size <= 96 << 20
                })
                .count();
            if size < 512 << 10 {
                self.jobs.clear();
                return None;
            }
            if count < 2 {
                self.jobs.pop_front();
                return None;
            }
            let mut jobs: Vec<_> = self.jobs.drain(..count).collect();
            jobs.sort_unstable_by_key(|job| std::cmp::Reverse(job.bytes));
            let next = std::sync::atomic::AtomicUsize::new(0);
            let build = || {
                let mut out = Vec::new();
                while let Some(job) =
                    jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let corners = rigid_vertices(job.kind, job.shade, job.occlusion);
                    out.push((job.key, PackedVertices::new(corners)));
                }
                out
            };
            std::thread::scope(|scope| {
                let handles: Vec<_> = (1..self.threads.min(count))
                    .filter_map(|_| std::thread::Builder::new().spawn_scoped(scope, build).ok())
                    .collect();
                self.prepared.extend(build());
                for handle in handles {
                    self.prepared
                        .extend(handle.join().unwrap_or_default());
                }
            });
        }
        self.prepared.remove(&key)
    }
}

#[test]
fn concurrent_visible_misses_preserve_their_own_corner_streams() {
    let triangle = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
    let kind = DrawKind::Mesh {
        vertices: triangle.repeat(1600).into(),
        normals: Default::default(),
        texcoords: Default::default(),
        colors: Default::default(),
        color: [1.; 3],
        emission: [0.; 3],
        pose: crate::world::identity_pose(),
        surface: None,
    };
    let mut batch = Visible {
        threads: 2,
        ..Visible::default()
    };
    for (key, shade) in [(42, 0.5), (19, 0.9)] {
        batch.jobs.push_back(Input {
            key,
            kind: &kind,
            shade,
            occlusion: None,
            bytes: 4800 * 64,
        });
    }
    for (key, shade) in [(42, 0.5), (19, 0.9)] {
        let vertices = batch.take(key).expect("prepared mesh");
        assert_eq!(vertices.len(), 4800);
        for (corner, point) in vertices.corners().zip(triangle.into_iter().cycle()) {
            assert_eq!(corner.pos, point);
            assert_eq!(corner.shade, shade);
        }
    }
}
