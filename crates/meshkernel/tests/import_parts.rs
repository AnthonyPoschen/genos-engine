//! Copying named parts from another saved document.

use genos_meshkernel::{primitives, Mesh};

fn source() -> Mesh {
    let mut m = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let ids: Vec<u64> = m.model.vertices.keys().copied().collect();
    assert!(m.add_part("box", None, &ids, &[]).is_ok());
    let Ok(text) = Mesh::load_text(&m.save_text()) else { return Mesh::new() };
    text
}

#[test]
fn a_part_comes_over_with_its_faces_and_name() {
    let from = source();
    let mut into = primitives::uv_sphere(0.5, 8, 6).unwrap_or_default();
    let (v0, f0) = (into.model.vertices.len(), into.model.faces.len());
    let done = into.import_parts(&from, &["box".to_owned()]);
    assert!(done.as_ref().is_ok_and(|d| d == &vec![("box".to_owned(), 8, 6)]), "{done:?}");
    assert_eq!(into.model.vertices.len(), v0 + 8);
    assert_eq!(into.model.faces.len(), f0 + 6);
    assert_eq!(into.part_vertices("box", false).map_or(0, |s| s.len()), 8);
}

#[test]
fn a_missing_or_taken_name_copies_nothing() {
    let from = source();
    let mut into = Mesh::new();
    assert!(into.import_parts(&from, &["box".to_owned(), "lid".to_owned()]).is_err());
    assert!(into.model.vertices.is_empty());
    assert!(into.import_parts(&from, &["box".to_owned()]).is_ok());
    assert!(into.import_parts(&from, &["box".to_owned()]).is_err());
}
