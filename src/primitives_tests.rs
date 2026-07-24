use super::*;
use serial_test::serial;
use std::mem;

// ─────────────────────────────────────────────────────────────────────────────
// FreeList::new
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_freelist_new_creates_single_block() {
    let mut fl = FreeList::new(1024).expect("FreeList::new should succeed");
    let offset = fl.allocate_mem(1024).expect("should fit exactly");
    assert_eq!(offset, 0);
}

#[test]
#[serial]
fn test_freelist_new_zero_size() {
    let mut fl = FreeList::new(0).expect("FreeList::new(0) should not fail at construction");
    assert!(
        fl.allocate_mem(1).is_err(),
        "allocating from a zero-size list should fail"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// FreeList::allocate_mem
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_allocate_returns_offset_zero_for_first_allocation() {
    let mut fl = FreeList::new(4096).unwrap();
    assert_eq!(fl.allocate_mem(128).unwrap(), 0);
}

#[test]
#[serial]
fn test_allocate_exact_size() {
    let mut fl = FreeList::new(512).unwrap();
    assert_eq!(fl.allocate_mem(512).unwrap(), 0);
}

#[test]
#[serial]
fn test_allocate_larger_than_available_fails() {
    let mut fl = FreeList::new(256).unwrap();
    assert!(fl.allocate_mem(512).is_err());
}

#[test]
#[serial]
fn test_allocate_from_empty_list_fails() {
    let mut fl = FreeList::new(64).unwrap();
    let _ = fl.allocate_mem(64).unwrap();
    assert!(fl.allocate_mem(1).is_err());
}

#[test]
#[serial]
fn test_allocate_size_one() {
    let mut fl = FreeList::new(1024).unwrap();
    assert_eq!(fl.allocate_mem(1).unwrap(), 0);
}

#[test]
#[serial]
fn test_large_allocation() {
    let size = 1024 * 1024 * 16; // 16 MiB
    let mut fl = FreeList::new(size).unwrap();
    assert_eq!(fl.allocate_mem(size).unwrap(), 0);
}

#[test]
#[serial]
fn test_multiple_sequential_allocations() {
    let mut fl = FreeList::new(1024).unwrap();

    let o1 = fl.allocate_mem(100).unwrap();
    let o2 = fl.allocate_mem(200).unwrap();
    let o3 = fl.allocate_mem(300).unwrap();

    assert!(o2 > o1, "second allocation should come after first");
    assert!(o3 > o2, "third allocation should come after second");
}

#[test]
#[serial]
fn test_partial_allocation_advances_offset_and_shrinks() {
    let mut fl = FreeList::new(512).unwrap();

    // First alloc takes the front; the root shrinks and its offset advances.
    assert_eq!(fl.allocate_mem(128).unwrap(), 0);
    // Next alloc continues from where the previous one ended.
    assert_eq!(fl.allocate_mem(128).unwrap(), 128);
    // Remaining 256 should still fit exactly.
    assert_eq!(fl.allocate_mem(256).unwrap(), 256);
    assert!(fl.allocate_mem(1).is_err(), "list should be exhausted");
}

// ─────────────────────────────────────────────────────────────────────────────
// FreeList::add_freed_mem — basic round-trips
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_add_freed_mem_then_reallocate() {
    let mut fl = FreeList::new(256).unwrap();

    assert_eq!(fl.allocate_mem(256).unwrap(), 0);
    fl.add_freed_mem(0, 256)
        .expect("add_freed_mem should succeed");
    assert_eq!(fl.allocate_mem(256).unwrap(), 0);
}

#[test]
#[serial]
fn test_add_freed_mem_to_empty_root() {
    let mut fl = FreeList::new(128).unwrap();
    let _ = fl.allocate_mem(128).unwrap();

    // Root is gone; freeing should recreate it.
    fl.add_freed_mem(0, 128)
        .expect("should succeed even with no root");
    assert_eq!(fl.allocate_mem(64).unwrap(), 0);
}

#[test]
#[serial]
fn test_free_into_existing_root_appends_block() {
    let mut fl = FreeList::new(1024).unwrap();
    let _ = fl.allocate_mem(1024).unwrap();

    // Recreate root, then add a second, higher, non-adjacent region.
    fl.add_freed_mem(0, 128).unwrap(); // root = [0..128]
    fl.add_freed_mem(512, 128).unwrap(); // appended after root

    // Two separate 128 blocks => 256 cannot fit, but two 128s can.
    assert!(fl.allocate_mem(256).is_err());
    assert_eq!(fl.allocate_mem(128).unwrap(), 0);
    assert_eq!(fl.allocate_mem(128).unwrap(), 512);
}

// ─────────────────────────────────────────────────────────────────────────────
// Block merging — coalescing adjacent freed regions
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_free_and_merge_two_adjacent_blocks() {
    let mut fl = FreeList::new(512).unwrap();

    let _o1 = fl.allocate_mem(256).unwrap(); // [0..256]
    let _o2 = fl.allocate_mem(256).unwrap(); // [256..512]

    // Freed in ascending order; the second free is adjacent to the root and
    // triggers a merge back into one 512-byte block.
    fl.add_freed_mem(0, 256).unwrap();
    fl.add_freed_mem(256, 256).unwrap();

    assert_eq!(fl.allocate_mem(512).unwrap(), 0);
}

#[test]
#[serial]
fn test_merge_three_adjacent_blocks_into_one() {
    let mut fl = FreeList::new(768).unwrap();

    let _o1 = fl.allocate_mem(256).unwrap(); // [0..256]
    let _o2 = fl.allocate_mem(256).unwrap(); // [256..512]
    let _o3 = fl.allocate_mem(256).unwrap(); // [512..768]

    // Free with the lowest region first so each subsequent adjacent free
    // merges into the growing root block.
    fl.add_freed_mem(0, 256).unwrap();
    fl.add_freed_mem(256, 256).unwrap();
    fl.add_freed_mem(512, 256).unwrap();

    assert_eq!(
        fl.allocate_mem(768).expect("all three should have merged"),
        0
    );
}

#[test]
#[serial]
fn test_merge_with_scrambled_free_order_higher_first() {
    let mut fl = FreeList::new(768).unwrap();

    let _o1 = fl.allocate_mem(256).unwrap(); // [0..256]
    let _o2 = fl.allocate_mem(256).unwrap(); // [256..512]
    let _o3 = fl.allocate_mem(256).unwrap(); // [512..768]

    fl.add_freed_mem(0, 256).unwrap();
    fl.add_freed_mem(512, 256).unwrap();
    fl.add_freed_mem(256, 256).unwrap();

    assert_eq!(
        fl.allocate_mem(768)
            .expect("scrambled frees should still merge"),
        0
    );
}

#[test]
#[serial]
fn test_merge_only_adjacent_leaves_gap_intact() {
    let mut fl = FreeList::new(1024).unwrap();

    let _a = fl.allocate_mem(256).unwrap(); // [0..256]
    let _b = fl.allocate_mem(256).unwrap(); // [256..512]
    let _c = fl.allocate_mem(256).unwrap(); // [512..768]
    let _d = fl.allocate_mem(256).unwrap(); // [768..1024]

    // Free A then B (adjacent -> merge to [0..512]); leave C allocated;
    // free D alone. Result: one 512 block at 0 and one 256 block at 768.
    fl.add_freed_mem(0, 256).unwrap();
    fl.add_freed_mem(256, 256).unwrap();
    fl.add_freed_mem(768, 256).unwrap();

    assert_eq!(fl.allocate_mem(512).expect("merged 512 block"), 0);
    assert!(
        fl.allocate_mem(512).is_err(),
        "only a lone 256 block should remain"
    );
    assert_eq!(fl.allocate_mem(256).unwrap(), 768);
}

#[test]
#[serial]
fn test_free_non_adjacent_blocks_stay_separate() {
    let mut fl = FreeList::new(768).unwrap();

    let _o1 = fl.allocate_mem(256).unwrap();
    let _o2 = fl.allocate_mem(256).unwrap();
    let _o3 = fl.allocate_mem(256).unwrap();

    fl.add_freed_mem(0, 256).unwrap();
    fl.add_freed_mem(512, 256).unwrap();

    assert!(
        fl.allocate_mem(768).is_err(),
        "non-adjacent blocks must not merge across the gap"
    );
    assert_eq!(fl.allocate_mem(256).unwrap(), 0);
}

#[test]
#[serial]
fn test_merge_chain_collapses_when_freed_ascending() {
    let mut fl = FreeList::new(1024).unwrap();

    // Eight 128-byte chunks.
    for _ in 0..8 {
        let _ = fl.allocate_mem(128).unwrap();
    }

    // Free strictly ascending so every adjacent free coalesces into the root.
    for off in [0, 128, 256, 384, 512, 640, 768, 896] {
        fl.add_freed_mem(off, 128).unwrap();
    }

    assert_eq!(
        fl.allocate_mem(1024)
            .expect("entire range should have merged"),
        0
    );
}

#[test]
#[serial]
fn test_merge_then_split_then_merge_again() {
    let mut fl = FreeList::new(512).unwrap();

    // Split into two, free both (merge to 512), re-split, free again.
    let _a = fl.allocate_mem(256).unwrap();
    let _b = fl.allocate_mem(256).unwrap();
    fl.add_freed_mem(0, 256).unwrap();
    fl.add_freed_mem(256, 256).unwrap();

    // Full block is back; carve and free once more to confirm reusability.
    assert_eq!(fl.allocate_mem(512).unwrap(), 0);
    fl.add_freed_mem(0, 512).unwrap();
    assert_eq!(fl.allocate_mem(256).unwrap(), 0);
    assert_eq!(fl.allocate_mem(256).unwrap(), 256);
}

#[test]
#[serial]
fn test_free_below_root_becomes_new_root() {
    let mut fl = FreeList::new(1024).unwrap();
    let _ = fl.allocate_mem(1024).unwrap();

    fl.add_freed_mem(512, 128).unwrap();
    fl.add_freed_mem(0, 128).unwrap();

    assert!(fl.allocate_mem(256).is_err());
    assert_eq!(fl.allocate_mem(128).unwrap(), 0);
    assert_eq!(fl.allocate_mem(128).unwrap(), 512);
}

#[test]
#[serial]
fn test_adjacent_free_below_root_merges_on_insert() {
    let mut fl = FreeList::new(512).unwrap();
    let _ = fl.allocate_mem(128).unwrap();

    fl.add_freed_mem(0, 128).unwrap();

    // The freed block lands below the current root (offset 0 <= root's
    // offset 128) and is adjacent to it, so inserting it must merge the two
    // back into a single 512-byte block.
    assert_eq!(
        fl.allocate_mem(512)
            .expect("adjacent new-root block should have merged"),
        0
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Drop
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_freelist_drop_does_not_panic() {
    {
        let mut fl = FreeList::new(4096).unwrap();
        let _ = fl.allocate_mem(512).unwrap();
        fl.add_freed_mem(0, 512).unwrap();
    }
}

#[test]
#[serial]
fn test_drop_with_multiple_blocks() {
    let mut fl = FreeList::new(1024).unwrap();
    let _ = fl.allocate_mem(1024).unwrap();
    fl.add_freed_mem(0, 128).unwrap();
    fl.add_freed_mem(256, 128).unwrap();
    fl.add_freed_mem(512, 128).unwrap();
}

// ─────────────────────────────────────────────────────────────────────────────
// NodePool
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_node_pool_new_reserves_requested_capacity() {
    let pool = NodePool::new(16).expect("NodePool::new should succeed");
    assert_eq!(pool.capacity, 16);
    assert_eq!(
        pool.bump, 0,
        "a fresh pool shouldn't have handed out any slots"
    );
    assert!(
        pool.free_slots.is_none(),
        "a fresh pool has nothing to recycle"
    );
}

#[test]
#[serial]
fn test_node_pool_new_rejects_zero_capacity() {
    // `expect_err` would require `NodePool: Debug` (to print it if this were
    // `Ok`), so match instead of pulling in a derive just for this assertion.
    match NodePool::new(0) {
        Ok(_) => panic!("NodePool::new(0) should be rejected"),
        Err(err) => assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput),
    }
}

#[test]
#[serial]
fn test_acquire_initializes_fields() {
    let mut pool = NodePool::new(4).unwrap();
    let node = pool.acquire(128, 64, None).unwrap();

    unsafe {
        assert_eq!(node.as_ref().offset, 128);
        assert_eq!(node.as_ref().size, 64);
        assert!(node.as_ref().next.is_none());
    }
}

#[test]
#[serial]
fn test_acquire_preserves_given_next_pointer() {
    let mut pool = NodePool::new(4).unwrap();
    let tail = pool.acquire(64, 64, None).unwrap();
    let head = pool.acquire(0, 64, Some(tail)).unwrap();

    unsafe {
        assert_eq!(head.as_ref().next, Some(tail));
    }
}

#[test]
#[serial]
fn test_acquire_bump_allocates_from_pool_storage() {
    let mut pool = NodePool::new(4).unwrap();
    let node = pool.acquire(0, 64, None).unwrap();

    let base = pool.storage.as_ptr() as usize;
    let end = base + pool.capacity * mem::size_of::<FreeBlock>();
    let addr = node.as_ptr() as usize;

    assert!(
        (base..end).contains(&addr),
        "first acquire should be carved out of the pool's own mmap"
    );
    assert_eq!(pool.bump, 1, "bump pointer should advance on a fresh slot");
}

#[test]
#[serial]
fn test_acquire_hands_out_distinct_slots_without_reuse() {
    let mut pool = NodePool::new(8).unwrap();
    let mut ptrs = Vec::new();

    for i in 0..8 {
        let ptr = pool.acquire(i * 64, 64, None).unwrap();
        ptrs.push(ptr.as_ptr() as usize);
    }

    for (i, &p) in ptrs.iter().enumerate() {
        for &q in &ptrs[i + 1..] {
            assert_ne!(p, q, "bump-allocated slots must be distinct");
        }
    }
    assert_eq!(pool.bump, 8);
}

#[test]
#[serial]
fn test_release_recycles_slot_for_next_acquire() {
    let mut pool = NodePool::new(4).unwrap();
    let first = pool.acquire(0, 64, None).unwrap();

    pool.release(first);
    assert!(
        pool.free_slots.is_some(),
        "released pool slot should sit on the free stack"
    );
    assert_eq!(pool.bump, 1, "releasing must not rewind the bump pointer");

    let second = pool.acquire(64, 32, None).unwrap();
    assert_eq!(
        second.as_ptr(),
        first.as_ptr(),
        "acquire should recycle the freed slot before touching new bump slots"
    );
    assert!(
        pool.free_slots.is_none(),
        "free stack should be drained once its only entry is reused"
    );
}

#[test]
#[serial]
fn test_release_is_preferred_over_extending_bump() {
    let mut pool = NodePool::new(8).unwrap();
    let a = pool.acquire(0, 64, None).unwrap();
    let _b = pool.acquire(64, 64, None).unwrap();
    assert_eq!(pool.bump, 2);

    pool.release(a);

    // A third acquire should come from the free stack (reusing `a`), not
    // advance the bump pointer to a fresh, never-touched slot.
    let c = pool.acquire(128, 64, None).unwrap();
    assert_eq!(c.as_ptr(), a.as_ptr());
    assert_eq!(
        pool.bump, 2,
        "bump pointer should be untouched when a recycled slot satisfies the acquire"
    );
}

#[test]
#[serial]
fn test_release_free_stack_is_lifo() {
    let mut pool = NodePool::new(8).unwrap();
    let a = pool.acquire(0, 64, None).unwrap();
    let b = pool.acquire(64, 64, None).unwrap();

    pool.release(a);
    pool.release(b);

    // Most-recently-released slot should come back first.
    let first = pool.acquire(0, 1, None).unwrap();
    assert_eq!(first.as_ptr(), b.as_ptr());

    let second = pool.acquire(0, 1, None).unwrap();
    assert_eq!(second.as_ptr(), a.as_ptr());
}

#[test]
#[serial]
fn test_acquire_falls_back_to_mmap_once_pool_is_exhausted() {
    let mut pool = NodePool::new(1).unwrap();
    let in_pool = pool.acquire(0, 64, None).unwrap();

    let base = pool.storage.as_ptr() as usize;
    let end = base + pool.capacity * mem::size_of::<FreeBlock>();
    assert!((base..end).contains(&(in_pool.as_ptr() as usize)));

    // The pool has no free slots and bump == capacity, so this must fall
    // back to an individually mmap'd node rather than erroring or aliasing
    // `in_pool`.
    let overflow = pool.acquire(64, 64, None).unwrap();
    let overflow_addr = overflow.as_ptr() as usize;

    assert!(
        !(base..end).contains(&overflow_addr),
        "overflow slot should be a standalone mmap outside pool storage"
    );
    assert_ne!(overflow.as_ptr(), in_pool.as_ptr());

    unsafe {
        assert_eq!(overflow.as_ref().offset, 64);
        assert_eq!(overflow.as_ref().size, 64);
    }

    // Clean up the fallback allocation so the test doesn't leak the mapping.
    unsafe { FreeBlock::deallocate_mmapped(overflow) };
}

#[test]
#[serial]
fn test_release_of_fallback_node_does_not_join_free_stack() {
    let mut pool = NodePool::new(1).unwrap();
    let in_pool = pool.acquire(0, 64, None).unwrap();
    let overflow = pool.acquire(64, 64, None).unwrap();

    // Prime the free stack with a genuine pool slot first.
    pool.release(in_pool);
    assert_eq!(pool.free_slots, Some(in_pool));

    // Releasing the fallback (non-pool) node should munmap it directly
    // instead of being pushed onto the pool's free stack.
    pool.release(overflow);
    assert_eq!(
        pool.free_slots,
        Some(in_pool),
        "a fallback node must not be recycled into pool storage"
    );
}

#[test]
#[serial]
fn test_freelist_new_sizes_pool_from_mem_size() {
    // Large enough that the mem_size-derived capacity dominates the floor,
    // so this isolates the "scales with mem_size" behavior from it.
    let mem_size = BYTES_PER_RESERVED_NODE * 200;
    let fl = FreeList::new(mem_size).unwrap();
    assert_eq!(fl.pool.capacity, 200);
}

#[test]
#[serial]
fn test_freelist_new_floors_pool_capacity_for_small_arenas() {
    // A tiny arena would otherwise round down to a pool too small to be
    // useful; `MIN_POOL_CAPACITY` guarantees a sane floor.
    let fl = FreeList::new(1).unwrap();
    assert_eq!(fl.pool.capacity, MIN_POOL_CAPACITY);
}
