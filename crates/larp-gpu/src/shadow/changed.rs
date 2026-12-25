//! Moonshine: of a buffer object that is closed again, only the blocks that changed go to the card
//! (`LARP_CHANGED=1`; `LARP_CHANGED_TURNS=1`: in turns with plain frames, `crate::lab`).
//!
//! A run of 12/24 sent some 16 MB of buffer objects a frame, each whole at every close of a write lock, and five
//! submissions a frame stood behind the copy queue. Here a close hashes the object's bytes by blocks of 4 KiB on their way
//! into upload memory, and the submission copies the blocks whose hash differs from what the copy's newest upload carried.
//!
//! What keeps it right:
//! - The hash is of the very bytes written to upload memory, read once from title memory into memory of ours.
//! - It is held against the newest upload of the copy alone ([`super::unchanged::Sent::cut`]'s number): any other upload
//!   in between, and the object goes whole.
//! - All of the object is in upload memory, so it can go whole at any time: it does where a page was not readable, and where
//!   it left its class meanwhile (something else may have written its copy).
//! - The parts are known before the submission takes the upload: a take waits for its writers.
//! An object that changes all over is passed over for a while, longer each time, as in [`super::unchanged`].

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use super::Shadow;

const BLOCK: usize = 4096;
/// Smaller objects go whole.
const LEAST: u64 = 2 * BLOCK as u64;
/// Copies one upload is parted into at most.
const MOST: usize = 12;
const MOST_MISSES: u8 = 6;

/// Bytes of the object from the first to before the second.
pub(super) type Range = (u64, u64);
/// What of an upload goes to the card (not set: all of it).
pub(super) type Parts = Arc<OnceLock<Vec<Range>>>;

fn asked(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v.trim() == "1")
}

pub(crate) fn in_turns() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked("LARP_CHANGED_TURNS"))
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    // (Diagnostics builds check whole uploads.)
    !cfg!(feature = "diagnostics") && (*ON.get_or_init(|| asked("LARP_CHANGED")) || in_turns() && crate::lab::on(crate::lab::Idea::Changed))
}

/// What a copy keeps for it: its newest upload's number and the hashes of that one's blocks.
pub(super) struct Blocks(Mutex<State>);

struct State {
    known: Option<(u64, Vec<u64>)>,
    /// Closes to pass over before the next look.
    pass: u8,
    misses: u8,
}

impl Blocks {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(State { known: None, pass: 1, misses: 0 }))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether this close looks.
    fn looks(&self) -> bool {
        let mut s = self.state();
        if s.pass > 0 {
            s.pass -= 1;
            // (The upload passed over makes what was known old.)
            s.known = None;
            return false;
        }
        true
    }

    /// Upload `cut` carried `len` bytes whose blocks hash to `now`: what of it must go to the card.
    fn carried(&self, cut: u64, now: Vec<u64>, len: u64) -> Option<Vec<Range>> {
        let mut s = self.state();
        let before = s.known.replace((cut, now));
        let (at, before) = before?;
        if at + 1 != cut {
            return None;
        }
        let ranges = differ(&before, &s.known.as_ref()?.1, len);
        if bytes(&ranges) * 4 > len * 3 {
            s.misses = (s.misses + 1).min(MOST_MISSES);
            s.pass = (1 << s.misses) - 1;
        } else {
            s.misses = 0;
        }
        Some(ranges)
    }

    fn forget(&self) {
        self.state().known = None;
    }
}

fn bytes(ranges: &[Range]) -> u64 {
    ranges.iter().map(|r| r.1 - r.0).sum()
}

/// The blocks of `len` bytes whose hashes differ, near ones joined until there are [`MOST`] at most.
fn differ(before: &[u64], now: &[u64], len: u64) -> Vec<Range> {
    if before.len() != now.len() {
        return vec![(0, len)];
    }
    let mut gap = 1;
    loop {
        let mut out: Vec<Range> = Vec::new();
        for (i, _) in before.iter().zip(now).enumerate().filter(|(_, (a, b))| a != b) {
            let (from, to) = ((i * BLOCK) as u64, (((i + 1) * BLOCK) as u64).min(len));
            match out.last_mut() {
                Some(last) if from - last.1 <= gap * BLOCK as u64 => last.1 = to,
                _ => out.push((from, to)),
            }
        }
        if out.len() <= MOST {
            return out;
        }
        gap *= 2;
    }
}

/// How a close of `shadow` begins: where its parts will be, if it looks.
pub(super) fn begins(shadow: &Shadow) -> Option<Parts> {
    let object = shadow.uploaded.as_ref()?;
    if in_turns() {
        count(CLOSED, shadow.len);
    }
    let looks = on() && shadow.len >= LEAST && object.in_class() && shadow.object_direct.is_none() && shadow.readback.is_none();
    (looks && shadow.blocks.looks()).then(Parts::default)
}

/// The object's bytes into `into`, upload `cut`, and its parts.
pub(super) fn fill(shadow: &Shadow, cut: u64, into: &mut [u8], parts: &Parts) {
    let Some(object) = &shadow.uploaded else { return };
    let begun = std::time::Instant::now();
    let read = read_blocks(object.len, |at, block| crate::host::read_title((object.start + at) as *const u8, block), into);
    crate::bufobj::sent(object, crate::bufobj::Sent::Close, into);
    match read {
        Some(now) => {
            let ranges = shadow.blocks.carried(cut, now, shadow.len);
            if !object.in_class() {
                shadow.blocks.forget();
            } else if let Some(ranges) = ranges {
                count(LOOKED, shadow.len);
                count(SENT, bytes(&ranges));
                COUNTS[SAME].fetch_add(u64::from(ranges.is_empty()), Relaxed);
                COUNTS[PIECES].fetch_add(ranges.len() as u64, Relaxed);
                let _ = parts.set(ranges);
            }
        }
        None => {
            into.fill(0);
            shadow.blocks.forget();
        }
    }
    COUNTS[NANOS].fetch_add(begun.elapsed().as_nanos() as u64, Relaxed);
}

/// `len` bytes that `read` gives, a block at a time through memory of ours into `into`: each block's hash (none: one
/// could not be read).
fn read_blocks(len: usize, mut read: impl FnMut(usize, &mut [u8]) -> bool, into: &mut [u8]) -> Option<Vec<u64>> {
    #[repr(align(64))]
    struct Page([u8; BLOCK]);
    let mut page = Page([0; BLOCK]);
    let mut hashes = Vec::with_capacity(len.div_ceil(BLOCK));
    for at in (0..len).step_by(BLOCK) {
        let block = &mut page.0[..BLOCK.min(len - at)];
        if !read(at, block) {
            return None;
        }
        hashes.push(super::unchanged::hash(block));
        into[at..at + block.len()].copy_from_slice(block);
    }
    Some(hashes)
}

/// The uploads of a take, those with parts in their parts (its writers have ended).
pub(super) fn parted(sends: Vec<super::OwnedSend>) -> Vec<super::OwnedSend> {
    if sends.iter().all(|s| s.parts.is_none()) {
        return sends;
    }
    let mut out = Vec::with_capacity(sends.len() + 16);
    for mut send in sends {
        let Some(ranges) = send.parts.take().and_then(|p| p.get().cloned()) else {
            out.push(send);
            continue;
        };
        let part = |send: &super::OwnedSend, (from, to): Range| (send.dst_at + from, send.offset + from, to - from);
        if send.own_buffer() {
            // One copy of it alone, which has its buffer let go.
            if let (Some(first), Some(last)) = (ranges.first(), ranges.last()) {
                (send.dst_at, send.offset, send.len) = part(&send, (first.0, last.1));
                out.push(send);
            }
            continue;
        }
        for range in ranges {
            let (dst_at, offset, len) = part(&send, range);
            out.push(super::OwnedSend { copy: send.copy.clone(), upload: send.upload.clone(), dst_at, offset, len, arena: send.arena, parts: None });
        }
    }
    out
}

/// Since the last line: closes and bytes of all objects, of those looked at, what of these went to the card; closes that
/// sent nothing, copies made, nanoseconds of the title's threads.
static COUNTS: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
const CLOSED: usize = 0;
const LOOKED: usize = 2;
const SENT: usize = 4;
const SAME: usize = 6;
const PIECES: usize = 7;
const NANOS: usize = 8;

fn count(at: usize, bytes: u64) {
    COUNTS[at].fetch_add(1, Relaxed);
    COUNTS[at + 1].fetch_add(bytes, Relaxed);
}

/// With the frame-rate line.
pub(super) fn line(frames: f64) {
    let c: [u64; 9] = std::array::from_fn(|i| COUNTS[i].swap(0, Relaxed));
    if c[LOOKED] == 0 || frames <= 0.0 {
        return;
    }
    let mb = |v: u64| v as f64 / 1e6 / frames;
    tracing::info!(
        same_percent = format_args!("{:.0}", 100.0 * (1.0 - c[SENT + 1] as f64 / c[LOOKED + 1] as f64)),
        "only changes sent (LARP_CHANGED), a frame: {:.1} closes of buffer objects with {:.2} MB, of them {:.1} looked at with {:.2} MB, \
         of which {:.2} MB went to the card in {:.1} copies; {:.1} closes sent nothing; {:.2} ms of the game's threads",
        c[CLOSED] as f64 / frames,
        mb(c[CLOSED + 1]),
        c[LOOKED] as f64 / frames,
        mb(c[LOOKED + 1]),
        mb(c[SENT + 1]),
        c[PIECES] as f64 / frames,
        c[SAME] as f64 / frames,
        c[NANOS] as f64 / 1e6 / frames,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_that_differ_are_joined_when_near_and_never_too_many() {
        let before = vec![0u64; 100];
        let mut now = before.clone();
        assert!(differ(&before, &now, 100 * 4096).is_empty());
        (now[3], now[5], now[9], now[99]) = (1, 1, 1, 1);
        let b = BLOCK as u64;
        assert_eq!(differ(&before, &now, 100 * b - 7), [(3 * b, 6 * b), (9 * b, 10 * b), (99 * b, 100 * b - 7)]);
        for i in (0..100).step_by(3) {
            now[i] = 1;
        }
        assert!(differ(&before, &now, 100 * b).len() <= MOST);
        assert_eq!(differ(&before, &now[1..], 5), [(0, 5)]);
    }

    /// The card's copy holds the title's bytes after every take, whatever changed, whichever closes looked, and with
    /// uploads of other kinds between.
    #[test]
    fn the_card_holds_the_titles_bytes_after_every_close() {
        let mut x = 0x1234_5678_9abc_def1u64;
        let mut next = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 20) % n
        };
        for len in [2 * BLOCK, 7 * BLOCK + 13, 64 * BLOCK + 1] {
            let (blocks, sent) = (Blocks::new(), super::super::unchanged::Sent::new());
            let mut title: Vec<u8> = (0..len).map(|_| next(256) as u8).collect();
            let old = title.clone();
            let mut card = title.clone();
            sent.cut();
            let (mut whole, mut went) = (0, 0);
            for close in 0..4000 {
                for _ in 0..next(4) {
                    let at = next(len as u64) as usize;
                    // To new bytes or back to those it held at first.
                    title[at] = if next(2) == 0 { old[at] } else { next(256) as u8 };
                }
                if close % 500 == 499 {
                    title.iter_mut().for_each(|b| *b = b.wrapping_add(1));
                }
                let mut into = vec![0xEE; len];
                let looks = next(20) != 0 && blocks.looks();
                let cut = sent.cut();
                whole += len as u64;
                let ranges = if looks {
                    let now = read_blocks(len, |at, b| { b.copy_from_slice(&title[at..at + b.len()]); true }, &mut into).unwrap();
                    blocks.carried(cut, now, len as u64)
                } else {
                    into.copy_from_slice(&title);
                    None
                };
                for (from, to) in ranges.unwrap_or_else(|| vec![(0, len as u64)]) {
                    card[from as usize..to as usize].copy_from_slice(&into[from as usize..to as usize]);
                    went += to - from;
                }
                assert!(card == title, "close {close} of {len} bytes");
            }
            assert!(len < 8 * BLOCK || went * 2 < whole, "{went} of {whole}");
        }
    }

    #[test]
    fn an_upload_between_sends_it_whole() {
        let blocks = Blocks::new();
        assert!(!blocks.looks() && blocks.looks());
        assert_eq!(blocks.carried(2, vec![1, 2, 3, 4, 5], 5 * 4096), None);
        assert_eq!(blocks.carried(3, vec![1, 2, 3, 4, 6], 5 * 4096), Some(vec![(4 * 4096, 5 * 4096)]));
        assert_eq!(blocks.carried(5, vec![1, 2, 3, 4, 6], 5 * 4096), None);
        assert_eq!(blocks.carried(6, vec![1, 2, 3, 4, 6], 5 * 4096), Some(vec![]));
        assert_eq!(read_blocks(5000, |at, _| at == 0, &mut [0; 5000]), None);
        // All of it changed: passed over once, and what was known is old.
        assert_eq!(blocks.carried(7, vec![9; 5], 5 * 4096), Some(vec![(0, 5 * 4096)]));
        assert!(!blocks.looks() && blocks.looks());
        assert_eq!(blocks.carried(9, vec![9; 5], 5 * 4096), None);
    }
}
