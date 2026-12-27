use super::{
    ambient::{self, Random},
    atlas,
    body::Body,
    finishes::Finish,
    math::{dot, gauss, number, unit, Plane, Point},
    Result,
};
use num_traits::ToPrimitive;
use std::{fs::File, path::Path};
fn byte(x: f64) -> u8 {
    x.clamp(0., 255.).to_u8().unwrap_or_default()
}
struct Maps {
    albedo: Vec<[u8; 3]>,
    orm: Vec<[u8; 3]>,
    normal: Vec<[u8; 3]>,
}
impl Maps {
    fn new(size: usize) -> Self {
        Self {
            albedo: vec![[0; 3]; size * size],
            orm: vec![[255, 220, 0]; size * size],
            normal: vec![[128, 128, 255]; size * size],
        }
    }
    fn save(&self, out: &Path, size: usize) -> Result<()> {
        for (name, data) in [
            ("albedo", &self.albedo),
            ("orm", &self.orm),
            ("normal", &self.normal),
        ] {
            let file = File::create(out.join(format!("dunlin_{name}.png")))?;
            let mut encoder = png::Encoder::new(file, size.try_into()?, size.try_into()?);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header()?;
            writer.write_image_data(data.as_flattened())?;
            writer.finish()?;
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Default)]
struct Texel {
    rgb: [u8; 3],
    orm: [u8; 3],
    height: f64,
}
fn pad(patch: &mut [Texel], width: usize, height: usize) -> Result<()> {
    let mut nearest: Vec<_> = patch
        .iter()
        .enumerate()
        .map(|(i, p)| if p.orm[0] == 0 { usize::MAX } else { i })
        .collect();
    if nearest.iter().all(|&v| v == usize::MAX) {
        return Err("empty chart".into());
    }
    for x in 0..width {
        let mut last = None;
        for y in 0..height {
            let i = y * width + x;
            if nearest[i] != usize::MAX {
                last = Some(i);
            } else if let Some(above) = last {
                nearest[i] = above;
            }
        }
        last = None;
        for y in (0..height).rev() {
            let i = y * width + x;
            if nearest[i] == i {
                last = Some(i);
            } else if let Some(below) = last {
                if below - i < i.abs_diff(nearest[i]) {
                    nearest[i] = below;
                }
            }
        }
    }
    let mut sites = Vec::new();
    let mut starts = Vec::new();
    for y in 0..height {
        sites.clear();
        starts.clear();
        for x in 0..width {
            let source = nearest[y * width + x];
            if source == usize::MAX {
                continue;
            }
            let cost = number(y.abs_diff(source / width)).powi(2) + number(x).powi(2);
            let mut start = f64::NEG_INFINITY;
            while let Some(&(last, prev)) = sites.last() {
                start = (cost - prev) / (2. * number(x - last));
                if starts.last().is_some_and(|&s| start > s) {
                    break;
                }
                sites.pop();
                starts.pop();
            }
            sites.push((x, cost));
            starts.push(start);
        }
        let mut k = 0;
        for x in 0..width {
            while k + 1 < sites.len() && starts[k + 1] < number(x) {
                k += 1;
            }
            patch[y * width + x] = patch[nearest[y * width + sites[k].0]];
        }
    }
    Ok(())
}
fn blur(patch: &[Texel], width: usize, height: usize) -> Vec<f64> {
    let mut values: Vec<_> = patch.iter().map(|p| p.height).collect();
    let kernel = [0., 1., 2.].map(|dx| gauss(dx / (0.58 * 2_f64.sqrt())));
    let sum = kernel[0] + 2. * (kernel[1] + kernel[2]);
    for (step, count) in [(1, width), (width, height)] {
        let source = values.clone();
        for (i, v) in values.iter_mut().enumerate() {
            let offset = (i / step) % count;
            let mut value = source[i] * kernel[0];
            for (k, weight) in kernel.iter().enumerate().skip(1) {
                let left = offset.saturating_sub(k);
                let right = (offset + k).min(count - 1);
                value += weight
                    * (source[i - (offset - left) * step] + source[i + (right - offset) * step]);
            }
            *v = value / sum;
        }
    }
    values
}
struct Baker<'a> {
    body: &'a Body,
    ao: Vec<f64>,
    finish: Finish,
    rng: Random,
    size: usize,
    scale: f64,
    uv: Vec<Plane>,
    maps: Maps,
}
impl Baker<'_> {
    fn paint(&mut self, solid: usize, face: usize, weights: Point) -> Texel {
        let corners = self.body.faces[face];
        let point = [0, 1, 2].map(|k| dot(weights, corners.map(|i| self.body.points[i][k])));
        let occlusion = dot(weights, corners.map(|i| self.ao[i]));
        let surface = &self.body.solids[solid];
        let coords = matches!(
            surface.part.as_str(),
            "hand_l" | "hand_r" | "glove_l" | "glove_r"
        )
        .then(|| {
            let chart =
                [0, 1, 2, 3].map(|k| dot(weights, corners.map(|i| self.body.rig.coords[i][k])));
            (chart, &self.body.rig.digits)
        });
        let pigment = self.finish.shade(
            &surface.part,
            &surface.finish,
            point,
            self.rng.normal(),
            coords,
        );
        Texel {
            rgb: pigment.rgb.map(byte),
            orm: [
                byte(255. * occlusion),
                byte(pigment.rough),
                byte(pigment.metal),
            ],
            height: pigment.height,
        }
    }
    fn chart(
        &mut self,
        chart: &atlas::Chart,
        [left, top, width, height]: [usize; 4],
    ) -> Result<()> {
        let mut patch = vec![Texel::default(); width * height];
        let mut inner = vec![false; width * height];
        let mut repeated = false;
        for (&id, plane) in chart.triangles.iter().zip(&chart.plane) {
            let local = plane.map(|p| p.map(|x| x * self.scale + 5.));
            self.uv[id] = local.map(|[x, y]| {
                [
                    (x + number(left)) / number(self.size),
                    (y + number(top)) / number(self.size),
                ]
            });
            atlas::raster(local, |x, y, weights| {
                let idx = y * width + x;
                if weights.iter().all(|&w| w > 1e-7) {
                    repeated |= std::mem::replace(&mut inner[idx], true);
                }
                patch[idx] = self.paint(chart.solid, id, weights);
            });
        }
        if repeated {
            return Err(format!(
                "overlapping chart on {}",
                self.body.solids[chart.solid].part
            )
            .into());
        }
        if patch.iter().all(|p| p.orm[0] == 0) {
            patch[(height / 2) * width + width / 2] =
                self.paint(chart.solid, chart.triangles[0], [1. / 3.; 3]);
        }
        pad(&mut patch, width, height)?;
        let relief = blur(&patch, width, height);
        for (i, pixel) in patch.iter().enumerate() {
            let (x, y) = (i % width, i / width);
            let gradient = |step, at, count| {
                let before = usize::from(at > 0);
                let after = usize::from(at + 1 < count);
                (relief[i + after * step] - relief[i - before * step]) * self.scale
                    / number(before + after)
            };
            let slope = unit([-gradient(1, x, width), gradient(width, y, height), 1.]);
            let dst = (top + y) * self.size + left + x;
            self.maps.normal[dst] = slope.map(|v| byte((1. + v) * 127.5));
            self.maps.albedo[dst] = pixel.rgb;
            self.maps.orm[dst] = pixel.orm;
        }
        Ok(())
    }
}
pub fn run(body: &Body, out: &Path, size: usize) -> Result<Vec<Plane>> {
    let charts = atlas::charts(body);
    let (scale, layout) = atlas::pack(&charts, size)?;
    let mut baker = Baker {
        body,
        ao: ambient::occlusion(body),
        finish: Finish::load()?,
        rng: Random(191),
        size,
        scale,
        uv: vec![[[0.; 2]; 3]; body.faces.len()],
        maps: Maps::new(size),
    };
    for (chart, rect) in charts.iter().zip(layout) {
        baker.chart(chart, rect)?;
    }
    atlas::check(&baker.uv, size)?;
    baker.maps.save(out, size)?;
    Ok(baker.uv)
}
