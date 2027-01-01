//! Default water path for borrowed game worlds. Submit before scene packing,
//! then try the exact result at upload. Never wait or use another tick's mesh.

use crate::pack::GpuVertex;
use crate::water_frame::WaterMesh;
use crate::water_mesh::{MeshInput, WaterDraw};
use crate::World;
use genos_scene::water::{WaterRequest, WaterThread, WaterUpdate};
use genos_scene::Camera;
use std::sync::Arc;

/// Cumulative work for the ordinary draw calls on a renderer.
#[derive(Clone, Copy, Debug, Default)]
pub struct WaterWorkerStats {
    /// A wet world started a worker. It parks between requests.
    pub started: bool,
    /// Draws that used a worker result, including exact reuse.
    pub prepared_draws: u64,
    /// Draws that needed an immediate exact result before the worker finished.
    pub inline_draws: u64,
    /// Sets of hull queries completed on the worker.
    pub sampled_batches: u64,
    /// Sets of hull queries used in an in-place physics step.
    pub used_batches: u64,
}

type Input = Option<Arc<MeshInput>>;
struct Picture {
    input: Input,
    mesh: WaterMesh,
}

#[derive(Default)]
pub(crate) struct WaterWorker {
    worker: Option<WaterThread<Input, Box<Picture>>>,
    current: Option<WaterUpdate<Box<Picture>>>,
    prepared: u64,
    inline: u64,
}

impl WaterWorker {
    pub fn stats(&self) -> WaterWorkerStats {
        let (sampled_batches, used_batches) = self
            .worker
            .as_ref()
            .map_or((0, 0), WaterThread::buoyancy_batches);
        WaterWorkerStats {
            started: self.worker.is_some(),
            prepared_draws: self.prepared,
            inline_draws: self.inline,
            sampled_batches,
            used_batches,
        }
    }

    pub fn begin(
        &mut self,
        world: &World,
        camera: &Camera,
        relative_z: f32,
        aspect: f32,
        matrix: &[f32; 16],
    ) -> Result<Option<WaterRequest<Input>>, String> {
        let water = &world.scene.water;
        if water.is_empty() && self.worker.is_none() {
            return Ok(None);
        }
        // The game owns its clock. A paused worker still processes changes to
        // its input and the buoyancy requests from the physics step.
        let request = WaterRequest {
            input: MeshInput::capture(world, camera, relative_z, aspect).map(|mut input| {
                input.clip_to_view(matrix);
                Arc::new(input)
            }),
            paused: true,
            generation: 0,
            stop_at: None,
        };
        let worker = match &self.worker {
            Some(worker) => worker,
            None => self
                .worker
                .insert(WaterThread::start(request.clone(), |input, _| {
                    let mut vertices = Vec::new();
                    let draw = input
                        .as_ref()
                        .map_or_else(WaterDraw::default, |i| i.append(&mut vertices));
                    Ok(Box::new(Picture {
                        input: input.clone(),
                        mesh: WaterMesh { vertices, draw },
                    }))
                })?),
        };
        worker.serve(water);
        worker.submit(&request)?;
        Ok(Some(request))
    }

    pub fn finish(
        &mut self,
        request: &WaterRequest<Input>,
        dynamic: &mut Vec<GpuVertex>,
    ) -> Result<(WaterDraw, &[GpuVertex]), String> {
        if let Some(worker) = &self.worker {
            worker.refresh(request, &mut self.current)?;
        }
        let Some(input) = &request.input else {
            return Ok((WaterDraw::default(), &[]));
        };
        if let Some(update) = &self.current {
            if update.frame.input == request.input {
                self.prepared += 1;
                if !crate::gate::guard(crate::gate::WATER_WORKER) {
                    return Ok((WaterDraw::default(), &[]));
                }
                return update.frame.mesh.shifted(dynamic.len());
            }
        }
        self.inline += 1;
        Ok((input.append(dynamic), &[]))
    }
}
