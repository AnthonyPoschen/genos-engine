//! Clear-air optical approximation. The table separates diffuse illumination
//! from the solar disk and normalizes the direct beam to the authored noon sun.
use std::sync::OnceLock;

#[derive(Clone, Copy)]
pub(super) struct Light {
    pub direct: [f32; 3],
    pub diffuse: [f32; 3],
}

// Integrate an exponential shell around the terrain sphere. Using
// altitude = scale * u² resolves the dense air close to a grazing ray.
// Normalization makes a vertical ray exactly one air mass.
fn air_mass(h: f32, scale: f32) -> f32 {
    let r = genos_math::curvature::RADIUS_M;
    let mut slant = 0.;
    let mut vertical = 0.;
    for i in 0_u16..64 {
        let u = (f32::from(i) + 0.5) / 16.;
        let altitude = scale * u * u;
        let weight = u * (-u * u).exp();
        let projection = ((r * h).powi(2) + altitude * (2. * r + altitude)).sqrt();
        slant += weight * (r + altitude) / projection;
        vertical += weight;
    }
    (slant / vertical).max(1.)
}

fn paths(h: f32) -> [f32; 2] {
    [air_mass(h, 8000.), air_mass(h, 350.)]
}

// Effective vertical RGB optical depths. Approximate successive diffuse
// scattering orders by retaining half the scattered flux in the hemisphere.
fn evaluate(h: f32, aerosol: f32, [gas, mist]: [f32; 2], orders: usize) -> Light {
    let optical =
        [0.045, 0.098, 0.215].map(|m| (m + aerosol * 0.35, m * gas + aerosol * 0.35 * mist));
    let direct = optical.map(|(vertical, slant)| (h * 40.0).min(1.0) * (vertical - slant).exp());
    let diffuse = optical.map(|(vertical, slant)| {
        let gain = |tau: f32| {
            let scatter = 1.0 - (-tau).exp();
            let mut sum = 0.0;
            for _ in 0..orders {
                sum = scatter * (1.0 + 0.5 * sum);
            }
            sum
        };
        (0.065 + 0.935 * h) * gain(slant) / gain(vertical)
    });
    Light { direct, diffuse }
}

pub(super) fn lookup(h: f32, aerosol: f32) -> Light {
    const WIDTH: usize = 257;
    static TABLE: OnceLock<Vec<Light>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let columns: Vec<_> = (0_u16..=256)
            .map(|x| {
                let h = f32::from(x) / 256.;
                (h, paths(h))
            })
            .collect();
        (0_u16..=32)
            .flat_map(|y| {
                columns
                    .iter()
                    .map(move |&(h, path)| evaluate(h, f32::from(y) / 32., path, 8))
            })
            .collect()
    });
    let x = h.clamp(0., 1.) * 256.;
    let y = aerosol.clamp(0., 1.) * 32.;
    let index = |v: f32| usize::try_from(genos_math::floor_i32(f64::from(v))).unwrap_or_default();
    let i = index(x).min(255) + index(y).min(31) * WIDTH;
    let blend = |a: Light, b: Light, t| Light {
        direct: super::lerp3(a.direct, b.direct, t),
        diffuse: super::lerp3(a.diffuse, b.diffuse, t),
    };
    let row = |at: usize| blend(table[at], table[at + 1], x - (x.floor().min(255.)));
    let mut light = blend(row(i), row(i + WIDTH), y - y.floor().min(31.));
    if h < 0.0 {
        light.diffuse = super::lerp3(light.diffuse, [0.012, 0.023, 0.048], (-h * 6.).min(1.));
    }
    light
}

#[test]
fn table_tracks_unquantized_scattering() {
    for degrees in [5_f32, 20., 60., 90.] {
        for aerosol in [0., 0.18, 0.65, 1.] {
            let h = degrees.to_radians().sin();
            let actual = lookup(h, aerosol);
            let reference = evaluate(h, aerosol, paths(h), 64);
            for (x, y) in actual
                .direct
                .into_iter()
                .chain(actual.diffuse)
                .zip(reference.direct.into_iter().chain(reference.diffuse))
            {
                assert!((x - y).abs() < 0.003, "{degrees} {aerosol} {x} {y}");
            }
        }
    }
}
