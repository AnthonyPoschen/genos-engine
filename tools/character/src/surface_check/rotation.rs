//! Closest proper rotation of the neighbourhood. The largest eigenvector
//! of Horn's symmetric quaternion matrix minimises squared edge error.
use crate::{Mat3, Quat, Vec3};
pub fn align(covariance: Mat3) -> Quat {
    let [x, y, z] = covariance.to_cols_array_2d().map(Vec3::from_array);
    let mut matrix = [
        [x.x - y.y - z.z, x.y + y.x, x.z + z.x, y.z - z.y],
        [x.y + y.x, y.y - z.z - x.x, y.z + z.y, z.x - x.z],
        [x.z + z.x, y.z + z.y, z.z - x.x - y.y, x.y - y.x],
        [y.z - z.y, z.x - x.z, x.y - y.x, x.x + y.y + z.z],
    ];
    let mut vectors = [[0.; 4]; 4];
    for (i, v) in vectors.iter_mut().enumerate() {
        v[i] = 1.;
    }
    for _ in 0..10 {
        let mut changed = false;
        for i in 0..3 {
            for j in i + 1..4 {
                let off = matrix[i][j];
                if off.abs() < 1e-16 {
                    continue;
                }
                changed = true;
                let cot = (matrix[j][j] - matrix[i][i]) / (2. * off);
                let t = cot.signum() / (cot.abs() + cot.hypot(1.));
                let cosine = 1. / t.hypot(1.);
                let sine = t * cosine;
                let rotate = |row: &mut [f64; 4]| {
                    (row[i], row[j]) = (
                        cosine * row[i] - sine * row[j],
                        sine * row[i] + cosine * row[j],
                    );
                };
                for row in &mut matrix {
                    rotate(row);
                }
                for k in 0..4 {
                    (matrix[i][k], matrix[j][k]) = (
                        cosine * matrix[i][k] - sine * matrix[j][k],
                        sine * matrix[i][k] + cosine * matrix[j][k],
                    );
                }
                for row in &mut vectors {
                    rotate(row);
                }
            }
        }
        if !changed {
            break;
        }
    }
    let k = (0..4)
        .max_by(|&a, &b| matrix[a][a].total_cmp(&matrix[b][b]))
        .unwrap_or_default();
    Quat::from_array(vectors.map(|v| v[k]))
}
#[test]
fn neighbourhood_follows_a_rigid_turn() {
    let q = Quat::from_axis_angle(Vec3::new(1., 2., 3.).normalize(), 2.8);
    let m = Mat3::from_quat(q) * Mat3::from_diagonal(Vec3::new(1., 4., 0.));
    assert!(q.dot(align(m)).abs() > 1. - 1e-10);
}
