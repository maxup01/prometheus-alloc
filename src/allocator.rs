use crate::primitives::FreeBlock;
use memmap2::MmapMut;
use std::{collections::HashMap, io::Error};

#[allow(unused)]
pub struct Allocator {
    mem: MmapMut,
    free_list: FreeBlock,
    allocations: HashMap<*const u8, usize>,
}

impl Allocator {
    pub fn new(mem_size: usize) -> Result<Self, Error> {
        let mem = MmapMut::map_anon(mem_size)?;
        let free_list = FreeBlock::new(mem_size);
        let allocations = HashMap::new();

        Ok(Self {
            mem,
            free_list,
            allocations,
        })
    }
}
