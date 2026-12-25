mod purge;

use super::image::read;
use crate::jobs::port::replace::ReplaceError;

const NOBODY: u32 = 0x1_ffff;

#[derive(Clone, Copy)]
struct Pool {
    items: usize,
    stride: u32,
    size: u32,
    marks: usize,
    live: u32,
}

impl Pool {
    #[inline(always)]
    unsafe fn at(pool: usize) -> Self {
        unsafe {
            Self {
                items: read(pool),
                stride: read(pool + 8),
                size: read(pool + 0xc),
                marks: read(pool + 0x28),
                live: read(pool + 0x30),
            }
        }
    }

    #[inline(always)]
    unsafe fn mark(&self, slot: u32) -> u32 {
        unsafe { read(self.marks + (slot & NOBODY) as usize * 4) }
    }

    #[inline(always)]
    unsafe fn holds(&self, slot: u32) -> bool {
        !unsafe { self.mark(slot) } & self.live == 0
    }

    #[inline(always)]
    fn item(&self, slot: u32) -> usize {
        self.items + slot.wrapping_mul(self.stride) as usize
    }
}

pub(super) fn install() -> Result<(), ReplaceError> {
    purge::install()
}
