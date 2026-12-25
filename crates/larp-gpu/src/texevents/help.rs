//! Moonshine: a drain's unread textures, shared out (`LARP_TEXTURE_HELP`, on unless `0`).
//!
//! The texture threads read and detile what the title's events name. What they have not come to when a submission
//! starts, that submission reads itself, one texture after another, on the thread that hands the card its work. (In 4.27
//! frames of 60 to 160 ms had 40 to 66 ms in its textures step, of which this may be a part: `stages:` tells it apart now.)
//! Here helpers take some of them while the drain goes on from the front. A texture is read once, by whoever has it
//! first ([`Late::read_with`]); the drain still looks at each and waits for one a helper is in, so nothing leaves the
//! queue sooner than it did.
//!
//! Two uploads of one address go in the title's order: only textures alone at their address are handed out.

use super::{Arc, Late, read_late};
use crate::mips::Helpers;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Fewer bytes than this are read before a helper is awake.
const WORTH: u64 = 512 << 10;

/// Drains that had something unread; textures; their bytes; those handed out.
static SEEN: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::enabled_by_default("LARP_TEXTURE_HELP"))
}

/// Which of `addresses` stand there once, but the first of all: the drain begins with that one.
fn alone(addresses: &[u64]) -> Vec<usize> {
    let mut times = crate::host::FastMap::<u64, u32>::default();
    for &a in addresses {
        *times.entry(a).or_default() += 1;
    }
    (1..addresses.len()).filter(|&i| times[&addresses[i]] == 1).collect()
}

/// Hands part of `unread` to the helpers.
pub(super) fn share(unread: &[Arc<Late>]) {
    let bytes: u64 = unread.iter().map(|l| l.shape.size as u64).sum();
    for (count, n) in SEEN.iter().zip([1, unread.len() as u64, bytes]) {
        count.fetch_add(n, Relaxed);
    }
    if !on() || unread.len() < 2 || bytes < WORTH {
        return;
    }
    static HELPERS: OnceLock<Helpers<Vec<Arc<Late>>>> = OnceLock::new();
    let helpers = HELPERS.get_or_init(|| {
        Helpers::start("larp-texture-help", |batch: Vec<Arc<Late>>| {
            for late in batch {
                read_late(&late, true);
            }
        })
    });
    let addresses: Vec<u64> = unread.iter().map(|l| l.address).collect();
    // From the back, and dealt like cards: a run of big ones is not one helper's.
    let mut hands = vec![Vec::new(); helpers.count()];
    for (n, i) in alone(&addresses).into_iter().rev().enumerate() {
        if let Some(hand) = hands.get_mut(n % (helpers.count() + 1)) {
            hand.push(unread[i].clone());
        }
    }
    for (i, hand) in hands.into_iter().enumerate().filter(|h| !h.1.is_empty()) {
        let n = hand.len() as u64;
        if helpers.give(i, hand) {
            SEEN[3].fetch_add(n, Relaxed);
        }
    }
}

/// With the frame-rate line.
pub(crate) fn line() {
    let [drains, textures, bytes, given] = std::array::from_fn(|i| SEEN[i].swap(0, Relaxed));
    if textures > 0 {
        tracing::info!(
            drains, textures, mb = format_args!("{:.1}", bytes as f64 / 1e6), handed_out = given,
            "texture help: textures the sending thread found unread since the last line (LARP_TEXTURE_HELP)"
        );
    }
}

#[test]
fn only_textures_alone_at_their_address_are_handed_out() {
    assert_eq!(alone(&[1, 2, 3, 2, 4]), [2, 4]);
    assert!(alone(&[7]).is_empty() && alone(&[7, 7]).is_empty() && alone(&[]).is_empty());
}
