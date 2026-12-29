use super::{Bounds, Index, Mat4, Obstacles, Triangle, Vec3};
use genos_load::{GltfMesh, PbrMaterial};

/// A node suffix takes priority over the first word of the glTF material name.
/// Gravel denotes a compacted surface. Loose gravel has a separate label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Surface {
    Pavement,
    Metal,
    #[default]
    Dirt,
    Gravel,
    LooseGravel,
    Mud,
    Grass,
}

impl Surface {
    /// Canonical surface name in terrain probes and per-wheel telemetry.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Metal => "metal",
            Self::Pavement => "pavement",
            Self::Dirt => "dirt",
            Self::Gravel => "gravel",
            Self::LooseGravel => "loose_gravel",
            Self::Mud => "mud",
            Self::Grass => "grass",
        }
    }

    pub(crate) fn label(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "asphalt" | "pavement" => Some(Self::Pavement),
            "metal" => Some(Self::Metal),
            "dirt" => Some(Self::Dirt),
            "gravel" => Some(Self::Gravel),
            "loose_gravel" => Some(Self::LooseGravel),
            "mud" => Some(Self::Mud),
            "grass" => Some(Self::Grass),
            _ => None,
        }
    }
}

/// The layer at the solved contact height. An unlabelled support blocks
/// overlays below it and leaves material selection to the caller.
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceContact {
    pub surface: Option<Surface>,
    /// Fraction of the available road drain capacity, in percent.
    pub drain_percent: u8,
    layer: Layer,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Layer {
    #[default]
    Terrain,
    Overlay,
    Ground,
    Deck,
}

impl SurfaceContact {
    #[must_use]
    pub fn source(self) -> &'static str {
        match self.layer {
            Layer::Terrain => "terrain",
            Layer::Overlay => "overlay",
            Layer::Ground => "ground",
            Layer::Deck => "deck",
        }
    }
}

#[derive(Default, Debug)]
pub(super) struct Patches {
    pub(super) index: Index,
    surfaces: Vec<SurfaceContact>,
}

impl Patches {
    pub(super) fn add_mesh(
        &mut self,
        name: &str,
        mesh: &GltfMesh,
        materials: &[PbrMaterial],
        transform: Mat4,
    ) -> Result<(), String> {
        let (name, layer) = match name.rsplit_once('.') {
            Some((prefix, "deck")) => (prefix, Layer::Deck),
            Some((prefix, "ground")) => (prefix, Layer::Ground),
            _ => (name, Layer::Overlay),
        };
        let tag = name
            .rsplit_once('.')
            .and_then(|(_, suffix)| Surface::label(suffix));
        for part in &mesh.primitives {
            let surface = tag.or_else(|| {
                let name = materials.get(part.material?)?.name.as_deref()?;
                // A building material such as "Mud brick" is not soft ground.
                let label = Surface::label(name.split_whitespace().next()?)?;
                if label == Surface::Metal && layer == Layer::Overlay {
                    return None;
                }
                (label != Surface::Mud || name.trim().eq_ignore_ascii_case("mud")).then_some(label)
            });
            let drain_percent = name.split('.').chain(
                part.material.and_then(|m| materials.get(m))
                    .and_then(|m| m.name.as_deref()).unwrap_or_default().split_whitespace()
            ).find_map(|token| {
                if token == "drained" { return Some(100); }
                token.strip_prefix("drain=")?.parse::<u8>().ok().filter(|v| *v <= 100)
            }).unwrap_or(0);
            if surface.is_none() && layer == Layer::Overlay {
                continue;
            }
            if let Err(error) = self.index.add_part(part, transform) {
                self.index.faces.truncate(self.surfaces.len());
                return Err(error);
            }
            self.surfaces
                .resize(self.index.faces.len(), SurfaceContact { surface, layer, drain_percent });
        }
        Ok(())
    }

    pub(super) fn build(&mut self) {
        self.index.build();
    }
}

impl Triangle {
    pub(super) fn height_at(&self, at: Vec3) -> Option<f32> {
        let [a, b, c] = self.points.map(|point| point - at);
        let wa = b.cross(c).y;
        let wb = c.cross(a).y;
        let wc = a.cross(b).y;
        let area = wa + wb + wc;
        if area == 0. || (wa.min(wb).min(wc) < 0. && wa.max(wb).max(wc) > 0.) {
            return None;
        }
        Some(at.y + a.y + ((b.y - a.y) * wb + (c.y - a.y) * wc) / area)
    }
}

impl Obstacles {
    pub fn set_grades(&self, grades: std::sync::Arc<crate::grade::Grades>) {
        *self
            .grades
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = grades;
    }

    fn grade_contact(&self, point: Vec3) -> SurfaceContact {
        let grades = self
            .grades
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let p = [point.x, point.z];
        let hit = grades
            .modifiers
            .iter()
            .filter(|m| (point.y - m.plane(p)).abs() <= 0.05 && m.distance(p) <= 0.)
            .max_by_key(|m| m.priority);
        SurfaceContact {
            surface: hit.and_then(|m| m.surface),
            layer: Layer::Terrain,
            drain_percent: 0,
        }
    }

    /// Query with the actual contact point selected by the wheel solver.
    #[must_use]
    pub fn surface_at(&self, point: Vec3) -> Option<Surface> {
        self.surface_contact(point).surface
    }

    /// Only a matching support can supply deck or floor grip. Decals and
    /// roads painted above the heightfield retain their vertical tolerance.
    #[must_use]
    pub fn surface_contact(&self, point: Vec3) -> SurfaceContact {
        const REACH: f32 = 0.5;
        let bounds = Bounds {
            lo: point - Vec3::Y * REACH,
            hi: point + Vec3::Y * REACH,
        };
        let mut closest = None;
        self.patches.index.visit(0, bounds, &mut |face| {
            let Some(y) = face.height_at(point) else {
                return;
            };
            let distance = (y - point.y).abs();
            let layer = self.patches.surfaces[face.id].layer;
            let priority = match layer {
                Layer::Deck => 0,
                Layer::Ground => 1,
                Layer::Overlay | Layer::Terrain => 2,
            };
            let tolerance = if layer == Layer::Overlay {
                REACH
            } else {
                0.001
            };
            let candidate = (priority, distance, face.id);
            if distance <= tolerance && closest.is_none_or(|best| candidate < best) {
                closest = Some(candidate);
            }
        });
        closest.map_or_else(|| self.grade_contact(point), |(_, _, id)| {
            self.patches.surfaces[id]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Obstacles, Surface, Vec3};
    use genos_load::{GltfMesh, GltfScene, MeshInstance, PbrMaterial, Primitive};
    use genos_math::Mat4;

    #[test]
    fn tyre_contacts_follow_the_mesh_across_the_road_edge() -> Result<(), String> {
        let origin = Vec3::new(-21_000., 125., 18_000.);
        let place = |name: &str, x, y| MeshInstance {
            mesh: 0,
            node_name: Some(name.into()),
            transform: Mat4::from_translation(origin + Vec3::new(x, y, 0.)).cols,
            skin: None,
        };
        let triangle = |x: f32, rise, material| Primitive {
            positions: vec![[x, 0., 0.], [x + 1., 0., 0.], [x, rise, 1.]],
            indices: vec![0, 1, 2],
            material: Some(material),
            ..Primitive::default()
        };
        let mut obstacles = Obstacles::default();
        obstacles.add_model(&GltfScene {
            meshes: vec![GltfMesh {
                primitives: vec![
                    triangle(0., 0., 0),
                    triangle(1., 0.4, 1),
                    triangle(2., 0., 2),
                    triangle(3., 0., 3),
                ],
                ..GltfMesh::default()
            }],
            materials: ["Asphalt", "Grass reeds", "Gravel track", "Mud brick"]
                .map(|name| PbrMaterial {
                    name: Some(name.into()),
                    ..PbrMaterial::default()
                })
                .into(),
            instances: vec![
                place("street", 0., 0.),
                place("shoulder.dirt", -4., 0.),
                place("bank.grass", 0., 0.4),
                place("shoulder.loose_gravel", 4., 0.),
                place("rut.mud", 8., 0.),
            ],
            ..GltfScene::default()
        })?;
        obstacles.build();
        let road = origin + Vec3::new(0.25, 0., 0.25);
        assert_eq!(obstacles.surface_at(road), Some(Surface::Pavement));
        assert_eq!(
            obstacles.surface_at(road + Vec3::Y * 0.35),
            Some(Surface::Grass)
        );
        assert_eq!(
            obstacles.surface_at(road - Vec3::X * 4.),
            Some(Surface::Dirt)
        );
        assert_eq!(obstacles.surface_at(road + Vec3::X), Some(Surface::Grass));
        let brick = road + Vec3::X * 3. - Vec3::Y * 0.2;
        assert_eq!(obstacles.surface_at(brick), None);
        for (offset, label) in [(2., "gravel"), (4., "loose_gravel"), (8., "mud")] {
            let surface = obstacles.surface_at(road + Vec3::X * offset);
            assert_eq!(surface.map(Surface::as_str), Some(label));
        }
        assert_eq!(obstacles.surface_at(road + Vec3::Z * 0.6), None);
        assert_eq!(obstacles.surface_at(road + Vec3::Y), None);
        assert_eq!(obstacles.ground_height(road), None);
        assert_eq!(obstacles.triangles(), 0);
        Ok(())
    }

    #[test]
    fn garage_panels_and_bridge_decks_only_supply_grip_to_their_own_contacts() -> Result<(), String>
    {
        let mut index = Obstacles::default();
        let mesh = GltfMesh {
            primitives: vec![Primitive {
                positions: vec![[0., 0., 0.], [2., 0., 0.], [0., 0., 2.]],
                indices: vec![0, 1, 2],
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        };
        let place = |name: &str, x, y| MeshInstance {
            mesh: 0,
            node_name: Some(name.into()),
            skin: None,
            transform: Mat4::from_translation(Vec3::new(x, y, 0.)).cols,
        };
        index.add_model(&GltfScene {
            meshes: vec![mesh],
            instances: vec![
                place("yard.gravel", 0., 0.014),
                place("panel.metal.ground", 0., 0.030),
                place("bridge.drain=70.asphalt.deck", 0., 0.40),
                place("track.gravel", 3., 0.014),
                place("unnamed.deck", 3., 0.030),
            ],
            ..GltfScene::default()
        })?;
        index.build();
        let at = |x, eye| {
            let mut p = Vec3::new(x, eye, 0.1);
            p.y = index.support_height(p, 0.);
            index.surface_contact(p)
        };
        let panel = at(0.2, -0.2);
        assert_eq!(panel.source(), "ground");
        assert_eq!(panel.surface, Some(Surface::Metal));
        let bridge = at(0.2, 0.9);
        assert_eq!(bridge.source(), "deck");
        assert_eq!(bridge.drain_percent, 70);
        assert_eq!(panel.drain_percent, 0);
        assert_eq!(bridge.surface, Some(Surface::Pavement));
        let unlabelled = at(3.2, 0.5);
        assert_eq!(unlabelled.source(), "deck");
        assert_eq!(unlabelled.surface, None);
        assert_eq!(
            index.surface_at(Vec3::new(3.2, 0., 0.1)),
            Some(Surface::Gravel)
        );
        Ok(())
    }
}
