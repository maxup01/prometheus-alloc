use super::*;
use serial_test::serial;

#[test]
#[serial]
fn test_alloc_returns_non_null() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let ptr = alloc.allocate(64);
    assert!(!ptr.is_null());
}

#[test]
#[serial]
fn test_alloc_is_writable() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let ptr = alloc.allocate(64);
    unsafe {
        ptr.write_bytes(0xAB, 64);
        assert_eq!(*ptr, 0xAB);
    }
}

#[test]
#[serial]
fn test_alloc_multiple_non_overlapping() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let ptr1 = alloc.allocate(64);
    let ptr2 = alloc.allocate(64);

    assert!(!ptr1.is_null());
    assert!(!ptr2.is_null());

    let diff = (ptr2 as isize) - (ptr1 as isize);
    assert!(diff.unsigned_abs() >= 64);
}

#[test]
#[serial]
fn test_alloc_many() {
    let alloc = Allocator::new(4096).expect("Failed to create allocator");
    let mut ptrs = Vec::new();

    for _ in 0..16 {
        ptrs.push(alloc.allocate(64));
    }

    for (i, &p) in ptrs.iter().enumerate() {
        assert!(!p.is_null());
        for &q in &ptrs[i + 1..] {
            assert_ne!(p, q);
        }
    }
}

#[test]
#[serial]
fn test_dealloc_then_realloc() {
    let alloc = Allocator::new(256).expect("Failed to create allocator");
    let ptr = alloc.allocate(64);
    unsafe { alloc.dealloc(ptr, 64) };
    let ptr2 = alloc.allocate(64);
    assert!(!ptr2.is_null());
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
    assert_eq!(ptr1, ptr2);
}

#[test]
#[serial]
#[should_panic]
fn test_alloc_beyond_capacity_panics() {
    let alloc = Allocator::new(128).expect("Failed to create allocator");
    let _p1 = alloc.allocate(64);
    let _p2 = alloc.allocate(64);
    let _p3 = alloc.allocate(64);
}

#[test]
#[serial]
fn test_fill_and_free_all_then_reallocate() {
    let alloc = Allocator::new(512).expect("Failed to create allocator");
    let mut ptrs = Vec::new();

    for _ in 0..8 {
        ptrs.push(alloc.allocate(64));
    }
    for ptr in ptrs {
        unsafe { alloc.dealloc(ptr, 64) };
    }

    let ptr = alloc.allocate(256);
    assert!(!ptr.is_null());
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
fn test_written_data_persists_until_dealloc() {
    let alloc = Allocator::new(1024).expect("Failed to create allocator");
    let ptr = alloc.allocate(8);

    unsafe {
        let slice = std::slice::from_raw_parts_mut(ptr, 8);
        slice.copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let _other = alloc.allocate(8);
        assert_eq!(slice, &[1, 2, 3, 4, 5, 6, 7, 8]);
    }
}
