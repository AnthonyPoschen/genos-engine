use super::{execute, fs, Command, Result, Sheet};
use num_traits::ToPrimitive;
#[derive(clap::Args)]
pub struct Overlay {
    /// Rendered PNG on a solid background.
    #[arg(long)]
    pub render: String,
    /// Reference PNG.
    #[arg(long = "ref")]
    pub reference: String,
    /// Crown row in the reference.
    #[arg(long)]
    pub crown: u32,
    /// Sole row in the reference.
    #[arg(long)]
    pub sole: u32,
    /// Head center in the reference.
    #[arg(long)]
    pub head_col: u32,
    /// Flip the render left to right.
    #[arg(long)]
    pub mirror: bool,
    /// Heading.
    #[arg(long, default_value = "")]
    pub label: String,
    /// Side-by-side PNG.
    #[arg(long)]
    pub out: String,
}
#[expect(
    clippy::too_many_lines,
    reason = "Keep the ordered stages of this sheet layout together"
)]
pub fn overlay(a: &Overlay) -> Result {
    let mut image = genos_load::decode_image(&fs::read(&a.render)?)?;
    let reference = genos_load::decode_image(&fs::read(&a.reference)?)?;
    let w = usize::try_from(image.width)?;
    let h = usize::try_from(image.height)?;
    let mut rgb = Vec::with_capacity(w * h * 3);
    for row in image.pixels.chunks_exact_mut(4 * w) {
        if a.mirror {
            for x in 0..w / 2 {
                for k in 0..3 {
                    row.swap(x * 4 + k, (w - 1 - x) * 4 + k);
                }
            }
        }
        for pixel in row.as_chunks::<4>().0 {
            rgb.extend_from_slice(&pixel[..3]);
        }
    }
    let mask: Vec<_> = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            let delta: u16 = p
                .iter()
                .zip(&rgb[..3])
                .map(|(&x, &y)| u16::from(x.abs_diff(y)))
                .sum();
            if delta > 40 {
                255u8
            } else {
                0
            }
        })
        .collect();
    let top = mask.iter().position(|&m| m > 0).ok_or("no silhouette")? / w;
    let bottom = mask.iter().rposition(|&m| m > 0).ok_or("no silhouette")? / w;
    let mut left = w;
    let mut right = 0;
    for (i, &m) in mask
        .iter()
        .skip(top * w)
        .take(w * ((bottom - top) * 6 / 100).max(2))
        .enumerate()
    {
        if m > 0 {
            left = left.min(i % w);
            right = right.max(i % w);
        }
    }
    if a.sole <= a.crown {
        return Err("sole must be below crown".into());
    }
    let scale = f64::from(a.sole - a.crown) / f64::from(u32::try_from((bottom - top).max(1))?);
    let scaled = |x: u32| (f64::from(x) * scale).to_u32().unwrap_or(0).max(1);
    let size = format!("{}x{}!", scaled(image.width), scaled(image.height));
    let dx = (f64::from(a.head_col) - f64::from(u32::try_from(left + right)?) * 0.5 * scale)
        .round_ties_even();
    let dy = (f64::from(a.crown) - f64::from(u32::try_from(top)?) * scale).round_ties_even();
    let offset = format!("{dx:+0.0}{dy:+0.0}");
    let canvas = format!("{}x{}", reference.width, reference.height);
    let tmp = tempfile::tempdir()?;
    let file = |s: &str| tmp.path().join(s).display().to_string();
    let body = file("body.png");
    let alpha = file("alpha.png");
    let bound = file("bound.png");
    fs::write(
        &body,
        genos_load::encode_rgb(image.width, image.height, &rgb),
    )?;
    let bytes: Vec<_> = mask.iter().flat_map(|&v| [v; 3]).collect();
    fs::write(
        &alpha,
        genos_load::encode_rgb(image.width, image.height, &bytes),
    )?;
    execute(Command::new("magick").args([
        "-size",
        &canvas,
        "xc:black",
        "(",
        &alpha,
        "-resize",
        &size,
        ")",
        "-geometry",
        &offset,
        "-composite",
        &bound,
    ]))?;
    let width = usize::try_from(reference.width)?;
    let mut sheet = Sheet::new(width * 2, usize::try_from(reference.height)? + 16)?;
    sheet.0.args([
        "(",
        &a.reference,
        "(",
        "+clone",
        "-fill",
        "#ff7878",
        "-colorize",
        "35%",
        ")",
        &bound,
        "-composite",
        "-size",
        &canvas,
        "xc:#dc0000",
        "(",
        &bound,
        "-convolve",
        "-1,-1,-1,-1,8,-1,-1,-1,-1",
        "-threshold",
        "23.53%",
        ")",
        "-composite",
        ")",
        "-geometry",
        "+0+16",
        "-composite",
        "(",
        "-size",
        &canvas,
        "xc:#1e1e24",
        "(",
        &body,
        "-resize",
        &size,
        ")",
        "-geometry",
        &offset,
        "-composite",
        ")",
        "-geometry",
        &format!("+{width}+16"),
        "-composite",
    ]);
    sheet.text(4, 2, &a.label, false);
    sheet.save(&a.out, Some("768x768>"))
}
