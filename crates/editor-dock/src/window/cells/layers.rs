use super::{group_color, indices, marked_json, spacing_m};
use super::{groups, Editor, Marks, Value};
use genos_json::{array, float, int, object, string};

impl Editor {
    pub(in crate::window) fn group_path_names<'a>(&'a self, name: &'a str) -> Vec<&'a str> {
        let mut path = vec![name];
        let mut current = name;
        while let Some(parent) = self
            .workspace
            .groups
            .get(current)
            .and_then(|g| g.parent.as_deref())
        {
            path.push(parent);
            current = parent;
        }
        path.reverse();
        path
    }

    // Keep the intersection in each layer so a multi-cell request cannot
    // apply a local instruction to every selected cell.
    pub(super) fn selection_layers(&self, selected: &Marks) -> Value {
        let ws = &self.workspace;

        if selected.is_empty() {
            return array(Vec::new());
        }
        let mut layers = Vec::new();
        for (name, group) in &ws.groups {
            if Some(group.cell_m) != ws.cell_m {
                continue;
            }
            let mut cells = Marks {
                regional: group
                    .cells
                    .regional
                    .intersection(&selected.regional)
                    .copied()
                    .collect(),
                ..Marks::default()
            };
            for (source, mask) in [(selected, &group.cells), (&group.cells, selected)] {
                for (size, cell) in source.local_cells() {
                    if mask.contains_at(cell, size, group.cell_m) {
                        cells.insert_local(size, cell);
                    }
                }
            }
            if cells.is_empty() {
                continue;
            }
            let mut layer = group.clone();
            layer.cells = cells;
            layer
                .notes
                .retain(|&(size, c), _| selected.intersects_local(c, size, group.cell_m));
            layers.push((
                self.group_path_names(name),
                groups::describe_one(name, &layer),
            ));
        }
        layers.sort_by(|a, b| a.0.cmp(&b.0));
        array(layers.into_iter().map(|(_, v)| v).collect())
    }
}

impl Editor {
    pub(super) fn ungrouped(&self, cell: [i32; 2]) -> bool {
        let ws = &self.workspace;
        !ws.groups
            .values()
            .any(|g| Some(g.cell_m) == ws.cell_m && g.cells.regional.contains(&cell))
    }

    pub(super) fn group_view(&self) -> Value {
        let ws = &self.workspace;
        let Some(name) = ws.focus_group() else {
            return Value::Null;
        };
        let mode = if matches!(ws.cell_task, super::CellTask::Move) {
            "move"
        } else if ws.browsing_group() {
            "outline"
        } else if ws.note_mode() {
            "notes"
        } else if ws.pending_parent().is_some() {
            "subgroup"
        } else {
            "edit"
        };
        let children = ws
            .groups
            .iter()
            .filter(|(_, g)| g.parent.as_ref() == Some(name))
            .map(|(n, _)| string(n))
            .collect();
        object([
            (
                "path",
                array(
                    self.group_path_names(name)
                        .into_iter()
                        .map(string)
                        .collect(),
                ),
            ),
            ("mode", string(mode)),
            (
                "outline_rgb",
                array(
                    (if ws.browsing_group() {
                        super::MARK
                    } else {
                        [0.36, 1., 0.83]
                    })
                    .map(|v| float(f64::from(v)))
                    .to_vec(),
                ),
            ),
            ("children", array(children)),
        ])
    }

    pub(super) fn view_json(&self) -> Value {
        let ws = &self.workspace;
        let Some(width) = ws.cell_m else {
            return Value::Null;
        };
        let view = &ws.world_grid;
        let cells = &view.in_view;
        let aim = view.focus.or_else(|| {
            let picture = self.picture();
            self.grid_point(picture.ray(super::Pixel::new(picture.width / 2., picture.height / 2.)))
        });
        let center = aim.map_or(Value::Null, |[x, z]| {
            let regional = genos_terrain::cell_at(x, z, spacing_m(width));
            let detail = genos_terrain::cell_at(x, z, 1.);
            let mut focus = Marks::default();
            if let super::Grid::Fine(m) = ws.grid {
                focus.insert_local(m, genos_terrain::cell_at(x, z, spacing_m(f32::from(m))));
            } else if width > super::DETAIL_M {
                focus.detail.insert(detail);
            } else {
                focus.regional.insert(regional);
            }
            object([
                (
                    "source",
                    string(if view.focus.is_some() {
                        "terrain"
                    } else {
                        "grid_plane"
                    }),
                ),
                (
                    "drop_m",
                    float(f64::from(super::drop_m(
                        x - self.picture().eye.x,
                        z - self.picture().eye.z,
                    ))),
                ),
                ("down_planet_xyz", cell_down(regional, width)),
                ("xz_m", array([x, z].map(|v| float(f64::from(v))).to_vec())),
                ("cell", pair(regional)),
                ("detail_cell", pair(detail)),
                ("focus_marks", marked_json(Some(width), &focus)),
                ("layers", self.selection_layers(&focus)),
            ])
        });
        let overlays = ws
            .visible_groups
            .iter()
            .filter_map(|(name, slot)| {
                if ws.focus_group() == Some(name) {
                    return None;
                }
                let g = ws.groups.get(name)?;
                let mut visible = Marks {
                    regional: g
                        .cells
                        .regional
                        .intersection(&cells.regional)
                        .copied()
                        .collect(),
                    detail: g
                        .cells
                        .detail
                        .intersection(&cells.detail)
                        .copied()
                        .collect(),
                    ..Marks::default()
                };
                for (&size, set) in &g.cells.fine {
                    if let Some(shown) = cells.fine.get(&size) {
                        for &c in set.intersection(shown) {
                            visible.insert_local(size, c);
                        }
                    }
                }
                Some(object([
                    ("name", string(name)),
                    (
                        "color_rgb",
                        array(group_color(*slot).map(|v| float(f64::from(v))).to_vec()),
                    ),
                    ("in_view", marked_json(Some(width), &visible)),
                ]))
            })
            .collect();
        let unassigned = cells
            .regional
            .iter()
            .filter(|c| self.ungrouped(**c))
            .copied()
            .collect();
        object([
            ("curvature_radius_m", float(f64::from(super::RADIUS_M))),
            ("center", center),
            ("in_view", marked_json(Some(width), cells)),
            ("ungrouped", indices(&unassigned)),
            ("overlays", array(overlays)),
        ])
    }
}
fn pair(cell: [i32; 2]) -> Value {
    array(cell.map(|v| int(i64::from(v))).to_vec())
}

fn cell_down(cell: [i32; 2], width: f32) -> Value {
    let [x, z] = genos_terrain::cell_origin_m(cell, spacing_m(width));
    let down = genos_scene::curvature::down(x + width * 0.5, z + width * 0.5);
    array(
        [down.x, down.y, down.z]
            .map(|v| float(f64::from(v)))
            .to_vec(),
    )
}
