//! Aim down a sight in the mesh viewer (`docs/systems/scopes.md`).
//!
//! `viewer_view {"ads": {"sight": "primary" | "offset", "eye": [mm], "chart": m}}`
//! puts the eye on the worn optic's `sight_line` socket, eye relief behind it,
//! turns the weapon so the sight is upright (the offset sight's roll), and
//! draws the optic's lens (`genos_render::scope`). The camera stays upright at
//! `ADS_EYE` looking along -Z; the weapon is placed round it.

use std::path::Path;

use genos_editor_dock::AdsView;
use genos_render::scope::{LensOptic, LensPose, ReticleShape, ScopeKind, ScopeView};
use genos_scene::{Camera, ScopeSettings, Vec3};
use genos_weapons::optic::{Bore, Optic, OpticKind, SightFrame};

/// Where the viewer's eye stands while aiming.
pub(crate) const ADS_EYE: [f32; 3] = [0.0, 1.5, 0.0];

/// One resolved aim: the camera, the weapon's model matrix (before the
/// squeeze), the optic's lens, and what a probe reports.
pub(crate) struct Aim {
    pub camera_tan: f32,
    pub place: [f32; 16],
    pub scope: Option<ScopeView>,
    /// The chart's centre, right, up (world) and its half size, when asked for.
    pub chart: Option<(Vec3, Vec3, Vec3, f32)>,
    pub report: String,
}

fn f(v: f64) -> f32 {
    genos_math::f32_from_f64(v)
}

fn lens_optic(o: &Optic) -> Option<LensOptic> {
    let kind = match o.kind {
        OpticKind::Magnified => ScopeKind::Magnified,
        OpticKind::Reflex | OpticKind::Holographic => ScopeKind::Reflex,
        OpticKind::Iron => return None,
    };
    Some(LensOptic {
        kind,
        magnification: f(o.magnification),
        eye_relief: f(o.eye_relief),
        exit_pupil: f(o.exit_pupil_mm / 1000.0),
        true_field_deg: f(o.field_of_view_deg),
        lens_half: [f(o.lens_half[0]), f(o.lens_half[1])],
        cut: [f(o.cut[0]), f(o.cut[1])],
        reticle: ReticleShape::parse(&o.reticle.shape).ok()?,
        reticle_moa: f(o.reticle.size_moa),
        reticle_color: o.reticle.color.map(f),
        illumination: f(o.reticle.illumination),
        etched: o.reticle.etched,
        tint: o.tint.map(f),
        distortion: f(o.distortion),
        parallax_free: f(o.parallax_free_m),
    })
}

fn v3(v: Vec3) -> [f64; 3] {
    [f64::from(v.x), f64::from(v.y), f64::from(v.z)]
}

/// Resolve `ads` for the open document `doc`.
///
/// # Errors
/// No mechanism drives the document, no such sight, or its socket is missing.
pub(crate) fn resolve(doc: &str, ads: &AdsView, settings: &ScopeSettings, camera: &Camera) -> Result<Aim, String> {
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    let root = Path::new(&root);
    let mech = genos_scene_program::weapon_view::mechanism_named(doc, root)?;
    let sight = mech.sights.iter().find(|s| s.name == ads.sight).ok_or_else(|| {
        format!("{} has no sight {}; it has {}", mech.name, ads.sight, mech.sights.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "))
    })?;
    let (path, frame) = genos_scene_program::held::worn_socket(doc, &sight.slot, &sight.socket, root)?;
    let optic = mech.optic_for(&path);
    let line = SightFrame {
        origin: v3(frame.translation),
        axis: v3(frame.rotation.rotate(Vec3::Z)),
        up: v3(frame.rotation.rotate(Vec3::Y)),
    };
    let muzzle_name = mech.socket("muzzle").unwrap_or("muzzle");
    let muzzle = genos_scene_program::held::own_socket(doc, muzzle_name).map_or([0.0, 0.0, 0.5], |m| v3(m.translation));
    let bore = Bore { muzzle, dir: [0.0, 0.0, 1.0] };
    let relief = mech.eye_relief(sight, &path).ok_or_else(|| format!("{path}: no optic data and sight {} has no eye_relief", sight.name))?;
    let offset = ads.eye_mm.map(|v| f64::from(v) / 1000.0);
    let eye = line.eye(relief, offset);
    let base_tan = (ads.fov_deg.to_radians() * 0.5).tan();
    let lens = line.to_eye(eye, line.origin);
    let scope = optic.and_then(|o| {
        let aim = line.to_eye(eye, o.aim_point(&line, &bore));
        Some(ScopeView {
            optic: lens_optic(o)?,
            pose: LensPose { lens: lens.map(f), aim: aim.map(f) },
            base_tan,
            settings: *settings,
        })
    });
    let camera_tan = scope.as_ref().map_or(base_tan, ScopeView::render_tan);
    // The weapon's frame into the camera's: rows right, up, axis of the sight
    // (so the sight is upright), then the camera's basis at the eye.
    let (cr, cu, cf) = genos_render::scope::basis(camera);
    let rows = [line.right(), line.up, line.axis];
    let cam = [cr, cu, cf];
    let mut place = [0.0f32; 16];
    for col in 0..3 {
        for row in 0..3 {
            let mut v = 0.0f32;
            for k in 0..3 {
                let c = cam[k];
                let ck = [c.x, c.y, c.z][row];
                v += ck * f(rows[k][col]);
            }
            place[col * 4 + row] = v;
        }
    }
    let eye32 = eye.map(f);
    for row in 0..3 {
        let moved: f32 = (0..3).map(|c| place[c * 4 + row] * eye32[c]).sum();
        place[12 + row] = [camera.position.x, camera.position.y, camera.position.z][row] - moved;
    }
    place[15] = 1.0;
    let chart = ads.chart_m.map(|d| {
        let aim = scope.as_ref().map_or([0.0, 0.0, 1.0], |s| s.pose.aim);
        let dir = Vec3::new(aim[0], aim[1], aim[2]);
        let dir = dir / dir.length().max(1e-6);
        let world = cr * dir.x + cu * dir.y + cf * dir.z;
        (camera.position + world * d, cr, cu, d * 0.02)
    });
    let report = match &scope {
        Some(s) => {
            let r = s.reticle_at();
            format!(
                "ads sight={} optic={} doc={} kind={:?} magnification={:.2} eye_relief_m={:.4} eye_offset_mm={:?} lens_eye_m=[{:.4},{:.4},{:.4}] reticle_tan=[{:.6},{:.6}] base_tan={:.4} camera_tan={:.4} squeeze={:?}",
                sight.name,
                optic.map_or("none", |o| o.name.as_str()),
                path,
                s.optic.kind,
                s.magnification(),
                relief,
                ads.eye_mm,
                lens[0],
                lens[1],
                lens[2],
                r[0],
                r[1],
                base_tan,
                camera_tan,
                s.squeeze(camera_tan)
            )
        }
        None => format!("ads sight={} doc={} optic=none (iron or no data) eye_relief_m={relief:.4}", sight.name, path),
    };
    Ok(Aim { camera_tan, place, scope, chart, report })
}

/// The test chart: a white board with a black `#` and a centre dot, facing
/// the eye, `half` metres from its centre to an edge (two triangles a quad).
pub(crate) fn chart_mesh(centre: Vec3, right: Vec3, up: Vec3, half: f32) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let mut verts = Vec::new();
    let mut colors = Vec::new();
    let toward = right.cross(up) * (half * 0.02);
    let mut quad = |cx: f32, cy: f32, hx: f32, hy: f32, lift: f32, color: [f32; 3]| {
        let c = |x: f32, y: f32| {
            let p = centre + right * (cx + x) + up * (cy + y) + toward * lift;
            [p.x, p.y, p.z]
        };
        let (a, b, cc, d) = (c(-hx, -hy), c(hx, -hy), c(hx, hy), c(-hx, hy));
        for p in [a, b, cc, a, cc, d] {
            verts.push(p);
            colors.push(color);
        }
    };
    let white = [0.9, 0.9, 0.9];
    let black = [0.02, 0.02, 0.02];
    quad(0.0, 0.0, half, half, 0.0, white);
    let bar = half * 0.04;
    for at in [-0.35, 0.35] {
        quad(at * half, 0.0, bar, half * 0.8, 1.0, black);
        quad(0.0, at * half, half * 0.8, bar, 1.0, black);
    }
    quad(0.0, 0.0, half * 0.03, half * 0.03, 1.0, black);
    // Fine bars: five pairs, each a fifth of the last, along the top.
    let mut x = -0.7 * half;
    let mut w = half * 0.04;
    for _ in 0..4 {
        for k in 0..3 {
            quad(x + f32::from(u8::try_from(k).unwrap_or(0)) * w * 2.0, 0.62 * half, w * 0.5, half * 0.12, 1.0, black);
        }
        x += w * 7.0;
        w *= 0.5;
    }
    (verts, colors)
}
