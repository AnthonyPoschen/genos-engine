use genos_character_outfit::sheet::Sheet;
use genos_character_outfit::{args, flag, num, option, Result};
use num_traits::ToPrimitive;
fn required<T: std::str::FromStr>(a: &mut Vec<String>, flag: &str) -> Result<T> {
    if !a.iter().any(|s| s == flag) {
        return Err(format!("missing {flag}").into());
    }
    option(a, flag, String::new())?
        .parse()
        .map_err(|_| format!("invalid {flag}").into())
}
fn overlay(
    mut render: Sheet,
    plate: &Sheet,
    scale: f64,
    offset: [isize; 2],
    rect: [usize; 4],
    mirror: bool,
) -> Result<Sheet> {
    let size = (num(render.height) * scale)
        .round_ties_even()
        .to_usize()
        .filter(|&n| n > 0)
        .ok_or("invalid size")?;
    if mirror {
        for row in render
            .rgb
            .as_chunks_mut::<3>()
            .0
            .chunks_exact_mut(render.width)
        {
            row.reverse();
        }
    }
    let bg = render.rgb.as_chunks::<3>().0[0];
    let mut scaled = Sheet::new(size, size, bg);
    scaled.paste(&render, [0, 0], [size, size]);
    let colors = scaled.rgb.as_chunks::<3>().0;
    let mask: Vec<_> = colors
        .iter()
        .map(|p| {
            p.iter()
                .zip(bg)
                .map(|(&v, b)| u16::from(v.abs_diff(b)))
                .sum::<u16>()
                > 30
        })
        .collect();
    let crop = plate.crop(rect)?;
    let width = crop.width;
    let height = crop.height;
    let mut render_panel = Sheet::new(width, height, bg);
    let mut tint = Sheet::new(width, height, [0; 3]);
    tint.rgb.clone_from(&crop.rgb);
    let mut outline = vec![];
    for (i, &color) in colors.iter().enumerate() {
        let col = i % size;
        let row = i / size;
        let Some(x) = col
            .checked_add_signed(offset[0])
            .and_then(|x| x.checked_sub(rect[0]))
            .filter(|&x| x < width)
        else {
            continue;
        };
        let Some(y) = row
            .checked_add_signed(offset[1])
            .and_then(|y| y.checked_sub(rect[1]))
            .filter(|&y| y < height)
        else {
            continue;
        };
        let index = y * width + x;
        render_panel.rgb.as_chunks_mut::<3>().0[index] = color;
        if !mask[i] {
            continue;
        }
        for (v, t) in tint.rgb.as_chunks_mut::<3>().0[index]
            .iter_mut()
            .zip([0., 160., 200.])
        {
            *v = (f64::from(*v) * 0.7 + t * 0.3).to_u8().unwrap_or_default();
        }
        if row == 0
            || col == 0
            || row + 1 == size
            || col + 1 == size
            || [i - size, i, i + size]
                .iter()
                .any(|&j| !mask[j - 1] || !mask[j] || !mask[j + 1])
        {
            outline.push((x, y));
        }
    }
    for (x, y) in outline {
        for yy in y..=(y + 1).min(height - 1) {
            for xx in x..=(x + 1).min(width - 1) {
                tint.rgb.as_chunks_mut::<3>().0[yy * width + xx] = [230, 20, 20];
            }
        }
    }
    let mut out = Sheet::new(3 * width, height, [0; 3]);
    for (k, panel) in [crop, tint, render_panel].iter().enumerate() {
        for (y, row) in panel.rgb.chunks_exact(width * 3).enumerate() {
            let start = (y * out.width + k * width) * 3;
            out.rgb[start..start + row.len()].copy_from_slice(row);
        }
    }
    let factor = (2400. / num(out.width))
        .min(1400. / num(out.height))
        .min(1.);
    if factor >= 1. {
        return Ok(out);
    }
    let dims = [out.width, out.height].map(|n| (num(n) * factor).round().to_usize().unwrap_or(1));
    let mut reduced = Sheet::new(dims[0], dims[1], [0; 3]);
    reduced.paste(&out, [0; 2], dims);
    Ok(reduced)
}
fn main() -> Result {
    let Some(mut a)=args("plate-overlay --render PNG --center-y M [--center-h 0] --extent M [--height 1.78] --plate IMAGE --crown-row PX --sole-row PX --centre-col PX [--mirror] --out PNG")else{return Ok(())};
    let render = Sheet::load(required::<String>(&mut a, "--render")?)?;
    let plate = Sheet::load(required::<String>(&mut a, "--plate")?)?;
    let cy: f64 = required(&mut a, "--center-y")?;
    let horizontal = option(&mut a, "--center-h", 0.)?;
    let extent: f64 = required(&mut a, "--extent")?;
    let height = option(&mut a, "--height", 1.78)?;
    let crown: usize = required(&mut a, "--crown-row")?;
    let sole: usize = required(&mut a, "--sole-row")?;
    let center: usize = required(&mut a, "--centre-col")?;
    let mirror = flag(&mut a, "--mirror");
    let out: String = required(&mut a, "--out")?;
    if !a.is_empty()
        || sole <= crown
        || height <= 0.
        || extent <= 0.
        || render.height != render.width
    {
        return Err("invalid arguments or non-square render".into());
    }
    let size = num(render.height);
    let render_scale = size / (2. * extent);
    let plate_scale = num(sole - crown) / height;
    let scale = plate_scale / render_scale;
    let top = num(sole) - (cy + extent) * plate_scale;
    let left = num(center) - (size / 2. + horizontal * render_scale) * scale;
    let offset = [left, top].map(|v| v.round_ties_even().to_isize().unwrap_or_default());
    let half = (0.55 * num(sole - crown))
        .to_usize()
        .ok_or("invalid width")?;
    let rect = [
        center.saturating_sub(half),
        crown.saturating_sub(80),
        (center + half).min(plate.width),
        (sole + 60).min(plate.height),
    ];
    overlay(render, &plate, scale, offset, rect, mirror)?.write(&out)?;
    println!(
        "scale {scale:.3} plate px/m {plate_scale:.1} offset ({}, {}) -> {out}",
        offset[0], offset[1]
    );
    Ok(())
}
