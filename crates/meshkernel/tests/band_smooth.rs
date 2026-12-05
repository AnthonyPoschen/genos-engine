#![allow(
    clippy::panic,
    reason = "a fixture that cannot be built has nothing to assert"
)]
//! Band-limited smoothing takes 12 mm streaks off a sphere and leaves a
//! 40 mm bump, a 3 mm crease and the sphere's own curve.

use std::f64::consts::{PI, TAU};

use genos_json::{parse, Value};
use genos_meshkernel::band_smooth::Band;
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

const RADIUS: f64 = 0.05;
const STREAK: f64 = 0.012;
const STREAK_DEPTH: f64 = 0.0005;
const BUMP_HEIGHT: f64 = 0.002;
const CREASE_DEPTH: f64 = 0.001;

/// Latitude (from the y axis) and azimuth of a point.
fn angles(p: [f64; 3]) -> (f64, f64) {
    let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    ((p[1] / r).asin(), p[2].atan2(p[0]))
}

fn radius(p: [f64; 3]) -> f64 {
    (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()
}

/// The radial offset of the three features at a point of the plain sphere.
fn relief(p: [f64; 3]) -> f64 {
    let (lat, az) = angles(p);
    let mut out = 0.0;
    // Streaks: vertical bands round the front half, fading out by 30°.
    if az > 0.0 && az < PI && lat.abs() < PI / 6.0 {
        let taper = (lat * 3.0).cos().powi(2) * (az.min(PI - az) * 4.0).min(1.0);
        out += STREAK_DEPTH * (TAU * RADIUS * az / STREAK).sin() * taper;
    }
    // A bump 40 mm across at the back.
    let back = [0.0, 0.0, -1.0];
    let along = ((p[0] * back[0] + p[1] * back[1] + p[2] * back[2]) / radius(p))
        .clamp(-1.0, 1.0)
        .acos()
        * RADIUS;
    let sigma = 0.040 / 2.355;
    out += BUMP_HEIGHT * (-along * along / (2.0 * sigma * sigma)).exp();
    // A crease 3 mm across round latitude -50°.
    let off = (lat + 50f64.to_radians()) * RADIUS;
    let sigma = 0.003 / 2.355;
    out -= CREASE_DEPTH * (-off * off / (2.0 * sigma * sigma)).exp();
    out
}

fn featured() -> Mesh {
    let mut mesh = primitives::uv_sphere(RADIUS, 320, 160).unwrap_or_else(|e| panic!("{e}"));
    for p in mesh.model.vertices.values_mut() {
        let r = radius(*p);
        let k = (r + relief(*p)) / r;
        *p = [p[0] * k, p[1] * k, p[2] * k];
    }
    mesh.selection.vertices = mesh.model.vertices.keys().copied().collect();
    mesh
}

/// The streak amplitude left: a least-squares sine/cosine fit at the streak
/// wavelength over the band's middle.
fn streak_amplitude(mesh: &Mesh) -> f64 {
    let (mut ss, mut sc, mut cc, mut sh, mut ch) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in mesh.model.vertices.values() {
        let (lat, az) = angles(*p);
        if lat.abs() > 0.15 || az < 0.5 || az > PI - 0.5 {
            continue;
        }
        let h = radius(*p) - RADIUS;
        let phase = TAU * RADIUS * az / STREAK;
        let (s, c) = phase.sin_cos();
        ss += s * s;
        sc += s * c;
        cc += c * c;
        sh += s * h;
        ch += c * h;
    }
    let det = ss * cc - sc * sc;
    let a = (sh * cc - ch * sc) / det;
    let b = (ch * ss - sh * sc) / det;
    a.hypot(b)
}

/// The radial offset at the vertex nearest a direction.
fn offset_toward(mesh: &Mesh, dir: [f64; 3]) -> f64 {
    let best = mesh
        .model
        .vertices
        .values()
        .max_by(|a, b| {
            let da = (a[0] * dir[0] + a[1] * dir[1] + a[2] * dir[2]) / radius(**a);
            let db = (b[0] * dir[0] + b[1] * dir[1] + b[2] * dir[2]) / radius(**b);
            da.total_cmp(&db)
        })
        .copied()
        .unwrap_or([RADIUS, 0.0, 0.0]);
    radius(best) - RADIUS
}

fn crease_bottom(mesh: &Mesh) -> f64 {
    let lat = -50f64.to_radians();
    offset_toward(
        mesh,
        [
            lat.cos() * (-2.0f64).cos(),
            lat.sin(),
            lat.cos() * (-2.0f64).sin(),
        ],
    )
}

/// The mean radial offset over a cap with no features.
fn plain_offset(mesh: &Mesh) -> f64 {
    let picked: Vec<f64> = mesh
        .model
        .vertices
        .values()
        .filter(|p| {
            let (lat, _) = angles(**p);
            lat > 1.2 && lat < 1.4
        })
        .map(|p| radius(*p) - RADIUS)
        .collect();
    let (sum, count) = picked
        .iter()
        .fold((0.0, 0.0), |(sum, count), h| (sum + h, count + 1.0));
    sum / f64::max(count, 1.0)
}

#[test]
fn twelve_mm_streaks_go_while_a_40_mm_bump_and_a_3_mm_crease_stay() {
    let mut mesh = featured();
    let streaks = streak_amplitude(&mesh);
    let bump = offset_toward(&mesh, [0.0, 0.0, -1.0]);
    let crease = crease_bottom(&mesh);
    assert!(
        streaks > 0.8 * STREAK_DEPTH,
        "the fixture has its streaks: {streaks}"
    );
    let done = mesh
        .band_smooth_selection(&Band {
            low: 0.006,
            high: 0.020,
            repeat: 4,
            strength: 1.0,
            keep: 0.5,
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(done.moved > 0, "{done:?}");
    let streaks_after = streak_amplitude(&mesh);
    let bump_after = offset_toward(&mesh, [0.0, 0.0, -1.0]);
    let crease_after = crease_bottom(&mesh);
    let plain_after = plain_offset(&mesh);
    println!("streaks {streaks:.6} -> {streaks_after:.6}, bump {bump:.6} -> {bump_after:.6}, crease {crease:.6} -> {crease_after:.6}, plain {plain_after:.7}");
    assert!(
        streaks_after < 0.2 * streaks,
        "streaks left: {streaks_after} of {streaks}"
    );
    assert!(
        bump_after > 0.85 * bump,
        "bump kept: {bump_after} of {bump}"
    );
    assert!(
        crease_after < 0.7 * crease,
        "crease kept: {crease_after} of {crease}"
    );
    assert!(
        plain_after.abs() < 0.00002,
        "the plain sphere moved {plain_after}"
    );
}

#[test]
fn laplacian_smoothing_to_the_same_scale_does_not_keep_the_crease() {
    // The control: what select_smooth by scale does to the same fixture.
    let mut mesh = featured();
    let crease = crease_bottom(&mesh);
    mesh.smooth_selection_to_scale(0.020, genos_meshkernel::SmoothMode::Taubin)
        .unwrap_or_else(|e| panic!("{e}"));
    let crease_after = crease_bottom(&mesh);
    assert!(crease_after > 0.7 * crease, "taubin by scale kept the crease ({crease_after} of {crease}); the band test proves nothing");
}

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("s", "agent", &parse(text).unwrap_or(Value::Null), None)
        .map(|v| v.get("reply").cloned().unwrap_or(v))
}

#[test]
fn bad_bands_are_refused_and_change_nothing() {
    let mut docs = Documents::new();
    docs.open("s", primitives::uv_sphere(0.05, 32, 16).unwrap_or_default())
        .ok();
    let none = go(
        &mut docs,
        r#"{"command":"select_band_smooth","low":0.006,"high":0.02}"#,
    )
    .err()
    .unwrap_or_default();
    assert!(none.contains("nothing is selected"), "{none}");
    for (text, says) in [
        (
            r#"{"command":"select_band_smooth","high":0.02}"#,
            "needs low and high",
        ),
        (
            r#"{"command":"select_band_smooth","low":0.02,"high":0.006}"#,
            "0 < low < high",
        ),
        (
            r#"{"command":"select_band_smooth","low":0.006,"high":0.02,"repeat":0}"#,
            "repeat is 1 to 20",
        ),
        (
            r#"{"command":"select_band_smooth","low":0.006,"high":0.02,"strength":2}"#,
            "strength is 0 to 1",
        ),
        (
            r#"{"command":"select_band_smooth","low":0.006,"high":0.02,"keep":-1}"#,
            "keep is 0",
        ),
    ] {
        let all =
            format!(r#"[{{"command":"select","by":"sphere","center":[0,0,0],"radius":1}},{text}]"#);
        let err = go(&mut docs, &all).err().unwrap_or_default();
        assert!(err.contains(says), "{text}: {err}");
    }
    assert_eq!(docs.revision("s"), Ok(1), "a refused band changes nothing");
    let ok = go(
        &mut docs,
        r#"[{"command":"select","by":"sphere","center":[0,0,0],"radius":1},{"command":"select_band_smooth","low":0.006,"high":0.02,"repeat":1}]"#,
    );
    assert!(ok.is_ok(), "{ok:?}");
}
