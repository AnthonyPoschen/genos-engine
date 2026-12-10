//! A loaded document never hands out an id that it already uses.

use genos_meshkernel::Mesh;

#[test]
fn a_document_whose_counter_is_below_its_ids_gives_a_new_vertex_a_fresh_id() {
    let mut mesh = Mesh::new();
    let ids: Vec<u64> = (0..3).map(|i| mesh.add_vertex([f64::from(i), 0.0, 0.0])).collect();
    let text = mesh.save_text();
    // An outside JSON edit left the counter at the first id (the soldier's
    // tops stage left next_vertex at 221,137 under ids to 223,700).
    let stale = text.replacen(&format!("\"next_vertex\":{}", ids[2] + 1), "\"next_vertex\":1", 1);
    assert_ne!(stale, text, "the test edits the saved counter");
    let mut loaded = Mesh::load_text(&stale).unwrap_or_default();
    let fresh = loaded.add_vertex([9.0, 0.0, 0.0]);
    assert!(!ids.contains(&fresh), "new vertex {fresh} reuses an id in {ids:?}");
}
