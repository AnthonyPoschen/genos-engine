//! Deterministic tests for Phase 4 cluster page streaming and bounded VRAM pool.

use genos_load::{
    sha256, ClusterStreamBudget, ClusterStreamPool, GroupDeps, PageKey, PageRequest, UploadOutcome,
    UploadTask,
};

fn asset_id(tag: u8) -> [u8; 32] {
    [tag; 32]
}

fn page_hash(key: PageKey, generation: u64) -> [u8; 32] {
    let mut payload = Vec::with_capacity(44);
    payload.extend_from_slice(&key.asset_id);
    payload.extend_from_slice(&key.page_id.to_le_bytes());
    payload.extend_from_slice(&generation.to_le_bytes());
    sha256(&payload)
}

fn linear_deps(max_page: u32) -> Vec<GroupDeps> {
    (0u32..=max_page)
        .map(|id| GroupDeps {
            group_id: id,
            parent_group_id: if id == 0 { None } else { Some(0) },
            required_pages: vec![id],
        })
        .collect()
}

#[test]
fn budget_presets_match_plan_tiers() {
    const MIB: u64 = 1024 * 1024;
    assert_eq!(ClusterStreamBudget::low().max_resident_bytes, 128 * MIB);
    assert_eq!(ClusterStreamBudget::medium().max_resident_bytes, 256 * MIB);
    assert_eq!(ClusterStreamBudget::high().max_resident_bytes, 512 * MIB);
    assert_eq!(ClusterStreamBudget::default(), ClusterStreamBudget::high());
    assert_eq!(
        ClusterStreamBudget::default().per_frame_upload_bytes,
        16 * MIB
    );
    assert_eq!(ClusterStreamBudget::default().in_flight_frames, 3);
    assert_eq!(ClusterStreamBudget::default().relevancy_hold_frames, 60);
    assert_eq!(ClusterStreamBudget::default().dwell_frames, 16);
}

#[test]
fn forced_eviction_stress_respects_budget_and_root_pin() {
    let page_bytes = 1024u64;
    let budget = ClusterStreamBudget {
        max_resident_bytes: 12 * page_bytes,
        per_frame_upload_bytes: 4 * page_bytes,
        in_flight_frames: 3,
        relevancy_hold_frames: 60,
        dwell_frames: 4,
    };
    let mut pool = ClusterStreamPool::new(budget);

    let asset_a = asset_id(1);
    let asset_b = asset_id(2);
    let gen_a = pool.admit_asset(asset_a, 0, page_bytes, linear_deps(120));
    let gen_b = pool.admit_asset(asset_b, 0, page_bytes, linear_deps(120));
    assert_eq!(gen_a, 1);
    assert_eq!(gen_b, 1);

    let root_a = PageKey {
        asset_id: asset_a,
        page_id: 0,
    };
    let root_b = PageKey {
        asset_id: asset_b,
        page_id: 0,
    };

    let mut total_completed = 0u64;
    let mut saw_eviction = false;

    for frame in 0u64..160 {
        let mut requests = Vec::new();
        // Request 240 distinct stream pages across the run (120 per asset).
        let base_u32 = u32::try_from(frame % 120).unwrap_or(0) + 1;
        for offset in 0u32..3 {
            let pid = ((base_u32 + offset) % 120) + 1;
            let prio = f32::from(u16::try_from(frame + 1).unwrap_or(u16::MAX))
                + f32::from(u16::try_from(offset).unwrap_or(0)) * 0.1;
            requests.push(PageRequest {
                key: PageKey {
                    asset_id: asset_a,
                    page_id: pid,
                },
                group_id: pid,
                priority: prio,
                byte_size: page_bytes,
            });
            requests.push(PageRequest {
                key: PageKey {
                    asset_id: asset_b,
                    page_id: pid,
                },
                group_id: pid,
                priority: prio * 0.9,
                byte_size: page_bytes,
            });
        }

        pool.submit_feedback(frame, &requests);
        let tasks = pool.schedule_uploads(frame);
        let stats_mid = pool.stats();

        assert!(
            stats_mid.resident_bytes <= budget.max_resident_bytes,
            "frame {frame}: resident_bytes {} exceeded budget {}",
            stats_mid.resident_bytes,
            budget.max_resident_bytes
        );
        assert!(
            stats_mid.bytes_uploaded_this_frame <= budget.per_frame_upload_bytes,
            "frame {frame}: uploaded {} exceeded per-frame cap {}",
            stats_mid.bytes_uploaded_this_frame,
            budget.per_frame_upload_bytes
        );
        assert!(pool.is_page_resident(root_a), "root A evicted at frame {frame}");
        assert!(pool.is_page_resident(root_b), "root B evicted at frame {frame}");

        if stats_mid.evictions_total > 0 {
            saw_eviction = true;
        }

        for task in tasks {
            let hash = page_hash(task.key, task.generation);
            let outcome = pool.complete_upload(frame, task.key, task.generation, hash, hash);
            assert_eq!(
                outcome,
                UploadOutcome::GroupActivated {
                    group_id: task.group_id
                }
            );
            total_completed += 1;
        }

        let stats_end = pool.stats();
        assert!(stats_end.resident_bytes <= budget.max_resident_bytes);
        assert_eq!(stats_end.root_bytes, 2 * page_bytes);
    }

    assert!(saw_eviction, "tight budget stress test must trigger evictions");
    assert!(
        total_completed >= 40,
        "pool should continue making streaming progress after deferred retirement"
    );
}

#[test]
fn deferred_retirement_waits_for_in_flight_frames() {
    let page_bytes = 1024u64;
    let mut deferred_pool = ClusterStreamPool::new(ClusterStreamBudget {
        max_resident_bytes: 2 * page_bytes,
        per_frame_upload_bytes: 2 * page_bytes,
        in_flight_frames: 3,
        relevancy_hold_frames: 60,
        dwell_frames: 0,
    });
    let aid = asset_id(9);
    deferred_pool.admit_asset(
        aid,
        0,
        page_bytes,
        vec![
            GroupDeps {
                group_id: 0,
                parent_group_id: None,
                required_pages: vec![0],
            },
            GroupDeps {
                group_id: 1,
                parent_group_id: Some(0),
                required_pages: vec![1],
            },
            GroupDeps {
                group_id: 2,
                parent_group_id: Some(0),
                required_pages: vec![2],
            },
        ],
    );
    let p1 = PageKey {
        asset_id: aid,
        page_id: 1,
    };
    let p2 = PageKey {
        asset_id: aid,
        page_id: 2,
    };

    // Frame 0: fill pool with root (1 KiB) + p1 (1 KiB) = 2 KiB (full).
    deferred_pool.submit_feedback(
        0,
        &[PageRequest {
            key: p1,
            group_id: 1,
            priority: 10.0,
            byte_size: page_bytes,
        }],
    );
    let t0 = deferred_pool.schedule_uploads(0);
    assert_eq!(t0.len(), 1);
    let h1 = page_hash(p1, 1);
    assert_eq!(
        deferred_pool.complete_upload(0, p1, 1, h1, h1),
        UploadOutcome::GroupActivated { group_id: 1 }
    );

    // Frame 1: request p2 -> evicts p1 into retired at frame 1, cannot upload p2 yet.
    deferred_pool.submit_feedback(
        1,
        &[PageRequest {
            key: p2,
            group_id: 2,
            priority: 20.0,
            byte_size: page_bytes,
        }],
    );
    let t1 = deferred_pool.schedule_uploads(1);
    assert!(t1.is_empty(), "slot retired at frame 1 cannot be reused on frame 1");
    assert!(!deferred_pool.is_page_resident(p1));
    assert_eq!(deferred_pool.stats().resident_bytes, 2 * page_bytes);

    // Frames 2 and 3: still within in_flight_frames (1 + 3 = 4).
    assert_eq!(deferred_pool.evict_retired(2), 0);
    assert_eq!(deferred_pool.schedule_uploads(2).len(), 0);
    assert_eq!(deferred_pool.evict_retired(3), 0);
    assert_eq!(deferred_pool.schedule_uploads(3).len(), 0);

    // Frame 4: retirement delay elapsed -> slot reclaimed and p2 scheduled.
    let t4 = deferred_pool.schedule_uploads(4);
    assert_eq!(t4.len(), 1);
    assert_eq!(t4[0].key, p2);
    assert!(deferred_pool.stats().resident_bytes <= 2 * page_bytes);
}

#[test]
fn atomic_replacement_group_pins_ancestor_until_all_children_arrive() {
    let mut pool = ClusterStreamPool::new(ClusterStreamBudget::default());
    let aid = asset_id(7);
    pool.admit_asset(
        aid,
        0,
        4096,
        vec![
            GroupDeps {
                group_id: 0,
                parent_group_id: None,
                required_pages: vec![0],
            },
            GroupDeps {
                group_id: 1,
                parent_group_id: Some(0),
                required_pages: vec![1, 2],
            },
        ],
    );

    assert!(pool.is_group_ready(aid, 0));
    assert!(!pool.is_group_ready(aid, 1));
    assert_eq!(pool.stats().pinned_ancestors, 0);

    let p1 = PageKey {
        asset_id: aid,
        page_id: 1,
    };
    let p2 = PageKey {
        asset_id: aid,
        page_id: 2,
    };
    pool.submit_feedback(
        1,
        &[
            PageRequest {
                key: p1,
                group_id: 1,
                priority: 50.0,
                byte_size: 4096,
            },
            PageRequest {
                key: p2,
                group_id: 1,
                priority: 50.0,
                byte_size: 4096,
            },
        ],
    );

    let tasks = pool.schedule_uploads(1);
    assert_eq!(tasks.len(), 2);
    assert_eq!(pool.stats().pinned_ancestors, 1);

    // First child page arrives: group 1 stays inactive, ancestor 0 stays pinned.
    let h1 = page_hash(p1, 1);
    let outcome1 = pool.complete_upload(2, p1, 1, h1, h1);
    assert_eq!(
        outcome1,
        UploadOutcome::PageInstalledWaitingSiblings {
            group_id: 1,
            missing_pages: 1,
        }
    );
    assert!(pool.is_page_resident(p1));
    assert!(!pool.is_page_resident(p2));
    assert!(!pool.is_group_ready(aid, 1));
    assert!(pool.is_group_ready(aid, 0));
    assert_eq!(pool.stats().pinned_ancestors, 1);

    // Second child page arrives: group 1 flips atomically, ancestor unpins.
    let h2 = page_hash(p2, 1);
    let outcome2 = pool.complete_upload(3, p2, 1, h2, h2);
    assert_eq!(outcome2, UploadOutcome::GroupActivated { group_id: 1 });
    assert!(pool.is_page_resident(p2));
    assert!(pool.is_group_ready(aid, 1));
    assert_eq!(pool.stats().pinned_ancestors, 0);
}

#[test]
fn corrupt_sha256_and_stale_hot_reload_are_rejected_without_holes() {
    let mut pool = ClusterStreamPool::new(ClusterStreamBudget::default());
    let aid = asset_id(42);
    let deps = vec![
        GroupDeps {
            group_id: 0,
            parent_group_id: None,
            required_pages: vec![0],
        },
        GroupDeps {
            group_id: 1,
            parent_group_id: Some(0),
            required_pages: vec![1, 2],
        },
    ];
    let gen1 = pool.admit_asset(aid, 0, 4096, deps.clone());
    assert_eq!(gen1, 1);

    let p1 = PageKey {
        asset_id: aid,
        page_id: 1,
    };
    let p2 = PageKey {
        asset_id: aid,
        page_id: 2,
    };
    pool.submit_feedback(
        1,
        &[
            PageRequest {
                key: p1,
                group_id: 1,
                priority: 30.0,
                byte_size: 4096,
            },
            PageRequest {
                key: p2,
                group_id: 1,
                priority: 30.0,
                byte_size: 4096,
            },
        ],
    );
    let tasks = pool.schedule_uploads(1);
    assert_eq!(tasks.len(), 2);

    // Page 1 installs cleanly.
    let h1 = page_hash(p1, gen1);
    assert_eq!(
        pool.complete_upload(2, p1, gen1, h1, h1),
        UploadOutcome::PageInstalledWaitingSiblings {
            group_id: 1,
            missing_pages: 1,
        }
    );

    // Page 2 arrives with a corrupt SHA-256: rejected, counter incremented, ancestor stays pinned.
    let expected_h2 = page_hash(p2, gen1);
    let mut corrupt_h2 = expected_h2;
    corrupt_h2[0] ^= 0xFF;
    assert_eq!(
        pool.complete_upload(2, p2, gen1, corrupt_h2, expected_h2),
        UploadOutcome::RejectedCorrupt
    );
    assert_eq!(pool.stats().corrupt_rejections, 1);
    assert!(!pool.is_page_resident(p2));
    assert!(!pool.is_group_ready(aid, 1));
    assert!(pool.is_group_ready(aid, 0));
    assert_eq!(pool.stats().pinned_ancestors, 1);

    // Re-request page 2, schedule it, then hot-reload the asset before upload completes.
    pool.submit_feedback(
        3,
        &[PageRequest {
            key: p2,
            group_id: 1,
            priority: 30.0,
            byte_size: 4096,
        }],
    );
    let retry_tasks = pool.schedule_uploads(3);
    assert_eq!(retry_tasks.len(), 1);
    assert_eq!(retry_tasks[0].generation, gen1);

    let gen2 = pool.admit_asset(aid, 0, 4096, deps);
    assert_eq!(gen2, 2);
    assert_eq!(pool.asset_generation(aid), Some(2));

    // Stale arrival from generation 1 is rejected cleanly; root ancestor remains resident.
    assert_eq!(
        pool.complete_upload(4, p2, gen1, expected_h2, expected_h2),
        UploadOutcome::RejectedStale
    );
    assert_eq!(pool.stats().stale_rejections, 1);
    assert!(!pool.is_page_resident(p2));
    assert!(!pool.is_group_ready(aid, 1));
    assert!(pool.is_group_ready(aid, 0));
    assert!(pool.is_page_resident(PageKey {
        asset_id: aid,
        page_id: 0,
    }));
}

#[test]
fn per_frame_upload_ceiling_and_priority_per_byte_ordering() {
    let budget = ClusterStreamBudget {
        max_resident_bytes: 1024 * 1024,
        per_frame_upload_bytes: 10_000,
        in_flight_frames: 3,
        relevancy_hold_frames: 60,
        dwell_frames: 16,
    };
    let mut pool = ClusterStreamPool::new(budget);
    let aid = asset_id(3);
    let deps: Vec<GroupDeps> = (0u32..=10)
        .map(|id| GroupDeps {
            group_id: id,
            parent_group_id: if id == 0 { None } else { Some(0) },
            required_pages: vec![id],
        })
        .collect();
    pool.admit_asset(aid, 0, 4096, deps);

    // Deduplication test: page 1 submitted twice with priorities 5.0 and 40.0 -> keeps 40.0.
    // Priority per byte:
    // - page 1: 40.0 / 4000 = 0.0100 (highest)
    // - page 2: 45.0 / 5000 = 0.0090 (second)
    // - page 3: 50.0 / 8000 = 0.00625 (third)
    // - page 4: 10.0 / 4000 = 0.0025 (fourth)
    pool.submit_feedback(
        1,
        &[
            PageRequest {
                key: PageKey {
                    asset_id: aid,
                    page_id: 1,
                },
                group_id: 1,
                priority: 5.0,
                byte_size: 4000,
            },
            PageRequest {
                key: PageKey {
                    asset_id: aid,
                    page_id: 1,
                },
                group_id: 1,
                priority: 40.0,
                byte_size: 4000,
            },
            PageRequest {
                key: PageKey {
                    asset_id: aid,
                    page_id: 2,
                },
                group_id: 2,
                priority: 45.0,
                byte_size: 5000,
            },
            PageRequest {
                key: PageKey {
                    asset_id: aid,
                    page_id: 3,
                },
                group_id: 3,
                priority: 50.0,
                byte_size: 8000,
            },
            PageRequest {
                key: PageKey {
                    asset_id: aid,
                    page_id: 4,
                },
                group_id: 4,
                priority: 10.0,
                byte_size: 4000,
            },
        ],
    );

    // Frame 1: 4000 + 5000 = 9000 <= 10_000 (page 3 at 8000 and page 4 at 4000 wait).
    let frame1 = pool.schedule_uploads(1);
    assert_eq!(frame1.len(), 2);
    assert_eq!(frame1[0].key.page_id, 1);
    assert_eq!(frame1[1].key.page_id, 2);
    assert_eq!(pool.stats().bytes_uploaded_this_frame, 9000);
    assert!(pool.stats().bytes_uploaded_this_frame <= budget.per_frame_upload_bytes);

    // Frame 2: page 3 (8000 <= 10_000) schedules; page 4 (4000) waits for frame 3.
    let frame2 = pool.schedule_uploads(2);
    assert_eq!(frame2.len(), 1);
    assert_eq!(frame2[0].key.page_id, 3);
    assert!(pool.stats().bytes_uploaded_this_frame <= budget.per_frame_upload_bytes);

    // Frame 3: page 4 (4000 <= 10_000) schedules.
    let frame3 = pool.schedule_uploads(3);
    assert_eq!(frame3.len(), 1);
    assert_eq!(frame3[0].key.page_id, 4);
    assert!(pool.stats().bytes_uploaded_this_frame <= budget.per_frame_upload_bytes);
}

#[test]
fn relevancy_filtering_and_hold_frames() {
    let budget = ClusterStreamBudget {
        max_resident_bytes: 1024 * 1024,
        per_frame_upload_bytes: 256 * 1024,
        in_flight_frames: 2,
        relevancy_hold_frames: 10,
        dwell_frames: 0,
    };
    let mut pool = ClusterStreamPool::new(budget);
    let asset_a = asset_id(10);
    let asset_b = asset_id(20);
    let deps = vec![
        GroupDeps {
            group_id: 0,
            parent_group_id: None,
            required_pages: vec![0],
        },
        GroupDeps {
            group_id: 1,
            parent_group_id: Some(0),
            required_pages: vec![1],
        },
    ];
    pool.admit_asset(asset_a, 0, 1024, deps.clone());
    pool.admit_asset(asset_b, 0, 1024, deps);

    // Only asset A is relevant.
    pool.set_relevancy(0, &[asset_a]);

    let a1 = PageKey {
        asset_id: asset_a,
        page_id: 1,
    };
    let b1 = PageKey {
        asset_id: asset_b,
        page_id: 1,
    };
    pool.submit_feedback(
        0,
        &[
            PageRequest {
                key: a1,
                group_id: 1,
                priority: 10.0,
                byte_size: 2048,
            },
            PageRequest {
                key: b1,
                group_id: 1,
                priority: 100.0,
                byte_size: 2048,
            },
        ],
    );

    // Non-relevant asset B must not be scheduled.
    let tasks = pool.schedule_uploads(0);
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].key, a1);
    let h = page_hash(a1, 1);
    assert_eq!(
        pool.complete_upload(0, a1, 1, h, h),
        UploadOutcome::GroupActivated { group_id: 1 }
    );
    assert!(pool.is_page_resident(a1));

    // Asset A leaves relevancy at frame 5.
    pool.set_relevancy(5, &[]);

    // Hold for relevancy_hold_frames (10): still resident at frame 14 (5 + 9).
    let _ = pool.schedule_uploads(14);
    assert!(pool.is_page_resident(a1));

    // At frame 15 (5 + 10): stream page evicted, root page stays resident.
    let _ = pool.schedule_uploads(15);
    assert!(!pool.is_page_resident(a1));
    assert!(pool.is_page_resident(PageKey {
        asset_id: asset_a,
        page_id: 0,
    }));
}

#[test]
fn snapshot_and_restore_reproduces_exact_pool_state() {
    let mut pool = ClusterStreamPool::new(ClusterStreamBudget::medium());
    let aid = asset_id(55);
    pool.admit_asset(
        aid,
        0,
        4096,
        vec![
            GroupDeps {
                group_id: 0,
                parent_group_id: None,
                required_pages: vec![0],
            },
            GroupDeps {
                group_id: 1,
                parent_group_id: Some(0),
                required_pages: vec![1, 2],
            },
        ],
    );
    pool.set_relevancy(1, &[aid]);

    let p1 = PageKey {
        asset_id: aid,
        page_id: 1,
    };
    let p2 = PageKey {
        asset_id: aid,
        page_id: 2,
    };
    pool.submit_feedback(
        2,
        &[
            PageRequest {
                key: p1,
                group_id: 1,
                priority: 12.0,
                byte_size: 4096,
            },
            PageRequest {
                key: p2,
                group_id: 1,
                priority: 12.0,
                byte_size: 4096,
            },
        ],
    );
    let tasks = pool.schedule_uploads(2);
    assert_eq!(tasks.len(), 2);

    let h1 = page_hash(p1, 1);
    let _ = pool.complete_upload(3, p1, 1, h1, h1);

    let snap = pool.snapshot();
    assert_eq!(snap.frame, 3);
    assert_eq!(snap.generation, 1);
    assert_eq!(snap.relevant_assets, vec![aid]);
    assert!(snap.resident_keys.contains(&PageKey {
        asset_id: aid,
        page_id: 0,
    }));
    assert!(snap.resident_keys.contains(&p1));
    assert!(!snap.resident_keys.contains(&p2));

    // Mutate the original pool further.
    let h2 = page_hash(p2, 1);
    assert_eq!(
        pool.complete_upload(4, p2, 1, h2, h2),
        UploadOutcome::GroupActivated { group_id: 1 }
    );
    assert!(pool.is_group_ready(aid, 1));

    // Restore from snapshot and verify exact state match.
    let restored = ClusterStreamPool::from_snapshot(&snap);
    assert_eq!(restored.snapshot(), snap);
    assert!(restored.is_page_resident(p1));
    assert!(!restored.is_page_resident(p2));
    assert!(!restored.is_group_ready(aid, 1));
    assert_eq!(restored.stats().pinned_ancestors, 1);

    // Completing p2 on restored pool reproduces the exact transition.
    let mut restored_mut = restored;
    assert_eq!(
        restored_mut.complete_upload(4, p2, 1, h2, h2),
        UploadOutcome::GroupActivated { group_id: 1 }
    );
    assert_eq!(restored_mut.stats(), pool.stats());
    assert_eq!(restored_mut.snapshot(), pool.snapshot());
}

fn indexed_asset_id(index: u32) -> [u8; 32] {
    let mut id = [0xA5u8; 32];
    id[0..4].copy_from_slice(&index.to_le_bytes());
    id
}

fn hierarchy_deps_20() -> Vec<GroupDeps> {
    let mut deps = Vec::with_capacity(20);
    deps.push(GroupDeps {
        group_id: 0,
        parent_group_id: None,
        required_pages: vec![0],
    });
    for group_id in 1u32..20 {
        let parent_group_id = Some((group_id - 1) / 3);
        let required_pages = if group_id % 2 == 1 {
            vec![group_id * 2 - 1, group_id * 2]
        } else {
            vec![group_id * 2]
        };
        deps.push(GroupDeps {
            group_id,
            parent_group_id,
            required_pages,
        });
    }
    deps
}

fn build_stress_requests(
    assets: &[[u8; 32]],
    frame: u64,
    groups_per_asset: u32,
    count: usize,
    page_bytes: u64,
) -> Vec<PageRequest> {
    let asset_count = u32::try_from(assets.len()).unwrap_or(1);
    let frame_u32 = u32::try_from(frame).unwrap_or(0);
    let mut requests = Vec::with_capacity(count);
    for i in 0..count {
        let i_u32 = u32::try_from(i).unwrap_or(0);
        let asset_idx = usize::try_from((i_u32 + frame_u32 * 13) % asset_count).unwrap_or(0);
        let group_id = 1 + ((i_u32 / 2 + frame_u32) % (groups_per_asset - 1));
        let page_id = if group_id % 2 == 1 && i_u32 % 2 == 0 {
            group_id * 2 - 1
        } else {
            group_id * 2
        };
        let priority = f32::from(u16::try_from((i % 200) + 1).unwrap_or(1))
            + f32::from(u16::try_from(frame + 1).unwrap_or(1)) * 0.5;
        requests.push(PageRequest {
            key: PageKey {
                asset_id: assets[asset_idx],
                page_id,
            },
            group_id,
            priority,
            byte_size: page_bytes,
        });
    }
    requests
}

fn process_stress_tasks(
    pool: &mut ClusterStreamPool,
    frame: u64,
    tasks: Vec<UploadTask>,
    delayed_tasks: &mut Vec<UploadTask>,
    saw_corrupt_rejection: &mut bool,
    saw_stale_rejection: &mut bool,
) {
    for task in delayed_tasks.drain(..) {
        let hash = page_hash(task.key, task.generation);
        if pool.complete_upload(frame, task.key, task.generation, hash, hash)
            == UploadOutcome::RejectedStale
        {
            *saw_stale_rejection = true;
        }
    }

    for (idx, task) in tasks.into_iter().enumerate() {
        if idx % 7 == 6 {
            delayed_tasks.push(task);
            continue;
        }
        let expected = page_hash(task.key, task.generation);
        if idx % 10 == 9 {
            let mut bad = expected;
            bad[0] ^= 0xFF;
            assert_eq!(
                pool.complete_upload(frame, task.key, task.generation, bad, expected),
                UploadOutcome::RejectedCorrupt
            );
            *saw_corrupt_rejection = true;
        } else {
            let outcome = pool.complete_upload(frame, task.key, task.generation, expected, expected);
            assert!(matches!(
                outcome,
                UploadOutcome::GroupActivated { .. }
                    | UploadOutcome::PageInstalledWaitingSiblings { .. }
            ));
        }
    }
}

#[test]
fn large_scene_stress_and_cache_parity() {
    use std::time::{Duration, Instant};

    const ASSET_COUNT: u32 = 200;
    const GROUPS_PER_ASSET: u32 = 20;
    const FRAMES: u64 = 20;
    const REQUESTS_PER_FRAME: usize = 1000;
    const PAGE_BYTES: u64 = 1024;

    let root_total_bytes = u64::from(ASSET_COUNT) * PAGE_BYTES;
    let budget = ClusterStreamBudget {
        max_resident_bytes: root_total_bytes + 64 * PAGE_BYTES,
        per_frame_upload_bytes: 32 * PAGE_BYTES,
        in_flight_frames: 2,
        relevancy_hold_frames: 3,
        dwell_frames: 2,
    };
    let mut pool = ClusterStreamPool::new(budget);
    let deps = hierarchy_deps_20();
    assert_eq!(deps.len(), usize::try_from(GROUPS_PER_ASSET).unwrap_or(0));

    let assets: Vec<[u8; 32]> = (0..ASSET_COUNT).map(indexed_asset_id).collect();
    for &aid in &assets {
        assert_eq!(pool.admit_asset(aid, 0, PAGE_BYTES, deps.clone()), 1);
    }

    let mut saw_eviction = false;
    let mut saw_pinned_ancestor = false;
    let mut saw_corrupt_rejection = false;
    let mut saw_stale_rejection = false;
    let mut delayed_tasks: Vec<UploadTask> = Vec::new();
    let mut hot_loop_elapsed = Duration::ZERO;

    for frame in 0..FRAMES {
        let frame_start = Instant::now();

        let window_start = usize::try_from((frame * 10) % u64::from(ASSET_COUNT)).unwrap_or(0);
        let relevant: Vec<[u8; 32]> = (0..160)
            .map(|offset| assets[(window_start + offset) % assets.len()])
            .collect();
        pool.set_relevancy(frame, &relevant);

        let requests =
            build_stress_requests(&assets, frame, GROUPS_PER_ASSET, REQUESTS_PER_FRAME, PAGE_BYTES);
        pool.submit_feedback(frame, &requests);

        let tasks = pool.schedule_uploads(frame);
        let stats_mid = pool.stats();
        assert!(stats_mid.resident_bytes <= budget.max_resident_bytes);
        assert!(stats_mid.bytes_uploaded_this_frame <= budget.per_frame_upload_bytes);
        assert_eq!(stats_mid.root_bytes, root_total_bytes);
        saw_eviction |= stats_mid.evictions_total > 0;
        saw_pinned_ancestor |= stats_mid.pinned_ancestors > 0;

        process_stress_tasks(
            &mut pool,
            frame,
            tasks,
            &mut delayed_tasks,
            &mut saw_corrupt_rejection,
            &mut saw_stale_rejection,
        );

        if frame == 6 || frame == 13 {
            for &aid in assets.iter().take(5) {
                assert!(pool.admit_asset(aid, 0, PAGE_BYTES, deps.clone()) >= 2);
            }
            if let Some(task) = delayed_tasks.first().copied() {
                let _ = pool.admit_asset(task.key.asset_id, 0, PAGE_BYTES, deps.clone());
            }
        }

        let stats_end = pool.stats();
        hot_loop_elapsed += frame_start.elapsed();

        assert!(stats_end.resident_bytes <= budget.max_resident_bytes);
        assert_eq!(stats_end.root_bytes, root_total_bytes);
        assert!(stats_end.resident_bytes >= stats_end.root_bytes + stats_end.stream_bytes);
        saw_pinned_ancestor |= stats_end.pinned_ancestors > 0;

        let snap = pool.snapshot();
        let restored = ClusterStreamPool::from_snapshot(&snap);
        assert_eq!(
            restored.stats(),
            stats_end,
            "frame {frame}: incremental caches diverged from ground-truth rebuild"
        );
    }

    for &aid in &assets {
        assert!(pool.is_page_resident(PageKey {
            asset_id: aid,
            page_id: 0,
        }));
    }

    assert!(saw_eviction, "tight VRAM stress test must trigger evictions");
    assert!(saw_pinned_ancestor, "stress test must exercise pinned ancestors");
    assert!(saw_corrupt_rejection, "stress test must exercise corrupt upload rejection");
    assert!(saw_stale_rejection, "stress test must exercise stale rejection");
    assert!(
        hot_loop_elapsed.as_millis() < 100,
        "20-frame 200-asset stress test took {hot_loop_elapsed:?}, expected < 100 ms"
    );
}

#[test]
fn paced_uploads_drain_without_splitting_pages_or_exceeding_the_device_limit() {
    let mut pool = ClusterStreamPool::new(ClusterStreamBudget {
        per_frame_upload_bytes: 12,
        ..ClusterStreamBudget::high()
    });
    let asset_id = asset_id(3);
    pool.admit_asset(asset_id, 0, 1, linear_deps(4));
    let request = |page_id, byte_size| PageRequest {
        key: PageKey { asset_id, page_id },
        group_id: page_id,
        priority: 1.0,
        byte_size,
    };
    pool.submit_feedback(1, &[request(1, 4), request(2, 4), request(3, 10), request(4, 14)]);
    for frame in 1..=3 {
        let tasks = pool.schedule_uploads_paced(frame, 6);
        assert_eq!(tasks.len(), 1);
        let task = &tasks[0];
        assert_eq!(u64::from(task.key.page_id), frame);
        let hash = page_hash(task.key, task.generation);
        pool.complete_upload(frame, task.key, task.generation, hash, hash);
        assert!(pool.is_page_resident(task.key));
    }
    assert!(pool.schedule_uploads_paced(4, 6).is_empty());
}
