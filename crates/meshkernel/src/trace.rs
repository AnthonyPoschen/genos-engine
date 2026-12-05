//! Tracing an outline on a region's reference image. Points are picked in
//! the image's own pixels and carried into the region's view through the
//! same registration `focus` uses to set the crop beside the render: the
//! crop, centred and scaled to the region's radius. The result is the
//! `[right, up]` offsets `outline_patch` and `probe` take, so a lip border,
//! an eyelid, a vent or a panel line is drawn once on the picture and
//! projected onto whatever mesh sits there.

use crate::regions::Region;

/// Image size in pixels of `path`.
///
/// # Errors
/// The file won't read or decode.
pub fn image_size(path: &str) -> Result<[f64; 2], String> {
    let bytes = std::fs::read(path).map_err(|e| format!("could not read {path}: {e}"))?;
    let image = genos_load::decode_image(&bytes).map_err(|e| format!("{path}: {e:?}"))?;
    Ok([f64::from(image.width), f64::from(image.height)])
}

/// Pixel `[x, y]` on an image of `size` to `[right, up]` in `region`'s view.
#[must_use]
pub fn pixel_to_view(region: &Region, size: [f64; 2], pixel: [f64; 2]) -> [f64; 2] {
    let [left, top, right, bottom] = region.crop;
    let (cw, ch) = ((right - left) * size[0], (bottom - top) * size[1]);
    let span = cw.max(ch).max(1e-9);
    let across = (pixel[0] - left * size[0]) / span + (1.0 - cw / span) / 2.0;
    let down = (pixel[1] - top * size[1]) / span + (1.0 - ch / span) / 2.0;
    [
        (2.0 * across - 1.0) * region.radius,
        (1.0 - 2.0 * down) * region.radius,
    ]
}

/// `[right, up]` in `region`'s view back to a pixel on the reference.
#[must_use]
pub fn view_to_pixel(region: &Region, size: [f64; 2], at: [f64; 2]) -> [f64; 2] {
    let [left, top, right, bottom] = region.crop;
    let (cw, ch) = ((right - left) * size[0], (bottom - top) * size[1]);
    let span = cw.max(ch);
    let across = f64::midpoint(at[0] / region.radius, 1.0);
    let down = (1.0 - at[1] / region.radius) / 2.0;
    [
        left * size[0] + (across - (1.0 - cw / span) / 2.0) * span,
        top * size[1] + (down - (1.0 - ch / span) / 2.0) * span,
    ]
}

/// A closed outline from one half of it: from a point on the centre line
/// round one side to another point on the centre line. The ends are put on
/// the centre line and the other side is the mirror image.
#[must_use]
pub fn mirror_outline(half: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = half.to_vec();
    if let Some(first) = out.first_mut() {
        first[0] = 0.0;
    }
    if let Some(last) = out.last_mut() {
        last[0] = 0.0;
    }
    let inner = out.len().saturating_sub(1);
    let back: Vec<[f64; 2]> = out[1..inner].iter().rev().map(|p| [-p[0], p[1]]).collect();
    out.extend(back);
    out
}

/// An open line from one half of it: from one end to the centre line. The
/// last point is put on the centre line and the line goes on as the mirror
/// image to the other end.
#[must_use]
pub fn mirror_line(half: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = half.to_vec();
    if let Some(last) = out.last_mut() {
        last[0] = 0.0;
    }
    let inner = out.len().saturating_sub(1);
    let back: Vec<[f64; 2]> = out[..inner].iter().rev().map(|p| [-p[0], p[1]]).collect();
    out.extend(back);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region() -> Region {
        Region {
            center: [0.0; 3],
            radius: 0.5,
            yaw: 0.0,
            pitch: 0.0,
            reference: None,
            crop: [0.1, 0.0, 0.9, 0.5],
            details: Vec::new(),
            landmarks: std::collections::BTreeMap::new(),
            outline: None,
        }
    }

    #[test]
    fn the_crop_centre_is_the_view_centre_and_pixels_round_trip() {
        let size = [1000.0, 800.0];
        // Crop is 800 x 400 pixels from (100, 0); its centre is (500, 200).
        let c = pixel_to_view(&region(), size, [500.0, 200.0]);
        assert!(c[0].abs() < 1e-9 && c[1].abs() < 1e-9, "{c:?}");
        // The crop's wider side spans the view's full width.
        let r = pixel_to_view(&region(), size, [900.0, 200.0]);
        assert!((r[0] - 0.5).abs() < 1e-9, "{r:?}");
        let up = pixel_to_view(&region(), size, [500.0, 0.0]);
        assert!((up[1] - 0.25).abs() < 1e-9, "image up is view up: {up:?}");
        let back = view_to_pixel(
            &region(),
            size,
            pixel_to_view(&region(), size, [321.0, 123.0]),
        );
        assert!(
            (back[0] - 321.0).abs() < 1e-9 && (back[1] - 123.0).abs() < 1e-9,
            "{back:?}"
        );
    }

    #[test]
    fn mirroring_closes_the_outline_and_extends_the_line_symmetrically() {
        let half = [
            [0.01, 1.0],
            [0.6, 0.8],
            [1.0, 0.0],
            [0.5, -0.9],
            [-0.02, -1.0],
        ];
        let full = mirror_outline(&half);
        assert_eq!(full.len(), 8);
        assert_eq!(full[0], [0.0, 1.0]);
        assert_eq!(full[4], [0.0, -1.0]);
        assert_eq!(full[5], [-0.5, -0.9]);
        assert_eq!(full[7], [-0.6, 0.8]);
        let line = mirror_line(&[[1.0, 0.0], [0.5, 0.1], [0.03, 0.2]]);
        assert_eq!(
            line,
            vec![[1.0, 0.0], [0.5, 0.1], [0.0, 0.2], [-0.5, 0.1], [-1.0, 0.0]]
        );
    }
}
