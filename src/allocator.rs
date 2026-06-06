use crate::primitives::{FreeList, Size};
use memmap2::MmapMut;
use std::{
    alloc::{GlobalAlloc, Layout},
    io::Error,
    ptr::null_mut,
    sync::Mutex,
};

pub struct Allocator {
    mem: MmapMut,
    free_list: Mutex<FreeList>,
}

impl Allocator {
    pub fn new(mem_size: usize) -> Result<Self, Error> {
        let mem = MmapMut::map_anon(mem_size)?;
        let free_list = FreeList::new(mem_size)?;

        Ok(Self {
            mem,
            free_list: Mutex::new(free_list),
        })
    }

    fn allocate(&self, size: Size) -> *mut u8 {
        let mut free_list = self.free_list.lock().expect("Managed memory is corrupted");

        let offset = free_list.allocate_mem(size);

        match offset {
            Ok(offset) => self.mem[offset..].as_ptr() as *mut u8,
            Err(_) => null_mut(),
        }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, size: Size) {
        let mut free_list = self.free_list.lock().expect("Managed memory is corrupted");

        unsafe { ptr.write_bytes(0, size) };
        let offset = (ptr as usize) - (self.mem.as_ptr() as usize);

        free_list
            .add_freed_mem(offset, size)
            .expect("Allocator's free list is ");
    }
}

unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.allocate(layout.size())
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { self.dealloc(ptr, layout.size()) };
    }
}

unsafe impl Send for Allocator {}
unsafe impl Sync for Allocator {}

#[cfg(test)]
#[path = "allocator_tests.rs"]
mod tests;
