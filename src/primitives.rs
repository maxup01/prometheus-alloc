use core::ffi::c_void;
use memmap2::MmapMut;
use std::{
    io::Error,
    mem::{self},
    ptr::NonNull,
};

#[allow(unused)]
pub struct FreeBlock {
    offset: usize,
    size: usize,
    next: Option<NonNull<Self>>,
}

impl FreeBlock {
    pub fn new(size: usize) -> Self {
        Self {
            offset: 0,
            size,
            next: None,
        }
    }

    #[allow(unused)]
    pub fn find_first_appropriate_block(&mut self, size: usize) -> Option<NonNull<Self>> {
        if size <= self.size {
            return None;
        }

        let mut next = self.next?;
        Self::find_first_appropriate_block(unsafe { next.as_mut() }, size)
    }

    #[allow(unused)]
    pub fn add_freed_mem(&mut self, offset: usize, size: usize) -> Result<(), Error> {
        unsafe {
            match self.next {
                Some(mut block) => {
                    let block = block.as_mut() as &mut FreeBlock;
                    if self.offset < offset && offset < block.offset {
                        self.add_node(offset, size)
                    } else {
                        block.add_freed_mem(offset, size)
                    }
                }
                None => self.add_freed_mem(offset, size),
            }
        }
    }

    #[allow(unused)]
    pub fn remove_allocated_mem(&mut self, offset: usize, size: usize) -> Option<NonNull<Self>> {
        unsafe {
            if (self).size == size {
                let next_node = self.next;
                let self_non_null: NonNull<Self> = NonNull::new_unchecked(self as *mut Self);
                Self::deallocate(self_non_null);

                next_node
            } else {
                self.size -= size;
                Some(NonNull::new_unchecked(self as *mut Self))
            }
        }
    }

    fn add_node(&mut self, offset: usize, size: usize) -> Result<(), Error> {
        unsafe {
            let mut mem = MmapMut::map_anon(mem::size_of::<Self>())?;
            let ptr = mem.as_mut_ptr() as *mut FreeBlock;

            mem::forget(mem);

            (*ptr).offset = offset;
            (*ptr).size = size;
            (*ptr).next = self.next;
            self.next = Some(NonNull::new_unchecked(ptr));

            Ok(())
        }
    }

    pub unsafe fn deallocate(ptr: NonNull<Self>) {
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
