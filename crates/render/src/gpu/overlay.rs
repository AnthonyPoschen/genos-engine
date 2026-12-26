use super::{Gpu, GpuVertex, Handle, REFLECTION_QUAD_SPV, ScreenQuad};

impl Gpu {
    // Pass the supplied matrix through unchanged for both pixel and world panels.
    pub(super) fn make_overlay_pipeline(&mut self) -> Result<Handle, String> {
        let previous = self.vert_override.replace(REFLECTION_QUAD_SPV);
        let result = self.make_pipeline(false, true, false);
        self.vert_override = previous;
        result
    }
}

pub(super) fn screen_quads_ext(quads: &[ScreenQuad]) -> Vec<GpuVertex> {
    let mut verts = Vec::with_capacity(quads.len() * 6);
    for q in quads {
        if q.w <= 0.0 || q.h <= 0.0 || q.alpha <= 0.001 {
            continue;
        }
        let x0 = q.x;
        let y0 = q.y;
        let x1 = q.x + q.w;
        let y1 = q.y + q.h;
        let alpha = q.alpha.clamp(0.0, 1.0);
        if let Some([u0, v0, u1, v1]) = q.uv {
            let shade = -(3.0 + alpha);
            let corner = |x: f32, y: f32, u: f32, v: f32| GpuVertex {
                pos: [x, y, 0.0],
                albedo: q.color,
                normal: [0.0; 3],
                shade,
                uv: [u, v],
                joints: [0; 4],
                weights: [0; 4],
            };
            verts.extend([
                corner(x0, y0, u0, v0),
                corner(x1, y0, u1, v0),
                corner(x1, y1, u1, v1),
                corner(x0, y0, u0, v0),
                corner(x1, y1, u1, v1),
                corner(x0, y1, u0, v1),
            ]);
        } else {
            let hw = q.w * 0.5;
            let hh = q.h * 0.5;
            let shade = -(1.0 + alpha);
            let normal = [hw, hh, q.radius];
            let corner = |x: f32, y: f32, lx: f32, ly: f32| GpuVertex {
                pos: [x, y, 0.0],
                albedo: q.color,
                normal,
                shade,
                uv: [lx, ly],
                joints: [0; 4],
                weights: [0; 4],
            };
            verts.extend([
                corner(x0, y0, -hw, -hh),
                corner(x1, y0, hw, -hh),
                corner(x1, y1, hw, hh),
                corner(x0, y0, -hw, -hh),
                corner(x1, y1, hw, hh),
                corner(x0, y1, -hw, hh),
            ]);
        }
    }
    verts
}
