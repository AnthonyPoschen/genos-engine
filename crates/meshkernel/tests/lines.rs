//! Flat line renders: our own meshes drawn as concept-style line art, to
//! stand in for drawings as matched references and controls.

use std::collections::BTreeSet;

use genos_meshkernel::grade::corpus::{load_manifest, Entry};
use genos_meshkernel::grade::lines::{LineImage, Style};
use genos_meshkernel::primitives;

/// Runs of ink along row `y`.
fn runs(img: &LineImage, y: usize) -> usize {
    (0..img.width)
        .filter(|x| img.at(*x, y) && (*x == 0 || !img.at(x - 1, y)))
        .count()
}

fn inked(img: &LineImage) -> usize {
    img.ink.iter().filter(|i| **i).count()
}

#[test]
fn a_box_seen_square_on_is_its_outline_and_turned_shows_its_edges() {
    let cube = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let front = cube.line_render(
        &cube.frame(&BTreeSet::new(), 0.0, 0.0),
        256,
        Style::default(),
    );
    let mid = front.height / 2;
    assert_eq!(runs(&front, mid), 2, "outline only, flat face blank");
    let turned = cube.line_render(
        &cube.frame(&BTreeSet::new(), 35.0, 20.0),
        256,
        Style::default(),
    );
    assert!(
        runs(&turned, mid) >= 3,
        "the near vertical edge reads as a crease"
    );
}

#[test]
fn a_smooth_ball_is_one_ring() {
    let ball = primitives::uv_sphere(1.0, 64, 48).unwrap_or_default();
    let img = ball.line_render(
        &ball.frame(&BTreeSet::new(), 0.0, 0.0),
        256,
        Style::default(),
    );
    let mid = img.height / 2;
    assert_eq!(runs(&img, mid), 2);
    // A ring of about pi × diameter pixels, a little thick.
    let ring = inked(&img);
    assert!(ring > 300 && ring < 3000, "{ring}");
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test reads the corpus folder outside the repo and writes renders where asked"
)]
fn saved() -> (Vec<Entry>, Option<String>) {
    let root = std::env::var("GENOS_EVAL_CORPUS").unwrap_or_else(|_| "/workspace/ge-eval".into());
    let entries = load_manifest(
        include_str!("corpus/heads.json"),
        std::path::Path::new(&root),
    )
    .map_or_else(|_| Vec::new(), |(e, _)| e);
    (entries, std::env::var("GENOS_EVAL_OUT").ok())
}

/// Front and side line renders of each saved head, as matched references:
/// the same drawing a concept artist would hand over, from a mesh whose
/// faults are labelled.
#[test]
fn saved_heads_render_as_line_drawings() {
    let (entries, out) = saved();
    for e in &entries {
        for (view, yaw) in [("front", 0.0), ("side", 90.0)] {
            let img = e.mesh.line_render(
                &e.mesh.frame(&BTreeSet::new(), yaw, 0.0),
                512,
                Style::default(),
            );
            let ink = inked(&img);
            assert!(ink > 500, "{} {view}: {ink} ink pixels", e.id);
            if let Some(dir) = &out {
                write(dir, &format!("lines-{}-{view}.png", e.id), &img.png());
            }
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test writes its renders where the caller asks"
)]
fn write(dir: &str, name: &str, bytes: &[u8]) {
    let _ = std::fs::write(std::path::Path::new(dir).join(name), bytes);
}
