//! Projection-independent mip demand for an immutable triangle list.

/// Lower bound on the longer screen-axis UV step, before dividing by a
/// conservative upper bound on projected pixels per object-space metre.
///
/// For the triangle's UV gradient J and its screen projection P, the shader
/// sees D = J P⁻¹. The longer column of D is at least ‖D‖F / √2. Since
/// ‖J‖F ≤ ‖D‖F ‖P‖₂, we can cache ‖J‖F / √2 in object space. This is the
/// RMS of the two singular values. It is exact for isotropic charts and
/// remains useful when only one UV axis varies. Atlas scaling must use the
/// smaller axis scale, and the projection bound must include model stretch.
///
/// Ignore collapsed triangles and constant UVs as in the screen sampler.
/// A tiny positive chart still participates: clamping it could drop a mip.
/// Return `None` for missing or unreliable data so the caller can sample.
pub(super) fn uv_per_metre(vertices: &[[f32; 3]], uv: &[[f32; 2]]) -> Option<f32> {
    if vertices.len() != uv.len() || !vertices.len().is_multiple_of(3) {
        return None;
    }
    let mut finest_squared = f64::INFINITY;
    for (positions, coords) in vertices
        .as_chunks::<3>()
        .0
        .iter()
        .zip(uv.as_chunks::<3>().0)
    {
        let [u, v] = coords[0].map(f64::from);
        let [du, dv] = [f64::from(coords[1][0]) - u, f64::from(coords[1][1]) - v];
        let [eu, ev] = [f64::from(coords[2][0]) - u, f64::from(coords[2][1]) - v];
        if du == 0. && dv == 0. && eu == 0. && ev == 0. {
            continue;
        }
        let edge = |p: [f32; 3]| {
            std::array::from_fn::<_, 3, _>(|i| f64::from(p[i]) - f64::from(positions[0][i]))
        };
        let a = edge(positions[1]);
        let b = edge(positions[2]);
        let area_squared = squared([
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]);
        if area_squared == 0. {
            continue;
        }
        // Avoid magnifying cancellation on almost collinear edges beyond
        // the precision of the final f32 bound.
        if area_squared < 1e-14 * squared(a) * squared(b) {
            return None;
        }
        // Rotating (du*b - eu*a) by 90° in the tangent plane and dividing
        // by double area yields grad U. Its length needs no rotation.
        let gradient = |d, e| squared(std::array::from_fn(|i| d * b[i] - e * a[i]));
        let density_squared = (gradient(du, eu) + gradient(dv, ev)) / (2. * area_squared);
        if !density_squared.is_finite() || density_squared <= 0. {
            return None;
        }
        finest_squared = finest_squared.min(density_squared);
    }
    if !finest_squared.is_finite() {
        return None;
    }
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "the streamer consumes f32; round down and reject an unusable bound"
    )]
    let density = (finest_squared.sqrt() as f32).next_down();
    (density > 0. && density.is_finite()).then_some(density)
}

fn squared([x, y, z]: [f64; 3]) -> f64 {
    x * x + y * y + z * z
}

#[cfg(test)]
mod tests {
    use super::uv_per_metre;

    const PLANE: [[f32; 3]; 3] = [[0.; 3], [1., 0., 0.], [0., 1., 0.]];
    const UNIT: [[f32; 2]; 3] = [[0.; 2], [1., 0.], [0., 1.]];

    #[test]
    fn tilted_and_mirrored_chart_preserves_density() {
        let vertices = [[3., 2., 5.], [3., 2., 7.], [3., 6., 6.]];
        let coords = [[2., 1.], [1., 1.], [1.5, 3.]];
        let got = uv_per_metre(&vertices, &coords);
        assert!(got.is_some_and(|d| d > 0.499_999 && d <= 0.5));
    }

    #[test]
    fn one_axis_and_sheared_maps_bound_the_longer_screen_step() {
        let strip = [[0.; 2], [3., 0.], [4., 0.]];
        let expected = 5. / 2_f32.sqrt();
        assert!(uv_per_metre(&PLANE, &strip).is_some_and(|d| d <= expected && d > expected - 1e-5));
        // P = [[2,1],[0,1]], bounded by ‖P‖F = √6.
        // D = [[1, -1],[0, 1]], so J = D P = [[2,0],[0,1]].
        let coords = [[0.; 2], [2., 0.], [0., 1.]];
        let got = uv_per_metre(&PLANE, &coords);
        assert!(got.is_some_and(|d| d > 1.58 && d / 6_f32.sqrt() <= 2_f32.sqrt()));
    }

    #[test]
    fn a_small_chart_controls_the_whole_draw_but_empty_faces_do_not() {
        let mut positions = PLANE.repeat(4);
        positions[9..].fill([1.; 3]);
        let mut uv = UNIT.repeat(4);
        uv[3..6].fill([0.5; 2]);
        uv[7][0] = 1e-8;
        uv[8][1] = 1e-8;
        let got = uv_per_metre(&positions, &uv);
        assert!(got.is_some_and(|d| d > 9.99e-9 && d <= 1e-8));
    }

    #[test]
    fn unusable_data_falls_back_to_sampling() {
        assert!(uv_per_metre(&[], &[]).is_none());
        assert!(uv_per_metre(&PLANE, &UNIT[..2]).is_none());
        assert!(uv_per_metre(&PLANE[..2], &UNIT[..2]).is_none());
        assert!(uv_per_metre(&PLANE, &[[0.; 2]; 3]).is_none());
        assert!(uv_per_metre(&[[0.; 3]; 3], &UNIT).is_none());
        let mut bad = PLANE;
        bad[1][2] = f32::INFINITY;
        assert!(uv_per_metre(&bad, &UNIT).is_none());
        bad[1] = [1e-10, 1., 0.];
        assert!(uv_per_metre(&bad, &UNIT).is_none());
        let mut broken = UNIT;
        broken[0][0] = f32::NAN;
        assert!(uv_per_metre(&PLANE, &broken).is_none());
    }
}
