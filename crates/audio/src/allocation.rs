//! Plan replacement for a 32-slot stream without mutating the caller's
//! allocation until the device accepts the entire command batch.

#[derive(Clone, Copy)]
pub struct Occupant {
    pub group: u8,
    pub slots: u32,
    pub priority: f32,
}

/// Returns available slots and the subset reclaimed from displaced events.
/// Each event owns a whole mask. A group below its reservation can reclaim
/// borrowed voices regardless of the borrower's current score.
#[must_use]
pub fn allocate(
    active: &(impl Iterator<Item = Occupant> + Clone),
    reservations: &[usize],
    group: u8,
    priority: f32,
    width: u32,
) -> Option<(u32, u32)> {
    if !(1..=32).contains(&width) || !priority.is_finite() {
        return None;
    }
    let mut free = u32::MAX;
    let mut counts = [0usize; 256];
    let index = usize::from(group);
    let reserve = *reservations.get(index)?;
    for old in active.clone() {
        if old.slots == 0 || free & old.slots != old.slots || !old.priority.is_finite() {
            return None;
        }
        free &= !old.slots;
        reservations.get(usize::from(old.group))?;
        counts[usize::from(old.group)] += 1;
    }
    let mut stolen = 0;
    while free.count_ones() < width {
        let guaranteed = counts[index] < reserve;
        let victim = active
            .clone()
            .filter(|old| {
                if old.slots & stolen != 0 {
                    return false;
                }
                let i = usize::from(old.group);
                let spare = counts[i] > reservations[i];
                if guaranteed {
                    spare
                } else {
                    (spare || i == index) && old.priority < priority
                }
            })
            .min_by(|a, b| a.priority.total_cmp(&b.priority))?;
        counts[usize::from(victim.group)] -= 1;
        stolen |= victim.slots;
        free |= victim.slots;
    }
    Some((free, stolen))
}

#[test]
fn reclaims_whole_pairs_but_leaves_the_last_reserved_event() {
    let active = [
        Occupant {
            group: 0,
            slots: 3,
            priority: 2.,
        },
        Occupant {
            group: 0,
            slots: !3,
            priority: 5.,
        },
    ];
    assert_eq!(
        allocate(&active.iter().copied(), &[1, 1], 1, 1., 1),
        Some((3, 3))
    );
    assert_eq!(allocate(&active.iter().copied(), &[1, 1], 1, 1., 3), None);
}
