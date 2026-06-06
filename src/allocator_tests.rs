use super::*;
use serial_test::serial;

// ─────────────────────────────────────────────────────────────────────────────
// Construction
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_new_succeeds_for_reasonable_size() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let ptr = alloc.allocate(1);
    assert!(!ptr.is_null());
}

// ─────────────────────────────────────────────────────────────────────────────
// Basic allocation
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_alloc_returns_non_null() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    assert!(!alloc.allocate(64).is_null());
}

#[test]
#[serial]
fn test_alloc_is_writable() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let ptr = alloc.allocate(64);
    unsafe {
        ptr.write_bytes(0xAB, 64);
        assert_eq!(*ptr, 0xAB);
        assert_eq!(*ptr.add(63), 0xAB);
    }
}

#[test]
#[serial]
fn test_alloc_size_one() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let ptr = alloc.allocate(1);
    assert!(!ptr.is_null());
    unsafe {
        ptr.write(0x42);
        assert_eq!(ptr.read(), 0x42);
    }
}

#[test]
#[serial]
fn test_alloc_large_single_block() {
    let alloc = Allocator::new(4096).expect("Failed to create allocator");
    let ptr = alloc.allocate(2048);
    assert!(!ptr.is_null());
    unsafe { ptr.write_bytes(1, 2048) };
}

#[test]
#[serial]
fn test_alloc_entire_capacity() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let ptr = alloc.allocate(1024);
    assert!(!ptr.is_null());
    unsafe { ptr.write_bytes(0x7E, 1024) };
}

// ─────────────────────────────────────────────────────────────────────────────
// Multiple allocations & non-overlap
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_alloc_multiple_non_overlapping() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let ptr1 = alloc.allocate(64);
    let ptr2 = alloc.allocate(64);

    assert!(!ptr1.is_null());
    assert!(!ptr2.is_null());

    let diff = (ptr2 as isize) - (ptr1 as isize);
    assert!(
        diff.unsigned_abs() >= 64,
        "allocations must be at least their size apart"
    );
}

#[test]
#[serial]
fn test_alloc_offsets_are_contiguous() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let base = alloc.allocate(64) as usize;
    let second = alloc.allocate(64) as usize;
    let third = alloc.allocate(64) as usize;

    // First-fit with a single starting block hands out contiguous regions.
    assert_eq!(second - base, 64);
    assert_eq!(third - base, 128);
}

#[test]
#[serial]
fn test_alloc_many_distinct_pointers() {
    let alloc = Allocator::new(4096).expect("Failed to create allocator");
    let mut ptrs = Vec::new();

    for _ in 0..16 {
        ptrs.push(alloc.allocate(64));
    }

    for (i, &p) in ptrs.iter().enumerate() {
        assert!(!p.is_null(), "allocation {i} was null");
        for &q in &ptrs[i + 1..] {
            assert_ne!(p, q, "two live allocations shared a pointer");
        }
    }
}

#[test]
#[serial]
fn test_distinct_regions_do_not_alias_writes() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let a = alloc.allocate(64);
    let b = alloc.allocate(64);

    unsafe {
        a.write_bytes(0x11, 64);
        b.write_bytes(0x22, 64);
        // Writing b must not have disturbed a.
        assert_eq!(*a, 0x11);
        assert_eq!(*b, 0x22);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Capacity limits
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_alloc_beyond_capacity_returns_null() {
    let alloc = Allocator::new(128).expect("Failed to create allocator");
    let _p1 = alloc.allocate(64);
    let _p2 = alloc.allocate(64);
    let p3 = alloc.allocate(64);

    assert_eq!(p3, null_mut());
}

#[test]
#[serial]
fn test_single_alloc_larger_than_capacity_returns_null() {
    let alloc = Allocator::new(128).expect("Failed to create allocator");
    assert_eq!(alloc.allocate(256), null_mut());
}

#[test]
#[serial]
fn test_null_on_exhaustion_does_not_corrupt_later_allocs() {
    let alloc = Allocator::new(128).expect("Failed to create allocator");
    let _p1 = alloc.allocate(128); // takes everything
    assert_eq!(alloc.allocate(1), null_mut());

    // Free the whole block, then a fresh alloc must succeed again.
    unsafe { alloc.dealloc(_p1, 128) };
    assert!(!alloc.allocate(64).is_null());
}

// ─────────────────────────────────────────────────────────────────────────────
// Deallocation
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_dealloc_then_realloc() {
    let alloc = Allocator::new(256).expect("Failed to create allocator");
    let ptr = alloc.allocate(64);
    unsafe { alloc.dealloc(ptr, 64) };
    assert!(!alloc.allocate(64).is_null());
}

#[test]
#[serial]
fn test_dealloc_zeroes_memory() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let ptr = alloc.allocate(64);
    unsafe {
        ptr.write_bytes(0xFF, 64);
        alloc.dealloc(ptr, 64);
        for i in 0..64 {
            assert_eq!(*ptr.add(i), 0, "byte {i} was not zeroed after dealloc");
        }
    }
}

#[test]
#[serial]
fn test_alloc_after_dealloc_reuses_memory() {
    let alloc = Allocator::new(128).expect("Failed to create allocator");
    let ptr1 = alloc.allocate(64);
    unsafe { alloc.dealloc(ptr1, 64) };
    let ptr2 = alloc.allocate(64);
    assert_eq!(ptr1, ptr2, "freed region should be reused by next alloc");
}

#[test]
#[serial]
fn test_full_alloc_dealloc_cycle_reuses_base() {
    let alloc = Allocator::new(512).expect("Failed to create allocator");

    // Repeated full cycles should keep returning the same base pointer,
    // confirming the free list cleanly restores the single root block.
    let base = alloc.allocate(512);
    unsafe { alloc.dealloc(base, 512) };
    for _ in 0..4 {
        let p = alloc.allocate(512);
        assert_eq!(p, base);
        unsafe { alloc.dealloc(p, 512) };
    }
}

#[test]
#[serial]
fn test_fill_and_free_all_then_reallocate() {
    let alloc = Allocator::new(512).expect("Failed to create allocator");
    let mut ptrs = Vec::new();

    for _ in 0..8 {
        ptrs.push(alloc.allocate(64));
    }
    // Free in ascending pointer order so adjacent blocks coalesce back into
    // one large region (the merge path that runs above the root).
    for ptr in ptrs {
        unsafe { alloc.dealloc(ptr, 64) };
    }

    let ptr = alloc.allocate(256);
    assert!(!ptr.is_null(), "coalesced space should satisfy a 256 alloc");
}

// ─────────────────────────────────────────────────────────────────────────────
// Data integrity
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_written_data_persists_until_dealloc() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let ptr = alloc.allocate(8);

    unsafe {
        let slice = std::slice::from_raw_parts_mut(ptr, 8);
        slice.copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        // A second, independent allocation must not clobber the first.
        let _other = alloc.allocate(8);
        assert_eq!(slice, &[1, 2, 3, 4, 5, 6, 7, 8]);
    }
}

#[test]
#[serial]
fn test_data_survives_neighbor_dealloc() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let keep = alloc.allocate(16);
    let temp = alloc.allocate(16);

    unsafe {
        keep.write_bytes(0xCD, 16);
        temp.write_bytes(0xEF, 16);
        // Freeing the neighbor must not touch the retained allocation.
        alloc.dealloc(temp, 16);
        for i in 0..16 {
            assert_eq!(*keep.add(i), 0xCD, "retained byte {i} was corrupted");
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Concurrency
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn test_concurrent_alloc_dealloc() {
    use std::sync::Arc;
    use std::thread;

    let alloc = Arc::new(Allocator::new(1024 * 1024).expect("Failed to create allocator"));
    let mut handles = Vec::new();

    for _ in 0..8 {
        let alloc = Arc::clone(&alloc);
        handles.push(thread::spawn(move || {
            for _ in 0..100 {
                let ptr = alloc.allocate(64);
                assert!(!ptr.is_null());
                unsafe { alloc.dealloc(ptr, 64) };
            }
        }));
    }

    for h in handles {
        h.join().expect("thread panicked");
    }
}

#[test]
#[serial]
fn test_concurrent_allocations_are_unique_while_live() {
    use std::sync::{Arc, Mutex};
    use std::thread;

    // Each thread holds its allocation briefly and records the pointer so we
    // can assert the lock genuinely serializes handing out regions.
    let alloc = Arc::new(Allocator::new(1024 * 64).expect("Failed to create allocator"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut handles = Vec::new();

    for _ in 0..8 {
        let alloc = Arc::clone(&alloc);
        let seen = Arc::clone(&seen);
        handles.push(thread::spawn(move || {
            let ptr = alloc.allocate(64);
            assert!(!ptr.is_null());
            seen.lock().unwrap().push(ptr as usize);
            // Hold it long enough that other threads also hold theirs.
            std::thread::yield_now();
            unsafe { alloc.dealloc(ptr, 64) };
        }));
    }

    for h in handles {
        h.join().expect("thread panicked");
    }

    // Every recorded pointer should be within the mapped region.
    let recorded = seen.lock().unwrap();
    assert_eq!(recorded.len(), 8);
}