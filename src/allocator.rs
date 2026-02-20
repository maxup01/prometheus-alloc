use crate::primitives::{FreeList, Size};
use memmap2::MmapMut;
use std::{
    alloc::{GlobalAlloc, Layout},
    io::Error,
    sync::Mutex,
};

#[allow(unused)]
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

    pub fn alloc(&self, size: Size) -> *mut u8 {
        let mut free_list = self.free_list.lock().expect("Managed heap is corrupted");

        let offset = free_list
            .allocate_mem(size)
            .expect("Failed to allocate memory");

        self.mem[offset] as *mut u8
    }

    pub unsafe fn dealloc(&self, ptr: *mut u8, size: Size) {
        unsafe { ptr.write_bytes(0, size) };
        let offset = (ptr as usize) - (self.mem[0] as *const u8 as usize);

        let mut free_list = self.free_list.lock().expect("Managed heap is corrupted");

        free_list
            .add_freed_mem(offset, size)
            .expect("Allocator's free list is ");
    }
}

unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.alloc(layout.size())
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { self.dealloc(ptr, layout.size()) };
    }
}
