//! Convert the editable template's native mesh scales to ground footprints.
use super::{scene_dir, Brush, Draft, LiveScene, Mode, Value};
use std::collections::BTreeMap;

impl Draft {
    fn footprint(&self, live: &LiveScene) -> Result<(f32, f32), String> {
        let link = self.link.as_ref().ok_or("Choose a plant template")?;
        let mut clearance = 0.1_f32;
        let mut spacing = 0.5_f32;
        let mut found = false;
        for plant in link.rows.iter().flat_map(|row| &row.plants) {
            if plant.id.starts_with("grass:") {
                continue;
            }
            let mesh = genos_scene_program::brush_mesh(scene_dir(live), &plant.id)?;
            let mut crown = 0_f32;
            for [x, y, z] in mesh.vertices {
                // Keep the largest variant out of the walking corridor.
                // High branches may overhang a path.
                let reach = x.hypot(z);
                crown = crown.max(reach);
                if y * plant.scale[0] <= 2.2 {
                    clearance = clearance.max(reach * plant.scale[1]);
                }
            }
            // Leave room for mature trees while allowing some leaf overlap.
            spacing = spacing.max(1.6 * crown * plant.scale[0].midpoint(plant.scale[1]));
            found = true;
        }
        if !found {
            return Err("Add a shrub or tree in Studio first".into());
        }
        Ok((clearance, spacing))
    }
}

/// Keep stable ground samples while a handle moves. The saved layer remains
/// the baseline for every frame, so a sweep never leaves extra plants behind.
#[derive(Default)]
pub(super) struct Preview {
    rejected: Option<Draft>,
    last: Option<(Draft, Value, usize)>,
    footprint: Option<(f32, f32)>,
    heights: BTreeMap<[u32; 3], Option<f32>>,
}

impl Preview {
    pub(super) fn prepare(
        &mut self,
        live: &LiveScene,
        draft: &Draft,
    ) -> Result<(&Value, usize), String> {
        if let Some((previous, _, _)) = &self.last {
            if previous.link != draft.link || previous.id != draft.id {
                *self = Self::default();
            }
        }
        if self
            .last
            .as_ref()
            .is_none_or(|(previous, _, _)| previous != draft)
        {
            let grass = live.terrain_grass().ok_or("No terrain")?;
            let mut zone = draft.json(None, false)?;
            let (clearance, spacing) = match self.footprint {
                Some(v) => v,
                None => *self.footprint.insert(draft.footprint(live)?),
            };
            let added = grass.plant_zone(&mut zone, draft.id, clearance, spacing, |x, z, r| {
                // The old solids still occupy the original footprint while dragging.
                // Keep collision tests for additions beyond the saved boundary.
                if draft.formation.is_some()
                    && (r == 0. || draft.id.is_some_and(|id| grass.contains_point(id, [x, z])))
                {
                    let y = live.survey_height(super::Vec3::new(x, 0., z))?;
                    let point = genos_scene::water::WidePos::new(x.into(), y.into(), z.into());
                    if live
                        .world()
                        .scene
                        .water
                        .sample(point, 0.)
                        .is_some_and(|w| w.surface_y >= point.y)
                    {
                        return None;
                    }
                    return Some(y);
                }
                *self
                    .heights
                    .entry([x.to_bits(), z.to_bits(), r.to_bits()])
                    .or_insert_with(|| live.plant_ground(x, z, r))
            })?;
            self.last = Some((draft.clone(), zone, added));
        }
        let (_, zone, added) = self.last.as_ref().ok_or("Missing planting draft")?;
        Ok((zone, *added))
    }
}

impl Brush {
    pub(super) fn update_plants(&mut self, live: &mut LiveScene) {
        if !self.active
            || !self.dirty
            || !self.draft.plant_layer
            || self.mode == Mode::Paint
            || (self.mode == Mode::Draw && self.draft.polygon.len() < 3)
        {
            if self.plant_preview.last.is_some() {
                if let Err(error) = live.preview_plants(None) {
                    self.note = error;
                }
            }
            self.plant_preview = Preview::default();
            return;
        }
        if self
            .plant_preview
            .last
            .as_ref()
            .is_some_and(|(draft, _, _)| draft == &self.draft)
        {
            return;
        }
        if self.plant_preview.rejected.as_ref() == Some(&self.draft) {
            return;
        }
        let result = self
            .plant_preview
            .prepare(live, &self.draft)
            .and_then(|(zone, _)| live.preview_plants(Some((self.draft.id, zone))));
        if let Err(error) = result {
            // An edge may cross another temporarily during a drag.
            self.plant_preview = Preview::default();
            self.plant_preview.rejected = Some(self.draft.clone());
            self.note = live.preview_plants(None).err().unwrap_or(error);
        } else {
            self.plant_preview.rejected = None;
            self.note.clear();
        }
    }
}
