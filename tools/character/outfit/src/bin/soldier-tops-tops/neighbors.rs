//! Preserve the legacy positive-integer set traversal when averaging offsets.
//! A different sum order changes positions by one ULP, enough for the downstream
//! armour rays to hit a different side of a triangle edge.
use genos_character_outfit::{edges, BTreeMap, Faces};

fn insert(slots: &mut [Option<usize>], id: usize) -> bool {
    let mask = slots.len() - 1;
    let mut perturb = id;
    let mut bucket = id & mask;
    loop {
        let end = if bucket + 9 <= mask {
            bucket + 9
        } else {
            bucket
        };
        for entry in &mut slots[bucket..=end] {
            if *entry == Some(id) {
                return false;
            }
            if entry.is_none() {
                *entry = Some(id);
                return true;
            }
        }
        perturb >>= 5;
        bucket = (5 * bucket + 1 + perturb) & mask;
    }
}

fn order(sequence: Vec<usize>) -> Vec<usize> {
    let mut slots = vec![None; 8];
    let mut count = 0;
    for id in sequence {
        if insert(&mut slots, id) {
            count += 1;
            if count * 5 >= (slots.len() - 1) * 3 {
                let mut larger = vec![None; (4 * count + 1usize).next_power_of_two()];
                for vertex in slots.into_iter().flatten() {
                    insert(&mut larger, vertex);
                }
                slots = larger;
            }
        }
    }
    slots.into_iter().flatten().collect()
}
pub fn adjacent(faces: &Faces) -> BTreeMap<usize, Vec<usize>> {
    let mut neighbors = BTreeMap::<usize, Vec<usize>>::new();
    for (i, j) in faces.iter().flat_map(|face| edges(face)) {
        neighbors.entry(i).or_default().push(j);
        neighbors.entry(j).or_default().push(i);
    }
    neighbors
        .into_iter()
        .map(|(i, ids)| (i, order(ids)))
        .collect()
}

#[test]
fn adjacent_vertices_follow_the_original_smoothing_order() {
    // Two fans with colliding indices, one large enough to grow the table.
    let faces = vec![
        vec![1, 9, 17],
        vec![1, 25, 33],
        vec![1, 9, 17],
        vec![2, 9, 17],
        vec![2, 25, 33],
        vec![2, 41, 49],
    ];
    let neighbors = adjacent(&faces);
    assert_eq!(neighbors[&1], [9, 33, 17, 25]);
    assert_eq!(neighbors[&2], [33, 9, 41, 17, 49, 25]);
}
