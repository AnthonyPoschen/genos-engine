#![expect(clippy::as_conversions, reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md")]
#![expect(clippy::cast_possible_truncation, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::manual_is_multiple_of, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::manual_midpoint, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::match_same_arms, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::must_use_candidate, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::too_many_lines, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::trivially_copy_pass_by_ref, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]

//! PNG images. Pixels are RGBA8, row-major, top to bottom.
//!
//! 8-bit greyscale, truecolor, indexed, greyscale-alpha, and truecolor-alpha
//! images are accepted. The image is not interlaced. Each edge is at most
//! 8192 pixels.

use crate::bin::{u16_be, u32_be};
use crate::error::LoadError;
use crate::inflate::zlib_decompress;

const MAX_EDGE: u32 = 8192;
const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// An RGBA8 image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA8 pixels. Length is `width * height * 4`.
    pub pixels: Vec<u8>,
}

impl Image {
    /// Pixel at `x`, `y`, or `None` when the point is outside the image.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = ((y * self.width + x) * 4) as usize;
        Some([
            self.pixels[index],
            self.pixels[index + 1],
            self.pixels[index + 2],
            self.pixels[index + 3],
        ])
    }
}

pub(crate) fn decode_png(data: &[u8]) -> Result<Image, LoadError> {
    if data.len() < SIGNATURE.len() || &data[..SIGNATURE.len()] != SIGNATURE {
        return Err(if data.starts_with(b"\x89PNG") {
            LoadError::Truncated
        } else {
            LoadError::Unrecognized
        });
    }
    let mut pos = SIGNATURE.len();
    let mut header = None;
    let mut palette = None;
    let mut transparency = None;
    let mut idat = Vec::new();
    let mut idat_started = false;
    let mut idat_closed = false;
    let mut saw_iend = false;
    let mut first = true;
    while !saw_iend {
        if pos + 8 > data.len() {
            return Err(LoadError::Truncated);
        }
        let length = u32_be(data, pos)? as usize;
        let kind = [data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]];
        let body_at = pos + 8;
        let crc_at = body_at.checked_add(length).ok_or(LoadError::Unrecognized)?;
        if crc_at + 4 > data.len() {
            return Err(LoadError::Truncated);
        }
        let body = &data[body_at..crc_at];
        if png_crc(&kind, body) != u32_be(data, crc_at)? {
            return Err(LoadError::Unrecognized);
        }
        pos = crc_at + 4;
        if first && &kind != b"IHDR" {
            return Err(LoadError::Unrecognized);
        }
        first = false;
        match &kind {
            b"IHDR" => {
                if header.is_some() || length != 13 {
                    return Err(LoadError::Unrecognized);
                }
                header = Some(parse_ihdr(body)?);
            }
            b"PLTE" => {
                if palette.is_some()
                    || idat_started
                    || length == 0
                    || length % 3 != 0
                    || length / 3 > 256
                {
                    return Err(LoadError::Unrecognized);
                }
                let mut colors = Vec::with_capacity(length / 3);
                for entry in body.chunks(3) {
                    colors.push([entry[0], entry[1], entry[2]]);
                }
                palette = Some(colors);
            }
            b"tRNS" => {
                if transparency.is_some() || idat_started {
                    return Err(LoadError::Unrecognized);
                }
                transparency = Some(body.to_vec());
            }
            b"IDAT" => {
                if idat_closed {
                    return Err(LoadError::Unrecognized);
                }
                idat_started = true;
                idat.extend_from_slice(body);
            }
            b"IEND" => {
                if length != 0 {
                    return Err(LoadError::Unrecognized);
                }
                saw_iend = true;
            }
            _ => {
                if idat_started {
                    idat_closed = true;
                }
                if kind[0].is_ascii_uppercase() {
                    return Err(LoadError::Unrecognized);
                }
            }
        }
    }
    let (width, height, color_type) = header.ok_or(LoadError::Unrecognized)?;
    if idat.is_empty() {
        return Err(LoadError::Unrecognized);
    }
    let channels = match color_type {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return Err(LoadError::Unrecognized),
    };
    if color_type == 3 && palette.is_none() {
        return Err(LoadError::Unrecognized);
    }
    if matches!(color_type, 0 | 4) && palette.is_some() {
        return Err(LoadError::Unrecognized);
    }
    if matches!(color_type, 4 | 6) && transparency.is_some() {
        return Err(LoadError::Unrecognized);
    }
    let row_bytes = (width as usize)
        .checked_mul(channels)
        .ok_or(LoadError::Unrecognized)?;
    let scan_bytes = row_bytes.checked_add(1).ok_or(LoadError::Unrecognized)?;
    let expected = scan_bytes
        .checked_mul(height as usize)
        .ok_or(LoadError::Unrecognized)?;
    let raw = zlib_decompress(&idat, expected)?;
    if raw.len() != expected {
        return Err(if raw.len() < expected {
            LoadError::Truncated
        } else {
            LoadError::Unrecognized
        });
    }
    let samples = unfilter(&raw, height as usize, row_bytes, channels)?;
    let pixels = expand(
        samples,
        color_type,
        palette.as_deref(),
        transparency.as_deref(),
    )?;
    Ok(Image {
        width,
        height,
        pixels,
    })
}

fn parse_ihdr(body: &[u8]) -> Result<(u32, u32, u8), LoadError> {
    let width = u32_be(body, 0)?;
    let height = u32_be(body, 4)?;
    let depth = body[8];
    let color = body[9];
    let compression = body[10];
    let filter = body[11];
    let interlace = body[12];
    if width == 0 || height == 0 || width > MAX_EDGE || height > MAX_EDGE {
        return Err(LoadError::Unrecognized);
    }
    if depth != 8 || compression != 0 || filter != 0 || interlace != 0 {
        return Err(LoadError::Unrecognized);
    }
    if !matches!(color, 0 | 2 | 3 | 4 | 6) {
        return Err(LoadError::Unrecognized);
    }
    Ok((width, height, color))
}

fn unfilter(
    raw: &[u8],
    height: usize,
    row_bytes: usize,
    channels: usize,
) -> Result<Vec<u8>, LoadError> {
    let zero = vec![0u8; row_bytes];
    let mut samples = Vec::with_capacity(height * row_bytes);
    for scan in raw.chunks_exact(row_bytes + 1) {
        let start = samples.len();
        samples.extend_from_slice(&scan[1..]);
        let (prior, row) = samples.split_at_mut(start);
        let up = if start == 0 {
            &zero[..]
        } else {
            &prior[start - row_bytes..]
        };
        match scan[0] {
            0 => {}
            1 => {
                for i in channels..row_bytes {
                    row[i] = row[i].wrapping_add(row[i - channels]);
                }
            }
            2 => add_up(row, up),
            3 => {
                for i in 0..row_bytes {
                    let left = if i < channels { 0 } else { row[i - channels] };
                    let mean = ((u16::from(left) + u16::from(up[i])) / 2) as u8;
                    row[i] = row[i].wrapping_add(mean);
                }
            }
            4 => {
                // Paeth with both left predictors zero selects the byte above.
                add_up(&mut row[..channels], &up[..channels]);
                for i in channels..row_bytes {
                    let predicted = paeth(row[i - channels], up[i], up[i - channels]);
                    row[i] = row[i].wrapping_add(predicted);
                }
            }
            _ => return Err(LoadError::Unrecognized),
        }
    }
    Ok(samples)
}

fn add_up(row: &mut [u8], up: &[u8]) {
    for (value, above) in row.iter_mut().zip(up) {
        *value = value.wrapping_add(*above);
    }
}

fn paeth(left: u8, up: u8, up_left: u8) -> u8 {
    let a = i16::from(left);
    let b = i16::from(up);
    let c = i16::from(up_left);
    let estimate = a + b - c;
    let distance_left = (estimate - a).abs();
    let distance_up = (estimate - b).abs();
    let distance_up_left = (estimate - c).abs();
    if distance_left <= distance_up && distance_left <= distance_up_left {
        left
    } else if distance_up <= distance_up_left {
        up
    } else {
        up_left
    }
}

fn expand(
    samples: Vec<u8>,
    color_type: u8,
    palette: Option<&[[u8; 3]]>,
    transparency: Option<&[u8]>,
) -> Result<Vec<u8>, LoadError> {
    let channels = channels_of(color_type);
    if samples.len() % channels != 0 {
        return Err(LoadError::Unrecognized);
    }
    if color_type == 6 {
        return Ok(samples);
    }
    let mut pixels = Vec::with_capacity(samples.len() / channels * 4);
    match color_type {
        0 => {
            let transparent = match transparency {
                Some(bytes) if bytes.len() >= 2 => Some((u16_be(bytes, 0)? & 0xff) as u8),
                Some(_) => return Err(LoadError::Unrecognized),
                None => None,
            };
            for &gray in &samples {
                let alpha = if transparent == Some(gray) { 0 } else { 255 };
                pixels.extend_from_slice(&[gray, gray, gray, alpha]);
            }
        }
        2 => {
            let key = match transparency {
                Some(bytes) if bytes.len() >= 6 => Some((
                    (u16_be(bytes, 0)? & 0xff) as u8,
                    (u16_be(bytes, 2)? & 0xff) as u8,
                    (u16_be(bytes, 4)? & 0xff) as u8,
                )),
                Some(_) => return Err(LoadError::Unrecognized),
                None => None,
            };
            for pixel in samples.chunks(3) {
                let alpha = if key == Some((pixel[0], pixel[1], pixel[2])) {
                    0
                } else {
                    255
                };
                pixels.extend_from_slice(&[pixel[0], pixel[1], pixel[2], alpha]);
            }
        }
        3 => {
            let colors = palette.ok_or(LoadError::Unrecognized)?;
            let alphas = transparency.unwrap_or(&[]);
            for &index in &samples {
                let color = colors
                    .get(usize::from(index))
                    .ok_or(LoadError::Unrecognized)?;
                let alpha = alphas.get(usize::from(index)).copied().unwrap_or(255);
                pixels.extend_from_slice(&[color[0], color[1], color[2], alpha]);
            }
        }
        4 => {
            for pixel in samples.chunks(2) {
                pixels.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
        }
        _ => return Err(LoadError::Unrecognized),
    }
    if pixels.len() != samples.len() / channels * 4 {
        return Err(LoadError::Unrecognized);
    }
    Ok(pixels)
}

fn channels_of(color_type: u8) -> usize {
    match color_type {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => 1,
    }
}

/// PNG of tightly packed RGB8 rows.
#[must_use]
pub fn encode_rgb(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(rgb.len());
    for y in 0..height {
        raw.push(0);
        let row = usize::try_from(y * width * 3).unwrap_or_default();
        for i in row..row + usize::try_from(width * 3).unwrap_or_default() {
            raw.push(rgb.get(i).copied().unwrap_or(0));
        }
    }
    let mut zlib = Vec::new();
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut adler_s1: u32 = 1;
    let mut adler_s2: u32 = 0;
    let mut rest = raw.as_slice();
    while !rest.is_empty() {
        let take = rest.len().min(65535);
        let last = take == rest.len();
        zlib.push(u8::from(last));
        let length = u16::try_from(take).unwrap_or(u16::MAX);
        zlib.extend_from_slice(&length.to_le_bytes());
        zlib.extend_from_slice(&(!length).to_le_bytes());
        zlib.extend_from_slice(&rest[..take]);
        for byte in &rest[..take] {
            adler_s1 = (adler_s1 + u32::from(*byte)) % 65521;
            adler_s2 = (adler_s2 + adler_s1) % 65521;
        }
        rest = &rest[take..];
    }
    zlib.extend_from_slice(&((adler_s2 << 16) | adler_s1).to_be_bytes());

    let mut png = Vec::new();
    png.extend_from_slice(SIGNATURE);
    write_chunk(&mut png, b"IHDR", &{
        let mut hdr = Vec::new();
        hdr.extend_from_slice(&width.to_be_bytes());
        hdr.extend_from_slice(&height.to_be_bytes());
        hdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        hdr
    });
    write_chunk(&mut png, b"IDAT", &zlib);
    write_chunk(&mut png, b"IEND", &[]);
    png
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&u32::try_from(data.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&png_crc(kind, data).to_be_bytes());
}

fn png_crc(kind: &[u8; 4], body: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in kind.iter().chain(body.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if crc & 1 == 1 {
                crc = (crc >> 1) ^ 0xedb8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::unfilter;
    use crate::error::LoadError;

    #[test]
    fn the_previous_rgb_row_and_the_first_pixel_of_each_filter_are_preserved() {
        let raw = [
            4, 10, 20, 30, 1, 2, 3, // first Paeth row adds the left pixel
            2, 1, 2, 3, 255, 254, 253, // Up wraps each channel independently
            3, 0, 0, 0, 1, 2, 3, // Average uses 0 as the missing left pixel
            1, 1, 2, 3, 4, 5, 6, // Sub ignores the preceding row
            0, 255, 0, 1, 2, 3, 4,
        ];
        let pixels = [
            10, 20, 30, 11, 22, 33, 11, 22, 33, 10, 20, 30, 5, 11, 16, 8, 17, 26, 1, 2, 3, 5, 7, 9,
            255, 0, 1, 2, 3, 4,
        ];
        assert_eq!(unfilter(&raw, 5, 6, 3), Ok(pixels.to_vec()));
        assert_eq!(
            unfilter(&[5, 1, 2, 3], 1, 3, 3),
            Err(LoadError::Unrecognized)
        );
    }
}
