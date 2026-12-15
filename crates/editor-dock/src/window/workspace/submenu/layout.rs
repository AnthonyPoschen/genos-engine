//! Child menus borrow the parent's current bounds. Only the preferred side
//! persists, so moving a panel never edits or accumulates pixel offsets.
use super::super::controls::Act;
use super::super::draw::{rect, Frame, LINE, MINT};
use super::super::paint::{GAP, TOP};
use super::{MenuMode, MenuSide, Rect, Trigger};
use MenuSide::{Above, Auto, Below, Left, Right};

#[derive(Clone, Copy)]
pub(in crate::window::workspace) struct Layout {
    pub parent: Rect,
    pub row: Rect,
    pub area: Rect,
    pub mode: MenuMode,
    pub side: MenuSide,
}

fn sides(first: MenuSide) -> [MenuSide; 4] {
    match first {
        Left => [Left, Right, Below, Above],
        Above => [Above, Below, Right, Left],
        Below => [Below, Above, Right, Left],
        Right | Auto => [Right, Left, Below, Above],
    }
}

impl Trigger {
    pub(super) fn layout(
        &self,
        row: Rect,
        [width, height]: [f32; 2],
        preferred: MenuSide,
        [menu_w, menu_h]: [f32; 2],
    ) -> Layout {
        let parent = self.parent;
        let top = if height >= 300. { TOP } else { GAP };
        let w = menu_w.min(width - 2. * GAP).max(1.);
        let h = menu_h.min(height - top - GAP).max(1.);
        let limit_x = (width - GAP - w).max(0.);
        let limit_y = (height - GAP - h).max(0.);
        let clamp_x = |x: f32| x.max(GAP).min(limit_x);
        let clamp_y = |y: f32| y.max(top).min(limit_y);
        let place = |area, side| Layout {
            parent,
            row,
            area,
            side,
            mode: self.options.mode,
        };
        if self.options.mode == MenuMode::Page {
            // The inspector keeps its header, corner and size. A custom
            // single-row control can be smaller than the minimum usable child.
            let body_w = parent.w.max(268_f32.min(w));
            let body_h = (parent.h - self.header).max(158_f32.min(h));
            let left = parent.x.min(width - GAP - body_w).max(0.);
            let y = (parent.y + self.header).min(height - GAP - body_h).max(0.);
            return place(rect(left, y, body_w, body_h), Auto);
        }
        if self.options.mode == MenuMode::Fixed {
            let [x, y] = self.options.offset;
            return place(
                rect(clamp_x(parent.x + x), clamp_y(parent.y + y), w, h),
                Auto,
            );
        }

        let floating = self.options.mode == MenuMode::Floating;
        let gap = if floating { 10. } else { 0. };
        let first = if self.options.side == Auto {
            preferred
        } else {
            self.options.side
        };
        for side in sides(first) {
            let x = match side {
                Left => parent.x - w - gap,
                Right => parent.x + parent.w + gap,
                Auto | Above | Below => clamp_x(if floating {
                    row.x + row.w - w
                } else {
                    parent.x
                }),
            };
            let y = match side {
                Above => parent.y - h - gap,
                Below => parent.y + parent.h + gap,
                Auto | Left | Right => clamp_y(if floating {
                    row.y - 10.
                } else {
                    row.y + (row.h - h) * 0.5
                }),
            };
            if x >= GAP && y >= top && x <= limit_x && y <= limit_y {
                return place(rect(x, y, w, h), side);
            }
        }
        // With no free edge, cover only the body of an inspector. Keeping its
        // title bar accessible also gives the user a way to move the pair.
        if !floating && self.key.owner.is_some() && parent.h >= 200. {
            return place(
                rect(parent.x, parent.y + 46., parent.w, (parent.h - 46.).min(h)),
                Auto,
            );
        }
        place(
            rect(
                clamp_x(row.x + row.w - w),
                clamp_y(row.y + row.h + 8.),
                w,
                h,
            ),
            Auto,
        )
    }
}

impl Layout {
    // Once either header is grabbed, the two visible shapes move as one.
    // A clamp on one edge stops both panels instead of flipping the child.
    pub(super) fn translated(self, mut next: Self) -> Self {
        next.area = Rect {
            x: self.area.x + next.parent.x - self.parent.x,
            y: self.area.y + next.parent.y - self.parent.y,
            ..self.area
        };
        next.side = self.side;
        next
    }

    pub(super) fn constrain(self, [width, height]: [f32; 2], [x, y]: [f32; 2]) -> [f32; 2] {
        let dx = self.area.x - self.parent.x;
        let dy = self.area.y - self.parent.y;
        let left = GAP - dx.min(0.);
        let top = GAP.max(TOP.min(self.area.y) - dy);
        let right = width - GAP - self.parent.w.max(dx + self.area.w);
        let bottom = height - GAP - self.parent.h.max(dy + self.area.h);
        [x.max(left).min(right), y.max(top).min(bottom)]
    }

    pub(super) fn panel(self, ui: &mut Frame, shell: std::ops::Range<usize>) {
        if self.mode == MenuMode::Floating {
            ui.panel(self.area);
            return;
        }
        super::outline::joined(ui, self.parent, self.area, shell);
        ui.hits.push((self.area, Act::Block));
        let parent = self.parent;
        let r = self.area;
        // Mark the shared edge opposite the control that opened this child.
        let side = if self.mode == MenuMode::Fixed {
            if r.x + r.w <= parent.x {
                Left
            } else if r.x >= parent.x + parent.w {
                Right
            } else if r.y + r.h <= parent.y {
                Above
            } else if r.y >= parent.y + parent.h {
                Below
            } else {
                Auto
            }
        } else {
            self.side
        };
        match side {
            Left | Right => {
                let x = if side == Left { parent.x } else { r.x };
                let y = parent.y.max(r.y);
                let end = (parent.y + parent.h).min(r.y + r.h);
                if end - y >= 30. {
                    ui.box_at(rect(x - 1., y + 10., 2., end - y - 20.), LINE);
                    let center = (self.row.y + self.row.h * 0.5).clamp(y + 14., end - 14.);
                    ui.round(rect(x - 2., center - 12., 4., 24.), 2., MINT);
                }
            }
            Above | Below => {
                let y = if side == Above { parent.y } else { r.y };
                let x = parent.x.max(r.x);
                let end = (parent.x + parent.w).min(r.x + r.w);
                if end - x >= 30. {
                    ui.box_at(rect(x + 10., y - 1., end - x - 20., 2.), LINE);
                    ui.round(rect(x.midpoint(end) - 12., y - 2., 24., 4.), 2., MINT);
                }
            }
            Auto => {
                ui.round(rect(r.x + 14., r.y, r.w - 28., 2.), 1., LINE);
                ui.round(rect(r.x + r.w * 0.5 - 12., r.y, 24., 2.), 1., MINT);
            }
        }
    }
}
