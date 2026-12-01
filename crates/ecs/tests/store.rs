//! Store behavior: handles, queries, ticks, and one-component deltas.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_ecs::{
    push_u32, read_u32, Component, ComponentDelta, DecodeError, SceneHandle, StoreError, World,
};
use genos_load::{sha256, AssetId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Health(u32);

impl Component for Health {
    fn component_name() -> &'static str {
        "health"
    }

    fn encode(&self, out: &mut Vec<u8>) {
        push_u32(out, self.0);
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut input = bytes;
        let value = read_u32(&mut input)?;
        if !input.is_empty() {
            return Err(DecodeError::Trailing);
        }
        Ok(Self(value))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Position(u32);

impl Component for Position {
    fn component_name() -> &'static str {
        "position"
    }

    fn encode(&self, out: &mut Vec<u8>) {
        push_u32(out, self.0);
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut input = bytes;
        let value = read_u32(&mut input)?;
        if !input.is_empty() {
            return Err(DecodeError::Trailing);
        }
        Ok(Self(value))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Outfit {
    mesh: AssetId,
}

impl Component for Outfit {
    fn component_name() -> &'static str {
        "outfit"
    }

    fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.mesh);
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        if bytes.len() != 32 {
            return Err(DecodeError::Truncated);
        }
        let mut mesh = [0; 32];
        mesh.copy_from_slice(bytes);
        Ok(Self { mesh })
    }
}

fn spawn_health(world: &mut World, value: u32) -> SceneHandle {
    world.spawn_with(Health(value)).expect("spawn")
}

#[test]
fn the_first_handle_reads_back_the_component() {
    let mut world = World::new();
    let handle = spawn_health(&mut world, 4);
    assert_eq!(handle.index(), 0);
    assert_eq!(handle.generation(), 1);
    assert_eq!(world.get::<Health>(handle).expect("health").0, 4);
    world.audit().expect("audit");
}

#[test]
fn despawn_makes_the_handle_stale_and_the_lowest_index_is_reused() {
    let mut world = World::new();
    let first = spawn_health(&mut world, 1);
    let second = spawn_health(&mut world, 2);
    world.despawn(first).expect("despawn");
    let err = world.insert(first, Health(9)).expect_err("stale");
    assert!(matches!(err, genos_ecs::StoreError::Stale));
    assert_eq!(world.stats().stale_rejects, 1);
    assert!(world.get::<Health>(first).is_none());
    world.despawn(second).expect("despawn second");
    let reused = spawn_health(&mut world, 3);
    assert_eq!(reused.index(), 0, "the lowest free index is reused");
    assert_eq!(reused.generation(), 2);
    assert!(world.get::<Health>(first).is_none());
    assert_eq!(world.get::<Health>(reused).expect("reused").0, 3);
    world.audit().expect("audit");
}

#[test]
fn a_free_middle_index_is_taken_before_a_new_one() {
    let mut world = World::new();
    let first = spawn_health(&mut world, 1);
    let second = spawn_health(&mut world, 2);
    world.despawn(second).expect("despawn");
    let reused = spawn_health(&mut world, 3);
    assert_eq!(reused.index(), second.index());
    assert_eq!(reused.generation(), 2);
    assert_eq!(world.get::<Health>(first).expect("first").0, 1);
    world.audit().expect("audit");
}

#[test]
fn a_pair_query_skips_objects_missing_either_component() {
    let mut world = World::new();
    let health_only = spawn_health(&mut world, 1);
    let both = spawn_health(&mut world, 2);
    world.insert(both, Position(8)).expect("position");
    let position_only = world.spawn_with(Position(9)).expect("position only");
    let mut pairs = Vec::new();
    world.for_each_pair::<Health, Position>(|handle, health, position| {
        pairs.push((handle, health.0, position.0));
    });
    assert_eq!(pairs, vec![(both, 2, 8)]);
    assert!(world.get::<Position>(health_only).is_none());
    assert!(world.get::<Health>(position_only).is_none());
    assert_eq!(world.handles_with::<Health>(), vec![health_only, both]);
    world.audit().expect("audit");
}

#[test]
fn editing_one_component_emits_only_that_delta() {
    let mut world = World::new();
    let handle = spawn_health(&mut world, 1);
    world.insert(handle, Position(4)).expect("position");
    let position_tick = world.tick_of::<Position>(handle).expect("tick");
    let cursor = world.clock();
    {
        let mut health = world.get_mut::<Health>(handle).expect("health");
        health.0 = 5;
    }
    let deltas = world.changes_since(cursor);
    assert_eq!(deltas.len(), 1);
    assert_eq!(deltas[0].component, "health");
    assert_eq!(deltas[0].handle, handle);
    assert_eq!(deltas[0].bytes, Health(5).to_bytes());
    assert_eq!(world.tick_of::<Position>(handle), Some(position_tick));
    assert_eq!(world.changes_since(world.clock()).len(), 0);
}

#[test]
fn a_read_does_not_advance_the_component_tick() {
    let mut world = World::new();
    let handle = spawn_health(&mut world, 1);
    let tick = world.tick_of::<Health>(handle).expect("tick");
    let cursor = world.clock();
    let _ = world.get::<Health>(handle);
    {
        let health = world.get_mut::<Health>(handle).expect("health");
        let _ = health.0;
    }
    assert_eq!(world.tick_of::<Health>(handle), Some(tick));
    assert_eq!(world.clock(), cursor);
    assert_eq!(world.changes_since(cursor).len(), 0);
}

#[test]
fn an_outfit_asset_change_is_a_32_byte_delta() {
    let coat = sha256(b"coat");
    let hat = sha256(b"hat");
    assert_eq!(coat.len(), 32);
    let mut world = World::new();
    let handle = world.spawn_with(Outfit { mesh: coat }).expect("spawn");
    world.insert(handle, Health(1)).expect("health");
    let cursor = world.clock();
    world.insert(handle, Outfit { mesh: hat }).expect("hat");
    let deltas = world.changes_since(cursor);
    assert_eq!(deltas.len(), 1);
    assert_eq!(deltas[0].component, "outfit");
    assert_eq!(deltas[0].bytes, hat);
    assert_ne!(deltas[0].bytes, coat);
    let mut replica = World::new();
    replica.register::<Outfit>().expect("register");
    let copied = replica.spawn().expect("replica");
    assert_eq!(copied, handle);
    replica.apply_delta(&deltas[0]).expect("apply");
    assert_eq!(replica.get::<Outfit>(copied).expect("outfit").mesh, hat);
}

#[test]
fn a_stale_delta_and_a_bad_payload_are_refused() {
    let mut world = World::new();
    world.register::<Health>().expect("register");
    let handle = spawn_health(&mut world, 1);
    let delta = world.changes_since(0).into_iter().next().expect("delta");
    world.despawn(handle).expect("despawn");
    let err = world.apply_delta(&delta).expect_err("stale");
    assert!(matches!(err, genos_ecs::StoreError::Stale));
    let live = spawn_health(&mut world, 2);
    let mut bad = delta;
    bad.handle = live;
    bad.bytes = vec![1, 2];
    let err = world.apply_delta(&bad).expect_err("decode");
    assert!(matches!(err, genos_ecs::StoreError::Decode));
    assert_eq!(world.get::<Health>(live).expect("unchanged").0, 2);
}

#[test]
fn removing_a_component_drops_it_from_the_query_and_keeps_the_other() {
    let mut world = World::new();
    let handle = spawn_health(&mut world, 6);
    world.insert(handle, Position(7)).expect("position");
    let removed = world.remove::<Health>(handle).expect("remove");
    assert_eq!(removed, Health(6));
    assert!(world.get::<Health>(handle).is_none());
    assert_eq!(world.get::<Position>(handle).expect("position").0, 7);
    assert!(world.alive(handle));
    world.audit().expect("audit");
}

#[test]
fn a_clone_does_not_share_later_writes() {
    let mut world = World::new();
    let handle = spawn_health(&mut world, 1);
    let mut copy = world.clone();
    copy.insert(handle, Health(9)).expect("copy");
    assert_eq!(world.get::<Health>(handle).expect("original").0, 1);
    assert_eq!(copy.get::<Health>(handle).expect("copy").0, 9);
}

#[test]
fn wide_column_visits_every_row() {
    let mut world = World::new();
    for value in 0..4096u32 {
        spawn_health(&mut world, value);
    }
    let mut count = 0u32;
    let mut sum = 0u64;
    world.for_each::<Health>(|_, health| {
        count += 1;
        sum += u64::from(health.0);
    });
    assert_eq!(count, 4096);
    assert_eq!(sum, 4095 * 4096 / 2);
    world.audit().expect("audit");
}

#[test]
fn a_cursor_from_clock_sees_the_next_write_and_keeps_older_ones() {
    let mut world = World::new();
    let handle = spawn_health(&mut world, 1);
    let cursor = world.clock();
    world.insert(handle, Position(9)).expect("position");
    let edit = world.changes_since(cursor);
    assert_eq!(edit.len(), 1);
    assert_eq!(edit[0].component, "position");
    let both = world.changes_since(0);
    assert_eq!(both.len(), 2, "an older unsent write was skipped");
    assert!(both.iter().any(|delta| delta.component == "health"));
    assert!(both.iter().any(|delta| delta.component == "position"));
    assert_eq!(world.changes_since(world.clock()).len(), 0);
}

#[test]
fn a_peek_does_not_change_the_tick_a_later_write_stores() {
    fn tick_after_edit(peek: bool) -> u32 {
        let mut world = World::new();
        let handle = spawn_health(&mut world, 1);
        if peek {
            let guard = world.get_mut::<Health>(handle).expect("peek");
            let _ = guard.0;
        }
        world.insert(handle, Health(2)).expect("edit");
        world.tick_of::<Health>(handle).expect("tick")
    }
    assert_eq!(tick_after_edit(false), tick_after_edit(true));
}

#[test]
fn a_follower_drops_a_removed_component_and_a_despawned_object() {
    let mut source = World::new();
    let handle = spawn_health(&mut source, 1);
    source.insert(handle, Position(2)).expect("position");
    let cursor = source.clock();
    source.remove::<Health>(handle).expect("remove");
    let removed = source.changes_since(cursor);
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].component, "health");
    assert_eq!(removed[0].bytes.len(), 0);

    let mut follower = World::new();
    follower.register::<Health>().expect("health");
    follower.register::<Position>().expect("position");
    let copied = follower.spawn_with(Health(1)).expect("spawn");
    follower.insert(copied, Position(2)).expect("position");
    assert_eq!(copied, handle);
    let before = follower.clock();
    follower.apply_delta(&removed[0]).expect("apply removal");
    assert!(follower.get::<Health>(copied).is_none());
    assert_eq!(follower.get::<Position>(copied).expect("position").0, 2);
    assert!(follower.alive(copied));
    assert_eq!(
        follower
            .changes_since(before)
            .iter()
            .filter(|delta| delta.bytes.is_empty())
            .count(),
        0,
        "applied removal was echoed"
    );

    let cursor = source.clock();
    source.despawn(handle).expect("despawn");
    let gone = source.changes_since(cursor);
    assert!(gone.iter().any(|delta| {
        delta.handle == handle && delta.component.is_empty() && delta.bytes.is_empty()
    }));
    let before = follower.clock();
    apply_batch(&mut follower, &gone).expect("apply despawn");
    assert!(!follower.alive(copied));
    assert_eq!(
        follower
            .changes_since(before)
            .iter()
            .filter(|delta| delta.bytes.is_empty())
            .count(),
        0,
        "applied despawn was echoed"
    );
}

#[test]
fn a_follower_applies_a_removal_it_never_had_and_the_later_record() {
    let mut source = World::new();
    let early = spawn_health(&mut source, 1);
    let later = spawn_health(&mut source, 2);
    let cursor = source.clock();
    source.insert(early, Position(4)).expect("add");
    source.remove::<Position>(early).expect("remove");
    source.insert(later, Health(9)).expect("later");
    let deltas = source.changes_since(cursor);
    let tomb = deltas
        .iter()
        .position(|delta| delta.handle == early && delta.bytes.is_empty())
        .expect("tombstone");
    let after = deltas
        .iter()
        .position(|delta| delta.handle == later && delta.component == "health")
        .expect("later record");
    assert!(tomb < after, "the later record must follow the tombstone");

    let mut follower = World::new();
    follower.register::<Health>().expect("health");
    follower.register::<Position>().expect("position");
    let follower_early = spawn_health(&mut follower, 1);
    let follower_later = spawn_health(&mut follower, 2);
    assert_eq!(follower_early, early);
    assert_eq!(follower_later, later);
    assert!(follower.get::<Position>(follower_early).is_none());
    let rejects = follower.stats().stale_rejects;
    let before = follower.clock();
    apply_batch(&mut follower, &deltas).expect("batch");
    assert_eq!(follower.stats().stale_rejects, rejects);
    assert!(follower.get::<Position>(follower_early).is_none());
    assert_eq!(follower.get::<Health>(follower_early).expect("health").0, 1);
    assert_eq!(follower.get::<Health>(follower_later).expect("later").0, 9);
    assert_eq!(
        follower
            .changes_since(before)
            .iter()
            .filter(|delta| delta.bytes.is_empty())
            .count(),
        0,
        "applied removal was echoed"
    );
}

#[test]
fn a_follower_applies_a_despawn_it_never_had_and_the_later_record() {
    let mut source = World::new();
    let gone = spawn_health(&mut source, 1);
    let kept = spawn_health(&mut source, 2);
    let cursor = source.clock();
    source.despawn(gone).expect("despawn");
    source.insert(kept, Health(8)).expect("later");
    let deltas = source.changes_since(cursor);
    let tomb = deltas
        .iter()
        .position(|delta| delta.handle == gone && delta.component.is_empty())
        .expect("tombstone");
    let after = deltas
        .iter()
        .position(|delta| delta.handle == kept && delta.component == "health")
        .expect("later record");
    assert!(tomb < after, "the later record must follow the tombstone");

    let mut follower = World::new();
    follower.register::<Health>().expect("health");
    let occupied = follower.spawn().expect("index 0");
    let follower_kept = spawn_health(&mut follower, 2);
    assert_eq!(follower_kept, kept);
    follower.despawn(occupied).expect("absent");
    assert!(!follower.alive(gone));
    let rejects = follower.stats().stale_rejects;
    let before = follower.clock();
    apply_batch(&mut follower, &deltas).expect("batch");
    assert_eq!(follower.stats().stale_rejects, rejects);
    assert!(!follower.alive(gone));
    assert_eq!(follower.get::<Health>(follower_kept).expect("later").0, 8);
    assert_eq!(
        follower
            .changes_since(before)
            .iter()
            .filter(|delta| delta.bytes.is_empty())
            .count(),
        0,
        "applied despawn was echoed"
    );
}

fn apply_batch(
    world: &mut World,
    deltas: &[genos_ecs::ComponentDelta],
) -> Result<(), genos_ecs::StoreError> {
    for delta in deltas {
        world.apply_delta(delta)?;
    }
    Ok(())
}

#[test]
fn a_duplicate_component_name_is_rejected() {
    #[derive(Clone, Copy)]
    struct Alias(u32);
    impl Component for Alias {
        fn component_name() -> &'static str {
            "health"
        }
        fn encode(&self, out: &mut Vec<u8>) {
            push_u32(out, self.0);
        }
        fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
            let mut input = bytes;
            let value = read_u32(&mut input)?;
            if !input.is_empty() {
                return Err(DecodeError::Trailing);
            }
            Ok(Self(value))
        }
    }
    let mut world = World::new();
    world.register::<Health>().expect("health");
    let err = world.register::<Alias>().expect_err("duplicate");
    assert!(matches!(err, genos_ecs::StoreError::Unknown));
}

#[test]
fn scene_handle_new_rejects_generation_zero() {
    assert!(SceneHandle::new(0, 0).is_none());
    assert_eq!(SceneHandle::new(3, 1).expect("handle").generation(), 1);
}

#[test]
fn the_store_is_send() {
    fn assert_send<T: Send>() {}
    assert_send::<World>();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Kin {
    of: SceneHandle,
}

impl Component for Kin {
    fn component_name() -> &'static str {
        "kin"
    }

    fn is_edge() -> bool {
        true
    }

    fn edge_target(&self) -> Option<SceneHandle> {
        Some(self.of)
    }

    fn encode(&self, out: &mut Vec<u8>) {
        push_u32(out, self.of.index());
        push_u32(out, self.of.generation());
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut input = bytes;
        let index = read_u32(&mut input)?;
        let generation = read_u32(&mut input)?;
        if !input.is_empty() {
            return Err(DecodeError::Trailing);
        }
        let Some(of) = SceneHandle::new(index, generation) else {
            return Err(DecodeError::Truncated);
        };
        Ok(Self { of })
    }
}

#[test]
fn a_parent_chain_stores_and_a_back_edge_does_not() {
    let mut world = World::new();
    let a = world.spawn().expect("a");
    let b = world.spawn().expect("b");
    let c = world.spawn().expect("c");
    let self_link = world.insert(a, Kin { of: a });
    assert_eq!(self_link, Err(StoreError::Cycle));
    assert!(world.get::<Kin>(a).is_none());
    world.insert(b, Kin { of: a }).expect("b to a");
    world.insert(c, Kin { of: b }).expect("c to b");
    let back = world.insert(a, Kin { of: c });
    assert_eq!(back, Err(StoreError::Cycle));
    assert!(world.get::<Kin>(a).is_none());
    assert_eq!(world.get::<Kin>(b).expect("b").of, a);
    assert_eq!(world.get::<Kin>(c).expect("c").of, b);
    assert_eq!(world.stats().cycle_rejects, 2);
    world.audit().expect("forest");
}

#[test]
fn a_mutable_borrow_cannot_retarget_an_edge() {
    let mut world = World::new();
    let a = world.spawn().expect("a");
    let b = world.spawn().expect("b");
    assert_eq!(world.get_mut::<Kin>(a).err(), Some(StoreError::Missing));
    assert_eq!(world.borrow_mut::<Kin>(a).err(), Some(StoreError::Missing));
    world.insert(b, Kin { of: a }).expect("link");
    let clock = world.stats().clock;
    assert_eq!(world.get_mut::<Kin>(b).err(), Some(StoreError::Edge));
    assert_eq!(world.borrow_mut::<Kin>(b).err(), Some(StoreError::Edge));
    assert_eq!(world.stats().clock, clock, "a refused borrow took a tick");
    assert_eq!(world.get::<Kin>(b).expect("link").of, a);
}

#[test]
fn a_delta_that_would_cycle_is_refused() {
    let mut world = World::new();
    let a = world.spawn().expect("a");
    let b = world.spawn().expect("b");
    world.insert(b, Kin { of: a }).expect("link");
    let delta = ComponentDelta {
        handle: a,
        component: "kin",
        tick: 1,
        bytes: Kin { of: b }.to_bytes(),
    };
    assert_eq!(world.apply_delta(&delta), Err(StoreError::Cycle));
    assert!(world.get::<Kin>(a).is_none());
    assert_eq!(world.get::<Kin>(b).expect("link").of, a);
    world.audit().expect("forest");
}

#[test]
fn an_edge_to_a_dead_handle_writes_nothing() {
    let mut world = World::new();
    let a = world.spawn().expect("a");
    let b = world.spawn().expect("b");
    world.despawn(b).expect("despawn");
    let before = world.stats().stale_rejects;
    assert_eq!(world.insert(a, Kin { of: b }), Err(StoreError::Stale));
    assert_eq!(world.stats().stale_rejects, before + 1);
    assert!(world.get::<Kin>(a).is_none());
}

#[test]
fn random_parent_writes_never_store_a_cycle() {
    let mut world = World::new();
    let mut live = Vec::new();
    for _ in 0..12 {
        live.push(world.spawn_with(Health(1)).expect("spawn"));
    }
    let mut state = 0xC0FF_EE00_u64;
    let mut graveyard = Vec::new();
    for step in 0..400 {
        let roll = lcg(&mut state) % 5;
        if roll == 0 && live.len() > 2 {
            let index = pick(&mut state, live.len());
            let dead = live.swap_remove(index);
            world.despawn(dead).expect("despawn");
            graveyard.push(dead);
            live.push(world.spawn_with(Health(1)).expect("reuse"));
        } else {
            let child = if roll == 1 && !graveyard.is_empty() {
                graveyard[pick(&mut state, graveyard.len())]
            } else {
                live[pick(&mut state, live.len())]
            };
            let parent = live[pick(&mut state, live.len())];
            let previous = world.get::<Kin>(child).map(|link| link.of);
            let result = world.insert(child, Kin { of: parent });
            assert!(
                matches!(result, Ok(()) | Err(StoreError::Cycle | StoreError::Stale)),
                "step {step}: {result:?}"
            );
            if result.is_ok() {
                assert_eq!(world.get::<Kin>(child).expect("link").of, parent);
            } else {
                assert_eq!(world.get::<Kin>(child).map(|link| link.of), previous);
            }
        }
        let audit = world.audit();
        assert!(audit.is_ok(), "step {step}: {audit:?}");
    }
    assert!(world.stats().cycle_rejects > 0);
}

fn lcg(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1);
    // The low bits of this generator are a short cycle. The high bits are not.
    *state >> 33
}

fn pick(state: &mut u64, len: usize) -> usize {
    let width = u64::try_from(len).unwrap_or(1);
    let index = lcg(state) % width.max(1);
    usize::try_from(index).unwrap_or(0)
}
