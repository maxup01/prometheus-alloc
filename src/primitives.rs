use std::ptr::NonNull;

#[allow(unused)]
pub struct FreeBlock {
    size: usize,
    is_free: bool,
    next: Option<NonNull<Self>>,
}

impl FreeBlock {
    #[allow(unused)]
    pub fn find_first_appropriate_block(&mut self, size: usize) -> Option<*mut Self> {
        if size <= self.size {
            return None;
        }

        let mut next = self.next?;
        Self::find_first_appropriate_block(unsafe { next.as_mut() }, size)
    }
}
