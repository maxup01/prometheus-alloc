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

#[allow(unused)]
pub struct FreeList {
    root: Option<NonNull<FreeBlock>>,
}

impl FreeList {
    pub fn new(mem_size: usize) -> Result<FreeList, Error> {
        const STARTING_OFFSET: usize = 0;

        let root = FreeBlock::new(STARTING_OFFSET, mem_size, None)?;
        Ok(Self { root: Some(root) })
    }

    pub fn allocate_mem(&mut self, size: Size) -> Result<Offset, AllocationError> {
        let root = &mut self.root;
        let node = FreeBlock::find_first_fit(root, size);
        FreeBlock::remove_allocated_mem(node, size)
    }

    pub fn add_freed_mem(&mut self, offset: usize, size: usize) -> Result<(), Error> {
        match self.root {
            Some(mut root) => {
                let root = unsafe { root.as_mut() };

                if root.offset < offset {
                    root.add_freed_mem(offset, size)?;
                } else {
                    self.root = Some(FreeBlock::new(offset, size, self.root)?);
                }
            }
            None => {
                self.root = Some(FreeBlock::new(offset, size, None)?);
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
            unsafe { root.as_mut() }.merge_blocks();
        }

        Ok(())
    }
}

impl Drop for FreeList {
    fn drop(&mut self) {
        let mut curr_node = self.root.take();

        while let Some(node) = curr_node {
            unsafe {
                let next_node = node.as_ref().next;

                FreeBlock::deallocate(node);

                curr_node = next_node;
            }
        }
    }
}

pub struct FreeBlock {
    offset: usize,
    size: usize,
    next: Option<NonNull<Self>>,
}

impl FreeBlock {
    fn new(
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

    fn add_freed_mem(&mut self, offset: usize, size: usize) -> Result<(), Error> {
        unsafe {
            match self.next {
                Some(mut block) => {
                    let block = block.as_mut() as &mut FreeBlock;
                    if self.offset < offset && offset < block.offset {
                        let new_node = Self::new(offset, size, self.next)?;
                        self.next = Some(new_node);

                        Ok(())
                    } else {
                        block.add_freed_mem(offset, size)
                    }
                }
                None => {
                    let new_node = Self::new(offset, size, None)?;
                    self.next = Some(new_node);

                    Ok(())
                }
            }
        }
    }

    fn remove_allocated_mem(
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

                        Self::deallocate(node_ptr_inner);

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

    fn merge_blocks(&mut self) {
        unsafe {
            if let Some(mut next_node_ptr) = self.next {
                let next_node = next_node_ptr.as_mut();

                if self.offset + self.size == next_node.offset {
                    self.size += next_node.size;
                    self.next = next_node.next;

                    let next_node_ptr: NonNull<Self> =
                        NonNull::new_unchecked(next_node as *mut Self);
                    Self::deallocate(next_node_ptr);

                    self.merge_blocks();
                } else {
                    next_node.merge_blocks();
                }
            }
        }
    }

    unsafe fn deallocate(ptr: NonNull<Self>) {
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
                "FreeBlock::deallocate is not implemented for this platform visit repo for more info"
            );
        }
    }
}

#[cfg(test)]
#[path = "primitives_tests.rs"]
mod tests;
