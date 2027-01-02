//! Directional maps are shared by a species, like its pooled crown and triangle slices.
use super::{DrawKind, NaniteWorldCompiler, PoolKey, PoolSpan};
use crate::foliage::nanite_foliage::impostor::{bake, word_count, VIEW_WORDS};
use crate::nanite_raster::VoxelBrick;
use crate::nanite_vis::GpuInstanceTransform;

const FLAG: u32 = 512;

pub(super) struct Job {
    key: u64,
    work: std::thread::JoinHandle<Vec<u32>>,
}

fn center(brick: &VoxelBrick) -> [f32; 3] {
    brick.min.map(|v| v + brick.extent * 0.5)
}

// Nearest octant sector in [0,90] in steps of 22.5 degrees.
fn quadrant(x: f32, z: f32) -> u16 {
    let (lo, hi) = (x.min(z), x.max(z));
    let sector = u16::from(lo > 0.198_912_37 * hi) + u16::from(lo > 0.668_178_6 * hi);
    if x > z {
        4 - sector
    } else {
        sector
    }
}

fn view([x, y, z]: [f32; 3]) -> u16 {
    let sector = quadrant(x.abs(), z.abs());
    let yaw = if z < 0. { 8 - sector } else { sector };
    let yaw = if x < 0. { (16 - yaw) & 15 } else { yaw };
    // Project onto the selected azimuth before rounding the elevation.
    let cos = [
        1.,
        0.923_879_5,
        std::f32::consts::FRAC_1_SQRT_2,
        0.382_683_43,
        0.,
    ];
    let horizontal = cos[usize::from(sector)] * z.abs() + cos[usize::from(4 - sector)] * x.abs();
    let elevation = quadrant(y.abs(), horizontal);
    if elevation == 4 {
        return 112 + u16::from(y > 0.);
    }
    let row = if y < 0. { 3 - elevation } else { 3 + elevation };
    row * 16 + yaw
}

pub(super) fn select(
    delta: [f32; 3],
    yaw: [f32; 2],
    height: f32,
    brick: &VoxelBrick,
    span: f32,
) -> u16 {
    let [dx, dy, dz] = delta;
    let [cos, sin] = yaw;
    let [x, y, z] = center(brick);
    let direction = [
        -dx * cos - dz * sin - x * height,
        -dy - y * height,
        dx * sin - dz * cos - z * height,
    ];
    let width = if span <= 2. {
        4
    } else if span <= 4. {
        8
    } else {
        16
    };
    view(direction) | (width << 8)
}

pub(super) fn bind(t: &mut GpuInstanceTransform, selection: u16, atlas: Option<PoolSpan>) {
    let Some(a) = atlas else { return };
    let offset = match selection >> 8 {
        4 => 640,
        8 => 512,
        16 => 0,
        _ => return,
    };
    t.col1[3] = f32::from_bits(t.col1[3].to_bits() | (FLAG << 16));
    t.meta[2] = a.offset + u32::from(selection & 255) * u32::from(VIEW_WORDS) + offset;
    t.meta[3] = u32::from(selection);
}

impl NaniteWorldCompiler {
    pub(super) fn request_views(
        &mut self,
        key: u64,
        source: &DrawKind,
        first: usize,
        count: usize,
    ) {
        if self.view_jobs.len() >= 2 || self.view_jobs.iter().any(|j| j.key == key) {
            return;
        }
        let Some(meta) = self.foliage_meta_cache.get(&key) else {
            return;
        };
        if meta.views.is_some()
            || meta.voxel_cluster_idx.is_none()
            || self.pool_live_bytes() + u64::from(word_count()) * 4 > self.runtime_budget_bytes
        {
            return;
        }
        let DrawKind::Mesh {
            vertices,
            normals,
            colors,
            ..
        } = source
        else {
            return;
        };
        let (vertices, normals, colors) = (vertices.clone(), normals.clone(), colors.clone());
        let brick = meta.voxel_brick;
        if let Ok(work) = std::thread::Builder::new()
            .name("shrub-views".into())
            .spawn(move || {
                let end = first + count;
                bake(
                    &vertices[first..end],
                    &normals[first.min(normals.len())..end.min(normals.len())],
                    &colors[first.min(colors.len())..end.min(colors.len())],
                    center(&brick),
                    brick.extent,
                )
            })
        {
            self.view_jobs.push(Job { key, work });
        }
    }
    pub(super) fn accept_views(&mut self) {
        let Some(slot) = self.view_jobs.iter().position(|j| j.work.is_finished()) else {
            return;
        };
        let Job { key, work } = self.view_jobs.swap_remove(slot);
        let Ok(data) = work.join() else { return };
        let bytes = u64::from(word_count()) * 4;
        if u32::try_from(data.len()) != Ok(word_count())
            || self.pool_live_bytes() + bytes > self.runtime_budget_bytes
        {
            return;
        }
        let Some(meta) = self.foliage_meta_cache.get_mut(&key) else {
            return;
        };
        let Some(entry) = self.pool_map.get_mut(&PoolKey::FoliageVoxel(key)) else {
            return;
        };
        if meta.views.is_some() {
            return;
        }
        let span = self.index_alloc.allocate(word_count());
        self.pending_writes.push_indices(span.offset, &data);
        entry.bytes += bytes;
        meta.views = Some(span);
    }
    pub(super) fn drop_plant(&mut self, key: u64) {
        if let Some(span) = self.foliage_meta_cache.remove(&key).and_then(|m| m.views) {
            self.index_alloc.free_deferred(span, self.frame_seq);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn view_ids_follow_the_baked_axes_and_poles() {
        for i in 0_u16..112 {
            let (sy, cy) = (f32::from(i % 16) * std::f32::consts::FRAC_PI_8).sin_cos();
            let (se, ce) = ((f32::from(i / 16) - 3.) * std::f32::consts::FRAC_PI_8).sin_cos();
            assert_eq!(view([sy * ce, se, cy * ce]), i);
        }
        assert_eq!(view([0., -1., 0.]), 112);
        assert_eq!(view([0., 1., 0.]), 113);
    }
}
