//! The band check on a real fault: a forehead patch from head round r5-2,
//! where rows of strokes left wide stripes, must fail; the same patch
//! smoothed to the band scale, and a plain ball, must pass. The check is
//! opt-in and scoped: it only runs inside `surface_quality`.

use genos_meshkernel::surface_quality::{Profile, Scope};
use genos_meshkernel::{Mesh, Model, SmoothMode};

fn patch() -> Mesh {
    let text = include_str!("fixtures/h2-r5-2-forehead.obj");
    let mut model = Model::default();
    let (mut v, mut f) = (0_u64, 0_u64);
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("v") => {
                let p: Vec<f64> = parts.filter_map(|x| x.parse().ok()).collect();
                v += 1;
                model.vertices.insert(v, [p[0], p[1], p[2]]);
            }
            Some("f") => {
                f += 1;
                model
                    .faces
                    .insert(f, parts.filter_map(|x| x.parse().ok()).collect());
            }
            _ => {}
        }
    }
    Mesh::from_model(model)
}

fn organic() -> Profile {
    Profile::named("organic").unwrap_or_else(|_| Profile {
        name: String::new(),
        rough_degrees: 0.0,
        p95_degrees: 0.0,
        max_ridges: 0,
        max_crescents: 0,
        max_bumps: 0,
        lines_allowed: false,
        band_p95_degrees: 0.0,
        max_bands: 0,
    })
}

#[test]
fn the_r5_2_forehead_bands_fail_and_the_smoothed_patch_passes() {
    let banded = patch().surface_quality(&organic(), &Scope::default());
    assert!(!banded.pass, "{banded:?}");
    assert!(banded.bands > 0, "a banded region is named: {banded:?}");
    assert!(banded.faults.iter().any(|f| f.kind == "band"));

    let mut smooth = patch();
    smooth.selection.vertices = smooth.model.vertices.keys().copied().collect();
    let scale = banded.band_scale;
    assert!(smooth
        .smooth_selection_to_scale(scale, SmoothMode::Taubin)
        .is_ok());
    let after = smooth.surface_quality(&organic(), &Scope::default());
    assert_eq!(after.bands, 0, "{after:?}");
    assert!(
        after.band_p95_degrees < 0.5 * banded.band_p95_degrees,
        "{after:?}"
    );
}

#[test]
fn the_band_check_is_parameterised_and_scoped() {
    let mut lenient = organic();
    lenient.max_bands = usize::MAX;
    lenient.band_p95_degrees = 90.0;
    let report = patch().surface_quality(&lenient, &Scope::default());
    assert_eq!(report.bands, 0, "a looser threshold finds no bands");
    let mut hard = organic();
    hard.lines_allowed = true;
    let report = patch().surface_quality(&hard, &Scope::default());
    assert!(
        report.faults.iter().all(|f| f.kind != "band"),
        "line-allowing profiles skip bands"
    );
    let mesh = patch();
    let corner: std::collections::BTreeSet<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[0] > 0.05 && p[1] < 0.01)
        .map(|(v, _)| *v)
        .collect();
    let scoped = mesh.surface_quality(
        &organic(),
        &Scope {
            only: Some(corner),
            ..Scope::default()
        },
    );
    assert_eq!(
        scoped.bands, 0,
        "a scope outside the stripes sees none: {scoped:?}"
    );
}
