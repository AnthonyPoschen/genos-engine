//! Pack the next unseen rigid mesh off the render thread. Keep only one
//! request or result alive. A visible miss always takes the direct path.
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
        vertices: triangle.repeat(10),
        normals: vec![[0., 0., 1.]; 30],
        texcoords: vec![[0.5, 0.25]; 30],
        colors: triangle.repeat(10),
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
