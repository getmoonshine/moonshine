//! Moonshine: the game goes first on the graphics card (`LARP_CARD_FIRST=1`, off by default).
//!
//! Windows shares the card among all that draw: the desktop, browsers, overlays. Here the layer's queues are made with
//! high priority and the process asks the card's scheduler for a high class of its own, gone with the process. Both are
//! what a program may ask for itself; a refusal changes nothing. After bandaid's `LARP_GPU_PRIORITY` and
//! `LARP_GPU_CLASS`, as larp frontier has them (GPL-3.0-or-later). Not proven here.

use std::sync::OnceLock;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_CARD_FIRST").is_ok_and(|v| v.trim() == "1"))
}

/// The priority the layer's queues are made with (`D3D12_COMMAND_QUEUE_PRIORITY`).
pub(crate) fn queue_priority() -> i32 {
    if on() { 100 } else { 0 }
}

/// Once, as the queues are made.
pub(crate) fn start() {
    if !on() {
        return;
    }
    #[cfg(windows)]
    {
        #[link(name = "gdi32")]
        unsafe extern "system" {
            fn D3DKMTSetProcessSchedulingPriorityClass(process: isize, class: i32) -> i32;
        }
        /// `GetCurrentProcess()`'s value.
        const SELF: isize = -1;
        // SAFETY: this process's pseudo handle, and classes of the documented list (4: high, 3: above normal).
        let taken = [4, 3].into_iter().find(|&class| unsafe { D3DKMTSetProcessSchedulingPriorityClass(SELF, class) } == 0);
        tracing::info!(
            class = match taken { Some(4) => "high", Some(_) => "above normal", None => "refused, as before" },
            "card first: queues of high priority, and the card's scheduler asked for a class (LARP_CARD_FIRST=1)"
        );
    }
}
