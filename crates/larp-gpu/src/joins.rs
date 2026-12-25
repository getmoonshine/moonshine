//! Moonshine: how many of the title's draws could be one (`LARP_LAB=1`).
//!
//! PengVIn (GPL-3.0-or-later) runs up to seven mesh draws of one program in a
//! row as one: the program finds each group's draw by a prefix sum of the draws'
//! group counts and takes that draw's root words. This counts what the same would
//! do here, by pass: no draw is changed.
//!
//! Two draws join if program, targets, viewport and the rest of the fixed state
//! are the same, nothing was waited for between them, and only root arguments
//! differ. In a pass without colour the order of draws does not show, so there
//! draws of a program can also be brought together first (`sorted`).
//!
//! It also looks up which of the title's programs PengVIn has a version of its
//! own of ([`twins`]), by the length and SHA-256 of their console code.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Draws PengVIn joins at most.
const MOST: u32 = 7;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub(crate) enum Pass {
    /// No colour target: shadows and depth.
    Depth = 0,
    /// Five colour targets or more: the materials.
    Materials,
    Other,
}

/// What a draw shares with the last.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Shares {
    /// Another list, other targets or fixed state, or a wait between.
    Nothing,
    /// The state, not the program.
    State,
    /// Both, but root arguments of another kind.
    Program,
    /// Both; views, constants or tables differ, or nothing does.
    All,
}

const COUNTS: usize = 7;
static STATS: [[AtomicU64; COUNTS]; 3] = [const { [const { AtomicU64::new(0) }; COUNTS] }; 3];
const DRAWS: usize = 0;
const MESH: usize = 1;
const NEW_STATE: usize = 2;
const NEW_PROGRAM: usize = 3;
const NEW_ROOTS: usize = 4;
const JOINED: usize = 5;
const SORTED: usize = 6;

#[derive(Default)]
struct Runs {
    pass: usize,
    run: u32,
    /// The draws of each program since the state last changed.
    programs: BTreeMap<usize, u32>,
}

impl Runs {
    fn add(&mut self, pass: Pass, program: usize, shares: Shares, mut count: impl FnMut(usize, usize, u64)) {
        if shares == Shares::Nothing {
            self.end(&mut count);
            self.pass = pass as usize;
        } else if shares != Shares::All {
            self.end_run(&mut count);
        }
        self.run += 1;
        *self.programs.entry(program).or_default() += 1;
    }

    fn end_run(&mut self, count: &mut impl FnMut(usize, usize, u64)) {
        count(self.pass, JOINED, u64::from(self.run.div_ceil(MOST)));
        self.run = 0;
    }

    fn end(&mut self, count: &mut impl FnMut(usize, usize, u64)) {
        self.end_run(count);
        let sorted = std::mem::take(&mut self.programs).values().map(|n| u64::from(n.div_ceil(MOST))).sum();
        count(self.pass, SORTED, sorted);
    }
}

thread_local! {
    static RUNS: RefCell<Runs> = RefCell::default();
}

fn count(pass: usize, what: usize, n: u64) {
    STATS[pass][what].fetch_add(n, Relaxed);
}

pub(crate) fn drawn(pass: Pass, mesh: bool, program: usize, shares: Shares) {
    let at = pass as usize;
    count(at, DRAWS, 1);
    count(at, MESH, u64::from(mesh));
    match shares {
        Shares::Nothing => count(at, NEW_STATE, 1),
        Shares::State => count(at, NEW_PROGRAM, 1),
        Shares::Program => count(at, NEW_ROOTS, 1),
        Shares::All => {}
    }
    RUNS.with_borrow_mut(|runs| runs.add(pass, program, shares, count));
}

/// With the frame-rate line.
pub(crate) fn line(frames: f64) {
    for (pass, stats) in ["depth", "materials", "other"].iter().zip(&STATS) {
        let [draws, mesh, new_state, new_program, new_roots, joined, sorted] =
            stats.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames);
        if draws < 1.0 {
            continue;
        }
        let n = |v: f64| format!("{v:.0}");
        tracing::info!(
            pass, draws = n(draws), mesh = n(mesh), joined = n(joined), sorted = n(sorted),
            new_state = n(new_state), new_program = n(new_program), new_roots = n(new_roots),
            "joins: draws a frame, what they would be as joined draws, and what ends a run"
        );
    }
}

/// The programs PengVIn 0.3.1 has its own version of: name, bytes of console
/// code, SHA-256 of it (`crates/pengvin-gpu/src/d3d12x/native`).
const TWINS: &[(&str, usize, &str)] = &[
    ("animated_foliage", 8664, "ee3ceba3e035a95080c3883a40ae537c34fef89a7238d79ff528cc82d64bdd58"),
    ("cascade", 3096, "b739dc7bb7d17d22c0c9604727864edb41e3d74716e98186293b4a0cd212996e"),
    ("gather", 14848, "c8a4ba19399c205d5c9da67edcbfac8fc39f3b13f8ef4d7a27ed1d18104c97fc"),
    ("transmission", 18240, "def348b3b52b37542342643e637d3b29325a2053097cd3965ea92bf014e9b195"),
    ("temporal", 7552, "7a784d90aa8cfd01545f1dc8a0af083208bd5f5070fc6b5348bcfa295c6c3776"),
    ("skinning", 21376, "31d4b86d8689c7830aeb8f623c8c1b80088c81fec9075fcd728fde329f33c063"),
    ("rigid", 10624, "928612241496f69f2919d98d42abd6e3dfbc8b1bc3f8c63b06b21b973b43b1e9"),
    ("shade_verify", 85568, "5d4ef63c858de7af173af1b196974491592d0ed290cd6012bb97395321a4ccdf"),
    ("shade", 86720, "988bb5cd25e08fd795b8e9257853b1c826d157ef8f8ba01939197a7b1d910632"),
    ("ray_binning", 53184, "b03241d4e967b890ad759cde213e043a79563fe66b4be2b4c51a8b4b8095120f"),
    ("clouds", 2688, "8b99f4e7305f15704a1feb32d7f45fc2441d3e6bfe8e1957c3d83cd52738fe0f"),
    ("primary_shade", 110848, "6164e16456eabb8ea830045c45d0918c1be30e4eb72cab0eac8e54da69b0ad78"),
    ("deferred_textured_alpha_clip_mesh", 4376, "6a99a115c9ecf8ab05c9ecc51dfbc1baefdcfabcd6be3792982faa81bae077fd"),
    ("deferred_textured_alpha_clip_pixel", 4760, "f52ef51af058e881055f7760296868e49b49b41ef8b0640409c94bb95775e4e3"),
    ("deferred_textured_terrain_normal_tint_mesh", 21912, "681fdee164ae9a160b046b5dedd51b9bd21000fec0731789ec99f7c5fd3cbc46"),
    ("fluid_projection", 768, "5a04ec5116f57d828550b6416fceafdb2c9faae1f8c4c351fc0a89a3a74a71ca"),
    ("foliage", 8664, "b22323bfef654cafd82f80dcdf8b5886b9a8919569d6498e95ddb4cccc95e091"),
    ("prop_foliage_deferred_mesh", 38616, "4c8a9ffec0d3cf097e3251cddeb6c0d5264c8142779edd135ed4455a0551f3a9"),
    ("radix_scatter", 896, "00c87ba4a127131f5888aecac9224d5c58b0bfe09ad32fd7ec41d7009421e08c"),
    ("ray_bin_offsets", 768, "dbc451140fb305625ba3d8442f77a169372229e05ed42df4cb050cb036bb8a0d"),
    ("s13", 13056, "189fcef54597506f7e19cb3ae76a4e6a60528ef15d5e48e68004025977245ff9"),
    ("terrain_material", 2072, "1cfeeff26f660132fed7bf9548424d4483ace2af7c86074d477fafbf16d39a00"),
    ("vehicle", 5656, "626ebf0a39cbf6a00f6a86610367c0afc1b17d6aa8790acc95f14b51b9111fe4"),
    ("vehicle_nodeform", 5912, "f10ab307120dde8a9df54ca6f229ec6fc59327ed320f5c7bae6cf24842050ea9"),
    ("vehicle_nodeform_pixel", 31512, "78180a3082a6adbb993444da6894481a92c8057fd4782b758211e81eebeca698"),
    ("vehicle_pixel", 28760, "2160f3bed432de294cd6d5ee57517c2da391cf45de759f84ef9e1fbb6aacca5b"),
    ("vehicle_skin4", 6872, "b14b56b4e84f0f73523dbdbedafd5c8170893feb442a25bae7b2eee4bffd8e6b"),
];

fn twin(code: &[u8]) -> Option<&'static str> {
    let mut digest = None;
    TWINS.iter().filter(|t| t.1 == code.len()).find(|t| *digest.get_or_insert_with(|| sha256(code)) == t.2).map(|t| t.0)
}

/// Once, a while into the run: names those the title made. `programs` gives
/// each program's stage, hash and console code.
pub(crate) fn twins(programs: impl FnOnce(&mut dyn FnMut(&str, &str, &[u8])) + Send + 'static) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let made = std::thread::Builder::new().name("moonshine-twins".into()).spawn(move || {
            let started = std::time::Instant::now();
            let (mut seen, mut found) = (0u32, 0u32);
            programs(&mut |stage, hash, code| {
                seen += 1;
                if let Some(name) = twin(code) {
                    found += 1;
                    tracing::info!(name, stage, hash, "twins: PengVIn has its own version of this program");
                }
                if seen.is_multiple_of(64) {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            });
            tracing::info!(seen, found, known = TWINS.len(), took_ms = started.elapsed().as_millis() as u64, "twins: looked");
        });
        if let Err(error) = made {
            tracing::warn!(%error, "twins: no thread");
        }
    });
}

/// SHA-256, in hex (FIPS 180-4).
pub(crate) fn sha256(data: &[u8]) -> String {
    // The first 64 primes' cube and square roots' fractions.
    let primes: Vec<u32> = (2..312u32).filter(|n| (2..*n).all(|d| n % d != 0)).take(64).collect();
    // floor(frac(p^(1/r)) * 2^32), by whole numbers.
    let root = |p: u32, r: u32| {
        let target = u128::from(p) << (32 * r);
        let (mut lo, mut hi) = (0u128, 1u128 << 40);
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if mid.pow(r) <= target { lo = mid } else { hi = mid }
        }
        lo as u32
    };
    let k: Vec<u32> = primes.iter().map(|&p| root(p, 3)).collect();
    let mut h: Vec<u32> = primes[..8].iter().map(|&p| root(p, 2)).collect();
    let mut message = data.to_vec();
    message.push(0x80);
    message.resize((message.len() + 8).next_multiple_of(64) - 8, 0);
    message.extend_from_slice(&(data.len() as u64 * 8).to_be_bytes());
    for block in message.chunks_exact(64) {
        let mut w: Vec<u32> = block.chunks_exact(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]])).collect();
        for i in 16..64 {
            let (a, b) = (w[i - 15], w[i - 2]);
            let s0 = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
            let s1 = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
            w.push(w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1));
        }
        let mut v = h.clone();
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(k[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            v.rotate_right(1);
            v[4] = v[4].wrapping_add(t1);
            v[0] = t1.wrapping_add(s0).wrapping_add(maj);
        }
        h.iter_mut().zip(v).for_each(|(h, v)| *h = h.wrapping_add(v));
    }
    h.iter().map(|w| format!("{w:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_of_the_standards_examples() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(
            sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn twins_are_known_once_each() {
        assert!(TWINS.iter().all(|t| t.2.len() == 64 && t.1 % 4 == 0));
        assert!((1..TWINS.len()).all(|i| TWINS[..i].iter().all(|t| t.2 != TWINS[i].2)));
        assert_eq!(twin(&[0; 768]), None);
    }

    #[test]
    fn runs_are_joined_by_sevens_and_sorted_by_program() {
        let mut runs = Runs::default();
        let mut got = [0u64; COUNTS];
        let mut add = |runs: &mut Runs, program: usize, shares: Shares| {
            runs.add(Pass::Depth, program, shares, |_, what, n| got[what] += n);
        };
        // Eight of one program, then two programs in turns.
        add(&mut runs, 1, Shares::Nothing);
        (0..7).for_each(|_| add(&mut runs, 1, Shares::All));
        for i in 0..4 {
            add(&mut runs, 2 + i % 2, Shares::State);
        }
        add(&mut runs, 9, Shares::Nothing);
        // 8 -> 2, then four alone; sorted: 2 + 1 + 1.
        assert_eq!((got[JOINED], got[SORTED]), (6, 4));
    }
}
