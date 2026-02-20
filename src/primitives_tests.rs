use super::*;
use serial_test::serial;

// ── FreeList::new ────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_freelist_new_creates_single_block() {
    let mut fl = FreeList::new(1024).expect("FreeList::new should succeed");
    // If the root block exists and covers the whole range, allocating the
    // entire size should return offset 0.
    let offset = fl.allocate_mem(1024).expect("should fit exactly");
    assert_eq!(offset, 0);
}

#[test]
#[serial]
fn test_freelist_new_zero_size() {
    // A zero-size free-list means nothing can be allocated.
    let mut fl = FreeList::new(0).expect("FreeList::new(0) should not fail at construction");
    let result = fl.allocate_mem(1);
    assert!(
        result.is_err(),
        "allocating from a zero-size list should fail"
    );
}

// ── FreeList::allocate_mem ───────────────────────────────────────────────────

#[test]
#[serial]
fn test_allocate_returns_offset_zero_for_first_allocation() {
    let mut fl = FreeList::new(4096).unwrap();
    let offset = fl.allocate_mem(128).unwrap();
    assert_eq!(offset, 0);
}

#[test]
#[serial]
fn test_allocate_exact_size() {
    let mut fl = FreeList::new(512).unwrap();
    let offset = fl.allocate_mem(512).unwrap();
    assert_eq!(offset, 0);
}

#[test]
#[serial]
fn test_allocate_larger_than_available_fails() {
    let mut fl = FreeList::new(256).unwrap();
    let result = fl.allocate_mem(512);
    assert!(result.is_err());
}

#[test]
#[serial]
fn test_allocate_from_empty_list_fails() {
    let mut fl = FreeList::new(64).unwrap();
    // Drain the only block.
    let _ = fl.allocate_mem(64).unwrap();
    let result = fl.allocate_mem(1);
    assert!(result.is_err());
}

// ── FreeList::add_freed_mem ──────────────────────────────────────────────────

#[test]
#[serial]
fn test_add_freed_mem_then_reallocate() {
    let mut fl = FreeList::new(256).unwrap();

    // Allocate the whole block, then free it, then allocate again.
    let offset = fl.allocate_mem(256).unwrap();
    assert_eq!(offset, 0);

    fl.add_freed_mem(0, 256)
        .expect("add_freed_mem should succeed");

    let offset2 = fl.allocate_mem(256).unwrap();
    assert_eq!(offset2, 0);
}

#[test]
#[serial]
fn test_free_and_merge_adjacent_blocks() {
    let mut fl = FreeList::new(512).unwrap();

    // Allocate two adjacent halves so we have no free memory.
    let _o1 = fl.allocate_mem(256).unwrap(); // [0..256]
    let _o2 = fl.allocate_mem(256).unwrap(); // [256..512]

    // Free them; merge should coalesce both back into a single 512-byte block.
    fl.add_freed_mem(0, 256).unwrap();
    fl.add_freed_mem(256, 256).unwrap();

    // After merging the full 512 bytes should be allocatable again.
    let offset = fl.allocate_mem(512).unwrap();
    assert_eq!(offset, 0);
}

#[test]
#[serial]
fn test_free_non_adjacent_blocks_stay_separate() {
    let mut fl = FreeList::new(768).unwrap();

    // Allocate three 256-byte chunks.
    let _o1 = fl.allocate_mem(256).unwrap(); // 0
    let _o2 = fl.allocate_mem(256).unwrap(); // 256
    let _o3 = fl.allocate_mem(256).unwrap(); // 512

    // Free only the first and third, leaving the middle allocated (gap at 256).
    fl.add_freed_mem(0, 256).unwrap();
    fl.add_freed_mem(512, 256).unwrap();

    // Neither individual block is 768 bytes, so a full allocation should fail.
    assert!(fl.allocate_mem(768).is_err());

    // But a 256-byte allocation should succeed (first-fit from block at 0).
    let o = fl.allocate_mem(256).unwrap();
    assert_eq!(o, 0);
}

#[test]
#[serial]
fn test_add_freed_mem_to_empty_root() {
    // Construct a list that starts with None root by exhausting it first.
    let mut fl = FreeList::new(128).unwrap();
    let _ = fl.allocate_mem(128).unwrap();

    // Now root is gone; adding freed memory should recreate the root.
    fl.add_freed_mem(0, 128)
        .expect("should succeed even with no root");
    let o = fl.allocate_mem(64).unwrap();
    assert_eq!(o, 0);
}

// ── Multiple allocations & mixed free/alloc ──────────────────────────────────

#[test]
#[serial]
fn test_multiple_sequential_allocations() {
    let mut fl = FreeList::new(1024).unwrap();

    let o1 = fl.allocate_mem(100).unwrap();
    let o2 = fl.allocate_mem(200).unwrap();
    let o3 = fl.allocate_mem(300).unwrap();

    // Offsets should be monotonically increasing (first-fit policy).
    assert!(o2 > o1, "second allocation should come after first");
    assert!(o3 > o2, "third allocation should come after second");
}

#[test]
#[serial]
fn test_freelist_drop_does_not_panic() {
    // Simply ensure the Drop impl runs without segfaulting or panicking.
    {
        let mut fl = FreeList::new(4096).unwrap();
        let _ = fl.allocate_mem(512).unwrap();
        fl.add_freed_mem(0, 512).unwrap();
    } // dropped here
}

// ── Edge-case sizes ──────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_allocate_size_one() {
    let mut fl = FreeList::new(1024).unwrap();
    let o = fl.allocate_mem(1).unwrap();
    assert_eq!(o, 0);
}

#[test]
#[serial]
fn test_large_allocation() {
    let size = 1024 * 1024 * 16; // 16 MiB
    let mut fl = FreeList::new(size).unwrap();
    let o = fl.allocate_mem(size).unwrap();
    assert_eq!(o, 0);
}
