//! A small built-in 5 by 7 bitmap font for annotating grading overlays:
//! letters (drawn as capitals), digits and a few marks. Generic: any
//! overlay that has an RGB buffer can write a name or a number on it.

/// The seven rows of a glyph, `#` for a lit pixel; unknown characters are blank.
#[must_use]
pub fn glyph(c: char) -> [&'static str; 7] {
    match c.to_ascii_uppercase() {
        'A' => [
            ".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#",
        ],
        'B' => [
            "####.", "#...#", "#...#", "####.", "#...#", "#...#", "####.",
        ],
        'C' => [
            ".###.", "#...#", "#....", "#....", "#....", "#...#", ".###.",
        ],
        'D' => [
            "####.", "#...#", "#...#", "#...#", "#...#", "#...#", "####.",
        ],
        'E' => [
            "#####", "#....", "#....", "####.", "#....", "#....", "#####",
        ],
        'F' => [
            "#####", "#....", "#....", "####.", "#....", "#....", "#....",
        ],
        'G' => [
            ".###.", "#...#", "#....", "#.###", "#...#", "#...#", ".###.",
        ],
        'H' => [
            "#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#",
        ],
        'I' => [
            ".###.", "..#..", "..#..", "..#..", "..#..", "..#..", ".###.",
        ],
        'J' => [
            "..###", "...#.", "...#.", "...#.", "...#.", "#..#.", ".##..",
        ],
        'K' => [
            "#...#", "#..#.", "#.#..", "##...", "#.#..", "#..#.", "#...#",
        ],
        'L' => [
            "#....", "#....", "#....", "#....", "#....", "#....", "#####",
        ],
        'M' => [
            "#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#",
        ],
        'N' => [
            "#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#", "#...#",
        ],
        'O' => [
            ".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###.",
        ],
        'P' => [
            "####.", "#...#", "#...#", "####.", "#....", "#....", "#....",
        ],
        'Q' => [
            ".###.", "#...#", "#...#", "#...#", "#.#.#", "#..#.", ".##.#",
        ],
        'R' => [
            "####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#",
        ],
        'S' => [
            ".####", "#....", "#....", ".###.", "....#", "....#", "####.",
        ],
        'T' => [
            "#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#..",
        ],
        'U' => [
            "#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###.",
        ],
        'V' => [
            "#...#", "#...#", "#...#", "#...#", "#...#", ".#.#.", "..#..",
        ],
        'W' => [
            "#...#", "#...#", "#...#", "#.#.#", "#.#.#", "##.##", "#...#",
        ],
        'X' => [
            "#...#", "#...#", ".#.#.", "..#..", ".#.#.", "#...#", "#...#",
        ],
        'Y' => [
            "#...#", "#...#", ".#.#.", "..#..", "..#..", "..#..", "..#..",
        ],
        'Z' => [
            "#####", "....#", "...#.", "..#..", ".#...", "#....", "#####",
        ],
        '0' => [
            ".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###.",
        ],
        '1' => [
            "..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###.",
        ],
        '2' => [
            ".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####",
        ],
        '3' => [
            "####.", "....#", "....#", ".###.", "....#", "....#", "####.",
        ],
        '4' => [
            "...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#.",
        ],
        '5' => [
            "#####", "#....", "####.", "....#", "....#", "#...#", ".###.",
        ],
        '6' => [
            "..##.", ".#...", "#....", "####.", "#...#", "#...#", ".###.",
        ],
        '7' => [
            "#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#...",
        ],
        '8' => [
            ".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###.",
        ],
        '9' => [
            ".###.", "#...#", "#...#", ".####", "....#", "...#.", ".##..",
        ],
        '-' => [
            ".....", ".....", ".....", "#####", ".....", ".....", ".....",
        ],
        '.' => [
            ".....", ".....", ".....", ".....", ".....", ".##..", ".##..",
        ],
        '+' => [
            ".....", "..#..", "..#..", "#####", "..#..", "..#..", ".....",
        ],
        ':' => [
            ".....", ".##..", ".##..", ".....", ".##..", ".##..", ".....",
        ],
        '>' => [
            "#....", ".#...", "..#..", "...#.", "..#..", ".#...", "#....",
        ],
        '<' => [
            "....#", "...#.", "..#..", ".#...", "..#..", "...#.", "....#",
        ],
        '(' => [
            "...#.", "..#..", ".#...", ".#...", ".#...", "..#..", "...#.",
        ],
        ')' => [
            ".#...", "..#..", "...#.", "...#.", "...#.", "..#..", ".#...",
        ],
        '/' => [
            "....#", "....#", "...#.", "..#..", ".#...", "#....", "#....",
        ],
        '%' => [
            "##..#", "##..#", "...#.", "..#..", ".#...", "#..##", "#..##",
        ],
        '=' => [
            ".....", ".....", "#####", ".....", "#####", ".....", ".....",
        ],
        _ => [
            ".....", ".....", ".....", ".....", ".....", ".....", ".....",
        ],
    }
}

/// Pixel width and height of `text` at `scale`: six columns per character
/// (five and a gap), seven rows.
#[must_use]
pub fn text_size(text: &str, scale: usize) -> [usize; 2] {
    [text.chars().count() * 6 * scale, 7 * scale]
}

/// How text is drawn: `scale` pixels per font pixel, its colour, and a
/// filled backing rectangle behind it when given so it reads on any picture.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub scale: usize,
    pub colour: [u8; 3],
    pub backing: Option<[u8; 3]>,
}

/// Write `text` into a `width` by `height` RGB buffer with its top-left at
/// `at` (pixels, which may be off the buffer: what falls outside is
/// dropped).
pub fn draw_text(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    at: [isize; 2],
    text: &str,
    style: Style,
) {
    let Style {
        scale,
        colour,
        backing,
    } = Style {
        scale: style.scale.max(1),
        ..style
    };
    let put = |rgb: &mut [u8], px: isize, py: isize, c: [u8; 3]| {
        let (Ok(px), Ok(py)) = (usize::try_from(px), usize::try_from(py)) else {
            return;
        };
        if px < width && py < height {
            let i = (py * width + px) * 3;
            if i + 3 <= rgb.len() {
                rgb[i..i + 3].copy_from_slice(&c);
            }
        }
    };
    let [w, h] = text_size(text, scale);
    if let Some(back) = backing {
        for dy in -1..=isize::try_from(h).unwrap_or(0) {
            for dx in -1..=isize::try_from(w).unwrap_or(0) {
                put(rgb, at[0] + dx, at[1] + dy, back);
            }
        }
    }
    for (k, ch) in text.chars().enumerate() {
        for (row, line) in glyph(ch).iter().enumerate() {
            for (col, lit) in line.chars().enumerate() {
                if lit != '#' {
                    continue;
                }
                for sy in 0..scale {
                    for sx in 0..scale {
                        let px = at[0] + isize::try_from((k * 6 + col) * scale + sx).unwrap_or(0);
                        let py = at[1] + isize::try_from(row * scale + sy).unwrap_or(0);
                        put(rgb, px, py, colour);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_lights_the_pixels_of_its_glyphs_and_backs_them() {
        let mut rgb = vec![0_u8; 40 * 20 * 3];
        draw_text(
            &mut rgb,
            40,
            20,
            [2, 2],
            "I",
            Style {
                scale: 1,
                colour: [255, 0, 0],
                backing: Some([0, 0, 255]),
            },
        );
        let at = |x: usize, y: usize| {
            [
                rgb[(y * 40 + x) * 3],
                rgb[(y * 40 + x) * 3 + 1],
                rgb[(y * 40 + x) * 3 + 2],
            ]
        };
        assert_eq!(
            at(4, 2),
            [255, 0, 0],
            "the top bar of an I is lit in its middle column"
        );
        assert_eq!(at(2, 2), [0, 0, 255], "its corner is backing");
        assert_eq!(at(20, 15), [0, 0, 0], "nothing is drawn elsewhere");
    }

    #[test]
    fn text_off_the_buffer_is_dropped_not_wrapped() {
        let mut rgb = vec![0_u8; 10 * 10 * 3];
        let white = Style {
            scale: 2,
            colour: [255, 255, 255],
            backing: None,
        };
        draw_text(&mut rgb, 10, 10, [-3, 8], "HELLO 12", white);
        draw_text(&mut rgb, 10, 10, [30, 30], "X", Style { scale: 1, ..white });
        assert_eq!(rgb.len(), 300);
    }

    #[test]
    fn every_digit_and_letter_has_a_glyph() {
        for c in ('A'..='Z').chain('0'..='9') {
            assert!(glyph(c).iter().any(|row| row.contains('#')), "{c}");
        }
    }
}
