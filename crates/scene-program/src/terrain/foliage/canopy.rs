//! One outstanding view per paint snapshot. Intermediate camera positions
//! never enter a backlog. Replacing the worker disconnects the old result.
use genos_foliage::grass::{CanopyPatch, Grass, TREE_RADIUS_M};
use genos_math::Vec3;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};

#[derive(Clone, Copy)]
pub(super) struct View {
    pub eye: Vec3,
    pub focal: f32,
    pub horizon: f32,
}

impl View {
    fn covers(self, other: Self) -> bool {
        (self.eye.x - other.eye.x).hypot(self.eye.z - other.eye.z) < 16.
            && (self.eye.y - other.eye.y).abs() < 32.
            && (self.focal - other.focal).abs() < 0.05 * other.focal
            && self.horizon.to_bits() == other.horizon.to_bits()
    }
}

type ResultView = (View, Vec<CanopyPatch>);

struct Worker {
    request: SyncSender<View>,
    ready: Receiver<ResultView>,
    busy: bool,
}

impl Worker {
    fn start(grass: &Grass) -> std::io::Result<Self> {
        let (request, views) = mpsc::sync_channel::<View>(1);
        let (send, ready) = mpsc::sync_channel(1);
        let mut sample = grass.canopy_sampler();
        std::thread::Builder::new()
            .name("canopy".into())
            .spawn(move || {
                while let Ok(view) = views.recv() {
                    let mut patches = sample(view.eye, view.focal, view.horizon);
                    patches.retain(|patch| patch.tree);
                    if send.send((view, patches)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            request,
            ready,
            busy: false,
        })
    }
}

#[derive(Default)]
pub(super) struct Stream {
    displayed: Option<View>,
    worker: Option<Worker>,
}

impl Stream {
    pub fn update(&mut self, grass: &Grass, view: View, force: bool) -> Option<ResultView> {
        // After a jump the previous handover ring no longer matches the
        // interactive trees. Disconnect any in-flight result before drawing.
        if force
            || self
                .displayed
                .is_none_or(|v| (v.eye.x - view.eye.x).hypot(v.eye.z - view.eye.z) >= TREE_RADIUS_M)
        {
            return Some(self.reset(grass, view));
        }
        let covered = self.displayed.is_some_and(|v| v.covers(view));
        let mut result = None;
        if let Some(worker) = &mut self.worker {
            if worker.busy {
                match worker.ready.try_recv() {
                    Ok((done, patches)) => {
                        worker.busy = false;
                        if !covered {
                            self.displayed = Some(done);
                            result = Some((done, patches));
                        }
                    }
                    Err(TryRecvError::Empty) => return None,
                    Err(TryRecvError::Disconnected) => return Some(self.reset(grass, view)),
                }
            }
        }
        if self.displayed.is_some_and(|v| v.covers(view)) || grass.strokes().is_empty() {
            return result;
        }
        if self.worker.is_none() {
            self.worker = Worker::start(grass)
                .map_err(|err| eprintln!("canopy worker: {err}"))
                .ok();
        }
        if let Some(worker) = &mut self.worker {
            if worker.request.try_send(view).is_ok() {
                worker.busy = true;
                return result;
            }
        }
        Some(self.reset(grass, view))
    }

    fn reset(&mut self, grass: &Grass, view: View) -> ResultView {
        self.worker = None;
        self.displayed = Some(view);
        let mut patches = grass.canopy_patches(view.eye, view.focal, view.horizon);
        patches.retain(|patch| patch.tree);
        (view, patches)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_foliage::grass::Stroke;

    #[test]
    fn movement_matches_fresh_paint_and_restore_discards_pending_canopy() -> Result<(), String> {
        let mut grass = Grass::terrain(Vec3::ZERO);
        grass.set_tree_meshes(vec!["tree.glb".into()]);
        grass.apply_zone(
            Stroke {
                center: [0., 0.],
                radius: 256.,
                density: 180,
                length: [1., 1.],
                width: 0.01,
                seed: 42,
            },
            vec![("tree.glb".into(), 1)],
            false,
            vec![[6., 10.]],
            vec![[-1280., 0.], [-1024., 0.], [-1024., 256.], [-1280., 256.]],
            |_, _| None,
        )?;
        let mut stream = Stream::default();
        let mut view = View {
            eye: Vec3::ZERO,
            focal: 640.,
            horizon: 2048.,
        };
        for x in [0., -64., -128., 0.] {
            view.eye.x = x;
            let expected = grass.canopy_patches(view.eye, view.focal, view.horizon);
            assert!(!expected.is_empty());
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                if let Some((_, patches)) = stream.update(&grass, view, false) {
                    assert_eq!(patches, expected);
                    break;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
        }
        view.eye.x = -96.;
        stream.update(&grass, view, false);
        let cleared = Grass::terrain(Vec3::ZERO);
        let (_, patches) = stream
            .update(&cleared, view, true)
            .ok_or("missing restore")?;
        assert!(patches.is_empty());
        view.eye.x = 0.;
        assert!(stream
            .update(&cleared, view, false)
            .is_none_or(|(_, patches)| patches.is_empty()));
        Ok(())
    }
}
