mod ages;

use crate::jobs::port::replace::ReplaceError;

const LOCAL: u32 = 0x3f_ffff;
const GLOBAL: u32 = 0xfff_ffff;

#[inline(always)]
fn key(id: u32) -> u32 {
    match id & GLOBAL {
        GLOBAL => u32::MAX,
        id => id,
    }
}

#[inline(always)]
fn global(first: u32, local: u32) -> u32 {
    let local = match local & LOCAL {
        LOCAL => u32::MAX,
        local => local,
    };
    local.wrapping_add(first) & GLOBAL
}

pub(super) fn install() -> Result<(), ReplaceError> {
    ages::install()
}
