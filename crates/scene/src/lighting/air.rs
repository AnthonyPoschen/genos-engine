//! Clear-air optical approximation. The table separates diffuse illumination
//! from the solar disk and normalizes the direct beam to the authored noon sun.
use std::sync::OnceLock;

#[derive(Clone, Copy)]
pub(super) struct Light {
    pub direct: [f32; 3],
    pub diffuse: [f32; 3],
}

// Effective vertical RGB optical depths. Approximate successive diffuse
// scattering orders by retaining half the scattered flux in the hemisphere.
fn evaluate(h: f32, aerosol: f32, orders: usize) -> Light {
    let path = (1.002 / (h * h + 0.004).sqrt()).max(1.0);
    let optical = [0.045, 0.098, 0.215].map(|m| m + aerosol * 0.35);
    let direct = optical.map(|tau| (h * 40.0).min(1.0) * (-(path - 1.0) * tau).exp());
    let diffuse = optical.map(|tau| {
        let gain = |distance: f32| {
            let scatter = 1.0 - (-distance * tau).exp();
            let mut sum = 0.0;
            for _ in 0..orders {
                sum = scatter * (1.0 + 0.5 * sum);
            }
            sum
        };
        (0.065 + 0.935 * h) * gain(path) / gain(1.0)
    });
    Light { direct, diffuse }
}

pub(super) fn lookup(h: f32, aerosol: f32) -> Light {
    const WIDTH: usize = 257;
    static TABLE: OnceLock<Vec<Light>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        (0_u16..=32)
            .flat_map(|y| {
                (0_u16..=256).map(move |x| evaluate(f32::from(x) / 256.0, f32::from(y) / 32.0, 8))
            })
            .collect()
    });
    let x = h.clamp(0., 1.) * 256.;
    let y = aerosol.clamp(0., 1.) * 32.;
    let i = (x as usize).min(255) + (y as usize).min(31) * WIDTH;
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
            let reference = evaluate(h, aerosol, 64);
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
