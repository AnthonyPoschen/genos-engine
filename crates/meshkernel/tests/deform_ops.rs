//! Blender batch 5, deform and sculpt on the selection.

use genos_meshkernel::deform_ops::Brush;
use genos_meshkernel::primitives;
use genos_meshkernel::select::{Mode, SetOp};
use genos_meshkernel::Mesh;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn pick(mesh: &mut Mesh, keep: impl Fn(u64, [f64; 3]) -> bool) {
    let (v, e, f) = mesh.by_vertex(keep, false);
    mesh.apply_selection(SetOp::Set, v, e, f);
}

#[test]
fn shrinkwrap_lays_a_loose_shirt_on_the_body() {
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let body: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    let shirt = mesh.append(&primitives::cuboid([2.4, 2.4, 2.4]).unwrap_or_default());
    assert!(mesh.add_part("body", None, &body, &[]).is_ok());
    mesh.set_select_mode(Mode::Vertex);
    let ids = shirt.added_vertices.clone();
    pick(&mut mesh, |id, _| ids.contains(&id));
    assert_eq!(mesh.shrinkwrap("body", 0.01).unwrap_or(0), 8);
    for v in &shirt.added_vertices {
        let p = mesh.model.vertices[v];
        let far = p.iter().map(|c| c.abs()).fold(0.0, f64::max);
        assert!(
            near(far, 1.01),
            "each corner sits 1 cm off the body, got {far}"
        );
    }
}

#[test]
fn to_sphere_puts_a_box_on_its_mean_radius() {
    let mut mesh = primitives::cuboid([2.0, 2.0, 4.0]).unwrap_or_default();
    pick(&mut mesh, |_, _| true);
    assert!(mesh.to_sphere(1.0).is_ok());
    let radii: Vec<f64> = mesh
        .model
        .vertices
        .values()
        .map(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt())
        .collect();
    assert!(radii.windows(2).all(|w| near(w[0], w[1])));
}

#[test]
fn shear_leans_the_top_one_way_and_the_bottom_the_other() {
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    pick(&mut mesh, |_, _| true);
    assert!(mesh.shear(0.5, [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]).is_ok());
    for p in mesh.model.vertices.values() {
        let expected = if p[1] > 0.0 { [-0.5, 1.5] } else { [-1.5, 0.5] };
        assert!(near(p[0], expected[0]) || near(p[0], expected[1]));
    }
}

#[test]
fn randomize_repeats_for_a_seed_and_stays_in_range() {
    let run = |seed: u64| {
        let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
        pick(&mut mesh, |_, _| true);
        assert!(mesh.randomize(0.1, seed).is_ok());
        mesh
    };
    assert_eq!(run(7), run(7));
    assert_ne!(run(7), run(8));
    assert!(run(7)
        .model
        .vertices
        .values()
        .all(|p| p.iter().all(|c| c.abs() <= 1.1 + 1e-12)));
}

#[test]
fn array_stacks_copies_at_the_offset() {
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let (v, e, f) = mesh.by_normal([0.0, 1.0, 0.0], 10.0);
    mesh.apply_selection(SetOp::Set, v, e, f);
    assert!(mesh.array_selection(3, [0.0, 1.0, 0.0]).is_ok());
    assert_eq!(mesh.model.faces.len(), 9);
    assert_eq!(mesh.selection.faces.len(), 3);
    let (lo, hi) = mesh.inspect_selection().bounds.unwrap_or_default();
    assert!(near(lo[1], 2.0) && near(hi[1], 4.0));
}

#[test]
fn inflate_raises_the_pole_by_the_strength() {
    let mut mesh = primitives::uv_sphere(1.0, 16, 8).unwrap_or_default();
    let touched = mesh
        .brush(Brush::Inflate, [0.0, 1.0, 0.0], 0.5, 0.1, [0.0; 3])
        .unwrap_or(0);
    assert!(touched > 1);
    let top = mesh
        .model
        .vertices
        .values()
        .map(|p| p[1])
        .fold(f64::MIN, f64::max);
    assert!(near(top, 1.1));
}

#[test]
fn flatten_presses_a_spike_toward_its_neighbours() {
    let mut mesh = primitives::grid(4.0, 4.0, 4, 4).unwrap_or_default();
    mesh.set_select_mode(Mode::Vertex);
    pick(&mut mesh, |_, p| near(p[0], 0.0) && near(p[2], 0.0));
    assert!(mesh.move_selection([0.0, 1.0, 0.0], None).is_ok());
    pick(&mut mesh, |_, _| true);
    assert!(mesh
        .brush(Brush::Flatten, [0.0, 1.0, 0.0], 1.5, 1.5, [0.0; 3])
        .is_ok());
    let spike = mesh
        .model
        .vertices
        .values()
        .find(|p| near(p[0], 0.0) && near(p[2], 0.0))
        .map_or(f64::NAN, |p| p[1]);
    assert!(spike < 0.5, "the spike is pressed down, now {spike}");
}

#[test]
fn grab_moves_the_centre_fully_and_the_rim_not_at_all() {
    let mut mesh = primitives::grid(4.0, 4.0, 4, 4).unwrap_or_default();
    assert!(mesh
        .brush(Brush::Grab, [0.0, 0.0, 0.0], 2.0, 0.0, [0.0, 0.3, 0.0])
        .is_ok());
    let at = |x: f64, z: f64| {
        mesh.model
            .vertices
            .values()
            .find(|p| near(p[0], x) && near(p[2], z))
            .map_or(f64::NAN, |p| p[1])
    };
    assert!(near(at(0.0, 0.0), 0.3));
    assert!(
        near(at(1.0, 0.0), 0.15),
        "smooth falloff is one half at half the radius"
    );
    assert!(near(at(2.0, 0.0), 0.0));
}

#[test]
fn crease_cuts_a_groove_below_the_surface() {
    let mut mesh = primitives::grid(4.0, 4.0, 8, 8).unwrap_or_default();
    assert!(mesh
        .brush(Brush::Crease, [0.0, 0.0, 0.0], 1.0, 0.1, [0.0; 3])
        .is_ok());
    let low = mesh
        .model
        .vertices
        .values()
        .map(|p| p[1])
        .fold(f64::MAX, f64::min);
    assert!(near(low, -0.1), "the centre presses in by the strength");
}

#[test]
fn smooth_brush_pulls_a_spike_down() {
    let mut mesh = primitives::grid(4.0, 4.0, 4, 4).unwrap_or_default();
    mesh.set_select_mode(Mode::Vertex);
    pick(&mut mesh, |_, p| near(p[0], 0.0) && near(p[2], 0.0));
    assert!(mesh.move_selection([0.0, 1.0, 0.0], None).is_ok());
    pick(&mut mesh, |_, _| true);
    assert!(mesh
        .brush(Brush::Smooth, [0.0, 1.0, 0.0], 0.5, 1.0, [0.0; 3])
        .is_ok());
    let spike = mesh
        .model
        .vertices
        .values()
        .find(|p| near(p[0], 0.0) && near(p[2], 0.0))
        .map_or(f64::NAN, |p| p[1]);
    assert!(
        near(spike, 0.0),
        "only the spike is under the brush, at full weight"
    );
}

#[test]
fn every_brush_kind_parses_by_name() {
    for name in [
        "inflate", "flatten", "pinch", "draw", "grab", "crease", "smooth",
    ] {
        assert!(Brush::parse(name).is_ok(), "{name}");
    }
    assert!(Brush::parse("scrape").is_err());
}
