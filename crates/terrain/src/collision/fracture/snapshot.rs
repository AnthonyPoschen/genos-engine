use super::{BTreeSet, Obstacles, PoisonError, Vec3};

impl Obstacles {
    /// First triangle of each disabled breakable draw, in scene order.
    /// Face IDs require the same models, placement order and fracture cuts.
    #[must_use]
    pub fn broken_faces(&self) -> Vec<usize> {
        let state = self.read_damage();
        if state.disabled.is_empty() {
            return Vec::new();
        }
        self.pieces()
            .filter_map(|(face, _)| state.disabled(face).then_some(face))
            .collect()
    }

    /// Replay one loss without transmitting stress to neighbors. The caller
    /// supplies the original support threshold and replays panes separately.
    /// Returns false for a duplicate, invalid face or zero threshold.
    pub fn apply_broken_face(&self, triangle: usize, collapse_after: usize) -> bool {
        self.replay_fracture(triangle, collapse_after, false)
    }

    /// Restore the debris disposition as part of the same loss as the hole.
    pub fn replay_fracture(&self, triangle: usize, collapse_after: usize, dust: bool) -> bool {
        if collapse_after == 0 {
            return false;
        }
        let i = self
            .pieces
            .partition_point(|(range, _)| range.end <= triangle);
        let Some((range, piece)) = self.pieces.get(i) else {
            return false;
        };
        if range.start != triangle {
            return false;
        }
        let mut state = self.damage.write().unwrap_or_else(PoisonError::into_inner);
        if state.disabled(triangle) {
            return false;
        }
        let cells = &self.fracture.cells;
        let key = (piece.structure.clone(), piece.piece.clone());
        let mut released = BTreeSet::new();
        let failed = if let Some(group) = self.fracture.groups.get(&key) {
            let Some(&id) = group
                .iter()
                .find(|&&id| cells[id].triangles.start == triangle)
            else {
                return false;
            };
            released.insert(id);
            let total = group.iter().map(|&n| cells[n].weight()).sum::<f32>();
            let lost = group
                .iter()
                .filter(|&&n| n == id || state.detached.contains(&n))
                .map(|&n| cells[n].weight())
                .sum::<f32>();
            lost >= 0.33 * total
        } else {
            true
        };
        let entry = state.structures.entry(piece.structure.clone()).or_default();
        if !released.is_empty() {
            entry.split.insert(piece.piece.clone());
        }
        if failed && entry.broken.insert(piece.piece.clone()) && piece.role == "support" {
            entry.supports += 1;
            entry.collapsed = entry.supports >= collapse_after;
        }
        let collapsed = entry.collapsed;
        state.disabled.resize(self.triangles(), false);
        state.disabled[range.clone()].fill(true);
        if collapsed {
            self.collapse(&piece.structure, &mut state, &mut released);
        }
        if !released.is_empty() {
            let mut rubble = self.rubble.write().unwrap_or_else(PoisonError::into_inner);
            for id in released {
                let cell = &cells[id];
                state.disabled[cell.triangles.clone()].fill(true);
                state.detached.insert(id);
                if dust && cell.triangles.start == triangle {
                    state.pulverized.insert(id);
                    continue;
                }
                let joinery = self
                    .piece(cell.triangles.start)
                    .is_some_and(|part| matches!(part.role.as_str(), "timber" | "door"));
                cell.release(
                    id,
                    &mut rubble,
                    Vec3::ZERO,
                    if joinery { 550. } else { 280. },
                );
            }
            self.refit_walls(&mut rubble, &state);
        }
        state.revision += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_load::{GltfMesh, GltfScene, MeshInstance, Primitive};
    use genos_math::Mat4;

    fn scene() -> Result<Obstacles, String> {
        let mut walls = Obstacles::default();
        let names = [
            "damage.house.side~0.wall.shard",
            "damage.house.side~1.wall.shard",
            "damage.house.door.door.solid",
            "damage.house.post~0.support.shard",
            "damage.house.other.support.solid",
            "damage.house.side+pane-1.glass.solid",
            "damage.grid.pole.timber.solid",
        ];
        let mut model = GltfScene::default();
        let cell = genos_fracture::box_cell(Vec3::ZERO, Vec3::new(1., 1., 0.25));
        let mut part = Primitive {
            positions: cell.vertices.iter().map(|p| [p.x, p.y, p.z]).collect(),
            ..Primitive::default()
        };
        for face in cell.faces {
            for edge in face[1..].windows(2) {
                part.indices
                    .extend([face[0], edge[0], edge[1]].map(u32::from));
            }
        }
        model.meshes.push(GltfMesh {
            name: None,
            primitives: vec![part],
        });
        for (x, name) in (0_u16..).zip(names) {
            model.instances.push(MeshInstance {
                mesh: 0,
                node_name: Some(name.to_owned()),
                transform: Mat4::from_translation(Vec3::X * f32::from(x)).cols,
                skin: None,
            });
        }
        walls.add_model(&model)?;
        walls.build();
        Ok(walls)
    }

    #[test]
    fn replay_opens_only_the_selected_cell_and_legacy_door() -> Result<(), String> {
        let server = scene()?;
        let point = Vec3::new(0.5, 0.5, 0.);
        let strike = super::super::Strike {
            point,
            normal: -Vec3::Z,
            hull: super::super::Hull::new(Mat4::IDENTITY, point, Vec3::new(0.01, 0.01, 0.5)),
            closing: 12.,
            load: None,
            energy_kj: 16.,
            resistance_kj: 20.,
            collapse_after: 2,
        };
        let hit = server.fracture(0, strike).ok_or("expected fracture")?;
        assert_eq!(hit.released, 1);
        assert!(server.destroy_piece(24, 2));
        let client = scene()?;
        let snapshot = server.broken_faces();
        assert_eq!(snapshot, vec![0, 24, 60]);
        for &face in &snapshot[..2] {
            assert!(client.apply_broken_face(face, 2));
        }
        assert_eq!(client.broken_faces(), vec![0, 24]);
        assert!(client.fragment_pose(0).is_some());
        assert!(client.fragment_pose(1).is_none());
        assert!(client.split_panel("house", "side"));
        assert!(client.is_destroyed("house", "door"));
        assert!(client.apply_broken_face(60, 2));
        let revision = client.damage_revision();
        for face in snapshot {
            assert!(!client.apply_broken_face(face, 2));
        }
        assert!(!client.apply_broken_face(13, 2));
        assert!(!client.apply_broken_face(usize::MAX, 2));
        assert_eq!(client.damage_revision(), revision);
        for x in 0_u16..7 {
            let center = Vec3::new(f32::from(x) + 0.5, 0.5, 0.);
            let trace = |site: &Obstacles| site.ray_faces(center - Vec3::Z, center + Vec3::Z);
            assert_eq!(trace(&client), trace(&server));
        }
        Ok(())
    }

    #[test]
    fn support_threshold_releases_remaining_cells_once_and_reset_restores_them(
    ) -> Result<(), String> {
        let client = scene()?;
        assert!(client.apply_broken_face(36, 2));
        assert!(!client.apply_broken_face(36, 2));
        assert_eq!(client.lost_supports("house"), 1);
        assert!(!client.is_collapsed("house"));
        assert!(client.apply_broken_face(48, 2));
        assert!(client.is_collapsed("house"));
        assert_eq!(client.broken_faces(), vec![0, 12, 24, 36, 48, 60]);
        assert!(client.fragment_pose(1).is_some());
        assert!(!client.is_destroyed("grid", "pole"));
        client.reset_damage();
        assert!(client.broken_faces().is_empty());
        assert!(client.fragment_pose(1).is_none());
        Ok(())
    }
}
