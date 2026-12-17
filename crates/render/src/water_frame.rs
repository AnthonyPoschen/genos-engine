//! CPU work for an immutable live water snapshot. There are no Vulkan objects here.

use crate::pack::GpuVertex;
use crate::water_mesh::{self, WaterDraw};
use crate::World;
use genos_scene::Camera;

/// A camera and scene bound to the water vertices, wake inputs, optics and wave
/// time that produced the picture. Reuse it until a newer simulation tick arrives.
pub struct WaterFrame {
    world: World,
    camera: Camera,
    extent: [u32; 2],
    mesh: WaterMesh,
}

impl WaterFrame {
    /// Prepare on the simulation thread after updating the visible hulls and
    /// setting the scene water clock to the current physics tick.
    #[must_use]
    pub fn prepare(world: World, camera: Camera, extent: [u32; 2]) -> Self {
        let aspect = genos_math::f32_from_f64(f64::from(extent[0]) / f64::from(extent[1].max(1)));
        let (_, relative_z) = world.projection(&camera, aspect);
        let mut vertices = Vec::new();
        let draw = water_mesh::append(&mut vertices, &world, &camera, relative_z, aspect);
        Self {
            world,
            camera,
            extent,
            mesh: WaterMesh { vertices, draw },
        }
    }

    #[must_use]
    pub fn world(&self) -> &World {
        &self.world
    }

    #[must_use]
    pub fn camera(&self) -> &Camera {
        &self.camera
    }

    #[must_use]
    pub fn extent(&self) -> [u32; 2] {
        self.extent
    }

    #[must_use]
    pub fn vertex_count(&self) -> usize {
        self.mesh.vertices.len()
    }

    // The number of dynamic objects and UI rectangles can change on each
    // presentation. Rebase only the first vertex, never the worker's snapshot.
    pub(crate) fn shifted(&self, offset: usize) -> Result<(WaterDraw, &[GpuVertex]), String> {
        if !crate::gate::guard(crate::gate::PREPARED_WATER) {
            return Ok((WaterDraw::default(), &[]));
        }
        self.mesh.shifted(offset)
    }
}

pub(crate) struct WaterMesh {
    pub vertices: Vec<GpuVertex>,
    pub draw: WaterDraw,
}

impl WaterMesh {
    pub fn shifted(&self, offset: usize) -> Result<(WaterDraw, &[GpuVertex]), String> {
        let mut draw = self.draw.clone();
        draw.first = u32::try_from(offset)
            .ok()
            .and_then(|base| base.checked_add(draw.first))
            .ok_or("water vertex offset overflow")?;
        Ok((draw, &self.vertices))
    }
}
