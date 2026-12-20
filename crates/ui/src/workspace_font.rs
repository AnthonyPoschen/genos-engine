//! Desktop labels shared by editor windows. The fallback uses the built-in face.
use crate::{OutlineFont, Paint, Rect};
use std::collections::BTreeMap;

#[must_use]
pub fn desktop_face() -> OutlineFont {
    desktop_face_at(48.0)
}

#[must_use]
pub fn desktop_face_at(px: f32) -> OutlineFont {
    let paths = [
        "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    ];
    let Some(font) = paths
        .iter()
        .find_map(|file| genos_load::load_font(&genos_load::FileSource::new(file)).ok())
    else {
        return OutlineFont::default();
    };
    let units = font.units_per_em();
    let mut face = crate::OutlineFont::default();
    for ch in ' '..='~' {
        let Ok(mut glyph) = font.glyph(ch) else {
            continue;
        };
        for point in glyph.contours.iter_mut().flatten() {
            point.y += i32::from(units) / 5;
        }
        let mask = crate::raster_outline(&glyph.contours, units, px);
        face.masks.insert(ch, mask);
        face.advances.insert(
            ch,
            f32::from(glyph.advance) * px / f32::from(units.max(1)),
        );
    }
    face
}

fn px(n: usize) -> f32 {
    f32::from(u16::try_from(n).unwrap_or(u16::MAX))
}
fn mix(bg: [f32; 3], fg: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| bg[i] + (fg[i] - bg[i]) * t)
}

struct Glyph {
    advance: f32,
    runs: Vec<(Rect, f32)>,
}

#[derive(Default)]
pub struct WorkspaceFont(BTreeMap<char, Glyph>);

impl WorkspaceFont {
    /// Install the desktop's 3x antialiased outline masks for the floating panels.
    #[must_use]
    pub fn new(face: &OutlineFont) -> Self {
        let mut font = Self::default();
        for (&ch, mask) in &face.masks {
            let side = usize::try_from(mask.w).unwrap_or(0);
            if side == 0 || mask.w != mask.h || mask.pixels.len() != side * side {
                continue;
            }
            let mut runs = Vec::new();
            for (y, rows) in mask.pixels.chunks_exact(side * 3).enumerate() {
                let mut start = 0;
                let mut last = 0;
                for x in 0..=side / 3 {
                    let mut value = 0u16;
                    if x < side / 3 {
                        for row in rows.chunks_exact(side) {
                            for byte in &row[3 * x..3 * x + 3] {
                                value += u16::from(*byte);
                            }
                        }
                    }
                    if value != last {
                        if last > 0 {
                            runs.push((
                                Rect {
                                    x: px(start),
                                    y: px(y),
                                    w: px(x - start),
                                    h: 1.0,
                                },
                                f32::from(last) / 2295.0,
                            ));
                        }
                        start = x;
                        last = value;
                    }
                }
            }
            let advance = face.advances.get(&ch).copied().unwrap_or(24.0) / 3.0;
            font.0.insert(ch, Glyph { advance, runs });
        }
        font
    }

    fn advance(&self, ch: char) -> f32 {
        self.0.get(&ch).map_or(9.0, |g| g.advance)
    }

    #[must_use]
    pub fn width(&self, label: &str) -> f32 {
        label.chars().map(|c| self.advance(c)).sum::<f32>().ceil()
    }

    #[must_use]
    pub fn lines<'a>(&self, mut text: &'a str, width: f32) -> Vec<&'a str> {
        let mut lines = Vec::new();
        loop {
            let mut left = width;
            let mut split = 0;
            let mut end = text.len();
            for (i, ch) in text.char_indices() {
                left -= self.advance(ch);
                if left < 0.0 && i > 0 {
                    end = if split == 0 { i } else { split };
                    break;
                }
                if ch == ' ' || ch == '/' {
                    split = i + 1;
                }
            }
            lines.push(&text[..end]);
            if end == text.len() {
                return lines;
            }
            text = &text[end..];
        }
    }

    #[must_use]
    pub fn tail<'a>(&self, text: &'a str, width: f32) -> &'a str {
        let mut left = width;
        for (i, ch) in text.char_indices().rev() {
            left -= self.advance(ch);
            if left < 0.0 {
                return &text[i + ch.len_utf8()..];
            }
        }
        text
    }
    pub fn paint(
        &self,
        r: Rect,
        label: &str,
        fg: [f32; 3],
        bg: [f32; 3],
        mut push: impl FnMut(Paint),
    ) {
        let y = r.y + (r.h / 2.0).round() - 8.0;
        let end = r.x + r.w;
        let cut = self.width(label) > r.w;
        let dots = if cut { ".." } else { "" };
        let available = end - self.width(dots);
        let mut width = 0.0;
        let prefix = label.chars().take_while(|ch| {
            width += self.advance(*ch);
            r.x + width <= available + 0.05
        });
        let mut at = r.x;
        for ch in prefix.chain(dots.chars()) {
            let step = self.advance(ch);
            if at + step > end + 0.05 {
                break;
            }
            if let Some(glyph) = self.0.get(&ch) {
                for &(pixel, coverage) in &glyph.runs {
                    let p = Rect {
                        x: at.round() + pixel.x,
                        y: y + pixel.y,
                        ..pixel
                    };
                    push(Paint {
                        x: p.x,
                        y: p.y,
                        w: p.w,
                        h: p.h,
                        color: mix(bg, fg, coverage),
                        alpha: 1.0,
                    });
                }
            } else {
                let (blots, _) = crate::small_text(&ch.to_string(), 0.0, 0.0, fg);
                for p in blots {
                    push(Paint {
                        x: at.round() + p.x * 1.5,
                        y: y + 3.0 + p.y * 1.5,
                        w: p.w * 1.5,
                        h: p.h * 1.5,
                        ..p
                    });
                }
            }
            at += step;
        }
    }
}
