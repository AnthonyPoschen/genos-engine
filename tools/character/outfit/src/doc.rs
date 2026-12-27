use crate::{json, num, save, BTreeMap, Faces, Path, Result, Set, Value, Vec3};
#[derive(Default)]
pub struct Doc {
    pub points: Vec<Vec3>,
    pub faces: Faces,
    pub parts: Vec<Value>,
}
impl Doc {
    pub fn add(
        &mut self,
        name: &str,
        points: &[Vec3],
        faces: &[Vec<usize>],
        parent: Option<&str>,
        material: Option<&str>,
        color: Option<[f64; 3]>,
    ) {
        let offset = self.points.len();
        self.points.extend_from_slice(points);
        self.faces.extend(
            faces
                .iter()
                .map(|face| face.iter().map(|i| offset + i).collect::<Vec<_>>()),
        );
        if name.is_empty() {
            return;
        }
        let vertices: Set = faces.iter().flatten().map(|v| offset + v + 1).collect();
        self.parts.push(json!({"name":name,"parent":parent,"vertices":vertices,"relation":{"kind":"unique"},"color":color,"material":material}));
    }
    #[must_use]
    pub fn document(&self, key: &str) -> Value {
        let vertices: Vec<_> = self
            .points
            .iter()
            .enumerate()
            .map(|(i, v)| json!([i + 1, v.x, v.y, v.z]))
            .collect();
        let faces: Vec<_> = self
            .faces
            .iter()
            .enumerate()
            .map(|(i, f)| json!([i + 1, f.iter().map(|v| v + 1).collect::<Vec<_>>()]))
            .collect();
        let mesh = json!({"vertices":vertices,"faces":faces,"uvs":[],"objects":[],"bones":[],"weights":[],"correctives":[],"seams":[],"parts":self.parts,"part_seams":[],"selection":{"mode":"face","vertices":[],"edges":[],"faces":[]},"saved_selections":[],"slots":[],"references":[],"multires":null,"mask":[],"groups":{"list":[],"active":[],"live_mirror":null},"checkpoints":[],"current_checkpoint":null,"regions":[],"feature_lines":[],"subject":null,"texture":null,"clips":[],"next_vertex":self.points.len()+1,"next_face":self.faces.len()+1});
        json!({"format":"genos-mesh-document","version":1,"key":key,"skeleton":null,"anim":null,"clip_sets":[],"actions":[],"sockets":[],"mesh":mesh})
    }
    /// # Errors
    /// The output file cannot be created or written.
    pub fn write(&self, name: &str, path: impl AsRef<Path>) -> Result {
        let hash = genos_load::sha256(format!("soldier-v2-{name}").as_bytes());
        save(path, &self.document(&genos_load::hex(&hash)[..16]))
    }
}
#[must_use]
pub fn sphere(n: usize) -> (Vec<Vec3>, Faces) {
    let mut map = BTreeMap::new();
    let mut points = vec![];
    let mut faces = vec![];
    for axis in 0..3 {
        for sign in [n, 0] {
            let mut grid = vec![vec![0; n + 1]; n + 1];
            for (i, row) in grid.iter_mut().enumerate() {
                for (j, vertex) in row.iter_mut().enumerate() {
                    let mut key = [0; 3];
                    key[axis] = sign;
                    key[(axis + 1) % 3] = i;
                    key[(axis + 2) % 3] = j;
                    *vertex = *map.entry(key).or_insert_with(|| {
                        points.push(
                            Vec3::from_array(key.map(|v| -1. + 2. * num(v) / num(n))).normalize(),
                        );
                        points.len() - 1
                    });
                }
            }
            for i in 0..n {
                for j in 0..n {
                    let mut face = vec![
                        grid[i][j],
                        grid[i + 1][j],
                        grid[i + 1][j + 1],
                        grid[i][j + 1],
                    ];
                    if sign == 0 {
                        face.reverse();
                    }
                    faces.push(face);
                }
            }
        }
    }
    (points, faces)
}
#[must_use]
pub fn rounded_box(size: Vec3, n: usize, power: f64) -> (Vec<Vec3>, Faces) {
    let (mut pts, f) = sphere(n);
    for p in &mut pts {
        *p /= p.abs().max_element();
        if power > 0. {
            *p /= p.abs().powf(power).element_sum().powf(1. / power);
        }
        *p *= size * 0.5;
    }
    (pts, f)
}
#[must_use]
pub fn grid(nu: usize, nv: usize) -> Faces {
    let mut faces = vec![];
    for j in 0..nv {
        for i in 0..nu {
            let a = j * (nu + 1) + i;
            faces.push(vec![a, a + 1, a + nu + 2, a + nu + 1]);
        }
    }
    faces
}
pub fn wind(pts: &[Vec3], faces: &mut Faces, toward: Vec3) {
    let f = &faces[0];
    let normal = (pts[f[1]] - pts[f[0]]).cross(pts[f[3]] - pts[f[0]]);
    if normal.dot(toward) < 0. {
        for face in faces {
            face.reverse();
        }
    }
}
pub fn orient(pts: &[Vec3], faces: &mut Faces, toward: impl Fn(&[usize]) -> Vec3) {
    let sum: f64 = faces
        .iter()
        .map(|f| {
            (pts[f[1]] - pts[f[0]])
                .cross(pts[f[3]] - pts[f[0]])
                .dot(toward(f))
        })
        .sum();
    if sum <= 0. {
        for f in faces {
            f.reverse();
        }
    }
}
