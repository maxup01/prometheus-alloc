//! Integration tests for `Allocator` as a `GlobalAlloc` implementation.
//!
//! Unlike the unit tests in `src/allocator_tests.rs`, these only touch the
//! crate's public surface: `Allocator::new` plus the `alloc`/`dealloc` methods
//! it exposes through the standard `GlobalAlloc` trait (the same entry points
//! a `#[global_allocator]` registration would call).

use prometheus_alloc::Allocator;
use serial_test::serial;
use std::alloc::{GlobalAlloc, Layout};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::thread;

fn new_layout(size: usize) -> Layout {
    Layout::from_size_align(size, 1).expect("valid layout")
}

// ─────────────────────────────────────────────────────────────────────────────
// Basic alloc/dealloc through the trait
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn alloc_and_dealloc_round_trip() {
    let alloc = Allocator::new(4096).expect("failed to create allocator");
    let layout = new_layout(128);

    let ptr = unsafe { alloc.alloc(layout) };
    assert!(!ptr.is_null());

    unsafe {
        ptr.write_bytes(0xAB, 128);
        assert_eq!(*ptr, 0xAB);
        alloc.dealloc(ptr, layout);
    }
}

#[test]
#[serial]
fn dealloc_zeroes_and_frees_region_for_reuse() {
    let alloc = Allocator::new(1024).expect("failed to create allocator");
    let layout = new_layout(256);

    let first = unsafe { alloc.alloc(layout) };
    assert!(!first.is_null());
    unsafe {
        first.write_bytes(0x7E, 256);
        alloc.dealloc(first, layout);
    }

    let second = unsafe { alloc.alloc(layout) };
    assert_eq!(first, second, "freed region should be reused by next alloc");
    unsafe {
        for i in 0..256 {
            assert_eq!(*second.add(i), 0, "byte {i} was not zeroed after dealloc");
        }
        alloc.dealloc(second, layout);
    }
}

#[test]
#[serial]
fn exhaustion_then_recovery_after_dealloc() {
    let alloc = Allocator::new(256).expect("failed to create allocator");
    let full = new_layout(256);

    let ptr = unsafe { alloc.alloc(full) };
    assert!(!ptr.is_null());

    let overflow = unsafe { alloc.alloc(new_layout(1)) };
    assert!(overflow.is_null(), "allocator should report exhaustion");

    unsafe { alloc.dealloc(ptr, full) };

    let after = unsafe { alloc.alloc(new_layout(64)) };
    assert!(
        !after.is_null(),
        "capacity should be reclaimed after dealloc"
    );
    unsafe { alloc.dealloc(after, new_layout(64)) };
}

#[test]
#[serial]
fn many_distinct_allocations_do_not_overlap() {
    let alloc = Allocator::new(8192).expect("failed to create allocator");
    let layout = new_layout(64);
    let mut ptrs = Vec::new();

    for _ in 0..32 {
        let ptr = unsafe { alloc.alloc(layout) };
        assert!(!ptr.is_null());
        ptrs.push(ptr);
    }

    for (i, &p) in ptrs.iter().enumerate() {
        for &q in &ptrs[i + 1..] {
            assert_ne!(p, q, "two live allocations shared a pointer");
        }
    }

    for ptr in ptrs {
        unsafe { alloc.dealloc(ptr, layout) };
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Concurrency
// ─────────────────────────────────────────────────────────────────────────────

#[test]
#[serial]
fn concurrent_alloc_dealloc_through_trait() {
    let alloc = Arc::new(Allocator::new(1024 * 1024).expect("failed to create allocator"));
    let layout = new_layout(64);
    let mut handles = Vec::new();

    for _ in 0..16 {
        let alloc = Arc::clone(&alloc);
        handles.push(thread::spawn(move || {
            for _ in 0..200 {
                let ptr = unsafe { alloc.alloc(layout) };
                assert!(!ptr.is_null(), "allocation failed under concurrency");
                unsafe {
                    ptr.write_bytes(0x5A, 64);
                    assert_eq!(*ptr, 0x5A);
                    alloc.dealloc(ptr, layout);
                }
            }
        }));
    }

    for h in handles {
        h.join().expect("worker thread panicked");
    }
    // No leaks and no lost coalescing: the whole arena should still be
    // available as a single contiguous block after the workload settles.
    let whole_layout = new_layout(1024 * 1024);
    let whole = unsafe { alloc.alloc(whole_layout) };
    assert!(
        !whole.is_null(),
        "expected full capacity to be reclaimed after concurrent workload"
    );
    unsafe { alloc.dealloc(whole, whole_layout) };
}

#[test]
#[serial]
fn concurrent_allocations_never_alias_while_live() {
    let alloc = Arc::new(Allocator::new(1024 * 64).expect("failed to create allocator"));
    let layout = new_layout(128);
    // Tracks addresses that are *currently* checked out, not every address
    // ever handed out. The allocator legitimately reuses freed memory, so a
    // permanent "ever seen" record (the previous approach) produces false
    // positives as soon as one thread's dealloc'd address is picked up by a
    // later thread's alloc — that's correct reuse, not aliasing.
    let live: Arc<Mutex<HashSet<usize>>> = Arc::new(Mutex::new(HashSet::new()));
    let mut handles = Vec::new();

    for _ in 0..16 {
        let alloc = Arc::clone(&alloc);
        let live = Arc::clone(&live);
        handles.push(thread::spawn(move || {
            let ptr = unsafe { alloc.alloc(layout) };
            assert!(!ptr.is_null());
            assert!(
                live.lock().unwrap().insert(ptr as usize),
                "two live allocations aliased the same address"
            );
            // Hold the region briefly so other threads are likely to be
            // mid-allocation too, then release it.
            thread::yield_now();
            live.lock().unwrap().remove(&(ptr as usize));
            unsafe { alloc.dealloc(ptr, layout) };
        }));
    }

    for h in handles {
        h.join().expect("worker thread panicked");
    }

    assert!(
        live.lock().unwrap().is_empty(),
        "every allocation should have been released"
    );
}

#[test]
#[serial]
fn concurrent_mixed_sizes_do_not_corrupt_neighbors() {
    // Threads use different sizes, stamp their region with a thread-specific
    // byte pattern, hold it briefly, then re-check it before freeing. This
    // would catch a locking or coalescing bug that lets two threads' live
    // regions overlap.
    let alloc = Arc::new(Allocator::new(1024 * 256).expect("failed to create allocator"));
    let mut handles = Vec::new();

    for i in 0..8u8 {
        let alloc = Arc::clone(&alloc);
        handles.push(thread::spawn(move || {
            let size = 32 + (i as usize) * 16;
            let layout = new_layout(size);
            let pattern = i.wrapping_add(1);

            for _ in 0..50 {
                let ptr = unsafe { alloc.alloc(layout) };
                assert!(!ptr.is_null());
                unsafe {
                    ptr.write_bytes(pattern, size);
                    thread::yield_now();
                    for offset in 0..size {
                        assert_eq!(
                            *ptr.add(offset),
                            pattern,
                            "thread {i}'s region was corrupted by a neighbor"
                        );
                    }
                    alloc.dealloc(ptr, layout);
                }
            }
        }));
    }

    for h in handles {
        h.join().expect("worker thread panicked");
    }
}
