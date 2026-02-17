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
    #[allow(unused)]
    pub fn new(mem_size: usize) -> Result<FreeList, Error> {
        const STARTING_OFFSET: usize = 0;

        let root = FreeBlock::new(STARTING_OFFSET, mem_size, None)?;
        Ok(Self { root: Some(root) })
    }

    #[allow(unused)]
    pub fn allocate_mem(&mut self, size: Size) -> Result<(Offset, Size), AllocationError> {
        match self.root {
            Some(mut root) => {
                let root = unsafe { root.as_mut() };

                let mut sufficient_block = root
                    .find_first_fit(size)
                    .ok_or_else(|| AllocationError::FailedToFit)?;
                let sufficient_block = unsafe { sufficient_block.as_mut() };
                sufficient_block.remove_allocated_mem(sufficient_block.offset, size);

                Ok((sufficient_block.offset, sufficient_block.size))
            }
            None => Err(AllocationError::NotAvailableMemory),
        }
    }

    #[allow(unused)]
    pub fn add_freed_mem(&mut self, offset: usize, size: usize) -> Result<(), Error> {
        match self.root {
            Some(mut root) => {
                let root = unsafe { root.as_mut() };

                root.add_freed_mem(offset, size)?;
                root.merge_blocks();
            }
            None => {
                self.root = Some(FreeBlock::new(offset, size, None)?);
            }
        }

        Ok(())
    }
}

impl Drop for FreeList {
    fn drop(&mut self) {
        let mut curr_node = self.root;

        while let Some(mut node) = curr_node {
            unsafe {
                curr_node = node.as_mut().next;
                FreeBlock::deallocate(node);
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

    #[allow(unused)]
    fn find_first_fit(&mut self, size: usize) -> Option<NonNull<Self>> {
        if size <= self.size {
            return None;
        }

        let mut next = self.next?;
        Self::find_first_fit(unsafe { next.as_mut() }, size)
    }

    #[allow(unused)]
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

    #[allow(unused)]
    fn remove_allocated_mem(&mut self, offset: usize, size: usize) -> Option<NonNull<Self>> {
        unsafe {
            if (self).size == size {
                let next_node = self.next;
                let self_not_null: NonNull<Self> = NonNull::new_unchecked(self as *mut Self);
                Self::deallocate(self_not_null);

                next_node
            } else {
                self.size -= size;
                Some(NonNull::new_unchecked(self as *mut Self))
            }
        }
    }

    #[allow(unused)]
    fn merge_blocks(&mut self) {
        unsafe {
            if let Some(mut next_node_ptr) = self.next {
                let next_node = next_node_ptr.as_mut();

                if self.offset + self.size == next_node.offset {
                    self.size += next_node.size;
                    self.next = next_node.next;

                    let next_node_not_null: NonNull<Self> =
                        NonNull::new_unchecked(next_node as *mut Self);
                    Self::deallocate(next_node_not_null);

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
                    self.as_ptr() as *mut c_void,
                    REQUIRED_VALUE_BY_WINDOWS_API,
                    windows_sys::Win32::System::Memory::MEM_RELEASE,
                )
            }
        }

        #[cfg(not(any(unix, windows)))]
        {
            compile_error!("FreeBlock::deallocate is not implemented for this platform visit repo for more info");
        }
    }
}
