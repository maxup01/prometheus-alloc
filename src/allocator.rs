use crate::primitives::{FreeList, Size};
use memmap2::MmapMut;
use std::{
    alloc::{GlobalAlloc, Layout},
    io::Error,
    ptr::null_mut,
    sync::Mutex,
};

/// A fixed-capacity, `mmap`-backed arena allocator that implements
/// [`GlobalAlloc`].
///
/// `Allocator::new` reserves `mem_size` bytes of anonymous memory up front
/// with a single `mmap` call, and every subsequent `alloc`/`dealloc` is
/// served out of that one arena via a first-fit, offset-sorted free list
/// (see the crate's `primitives` module). It never grows: once the arena is
/// exhausted, `alloc` returns a null pointer instead of requesting more
/// memory or falling back to another allocator.
///
/// # Example
///
/// ```
/// use prometheus_alloc::Allocator;
/// use std::alloc::{GlobalAlloc, Layout};
///
/// let alloc = Allocator::new(4096).expect("failed to reserve arena");
/// let layout = Layout::from_size_align(128, 1).unwrap();
///
/// unsafe {
///     let ptr = alloc.alloc(layout);
///     assert!(!ptr.is_null());
///     ptr.write_bytes(0xAB, 128);
///     alloc.dealloc(ptr, layout);
/// }
/// ```
///
/// # Caveats
///
/// - **Alignment is not honored.** `alloc` only ever looks at
///   [`Layout::size`]; [`Layout::align`] is ignored, so a returned pointer is
///   guaranteed to land somewhere inside the arena but *not* guaranteed to
///   satisfy the requested alignment. Don't register this as a
///   `#[global_allocator]` for a program that allocates over-aligned types
///   without separately confirming that's safe for your workload.
/// - **Fixed capacity, no growth path.** Once the arena fills up, `alloc`
///   returns a null pointer (as the `GlobalAlloc` contract requires) rather
///   than panicking, growing, or delegating elsewhere.
/// - **`dealloc` zeroes the freed region** before returning it to the free
///   list, so stale data never leaks into the next allocation that reuses
///   it — at the cost of a `size`-proportional `memset` on every free.
/// - **Lock poisoning is fatal.** Free-list bookkeeping is guarded by a
///   `Mutex`; if a panic ever occurs while it's held, every subsequent
///   `alloc`/`dealloc` on this `Allocator` panics too rather than proceeding
///   over potentially corrupted state.
pub struct Allocator {
    /// The single up-front `mmap` backing every allocation handed out.
    mem: MmapMut,
    /// First-fit free-space bookkeeping for `mem`; see `primitives::FreeList`.
    free_list: Mutex<FreeList>,
}

impl Allocator {
    /// Reserves `mem_size` bytes via a single anonymous `mmap` and sets up
    /// an empty-of-allocations free list covering the whole arena.
    ///
    /// Fails if the underlying `mmap` call fails (e.g. the OS refuses a
    /// mapping of that size).
    pub fn new(mem_size: usize) -> Result<Self, Error> {
        let mem = MmapMut::map_anon(mem_size)?;
        let free_list = FreeList::new(mem_size)?;

        Ok(Self {
            mem,
            free_list: Mutex::new(free_list),
        })
    }

    /// Finds `size` free bytes via first-fit and returns a pointer into the
    /// arena, or a null pointer if no free region is big enough.
    fn allocate(&self, size: Size) -> *mut u8 {
        let mut free_list = self.free_list.lock().expect("Managed memory is corrupted");

        let offset = free_list.allocate_mem(size);

        match offset {
            Ok(offset) => self.mem[offset..].as_ptr() as *mut u8,
            Err(_) => null_mut(),
        }
    }

    /// Zeroes `size` bytes at `ptr` and returns that range to the free list
    /// for reuse. `ptr` must be a still-live pointer previously returned by
    /// `allocate` on this same `Allocator`, with the same `size`.
    fn dealloc(&self, ptr: *mut u8, size: Size) {
        let mut free_list = self.free_list.lock().expect("Managed memory is corrupted");

        unsafe { ptr.write_bytes(0, size) };
        let offset = (ptr as usize) - (self.mem.as_ptr() as usize);

        free_list
            .add_freed_mem(offset, size)
            .expect("Allocator's free list is ");
    }
}

/// See the [`Allocator`] type docs, particularly the alignment caveat:
/// `layout.align()` is not honored by either method here.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.allocate(layout.size())
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        self.dealloc(ptr, layout.size());
    }
}

// Safety: every access to shared state (`free_list`) goes through a `Mutex`,
// and `mem` is only ever read via offsets handed out exclusively by that
// same lock, so concurrent access from multiple threads is sound.
unsafe impl Send for Allocator {}
unsafe impl Sync for Allocator {}

#[cfg(test)]
#[path = "allocator_tests.rs"]
mod tests;
