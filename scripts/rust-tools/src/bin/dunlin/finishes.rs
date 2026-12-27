use super::{
    ambient::Random,
    math::{add, gauss, index, mix, mul, number, smooth, sub, Point},
    read,
    rig::Digits,
    root, Result,
};
use std::{collections::HashMap, f64::consts::TAU, fs::File};
mod hand;
pub struct Tile {
    w: usize,
    h: usize,
    pixels: Vec<Point>,
}
impl Tile {
    fn portrait() -> Result<Self> {
        let mut reader = png::Decoder::new(File::open(
            root().join("assets/source/dunlin/portrait.png"),
        )?)
        .read_info()?;
        let mut bytes = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut bytes)?;
        if info.color_type != png::ColorType::Rgb || info.bit_depth != png::BitDepth::Eight {
            return Err("expected RGB8 portrait".into());
        }
        Ok(Self {
            w: info.width.try_into()?,
            h: info.height.try_into()?,
            pixels: bytes
                .as_chunks::<3>()
                .0
                .iter()
                .map(|pixel| pixel.map(f64::from))
                .collect(),
        })
    }
    fn swatch(&self, left: usize, top: usize, w: usize, h: usize) -> Self {
        let mut pixels = Vec::new();
        for y in top..top + h {
            pixels.extend_from_slice(&self.pixels[y * self.w + left..y * self.w + left + w]);
        }
        let mut blur = pixels.clone();
        let kernel: Vec<_> = (0..=40)
            .map(|i| gauss((f64::from(i) - 20.) / (5. * 2_f64.sqrt())))
            .collect();
        let total = kernel.iter().sum::<f64>();
        for (step, count) in [(1, w), (w, h)] {
            let src = blur.clone();
            for (i, pixel) in blur.iter_mut().enumerate() {
                let pos = (i / step) % count;
                *pixel = mul(
                    kernel
                        .iter()
                        .enumerate()
                        .fold([0.; 3], |sum, (k, &weight)| {
                            let at = (pos + k).saturating_sub(20).min(count - 1);
                            add(sum, mul(src[i - pos * step + at * step], weight))
                        }),
                    1. / total,
                );
            }
        }
        for (i, pixel) in pixels.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            let margin = x.min(w - 1 - x).min(y).min(h - 1 - y);
            *pixel = mul(sub(*pixel, blur[i]), smooth(number(margin) / 5.));
        }
        Self { w, h, pixels }
    }
    fn sample(&self, u: f64, v: f64) -> Point {
        let x = u.rem_euclid(number(self.w));
        let y = v.rem_euclid(number(self.h));
        let row = |dy: usize| {
            let start = ((index(y) + dy) % self.h) * self.w;
            mix(
                self.pixels[start + index(x) % self.w],
                self.pixels[start + (index(x) + 1) % self.w],
                x.fract(),
            )
        };
        mix(row(0), row(1), y.fract())
    }
}
pub struct Finish {
    portrait: Tile,
    pores: Tile,
    crop: Tile,
    field: Vec<f64>,
    palette: HashMap<String, Point>,
}
pub struct Paint {
    pub rgb: Point,
    pub rough: f64,
    pub metal: f64,
    pub height: f64,
}
impl Finish {
    pub fn load() -> Result<Self> {
        let portrait = Tile::portrait()?;
        let mut rng = Random(89);
        Ok(Self {
            pores: portrait.swatch(885, 620, 139, 152),
            crop: portrait.swatch(826, 145, 205, 175),
            portrait,
            field: (0..61_usize.pow(3)).map(|_| rng.normal()).collect(),
            palette: read("palette")?,
        })
    }
    fn noise(&self, pos: Point, scale: f64) -> f64 {
        let [x, y, z] = pos.map(|a| (a / scale).rem_euclid(61.));
        let along = |dx: usize, dy: usize| {
            let start = ((index(x) + dx) % 61 * 61 + (index(y) + dy) % 61) * 61;
            self.field[start + index(z) % 61] * (1. - z.fract())
                + self.field[start + (index(z) + 1) % 61] * z.fract()
        };
        let row = |i| along(i, 0) * (1. - y.fract()) + along(i, 1) * y.fract();
        row(0) * (1. - x.fract()) + row(1) * x.fract()
    }
    fn camouflage(&self, [x, y, z]: Point, desert: bool) -> Point {
        let p = [x, y * 1.54, z];
        let broad = self.noise(p, 73.) + 0.29 * self.noise(p, 27.) + 0.07 * self.noise(p, 9.);
        let streaks = self.noise(add(p, [108.; 3]), 44.)
            + 0.36 * self.noise(p, 19.)
            + 0.08 * self.noise(p, 6.);
        if desert {
            if streaks > 0.58 && broad > 0.08 && broad < 0.64 {
                [113., 76., 58.]
            } else if broad > 0.29 {
                [174., 146., 113.]
            } else {
                [205., 181., 148.]
            }
        } else if streaks < -0.74 || broad < -1. {
            [43., 41., 34.]
        } else if streaks > 0.65 {
            [136., 121., 83.]
        } else if broad > 0. {
            [83., 83., 57.]
        } else {
            [107., 88., 66.]
        }
    }
    pub fn complexion(&self, p: Point, finish: &str) -> (Point, f64) {
        let [x, y, z] = p;
        let width = x.abs();
        let row = 393. + 3.32 * (1684. - y);
        let underside = gauss((y - 1640.) / 10.) * gauss((width - 9.) / 9.);
        let front = self.portrait.sample(
            (385. + 3.32 * x).clamp(163., 607.),
            (row - 11. * underside).clamp(49., 847.),
        );
        if finish == "eye" {
            return (mul(front, 0.95), 0.);
        }
        let level = 3.2 * (y - 1550.);
        let side_weight = smooth((width - 28.) / 30.);
        let texture = mix(
            self.pores.sample(3.1 * x, level - 0.51 * x),
            self.pores.sample(3. * z, level - 0.2 * z),
            side_weight,
        );
        let skin = add(
            add([174., 119., 90.], mul(texture, 0.84)),
            [6. * self.noise(p, 16.) + 5. * self.noise(p, 3.); 3],
        );
        let fine = self.noise([x * 1.7, y * 0.7, z * 1.7], 1.1);
        let hairline = 1598.
            + 42. * smooth((z + 66.) / 66.)
            + 36. * smooth((z + 16.) / 38.)
            + 28. * smooth((z - 30.) / 25.)
            + 35. * smooth((z - 56.) / 28.)
            + 6. * self.noise(p, 14.)
            + 3. * fine;
        let strength = smooth((y - hairline + 18.) / 65.);
        let hairs = mix(
            self.crop.sample(3. * x + 0.45 * level, level - z * 1.45),
            self.crop.sample(3. * z - 0.36 * level, level + x * 0.41),
            side_weight,
        );
        let hair = add(
            add([47., 37., 31.], mul(hairs, 0.85)),
            [8. * fine + 6. * self.noise(p, 7.); 3],
        );
        let side = self.portrait.sample(
            (990. + 3.35 * z).clamp(870., 1467.),
            (row - 7.).clamp(80., 821.),
        );
        let face = mul(mix(side, front, smooth((z - 47.) / 50.)), 0.95);
        let jaw = 1558. + 29. * smooth((width - 10.) / 57.);
        let mask = smooth((z - 11.) / 27.)
            * smooth((y - jaw + 12.) / 32.)
            * (1. - smooth((y - 1747.) / 28.))
            * (1. - smooth((y - 1720.) / 32.) * smooth((width - 48.) / 19.));
        let head = mix(mix(skin, hair, strength), face, mask);
        let hair_amount = strength * (1. - mask);
        if finish != "ear" {
            return (head, hair_amount);
        }
        let opening = gauss((z - 14.) / 7.) * gauss((y - 1656.) / 10.);
        let ear = mul(
            self.portrait.sample(
                (979. + 3.22 * z + 9. * opening).clamp(931., 1064.),
                (478. - 3.13 * (y - 1659.)).clamp(380., 577.),
            ),
            0.95,
        );
        let delta = sub(ear, [179., 122., 95.]);
        let light = delta.iter().sum::<f64>() / 3.;
        let folds = 0.67 * light.min(0.) + 0.32 * light.max(0.);
        let tint = add(mul(sub(delta, [light; 3]), 0.32), [3., -1., 0.]);
        let exposed = (smooth((width - 69.) / 7.) * smooth((y - 1633.) / 13.)).max(opening);
        let pinna = add(skin, mul(add([folds; 3], tint), exposed));
        let lift = smooth((width - (70.3 + 0.07 * (y - 1630.))) / 3.5).max(opening);
        (mix(head, pinna, lift), hair_amount * (1. - lift))
    }
    pub fn shade(
        &self,
        part: &str,
        finish: &str,
        p: Point,
        grain: f64,
        coords: Option<([f64; 4], &Digits)>,
    ) -> Paint {
        let [x, y, z] = p;
        let dust = self.noise(p, 29.);
        let micro = self.noise(p, 5.);
        let mut variation = grain * 6. + micro * 6. + dust * 9.;
        let mut height = grain * 0.15 + micro * 0.15;
        let mut rough = 211.;
        let mut rgb = match finish {
            "desert" | "woodland" => {
                variation += 3. * (2.45 * (y + x + z)).sin();
                self.camouflage(p, finish == "desert")
            }
            "portrait" | "eye" | "ear" => {
                let (face, hair) = self.complexion(p, finish);
                rough = if finish == "eye" {
                    79.
                } else {
                    149. + 55. * hair
                };
                variation = grain * (2.7 + hair * 6.);
                height = grain * (0.034 + hair * 0.075);
                face
            }
            "flag" => flag(y, z),
            _ => {
                match finish {
                    "olive" | "web" | "sand" => {
                        variation += 7. * (2. * (x + y + z)).sin() + 3. * (0.9 * (x - y + z)).sin();
                        height += 0.09 * (2.5 * (x - y + z)).cos();
                    }
                    "lens" => {
                        rough = 45.;
                        variation = 17. * ((y - 1672.) / 36.).clamp(0., 1.) + grain * 0.6;
                        height *= 0.02;
                    }
                    "rib" => {
                        variation += 6. * (2.1 * x + z).sin();
                        height += 0.13 * (2.1 * x + z).sin();
                    }
                    "glass" => {
                        rough = 68.;
                        variation =
                            grain * 2.4 + dust * 6. + 18. * ((y - 1758.) / 28.).clamp(0., 1.);
                        height *= 0.04;
                    }
                    "buckle" | "rubber" | "rim" | "leather" => {
                        rough = 140.;
                        height *= 0.36;
                        variation *= 0.55;
                    }
                    "skin" => {
                        variation *= 0.55;
                        height *= 0.2;
                    }
                    _ => {}
                }
                self.palette[finish]
            }
        };
        if let Some((coords, digits)) = coords {
            let (colour, texture, folds) = hand::finish(p, coords, finish == "leather", digits);
            rgb = colour;
            rough = texture;
            height += folds;
        }
        let (thread, relief) = stitching(part, p);
        Paint {
            rgb: add(rgb, [variation + thread; 3]),
            rough,
            metal: if finish == "buckle" { 255. } else { 0. },
            height: height + relief,
        }
    }
}
fn flag(y: f64, z: f64) -> Point {
    let u = ((z - 10.) / 74. + 0.5).clamp(0., 1.);
    let v = ((y - 1388.) / 48. + 0.5).clamp(0., 1.);
    if !(0.035..=0.965).contains(&u) || !(0.05..=0.95).contains(&v) {
        [129., 105., 74.]
    } else if u > 0.56 && v > 0.46 {
        if (TAU * u * 15.).cos() * (TAU * v * 9.).cos() > 0.53 {
            [209., 192., 159.]
        } else {
            [65., 65., 63.]
        }
    } else if index(v * 13.).is_multiple_of(2) {
        [113., 74., 56.]
    } else {
        [208., 181., 141.]
    }
}
fn stitching(part: &str, [x, y, z]: Point) -> (f64, f64) {
    let (edge, along) = match part {
        "tape" => (((y - 1128. + 28.).rem_euclid(56.) - 28.).abs() - 9., x),
        "pack_lid" => (y - 1359. - 12. * (x / 69.5).powi(2), x),
        "pack" => ((x - 3. * ((y - 1274.) / 28.75).sin()).abs() - 71., y),
        "coat" => (y - 916., x),
        "goggle_band" => ((y - 1722. - 0.225 * (z - 15.)).abs() - 9., x + z),
        _ if part.starts_with("flap_") => (
            y - 1142. - 6. * x.signum() - 4. - 8. * ((x.abs() - 114.) / 53.).powi(2),
            x,
        ),
        _ if part.starts_with("cargo_flap") => (y - 772. - 5. * (z / 40.).sin(), z),
        _ if part.starts_with("cuff_") => ((y - 931.).abs() - 16., x + z),
        _ if part.starts_with("glove_") => ((y - 880.).abs() - 9., x + z),
        _ => return (0., 0.),
    };
    let seam = gauss(edge / 2.5);
    let stitch = gauss((edge - 2.) / 0.95) * f64::from((along * 1.22).sin() > -0.52);
    (43. * stitch - 31. * seam, 0.48 * stitch - 0.39 * seam)
}
