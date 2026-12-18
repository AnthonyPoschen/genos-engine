use super::{Bounds, Index, Mat4, Obstacles, Triangle, Vec3};
use genos_load::{GltfMesh, PbrMaterial};

/// A node suffix takes priority over the first word of the glTF material name.
/// Gravel denotes a compacted surface. Loose gravel has a separate label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Surface {
    Pavement,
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
            Self::Pavement => "pavement",
            Self::Dirt => "dirt",
            Self::Gravel => "gravel",
            Self::LooseGravel => "loose_gravel",
            Self::Mud => "mud",
            Self::Grass => "grass",
        }
    }

    fn label(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "asphalt" | "pavement" => Some(Self::Pavement),
            "dirt" => Some(Self::Dirt),
            "gravel" => Some(Self::Gravel),
            "loose_gravel" => Some(Self::LooseGravel),
            "mud" => Some(Self::Mud),
            "grass" => Some(Self::Grass),
            _ => None,
        }
    }
}

#[derive(Default, Debug)]
pub(super) struct Patches {
    index: Index,
    surfaces: Vec<Surface>,
}

impl Patches {
    pub(super) fn add_mesh(
        &mut self,
        name: &str,
        mesh: &GltfMesh,
        materials: &[PbrMaterial],
        transform: Mat4,
    ) -> Result<(), String> {
        let tag = name
            .rsplit_once('.')
            .and_then(|(_, suffix)| Surface::label(suffix));
        for part in &mesh.primitives {
            let Some(surface) = tag.or_else(|| {
                let name = materials.get(part.material?)?.name.as_deref()?;
                // A building material such as "Mud brick" is not soft ground.
                let label = Surface::label(name.split_whitespace().next()?)?;
                (label != Surface::Mud || name.trim().eq_ignore_ascii_case("mud")).then_some(label)
            }) else {
                continue;
            };
            if let Err(error) = self.index.add_part(part, transform) {
                self.index.faces.truncate(self.surfaces.len());
                return Err(error);
            }
            self.surfaces.resize(self.index.faces.len(), surface);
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
    /// Nearest labelled face at this X/Z within 0.5 m of contact height.
    /// Unlabelled terrain leaves the choice of base material to the caller.
    #[must_use]
    pub fn surface_at(&self, point: Vec3) -> Option<Surface> {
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
            let candidate = ((y - point.y).abs(), face.id);
            if candidate.0 <= REACH && closest.is_none_or(|best| candidate < best) {
                closest = Some(candidate);
            }
        });
        closest.map(|(_, id)| self.patches.surfaces[id])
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
}
