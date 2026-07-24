use crate::error::AllocationError;
use core::ffi::c_void;
use memmap2::MmapMut;
use std::{
    io::Error,
    mem::{self},
    ptr::NonNull,
};

pub type Offset = usize;
pub type Size = usize;

/// One slot's worth of bytes per this many bytes of arena, used to size
/// `NodePool`'s upfront reservation. `mmap` only reserves virtual address
/// space eagerly (pages are committed lazily on first touch), so it's cheap
/// to size this generously rather than precisely.
const BYTES_PER_RESERVED_NODE: usize = 32;

/// Floor on the pool's slot count so tiny arenas still get a usable pool
/// instead of one sized down to almost nothing.
const MIN_POOL_CAPACITY: usize = 64;

/// A sorted, singly-linked list of an arena's currently-free byte ranges,
/// ordered by offset. Backs `Allocator`'s first-fit bookkeeping.
pub struct FreeList {
    /// Head of the offset-sorted list; `None` when nothing is free.
    root: Option<NonNull<FreeBlock>>,
    /// Backing storage for this list's own `FreeBlock` nodes.
    pool: NodePool,
}

impl FreeList {
    /// Creates a list with a single free block covering `[0, mem_size)`, and
    /// sizes its `NodePool` from `mem_size` (see `BYTES_PER_RESERVED_NODE`).
    pub fn new(mem_size: usize) -> Result<FreeList, Error> {
        const STARTING_OFFSET: usize = 0;

        let capacity = (mem_size / BYTES_PER_RESERVED_NODE).max(MIN_POOL_CAPACITY);
        let mut pool = NodePool::new(capacity)?;
        let root = pool.acquire(STARTING_OFFSET, mem_size, None)?;

        Ok(Self {
            root: Some(root),
            pool,
        })
    }

    /// Finds a first-fit free block for `size`, carves it off the front, and
    /// returns the offset of the reserved region.
    pub fn allocate_mem(&mut self, size: Size) -> Result<Offset, AllocationError> {
        let node = FreeBlock::find_first_fit(&mut self.root, size);
        FreeBlock::remove_allocated_mem(&mut self.pool, node, size)
    }

    /// Returns `[offset, offset + size)` to the free list, inserted in
    /// offset order, then coalesces it with any byte-adjacent neighbors.
    pub fn add_freed_mem(&mut self, offset: usize, size: usize) -> Result<(), Error> {
        match self.root {
            Some(mut root) => {
                let root = unsafe { root.as_mut() };

                if root.offset < offset {
                    root.add_freed_mem(&mut self.pool, offset, size)?;
                } else {
                    let new_root = self.pool.acquire(offset, size, self.root)?;
                    self.root = Some(new_root);
                }
            }
            None => {
                let new_root = self.pool.acquire(offset, size, None)?;
                self.root = Some(new_root);
            }
        }

        // Merge unconditionally, regardless of whether the freed block landed
        // as the new root or was inserted further down the list. Previously
        // this only ran on the "inserted after root" path, so a freed block
        // that became the new root (because its offset was <= the current
        // root's) never got a chance to coalesce with its neighbor, leaking
        // the arena into permanent fragments under concurrent alloc/dealloc
        // churn.
        if let Some(mut root) = self.root {
            unsafe { root.as_mut() }.merge_blocks(&mut self.pool);
        }

        Ok(())
    }
}

impl Drop for FreeList {
    fn drop(&mut self) {
        let mut curr_node = self.root.take();

        while let Some(node) = curr_node {
            curr_node = unsafe { node.as_ref().next };
            self.pool.release(node);
        }
    }
}

/// Fixed-capacity slab of `FreeBlock`-sized storage, reserved with a single
/// upfront `mmap` in `FreeList::new`. Node churn (splits in
/// `remove_allocated_mem`, inserts in `add_freed_mem`) hands out and reclaims
/// slots from this pool instead of syscalling per node, which is what made
/// alloc/dealloc-heavy workloads slow under the old one-`mmap`-per-node
/// design.
///
/// Reclaimed slots are threaded into an intrusive free stack via the slot's
/// own `next` field — no separate bookkeeping allocation is needed for that,
/// which matters because this crate can be registered as `#[global_allocator]`
/// and can't use `Box`/`Vec` for its own metadata without risking recursion.
///
/// If the pool is ever exhausted (more live nodes than `capacity`), `acquire`
/// falls back to an individual `mmap` per node, same as the old behavior, so
/// pathological fragmentation still works correctly — it just loses the
/// speedup for the slots beyond the pool's budget.
struct NodePool {
    storage: MmapMut,
    capacity: usize,
    bump: usize,
    free_slots: Option<NonNull<FreeBlock>>,
}

impl NodePool {
    /// Reserves `capacity` node-sized slots in one `mmap` call.
    ///
    /// Errors if `capacity` is zero — a pool with no slots can never satisfy
    /// an `acquire` from its bump path, so it's rejected outright rather than
    /// silently flooring to something usable.
    fn new(capacity: usize) -> Result<Self, Error> {
        if capacity == 0 {
            return Err(Error::new(
                std::io::ErrorKind::InvalidInput,
                "NodePool capacity must be greater than zero",
            ));
        }

        let storage = MmapMut::map_anon(capacity * mem::size_of::<FreeBlock>())?;

        Ok(Self {
            storage,
            capacity,
            bump: 0,
            free_slots: None,
        })
    }

    /// Hands out an initialized slot: a recycled one if available, otherwise
    /// the next never-touched slot in the pool, otherwise (pool exhausted) a
    /// one-off `mmap`.
    fn acquire(
        &mut self,
        offset: usize,
        size: usize,
        next: Option<NonNull<FreeBlock>>,
    ) -> Result<NonNull<FreeBlock>, Error> {
        let ptr = if let Some(slot) = self.free_slots {
            self.free_slots = unsafe { slot.as_ref().next };
            slot
        } else if self.bump < self.capacity {
            let base = self.storage.as_mut_ptr() as *mut FreeBlock;
            let slot = unsafe { NonNull::new_unchecked(base.add(self.bump)) };
            self.bump += 1;
            slot
        } else {
            return FreeBlock::new_mmapped(offset, size, next);
        };

        unsafe {
            let raw = ptr.as_ptr();
            (*raw).offset = offset;
            (*raw).size = size;
            (*raw).next = next;
        }

        Ok(ptr)
    }

    /// Returns a slot for reuse if it came from `storage`; otherwise it must
    /// have come from the exhausted-pool `mmap` fallback, so it's munmapped
    /// directly instead of being pushed onto the free stack.
    fn release(&mut self, mut ptr: NonNull<FreeBlock>) {
        let base = self.storage.as_ptr() as usize;
        let end = base + self.capacity * mem::size_of::<FreeBlock>();
        let addr = ptr.as_ptr() as usize;

        if addr >= base && addr < end {
            unsafe { ptr.as_mut() }.next = self.free_slots;
            self.free_slots = Some(ptr);
        } else {
            unsafe { FreeBlock::deallocate_mmapped(ptr) };
        }
    }
}

/// A node in `FreeList`'s sorted, singly-linked list of free regions.
///
/// Storage for these nodes normally comes from `NodePool`, not from a `mmap`
/// per node — see `NodePool` for why, and `new_mmapped`/`deallocate_mmapped`
/// for the (rare) fallback path.
struct FreeBlock {
    /// Start of the free region, in bytes from the arena's base.
    offset: usize,
    /// Length of the free region, in bytes.
    size: usize,
    /// Next block in offset-ascending order, if any.
    next: Option<NonNull<Self>>,
}

impl FreeBlock {
    /// Fallback used only once `NodePool`'s capacity is exhausted: allocates
    /// and initializes a node via its own anonymous `mmap`, matching this
    /// crate's original (slower) per-node behavior.
    fn new_mmapped(
        offset: usize,
        size: usize,
        next: Option<NonNull<Self>>,
    ) -> Result<NonNull<Self>, Error> {
        unsafe {
            let mut mem = MmapMut::map_anon(mem::size_of::<Self>())?;
            let ptr = mem.as_mut_ptr() as *mut FreeBlock;

            mem::forget(mem);

            (*ptr).offset = offset;
            (*ptr).size = size;
            (*ptr).next = next;

            Ok(NonNull::new_unchecked(ptr))
        }
    }

    /// Walks the list for the first node big enough for `size`; returns the
    /// slot holding it (or the trailing `None`) for in-place removal/mutation.
    fn find_first_fit(
        node_ptr: &mut Option<NonNull<Self>>,
        size: usize,
    ) -> &mut Option<NonNull<Self>> {
        if let Some(node) = node_ptr {
            let node_size = unsafe { node.as_ref().size };

            if size <= node_size {
                return node_ptr;
            }

            let next = unsafe { &mut node.as_mut().next };
            return Self::find_first_fit(next, size);
        }

        node_ptr
    }

    /// Inserts a freed region after `self`, keeping the list sorted by offset.
    /// Does not merge adjacent blocks; callers must follow up with `merge_blocks`.
    fn add_freed_mem(
        &mut self,
        pool: &mut NodePool,
        offset: usize,
        size: usize,
    ) -> Result<(), Error> {
        unsafe {
            match self.next {
                Some(mut block) => {
                    let block = block.as_mut() as &mut FreeBlock;
                    if self.offset < offset && offset < block.offset {
                        let new_node = pool.acquire(offset, size, self.next)?;
                        self.next = Some(new_node);

                        Ok(())
                    } else {
                        block.add_freed_mem(pool, offset, size)
                    }
                }
                None => {
                    let new_node = pool.acquire(offset, size, None)?;
                    self.next = Some(new_node);

                    Ok(())
                }
            }
        }
    }

    /// Carves `size` bytes off the front of the node found by `find_first_fit`,
    /// dropping the node entirely if it's fully consumed. Returns its offset.
    fn remove_allocated_mem(
        pool: &mut NodePool,
        node_ptr: &mut Option<NonNull<Self>>,
        size: usize,
    ) -> Result<Offset, AllocationError> {
        unsafe {
            match node_ptr {
                &mut Some(mut node_ptr_inner) => {
                    let node = node_ptr_inner.as_mut();
                    let offset = node.offset;

                    if node.size == size {
                        *node_ptr = node.next;

                        pool.release(node_ptr_inner);

                        Ok(offset)
                    } else {
                        node.size -= size;
                        node.offset += size;

                        Ok(offset)
                    }
                }
                None => Err(AllocationError::FailedToFit),
            }
        }
    }

    /// Recursively coalesces `self` with its next node(s) while they're
    /// byte-contiguous, returning each absorbed node to `pool`.
    fn merge_blocks(&mut self, pool: &mut NodePool) {
        unsafe {
            if let Some(mut next_node_ptr) = self.next {
                let next_node = next_node_ptr.as_mut();

                if self.offset + self.size == next_node.offset {
                    self.size += next_node.size;
                    self.next = next_node.next;

                    let next_node_ptr: NonNull<Self> =
                        NonNull::new_unchecked(next_node as *mut Self);
                    pool.release(next_node_ptr);

                    self.merge_blocks(pool);
                } else {
                    next_node.merge_blocks(pool);
                }
            }
        }
    }

    /// Fallback counterpart to `new_mmapped`: frees a node's own backing
    /// `mmap` allocation directly. Only used for nodes that were created via
    /// that fallback (see `NodePool::release`). Caller must ensure `ptr` is
    /// unlinked from the list first.
    unsafe fn deallocate_mmapped(ptr: NonNull<Self>) {
        #[cfg(unix)]
        {
            let _ = unsafe { libc::munmap(ptr.as_ptr() as *mut c_void, mem::size_of::<Self>()) };
        }

        #[cfg(windows)]
        {
            const REQUIRED_VALUE_BY_WINDOWS_API: usize = 0;

            unsafe {
                windows_sys::Win32::System::Memory::VirtualFree(
                    ptr.as_ptr() as *mut c_void,
                    REQUIRED_VALUE_BY_WINDOWS_API,
                    windows_sys::Win32::System::Memory::MEM_RELEASE,
                )
            }
        }

        #[cfg(not(any(unix, windows)))]
        {
            compile_error!(
                "FreeBlock::deallocate_mmapped is not implemented for this platform visit repo for more info"
            );
        }
    }
}

#[cfg(test)]
#[path = "primitives_tests.rs"]
mod tests;
