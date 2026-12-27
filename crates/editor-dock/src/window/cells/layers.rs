use super::{covered, groups, Editor, Marks, Value};
use super::{group_color, indices, marked_json, spacing_m};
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
                detail: selected
                    .detail
                    .iter()
                    .filter(|c| group.contains_detail(**c))
                    .copied()
                    .collect(),
            };
            cells.detail.extend(
                group
                    .cells
                    .detail
                    .iter()
                    .filter(|c| covered(**c, &selected.regional, group.cell_m)),
            );
            if cells.is_empty() {
                continue;
            }
            let mut layer = group.clone();
            layer.cells = cells;
            layer.notes.retain(|c, _| {
                selected.detail.contains(c) || covered(*c, &selected.regional, group.cell_m)
            });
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

    pub(super) fn view_json(&self) -> Value {
        let ws = &self.workspace;
        let Some(width) = ws.cell_m else {
            return Value::Null;
        };
        let view = &ws.world_grid;
        let cells = &view.in_view;
        // Distant outlines use the zero-height plane outside the resident
        // collision tiles. Use that same reference, explicitly labeled.
        let aim = view.focus.or_else(|| {
            let picture = self.picture();
            if picture.forward.y >= -0.001 {
                return None;
            }
            let d = -picture.eye.y / picture.forward.y;
            if !(0.0..=super::HIT_M).contains(&d) {
                return None;
            }
            let p = picture.eye + picture.forward * d;
            let cell = genos_terrain::cell_at(p.x, p.z, spacing_m(width));
            view.bounds
                .iter()
                .any(|(origin, count)| {
                    (0..2).all(|i| cell[i] >= origin[i] && cell[i].abs_diff(origin[i]) < count[i])
                })
                .then_some([p.x, p.z])
        });
        let center = aim.map_or(Value::Null, |[x, z]| {
            let regional = genos_terrain::cell_at(x, z, spacing_m(width));
            let detail = genos_terrain::cell_at(x, z, 1.);
            let mut focus = Marks::default();
            if width > super::DETAIL_M {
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
                ("xz_m", array([x, z].map(|v| float(f64::from(v))).to_vec())),
                ("cell", pair(regional)),
                ("detail_cell", pair(detail)),
                ("layers", self.selection_layers(&focus)),
            ])
        });
        let overlays = ws
            .visible_groups
            .iter()
            .filter_map(|(name, slot)| {
                let g = ws.groups.get(name)?;
                let visible = Marks {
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
                };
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
