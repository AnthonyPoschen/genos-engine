//! A static binary hierarchy per plant family. Spatial order is used only for
//! testing bounds. Packing in planting order preserves depth ties and fork IDs.
use super::{
    plants::{Placement, PlantWind},
    terrain_cull::TerrainView,
    Bounds,
};
use crate::world::{frustum_planes, in_view};
use std::sync::Arc;

/// Visibility policy for resident plant placements. All modes use the same LOD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlantCulling {
    Linear,
    Frustum,
    Mask,
    #[default]
    Hierarchy,
    Gpu,
    /// Use current-frame depth for conservative GPU occlusion.
    HiZ,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PlantCullStats {
    /// Individual placements hidden by the current frame depth.
    pub hiz_rejected: usize,
    pub hiz_active: bool,
    /// Plant triangles in the early depth pass across both views.
    pub hiz_early_triangles: u64,
    pub gpu_candidates: usize,
    pub gpu_upload_bytes: usize,
    pub gpu_record_bytes: usize,
    pub indirect_commands: usize,
    pub nodes: usize,
    pub edge_tests: usize,
    pub terrain_rejected: usize,
    pub masked: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Visibility {
    Hidden,
    Main,
    Both,
    Lens,
}

pub(crate) struct View<'a> {
    pub vp: &'a [f32; 16],
    pub lens: Option<&'a [f32; 16]>,
    pub mask: Option<crate::scope::ScopeMask>,
    pub terrain: Option<TerrainView<'a>>,
    pub wind: PlantWind,
}

impl View<'_> {
    // The native scope discards the entire main image inside this circle.
    // Project the enclosing box with the smallest possible positive W.
    fn circle(&self, m: &[f32; 16], bounds: Bounds) -> Relation {
        let Some(crate::scope::ScopeMask { aspect, radius, centre, .. }) = self.mask else {
            return Relation::Edge;
        };
        let clip = |i: usize| {
            let center = bounds.center[0] * m[i]
                + bounds.center[1] * m[i + 4]
                + bounds.center[2] * m[i + 8]
                + m[i + 12];
            let half = bounds.half[0] * m[i].abs()
                + bounds.half[1] * m[i + 4].abs()
                + bounds.half[2] * m[i + 8].abs();
            (center, half)
        };
        let (w, rw) = clip(3);
        if w <= rw || radius <= 0. {
            return Relation::Edge;
        }
        let (x, rx) = clip(0);
        let (y, ry) = clip(1);
        let [cx, cy] = centre;
        let (x, rx) = (x - cx * w, rx + cx.abs() * rw);
        let (y, ry) = (y - cy * w, ry + cy.abs() * rw);
        // Leave 1% of a half-frame on both sides for snapping and roundoff.
        if ((x.abs() + rx) * aspect).powi(2) + (y.abs() + ry).powi(2)
            < ((w - rw) * (radius - 0.01).max(0.)).powi(2)
        {
            Relation::Inside
        } else if ((x.abs() - rx).max(0.) * aspect).powi(2) + (y.abs() - ry).max(0.).powi(2)
            > ((w + rw) * (radius + 0.01)).powi(2)
        {
            Relation::Outside
        } else {
            Relation::Edge
        }
    }
}

const LEAF: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BatchKind {
    #[default]
    Plant,
    Grass,
    Infill,
    Shrub,
    Rigid,
    Rock,
}

#[derive(Clone, Debug)]
pub(crate) struct Batch {
    pub(crate) family: usize,
    pub(crate) kind: BatchKind,
    pub(crate) albedo: super::plants::Albedo,
    /// Contiguous placement IDs with permanent lighting geometry, independent of preview shadows.
    pub(crate) shadow_slots: u16,
    pub(crate) index: Arc<Index>,
    pub(crate) members: Vec<u16>,
}

#[derive(Debug)]
pub(crate) struct Index {
    pub(crate) plants: Vec<Placement>,
    order: Vec<u16>,
    nodes: Vec<Node>,
    extra: [f32; 3],
}

#[derive(Debug)]
struct Node {
    height: f32,
    bounds: Bounds,
    start: usize,
    end: usize,
    // First node after this subtree in the depth-first array.
    skip: usize,
}

impl Batch {
    pub(super) fn new(family: usize, plants: Vec<Placement>, extra: [f32; 3]) -> Self {
        let members: Vec<_> = (0..u16::try_from(plants.len()).unwrap_or_default()).collect();
        let mut index = Index {
            plants,
            order: members.clone(),
            nodes: Vec::new(),
            extra,
        };
        index.build(0, members.len());
        Self {
            family,
            kind: BatchKind::Plant,
            albedo: super::plants::Albedo::default(),
            shadow_slots: 0,
            index: Arc::new(index),
            members,
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Placement> {
        self.members
            .iter()
            .map(|&id| &self.index.plants[usize::from(id)])
    }
}

impl Index {
    /// A scope is contained by the main view. An independent sensor can
    /// also see whole batches behind the viewer, with separate occlusion.
    pub(crate) fn classify_views(&self, view: &View<'_>, remote: Option<&[f32; 16]>, stats: &mut PlantCullStats) -> Vec<Visibility> {
        use Visibility::{Both, Hidden, Lens, Main};
        let mut flags = self.classify(view, stats);
        if let Some(vp) = remote {
            let sensor = View { vp, lens: None, terrain: None, mask: None, wind: view.wind };
            for (main, feed) in flags.iter_mut().zip(self.classify(&sensor, stats)) {
                if feed != Hidden {
                    *main = if *main == Main { Both } else { Lens };
                }
            }
        }
        flags
    }

    pub(crate) fn envelope(&self, id: u16) -> Bounds {
        let p = &self.plants[usize::from(id)];
        let mut bounds = p.envelope();
        for (half, add) in bounds.half.iter_mut().zip(self.extra) {
            *half += add * p.record.real[3];
        }
        bounds
    }

    fn build(&mut self, start: usize, end: usize) {
        let mut height = 0_f32;
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        for &id in &self.order[start..end] {
            let b = self.envelope(id);
            height = height.max(self.plants[usize::from(id)].record.real[3]);
            for i in 0..3 {
                min[i] = min[i].min(b.center[i] - b.half[i]);
                max[i] = max[i].max(b.center[i] + b.half[i]);
            }
        }
        let center = std::array::from_fn(|i| f32::midpoint(min[i], max[i]));
        let half = std::array::from_fn(|i| (center[i] - min[i]).max(max[i] - center[i]) + 0.002);
        let here = self.nodes.len();
        self.nodes.push(Node {
            height,
            bounds: Bounds { center, half },
            start,
            end,
            skip: 0,
        });
        if end - start > LEAF {
            let axis = if half[0] >= half[2] { 0 } else { 2 };
            let mid = usize::midpoint(start, end);
            let coordinate = |id: &u16| self.plants[usize::from(*id)].bounds.center[axis];
            self.order[start..end].select_nth_unstable_by(mid - start, |a, b| {
                coordinate(a).total_cmp(&coordinate(b))
            });
            self.build(start, mid);
            self.build(mid, end);
        }
        self.nodes[here].skip = self.nodes.len();
    }

    /// Visit each placement once. Only descend if some member might need
    /// a finer level than the last one.
    pub(super) fn visit_lod(
        &self,
        distant: impl Fn(Bounds, f32) -> bool,
        mut visit: impl FnMut(usize, bool),
    ) {
        let mut at = 0;
        while let Some(node) = self.nodes.get(at) {
            let far = distant(node.bounds, node.height);
            if !far && node.end - node.start > LEAF {
                at += 1;
                continue;
            }
            for &id in &self.order[node.start..node.end] {
                visit(usize::from(id), far);
            }
            at = node.skip;
        }
    }

    pub(crate) fn classify(&self, view: &View<'_>, stats: &mut PlantCullStats) -> Vec<Visibility> {
        use Visibility::{Both, Hidden, Lens, Main};
        let main = frustum_planes(view.vp);
        let glass = view.lens.map(frustum_planes);
        let mut flags = vec![Hidden; self.plants.len()];
        let mut at = 0;
        while let Some(node) = self.nodes.get(at) {
            stats.nodes += 1;
            let wide = relation(&main, node.bounds);
            if wide == Relation::Outside {
                at = node.skip;
                continue;
            }
            let ids = &self.order[node.start..node.end];
            let narrow = glass
                .as_ref()
                .map_or(Relation::Outside, |planes| relation(planes, node.bounds));
            let disk = if view.mask.is_none() {
                Relation::Outside
            } else {
                view.circle(view.vp, node.bounds)
            };
            let glass_disk = if narrow == Relation::Outside {
                Relation::Outside
            } else {
                view.lens
                    .map_or(Relation::Edge, |m| view.circle(m, node.bounds))
            };
            let covered = disk == Relation::Inside;
            if covered && glass_disk == Relation::Outside {
                stats.masked += ids.len();
                at = node.skip;
                continue;
            }
            if view.terrain.as_ref().is_some_and(|t| t.hidden(node.bounds)) {
                stats.terrain_rejected += ids.len();
                at = node.skip;
                continue;
            }
            if wide == Relation::Inside
                && (glass_disk == Relation::Outside
                    || (narrow == Relation::Inside
                        && (view.mask.is_none() || glass_disk == Relation::Inside)))
                && view.terrain.is_none()
                && disk != Relation::Edge
            {
                let value = if covered {
                    stats.masked += ids.len();
                    Lens
                } else if glass_disk != Relation::Outside {
                    Both
                } else {
                    Main
                };
                for &id in ids {
                    flags[usize::from(id)] = value;
                }
            } else if ids.len() <= LEAF {
                stats.edge_tests += ids.len();
                for &id in ids {
                    let i = usize::from(id);
                    let b = self.plants[i].wind_bounds(view.wind);
                    if view.terrain.as_ref().is_some_and(|t| t.hidden(b)) {
                        stats.terrain_rejected += 1;
                        continue;
                    }
                    if wide == Relation::Inside || in_view(view.vp, b) {
                        let hit = glass_disk != Relation::Outside
                            && view.lens.is_some_and(|l| {
                                (narrow == Relation::Inside || in_view(l, b))
                                    && (view.mask.is_none()
                                        || glass_disk == Relation::Inside
                                        || view.circle(l, self.envelope(id)) != Relation::Outside)
                            });
                        flags[i] = if covered
                            || (disk == Relation::Edge
                                && view.circle(view.vp, self.envelope(id)) == Relation::Inside)
                        {
                            stats.masked += 1;
                            if hit {
                                Lens
                            } else {
                                Hidden
                            }
                        } else if hit {
                            Both
                        } else {
                            Main
                        };
                    }
                }
            } else {
                at += 1;
                continue;
            }
            at = node.skip;
        }
        flags
    }
}

#[derive(PartialEq, Eq)]
enum Relation {
    Outside,
    Edge,
    Inside,
}

#[allow(clippy::many_single_char_names)]
fn relation(planes: &[[f32; 4]; 6], b: Bounds) -> Relation {
    let mut side = Relation::Inside;
    for p in planes {
        let extent = b.half[0] * p[0].abs() + b.half[1] * p[1].abs() + b.half[2] * p[2].abs();
        let x = b.center[0] * p[0];
        let y = b.center[1] * p[1];
        let z = b.center[2] * p[2];
        let d = x + y + z + p[3];
        let tolerance = 8. * f32::EPSILON * (x.abs() + y.abs() + z.abs() + p[3].abs() + extent);
        if d + extent < -tolerance {
            return Relation::Outside;
        }
        if d - extent <= tolerance {
            side = Relation::Edge;
        }
    }
    side
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foliage::{Plant, World};
    use genos_scene::{view_proj, Camera, Floor, Scene, Vec3};

    fn field(roots: impl IntoIterator<Item = Vec3>) -> Result<World, String> {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 5.,
            half_z: 5.,
            color: [0.; 3],
        }));
        let plants = roots
            .into_iter()
            .map(|root| Plant {
                root,
                height: 0.2,
                yaw: 0.,
            })
            .collect::<Vec<_>>();
        world.add_plants(
            vec![[-0.1, 0., 0.], [0.1, 0., 0.], [0., 1., 0.]],
            vec![[0., 0., 1.]; 3],
            vec![[1.; 3]; 3],
            &plants,
        )?;
        Ok(world)
    }

    #[test]
    fn subtree_decisions_match_individual_tests_through_a_turn() -> Result<(), String> {
        let mut world = field((0..4096_u16).map(|id| {
            Vec3::new(
                f32::from(id % 64) - 32.,
                f32::from(id % 3),
                f32::from(id / 64) - 32.,
            )
        }))?;
        for strength in [0., 0.2, 1.] {
            world.set_plant_wind(1., strength);
            let index = &world.plants.values().next().ok_or("missing field")?.index;
            for yaw in [0., 0.1, 0.8, 1.9, 3.1, 5.2] {
                let mut camera = Camera::opening();
                camera.set_pose(Vec3::new(0., 2., 0.), yaw, -0.12);
                let vp = view_proj(&camera, 16. / 9.);
                let lens = crate::scope::magnify(vp, 8.);
                let view = View {
                    vp: &vp,
                    lens: Some(&lens),
                    mask: None,
                    terrain: None,
                    wind: world.plant_wind,
                };
                let mut stats = PlantCullStats::default();
                let flags = index.classify(&view, &mut stats);
                assert!(stats.edge_tests < flags.len() / 2);
                for (flag, plant) in flags.iter().zip(&index.plants) {
                    let bounds = plant.wind_bounds(view.wind);
                    assert_eq!(*flag != Visibility::Hidden, in_view(&vp, bounds));
                    assert_eq!(
                        *flag == Visibility::Both,
                        in_view(&vp, bounds) && in_view(&lens, bounds)
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn retain_rim_crossings_in_each_projection_and_skip_the_gap() -> Result<(), String> {
        use Visibility::{Hidden, Lens, Main};
        let world = field([0., 0.1, 0.2, 0.8, 0.95].map(|x| Vec3::new(x, -0.1, 0.5)))?;
        let index = &world.plants.values().next().ok_or("missing field")?.index;
        let vp = crate::world::identity_pose();
        let lens = crate::scope::magnify(vp, 8.);
        let view = View {
            vp: &vp,
            lens: Some(&lens),
            mask: Some(crate::scope::ScopeMask {
                aspect: 1., radius: 0.8, centre: [0.; 2], shift_px: [0.; 2], offset: [0.; 2], zoom: 8.,
            }),
            terrain: None,
            wind: world.plant_wind,
        };
        let mut stats = PlantCullStats::default();
        assert_eq!(
            index.classify(&view, &mut stats),
            [Lens, Lens, Hidden, Main, Main]
        );
        assert_eq!(stats.masked, 3);
        Ok(())
    }
}
