//! Tree roots use a single world grid across all render and simulation ranges.
use super::{meadow::random as unit, mix, Clump, Grass, Stroke};
use genos_math::{f32_from_f64, floor_i32, Vec3};
use std::f32::consts::TAU;

const PITCH: f32 = 7.;
const JITTER: f32 = 2.25;
pub(super) const FULL: u32 = 225;

impl Grass {
    /// Set the scene's interactive tree mesh IDs before applying any strokes.
    pub fn set_tree_meshes(&mut self, ids: Vec<String>) {
        self.tree_meshes = ids.into_iter().collect();
        self.rebuild_canopy();
    }

    /// Whether this scene gives the selected mesh a tree rig.
    #[must_use]
    pub fn is_tree_mesh(&self, id: &str) -> bool {
        self.tree_meshes.contains(id)
    }

    /// Tree-only paint masks prior ground cover without spawning grass guides.
    pub(super) fn ground_cover(&self, id: usize) -> Stroke {
        let mut stroke = self.strokes[id];
        if !self.has_terrain(id)
            && !self.tree_meshes.is_empty()
            && self
                .mixes
                .get(&id)
                .is_some_and(|p| p.meshes().all(|mesh| self.tree_meshes.contains(mesh)))
        {
            stroke.density = 0;
        }
        stroke
    }

    /// Return the tree placements within a disc in map metres. Project each
    /// root onto the resident terrain before creating its physics rig.
    #[must_use]
    pub fn painted_trees(&self, center: [f32; 2], radius: f32) -> Vec<Clump> {
        let mut trees = Vec::new();
        if self.tree_meshes.is_empty()
            || !radius.is_finite()
            || radius < 0.
            || !center.iter().all(|v| v.is_finite())
        {
            return trees;
        }
        let lo = center.map(|x| x - radius);
        let hi = center.map(|x| x + radius);
        for id in self.paint.candidates(lo, hi) {
            let Some(palette) = self.mixes.get(&id) else {
                continue;
            };
            let stroke = self.strokes[id];
            if stroke.density == 0 || !palette.meshes().any(|id| self.tree_meshes.contains(id)) {
                continue;
            }
            let cells = |axis: usize| {
                let cell = |x: f32| floor_i32(f64::from(x / PITCH));
                let first = cell(lo[axis].max(stroke.center[axis] - stroke.radius));
                let last = cell(hi[axis].min(stroke.center[axis] + stroke.radius));
                first..=last
            };
            for z in cells(1) {
                for x in cells(0) {
                    let hash = mix(mix(x.cast_unsigned()) ^ z.cast_unsigned() ^ 0x5199_25bf);
                    let point = [x, z].map(|i| f32_from_f64(f64::from(i)) * PITCH + PITCH / 2.);
                    let [x, z] = [
                        point[0] + JITTER * (2. * unit(hash) - 1.),
                        point[1] + JITTER * (2. * unit(hash ^ 0x7925_b937) - 1.),
                    ];
                    let seed = mix(hash ^ stroke.seed);
                    if (center[0] - x).powi(2) + (center[1] - z).powi(2) > radius * radius
                        || seed % FULL >= stroke.density
                        || !self.contains_point(id, [x, z])
                    {
                        continue;
                    }
                    let layers = self.terrain_layers(id);
                    let palette = if layers.is_empty() {
                        palette
                    } else {
                        let Some(local) = super::terrain::planted(
                            layers,
                            [x, z],
                            seed,
                            super::terrain::Stream::Trees,
                        ) else {
                            continue;
                        };
                        local
                    };
                    let Some((mesh, scale)) = palette.pick(mix(seed ^ 0xc4ab_3111)) else {
                        continue;
                    };
                    if !self.tree_meshes.contains(mesh.as_ref())
                        || self
                            .paint
                            .candidates([x, z], [x, z])
                            .any(|other| other > id && self.contains_point(other, [x, z]))
                    {
                        continue;
                    }
                    let [low, high] = stroke.length;
                    let height = (low + (high - low) * unit(seed ^ 0x84d1_8563)) * scale;
                    if self
                        .exclusions
                        .as_ref()
                        .is_some_and(|e| e.blocks([x, z], height * 0.5, true))
                    {
                        continue;
                    }
                    trees.push(Clump {
                        root: Vec3::new(x, 0., z),
                        height,
                        yaw: TAU * unit(seed ^ 0x2317_bf13),
                        mesh: Some(mesh),
                        variant: 0,
                    });
                }
            }
        }
        trees
    }
}
