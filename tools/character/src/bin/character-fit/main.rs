//! Offline mesh edits for the soldier. Lengths are metres unless labelled.
mod collar;
mod design;
mod face;
mod fit;
mod probe;
mod views;
mod weights;
use clap::Parser;
use genos_character::{
    layer_gaps::{load, tris, Mesh},
    Result, Vec3,
};
use num_traits::ToPrimitive;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(about)]
enum Action {
    /// Check layer gaps for a slot combination.
    LayerProbe(probe::Options),
    /// Check tears and exposed hidden faces for the worn kit.
    WearProbe(probe::Options),
    /// Drape a blouse collar over the neckline and refit kit.
    BlouseCollar {
        doc: PathBuf,
        out: PathBuf,
        #[arg(long, default_value = "genos-debug/soldier/rig5/collar")]
        work: PathBuf,
    },
    /// Replace the head, bridge the neck, transfer weights and record ear tuck.
    HeadRefit {
        doc: PathBuf,
        out: PathBuf,
        #[arg(long, default_value = "genos-debug/soldier/rig5/head")]
        work: PathBuf,
    },
    /// Blend carrier weights onto nearby skin and tops in place.
    UnderCarrier { doc: PathBuf },
    /// Rebuild the head cage from the reference tracing and editable measurements.
    Design {
        out: PathBuf,
        #[arg(
            long,
            default_value = "tools/character/head_template/measurements.json"
        )]
        measurements: PathBuf,
    },
    /// Apply a face field to a bare body and transfer it to clothing.
    Reshape {
        field: PathBuf,
        body: PathBuf,
        out: PathBuf,
        #[arg(value_names=["DOC","DEST"],num_args=0..)]
        pairs: Vec<PathBuf>,
    },
    /// Report nearest skin distances before and after a fit.
    LayerGaps { before: PathBuf, after: PathBuf },
    /// Write a comparison sheet of the face and neck.
    Clay {
        before: PathBuf,
        after: PathBuf,
        out: PathBuf,
        #[arg(long, default_value = "before | after")]
        label: String,
    },
    /// Render nine ear views in the given directory.
    EarViews {
        doc: PathBuf,
        out: PathBuf,
        label: String,
    },
    /// Trace a right-facing profile. Box is x0,y0,x1,y1 in photo pixels.
    TraceProfile {
        photo: PathBuf,
        bbox: String,
        threshold: f64,
        out: PathBuf,
    },
    /// Copy plate weights onto carrier panels in a JSON document in place.
    Panels {
        doc: PathBuf,
        #[arg(
            long,
            value_delimiter = ',',
            default_value = "carrier_front,carrier_back"
        )]
        parts: Vec<String>,
    },
    /// Update the shoulder socket on the bare body and tight tops in place.
    Pockets { doc: PathBuf },
    /// Smooth weights on connected part vertices in place.
    SmoothParts {
        doc: PathBuf,
        #[arg(long, value_delimiter = ',', required = true)]
        parts: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        hold: Vec<String>,
        #[arg(long, default_value_t = 20)]
        passes: usize,
        #[arg(long)]
        drop_arms: bool,
    },
    /// Transfer smooth skin weights to the waist in place.
    SmoothField {
        doc: PathBuf,
        #[arg(long,num_args=0..,default_value="waist")]
        region: Vec<String>,
        #[arg(long, default_value_t = 0.04)]
        sigma: f64,
    },
    /// Smooth crotch and seat weights in place.
    JointField {
        doc: PathBuf,
        #[arg(long, value_delimiter = ',', default_value = "crotch,seat")]
        zones: Vec<String>,
    },
    /// Write mirrored seat flexion strokes. Box is x0,x1,y0,y1,z0,z1.
    SeatSpec {
        doc: PathBuf,
        out: PathBuf,
        #[arg(long, default_value_t = 0.012)]
        lift: f64,
        #[arg(long, default_value_t = 0.)]
        back: f64,
        #[arg(long, default_value_t = 0.07)]
        radius: f64,
        #[arg(
            long = "box",
            value_delimiter = ',',
            default_value = "0.02,0.17,0.80,0.875,-0.2,-0.06"
        )]
        bounds: Vec<f64>,
    },
}
fn main() -> Result<()> {
    match Action::parse() {
        Action::LayerProbe(options) => options.run(false),
        Action::WearProbe(options) => options.run(true),
        Action::BlouseCollar { doc, out, work } => collar::build(&doc, &out, &work),
        Action::HeadRefit { doc, out, work } => fit::head(&doc, &out, &work),
        Action::UnderCarrier { doc } => weights::under(&doc),
        Action::Design { out, measurements } => design::write(&out, &measurements),
        Action::Reshape {
            field,
            body,
            out,
            pairs,
        } => face::reshape(&field, &body, &out, &pairs),
        Action::LayerGaps { before, after } => face::gaps(&before, &after),
        Action::Clay {
            before,
            after,
            out,
            label,
        } => views::clay(&before, &after, &out, &label),
        Action::EarViews { doc, out, label } => views::ear(&doc, &out, &label),
        Action::TraceProfile {
            photo,
            bbox,
            threshold,
            out,
        } => views::trace(
            &photo,
            bbox.split(',')
                .map(str::parse)
                .collect::<std::result::Result<Vec<usize>, _>>()?
                .try_into()
                .map_err(|_| "expected four pixel coordinates")?,
            threshold,
            &out,
        ),
        Action::Panels { doc, parts } => weights::panels(&doc, &parts),
        Action::Pockets { doc } => weights::pockets(&doc),
        Action::SmoothParts {
            doc,
            parts,
            hold,
            passes,
            drop_arms,
        } => weights::smooth_parts(&doc, &parts, &hold, passes, drop_arms),
        Action::SmoothField { doc, region, sigma } => weights::field(&doc, &region, Some(sigma)),
        Action::JointField { doc, zones } => weights::field(&doc, &zones, None),
        Action::SeatSpec {
            doc,
            out,
            lift,
            back,
            radius,
            bounds,
        } => weights::seat(
            &doc,
            &out,
            lift,
            back,
            radius,
            bounds
                .try_into()
                .map_err(|_| "expected six box coordinates")?,
        ),
    }
}

fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn save(path: &Path, doc: &Value) -> Result<()> {
    Ok(fs::write(path, serde_json::to_vec(doc)?)?)
}
fn number(n: usize) -> f64 {
    n.to_f64().unwrap_or_default()
}
fn smooth(value: f64) -> f64 {
    let t = value.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn normals(mesh: &Mesh) -> Vec<Vec3> {
    let mut sums = vec![Vec3::ZERO; mesh.pos.len()];
    for tri in tris(&mesh.faces) {
        let [a, b, c] = tri.map(|i| mesh.pos[i]);
        let direction = (b - a).cross(c - a);
        for i in tri {
            sums[i] += direction;
        }
    }
    sums.into_iter().map(Vec3::normalize_or_zero).collect()
}
fn neighbors(mesh: &Mesh) -> Vec<BTreeSet<usize>> {
    let mut links = vec![BTreeSet::new(); mesh.pos.len()];
    for face in &mesh.faces {
        for (&i, &j) in face.iter().zip(face.iter().cycle().skip(1)) {
            links[i].insert(j);
            links[j].insert(i);
        }
    }
    links
}
fn move_points(doc: &mut Value, points: &[Vec3]) -> Result<()> {
    for (vertex, p) in doc["mesh"]["vertices"]
        .as_array_mut()
        .ok_or("missing vertices")?
        .iter_mut()
        .zip(points)
    {
        for i in 0..3 {
            vertex[i + 1] = p[i].into();
        }
    }
    Ok(())
}

struct Tree(Vec<(usize, Vec3)>);
impl Tree {
    fn new(mesh: &Mesh, indices: impl IntoIterator<Item = usize>) -> Self {
        Self::from_points(indices.into_iter().map(|i| (i, mesh.pos[i])).collect())
    }
    fn from_points(mut data: Vec<(usize, Vec3)>) -> Self {
        fn build(items: &mut [(usize, Vec3)], axis: usize) {
            if items.len() < 2 {
                return;
            }
            let (left, _, right) = items
                .select_nth_unstable_by(items.len() / 2, |a, b| a.1[axis].total_cmp(&b.1[axis]));
            build(left, (axis + 1) % 3);
            build(right, (axis + 1) % 3);
        }
        build(&mut data, 0);
        Self(data)
    }
    fn nearest(&self, p: Vec3, count: usize) -> Vec<(f64, usize)> {
        fn visit(
            items: &[(usize, Vec3)],
            axis: usize,
            p: Vec3,
            count: usize,
            hits: &mut Vec<(f64, usize)>,
        ) {
            if items.is_empty() {
                return;
            }
            let (left, rest) = items.split_at(items.len() / 2);
            let (id, point) = rest[0];
            let delta = p[axis] - point[axis];
            let (near, far) = if delta < 0. {
                (left, &rest[1..])
            } else {
                (&rest[1..], left)
            };
            visit(near, (axis + 1) % 3, p, count, hits);
            let distance = p.distance_squared(point);
            let pos = hits.partition_point(|v| *v < (distance, id));
            if pos < count {
                hits.insert(pos, (distance, id));
                hits.truncate(count);
            }
            if hits.len() < count || delta * delta <= hits[count - 1].0 {
                visit(far, (axis + 1) % 3, p, count, hits);
            }
        }
        let mut hits = vec![];
        visit(&self.0, 0, p, count, &mut hits);
        hits
    }
}
