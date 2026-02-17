use memmap2::MmapMut;
use std::io::Error;

#[allow(unused)]
pub struct Allocator {
    mem: MmapMut,
}

impl Allocator {
    pub fn new(mem_size: usize) -> Result<Self, Error> {
        let mem = MmapMut::map_anon(mem_size)?;

        Ok(Self { mem })
    }
}
