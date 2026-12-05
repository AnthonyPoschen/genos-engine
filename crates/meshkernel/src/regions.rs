//! Working one region at a time against a reference. A region names a part
//! of the subject (the lips, an engine nacelle, a hatch), where it is, how to
//! look at it, which crop of which reference image shows it, and an
//! inventory of the details that reference shows there: each one `todo`,
//! `wrong` or `reads`, with a note. The inventory is saved with the document,
//! so a pass can tick details off and the next pass sees what is left.
//! `focus` renders the region alone (faces outside it are left out so
//! nothing in front hides it) beside its reference crop, in one image.

use genos_json::{array, float, object, string, Value};

use crate::shade::Camera;
use crate::vec3::{length, sub};
use crate::Mesh;

/// How a detail reads against the reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Todo,
    Wrong,
    Reads,
}

impl Status {
    /// # Errors
    /// Not todo, wrong or reads.
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "todo" => Ok(Self::Todo),
            "wrong" => Ok(Self::Wrong),
            "reads" => Ok(Self::Reads),
            other => Err(format!("status is todo, wrong or reads, not {other}")),
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Wrong => "wrong",
            Self::Reads => "reads",
        }
    }
}

/// One detail the reference shows in a region.
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub name: String,
    pub status: Status,
    pub note: String,
}

/// A line to draw over a focus image, in the region's `[right, up]`:
/// points, whether it closes back to its start, and its colour.
pub type Mark = (Vec<[f64; 2]>, bool, [u8; 3]);

/// Text to write over a focus image at a `[right, up]` position (its
/// top-left corner), `scale` pixels per font pixel.
#[derive(Clone, Debug)]
pub struct Label {
    pub text: String,
    pub at: [f64; 2],
    pub colour: [u8; 3],
    pub scale: usize,
}

/// A region of the subject and what its reference shows there.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub center: [f64; 3],
    pub radius: f64,
    pub yaw: f64,
    pub pitch: f64,
    /// An image file, and the crop of it showing this region as fractions
    /// `[left, top, right, bottom]` of its width and height.
    pub reference: Option<String>,
    pub crop: [f64; 4],
    pub details: Vec<Detail>,
    /// Named points on the reference, in the image's own pixels: the nose
    /// tip, the chin, a corner. Stored once with the region and read by
    /// any check that names a part of the outline.
    pub landmarks: std::collections::BTreeMap<String, [f64; 2]>,
    /// The reference outline kept with the region (`outline_extract` with
    /// `store`), so every later `outline_deviation`, `outline_fit` or
    /// `conform_warp` on this region measures against the same points.
    pub outline: Option<StoredOutline>,
}

/// An outline kept with a region, and how it was made.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredOutline {
    /// Outline points in the reference image's own pixels.
    pub points: Vec<[f64; 2]>,
    /// The `outline_extract` settings that made it (threshold, blur, open,
    /// simplify, seed, crop, erase, add), echoed so the setup can be rerun.
    pub extract: Value,
    /// `[min right, min up, max right, max up]` view boxes that
    /// `outline_deviation` leaves out unless the call gives its own `ignore`.
    pub ignore: Vec<[f64; 4]>,
}

impl StoredOutline {
    fn value(&self) -> Value {
        let pair = |p: &[f64; 2]| array(vec![float(p[0]), float(p[1])]);
        object([
            ("points", array(self.points.iter().map(pair).collect())),
            ("extract", self.extract.clone()),
            (
                "ignore",
                array(
                    self.ignore
                        .iter()
                        .map(|b| array(b.iter().map(|c| float(*c)).collect()))
                        .collect(),
                ),
            ),
        ])
    }

    fn from_value(v: &Value) -> Option<Self> {
        let nums = |item: &Value| -> Vec<f64> {
            item.as_array()
                .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect())
        };
        let points = v
            .get("points")?
            .as_array()?
            .iter()
            .filter_map(|p| match nums(p)[..] {
                [x, y] => Some([x, y]),
                _ => None,
            })
            .collect();
        let ignore = v
            .get("ignore")
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |l| {
                l.iter()
                    .filter_map(|item| match nums(item)[..] {
                        [x0, y0, x1, y1] => Some([x0, y0, x1, y1]),
                        _ => None,
                    })
                    .collect()
            });
        Some(Self {
            points,
            extract: v.get("extract").cloned().unwrap_or(Value::Null),
            ignore,
        })
    }
}

impl Region {
    /// The checklist as JSON: name, status and note per detail, and counts.
    #[must_use]
    pub fn checklist(&self) -> Value {
        let count = |s: Status| {
            genos_json::int(
                i64::try_from(self.details.iter().filter(|d| d.status == s).count()).unwrap_or(0),
            )
        };
        object([
            (
                "details",
                array(
                    self.details
                        .iter()
                        .map(|d| {
                            object([
                                ("name", string(&d.name)),
                                ("status", string(d.status.name())),
                                ("note", string(&d.note)),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("todo", count(Status::Todo)),
            ("wrong", count(Status::Wrong)),
            ("reads", count(Status::Reads)),
        ])
    }

    fn value(&self, name: &str) -> Value {
        let v3 = |p: [f64; 3]| array(p.iter().map(|c| float(*c)).collect());
        object([
            ("name", string(name)),
            ("center", v3(self.center)),
            ("radius", float(self.radius)),
            ("yaw", float(self.yaw)),
            ("pitch", float(self.pitch)),
            (
                "reference",
                self.reference.as_deref().map_or(Value::Null, string),
            ),
            ("crop", array(self.crop.iter().map(|c| float(*c)).collect())),
            (
                "landmarks",
                Value::Object(
                    self.landmarks
                        .iter()
                        .map(|(n, p)| (n.clone(), array(vec![float(p[0]), float(p[1])])))
                        .collect(),
                ),
            ),
            ("checklist", self.checklist()),
            (
                "outline",
                self.outline
                    .as_ref()
                    .map_or(Value::Null, StoredOutline::value),
            ),
        ])
    }
}

/// Every region as saved.
#[must_use]
pub fn regions_value(mesh: &Mesh) -> Value {
    array(mesh.regions.iter().map(|(n, r)| r.value(n)).collect())
}

/// Regions from a save; files saved before regions have none.
///
/// # Errors
/// A region entry is malformed.
pub fn regions_from(value: &Value, mesh: &mut Mesh) -> Result<(), String> {
    let Some(list) = value.get("regions").and_then(Value::as_array) else {
        return Ok(());
    };
    for r in list {
        let name = r
            .get("name")
            .and_then(Value::as_str)
            .ok_or("a region needs a name")?
            .to_owned();
        let nums = |key: &str| -> Vec<f64> {
            r.get(key)
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect())
        };
        let (c, crop) = (nums("center"), nums("crop"));
        let details = r
            .get("checklist")
            .and_then(|c| c.get("details"))
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |list| {
                list.iter()
                    .filter_map(|d| {
                        Some(Detail {
                            name: d.get("name")?.as_str()?.to_owned(),
                            status: Status::parse(d.get("status")?.as_str()?).ok()?,
                            note: d
                                .get("note")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                        })
                    })
                    .collect()
            });
        mesh.regions.insert(
            name,
            Region {
                center: [
                    c.first().copied().unwrap_or(0.0),
                    c.get(1).copied().unwrap_or(0.0),
                    c.get(2).copied().unwrap_or(0.0),
                ],
                radius: r.get("radius").and_then(Value::as_f64).unwrap_or(0.0),
                yaw: r.get("yaw").and_then(Value::as_f64).unwrap_or(0.0),
                pitch: r.get("pitch").and_then(Value::as_f64).unwrap_or(0.0),
                reference: r
                    .get("reference")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                crop: if crop.len() == 4 {
                    [crop[0], crop[1], crop[2], crop[3]]
                } else {
                    [0.0, 0.0, 1.0, 1.0]
                },
                details,
                landmarks: r
                    .get("landmarks")
                    .and_then(|v| {
                        if let Value::Object(p) = v {
                            Some(p)
                        } else {
                            None
                        }
                    })
                    .map_or_else(std::collections::BTreeMap::new, |pairs| {
                        pairs
                            .iter()
                            .filter_map(|(n, p)| {
                                let xy: Vec<f64> =
                                    p.as_array()?.iter().filter_map(Value::as_f64).collect();
                                Some((n.clone(), [*xy.first()?, *xy.get(1)?]))
                            })
                            .collect()
                    }),
                outline: r.get("outline").and_then(StoredOutline::from_value),
            },
        );
    }
    Ok(())
}

/// What `focus` looks at.
pub struct Focus {
    pub center: [f64; 3],
    pub radius: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub size: usize,
    pub isolate: bool,
    pub reference: Option<String>,
    pub crop: [f64; 4],
}

impl Mesh {
    /// Render the region (alone when `isolate`) and, beside it, the
    /// reference crop scaled into a square of the same size. Returns PNG bytes.
    ///
    /// # Errors
    /// A radius not above 0, a bad crop, or a reference that won't read.
    pub fn focus_png(&self, spec: &Focus) -> Result<Vec<u8>, String> {
        self.focus_png_marked(spec, &[])
    }

    /// As [`Mesh::focus_png`], with `lines` drawn over both halves: a
    /// traced outline over the render and over the reference it came from.
    ///
    /// # Errors
    /// As [`Mesh::focus_png`].
    pub fn focus_png_marked(&self, spec: &Focus, lines: &[Mark]) -> Result<Vec<u8>, String> {
        self.focus_png_annotated(spec, lines, 0, &[])
    }

    /// As [`Mesh::focus_png_marked`], with lines `half_width` pixels either
    /// side of their centre (0 is one pixel) and `labels` written over both
    /// halves in the built-in bitmap font.
    ///
    /// # Errors
    /// As [`Mesh::focus_png`].
    pub fn focus_png_annotated(
        &self,
        spec: &Focus,
        lines: &[Mark],
        half_width: usize,
        labels: &[Label],
    ) -> Result<Vec<u8>, String> {
        if !(spec.radius > 0.0 && spec.radius.is_finite()) {
            return Err("focus needs a radius above 0".into());
        }
        let [left, top, right, bottom] = spec.crop;
        if !(0.0 <= left
            && left < right
            && right <= 1.0
            && 0.0 <= top
            && top < bottom
            && bottom <= 1.0)
        {
            return Err(
                "crop is [left, top, right, bottom] as fractions, left < right, top < bottom"
                    .into(),
            );
        }
        let camera = Camera {
            yaw: spec.yaw,
            pitch: spec.pitch,
            center: spec.center,
            extent: spec.radius,
        };
        let shaded = if spec.isolate {
            let mut alone = self.clone();
            let reach = spec.radius * 1.5;
            let near = |v: &u64| {
                self.model
                    .vertices
                    .get(v)
                    .is_some_and(|p| length(sub(*p, spec.center)) <= reach)
            };
            alone
                .model
                .faces
                .retain(|_, corners| corners.iter().any(near));
            alone.shade(&camera, spec.size, false)
        } else {
            self.shade(&camera, spec.size, false)
        };
        let side = spec.size;
        let mut rgb = vec![30_u8; side * 2 * side * 3];
        let drawn = shaded.rgb(false);
        for row in 0..side {
            for col in 0..side {
                let from = (row * side + col) * 3;
                let to = (row * 2 * side + col) * 3;
                rgb[to..to + 3].copy_from_slice(&drawn[from..from + 3]);
            }
        }
        if let Some(path) = &spec.reference {
            let bytes = std::fs::read(path).map_err(|e| format!("could not read {path}: {e}"))?;
            let image = genos_load::decode_image(&bytes).map_err(|e| format!("{path}: {e:?}"))?;
            let (wide, high) = (f64::from(image.width), f64::from(image.height));
            let (cw, ch) = ((right - left) * wide, (bottom - top) * high);
            let fit = (cw.max(ch)) / f64::from(u32::try_from(side).unwrap_or(1));
            let n_f = f64::from(u32::try_from(side).unwrap_or(1));
            let (ox, oy) = ((n_f - cw / fit) / 2.0, (n_f - ch / fit) / 2.0);
            for row in 0..side {
                for col in 0..side {
                    let (xf, yf) = (
                        f64::from(u32::try_from(col).unwrap_or(0)),
                        f64::from(u32::try_from(row).unwrap_or(0)),
                    );
                    let (sx, sy) = (left * wide + (xf - ox) * fit, top * high + (yf - oy) * fit);
                    if sx < left * wide
                        || sy < top * high
                        || sx >= right * wide
                        || sy >= bottom * high
                    {
                        continue;
                    }
                    let px = (0..image.width)
                        .rev()
                        .find(|p| f64::from(*p) <= sx)
                        .unwrap_or(0);
                    let py = (0..image.height)
                        .rev()
                        .find(|p| f64::from(*p) <= sy)
                        .unwrap_or(0);
                    if let Some([pr, pg, pb, _]) = image.pixel(px, py) {
                        let to = (row * 2 * side + side + col) * 3;
                        rgb[to..to + 3].copy_from_slice(&[pr, pg, pb]);
                    }
                }
            }
        }
        draw_lines(&mut rgb, side, spec.radius, lines, half_width);
        draw_labels(&mut rgb, side, spec.radius, labels);
        Ok(crate::raster::png(&rgb, 2 * side, side))
    }

    /// The edge whose midpoint is nearest `point`, as its two vertex ids.
    #[must_use]
    pub fn edge_nearest(&self, point: [f64; 3]) -> Option<[u64; 2]> {
        let at = |v: &u64| self.model.vertices.get(v).copied().unwrap_or([f64::MAX; 3]);
        let mut best: Option<(f64, [u64; 2])> = None;
        for c in self.model.faces.values() {
            for i in 0..c.len() {
                let (a, b) = (c[i], c[(i + 1) % c.len()]);
                let gap = length(sub(crate::vec3::lerp(at(&a), at(&b), 0.5), point));
                if best.is_none_or(|(g, _)| gap < g) {
                    best = Some((gap, [a, b]));
                }
            }
        }
        best.map(|(_, e)| e)
    }

    /// How many vertices lie within `radius` of `center`, and the mean length
    /// of the edges between them: the detail scale the region can hold.
    #[must_use]
    pub fn edge_stats_near(&self, center: [f64; 3], radius: f64) -> (usize, f64) {
        let inside = |v: &u64| {
            self.model
                .vertices
                .get(v)
                .is_some_and(|p| length(sub(*p, center)) <= radius)
        };
        let count = self.model.vertices.keys().filter(|v| inside(v)).count();
        let (mut total, mut edges) = (0.0, 0_u32);
        for c in self.model.faces.values() {
            for i in 0..c.len() {
                let (a, b) = (c[i], c[(i + 1) % c.len()]);
                if a < b && inside(&a) && inside(&b) {
                    if let (Some(p), Some(q)) =
                        (self.model.vertices.get(&a), self.model.vertices.get(&b))
                    {
                        total += length(sub(*p, *q));
                        edges += 1;
                    }
                }
            }
        }
        (
            count,
            if edges == 0 {
                0.0
            } else {
                total / f64::from(edges)
            },
        )
    }
}

/// Draw `lines` (in a view of half-size `radius`) in red over both halves
/// of a side-by-side image of two `side`-pixel squares.
/// Write each label over both halves of the two-panel image, kept inside
/// its half so it is never cut off.
fn draw_labels(rgb: &mut [u8], side: usize, radius: f64, labels: &[Label]) {
    let n_f = f64::from(u32::try_from(side).unwrap_or(1));
    for label in labels {
        let [w, h] = crate::bitmap_font::text_size(&label.text, label.scale);
        let (px, py) = (
            f64::midpoint(label.at[0] / radius, 1.0) * n_f,
            f64::midpoint(1.0, -label.at[1] / radius) * n_f,
        );
        let wide = f64::from(u32::try_from(w).unwrap_or(0));
        let high = f64::from(u32::try_from(h).unwrap_or(0));
        let x = px.clamp(1.0, (n_f - wide - 1.0).max(1.0));
        let y = py.clamp(1.0, (n_f - high - 1.0).max(1.0));
        for half in [0_usize, side] {
            let (Some(cx), Some(cy)) = (to_pixel(x), to_pixel(y)) else {
                continue;
            };
            let style = crate::bitmap_font::Style {
                scale: label.scale,
                colour: label.colour,
                backing: Some([0, 0, 0]),
            };
            crate::bitmap_font::draw_text(
                rgb,
                2 * side,
                side,
                [
                    isize::try_from(cx + half).unwrap_or(0),
                    isize::try_from(cy).unwrap_or(0),
                ],
                &label.text,
                style,
            );
        }
    }
}

fn to_pixel(v: f64) -> Option<usize> {
    (0..=65_535_u32)
        .rev()
        .find(|k| f64::from(*k) <= v)
        .and_then(|k| usize::try_from(k).ok())
}

fn draw_lines(rgb: &mut [u8], side: usize, radius: f64, lines: &[Mark], half_width: usize) {
    for (line, closed, colour) in lines {
        let mut pts = line.clone();
        if *closed && !line.is_empty() {
            pts.push(line[0]);
        }
        let n_f = f64::from(u32::try_from(side).unwrap_or(1));
        let pix = |p: [f64; 2]| {
            [
                f64::midpoint(p[0] / radius, 1.0) * n_f,
                f64::midpoint(1.0, -p[1] / radius) * n_f,
            ]
        };
        let cell = |v: f64| {
            (0..side)
                .rev()
                .find(|c| f64::from(u32::try_from(*c).unwrap_or(0)) <= v)
                .unwrap_or(0)
        };
        for w in pts.windows(2) {
            let (from, to) = (pix(w[0]), pix(w[1]));
            let steps = (to[0] - from[0])
                .abs()
                .max((to[1] - from[1]).abs())
                .ceil()
                .max(1.0);
            let mut step = 0.0;
            while step <= steps {
                let at = [
                    from[0] + (to[0] - from[0]) * step / steps,
                    from[1] + (to[1] - from[1]) * step / steps,
                ];
                step += 1.0;
                if at[0] < 0.0 || at[1] < 0.0 || at[0] >= n_f || at[1] >= n_f {
                    continue;
                }
                let (col, row) = (cell(at[0]), cell(at[1]));
                for dy in 0..=2 * half_width {
                    for dx in 0..=2 * half_width {
                        let (c, r) = (col + dx, row + dy);
                        if c < half_width
                            || r < half_width
                            || c - half_width >= side
                            || r - half_width >= side
                        {
                            continue;
                        }
                        let (c, r) = (c - half_width, r - half_width);
                        for half in [0, side] {
                            let index = (r * 2 * side + half + c) * 3;
                            rgb[index..index + 3].copy_from_slice(colour);
                        }
                    }
                }
            }
        }
    }
}
