//! Moonshine: a long title list is cut into pieces while it is recorded, and each piece is translated by a thread of its
//! own (`LARP_CUT_LISTS=1`; off since 4.34).
//!
//! Off, as it lost: over the same drive the submission waited 5.8 ms a frame for the translators and not 8.6, at the same
//! average, and the 1% low fell from 26 to 22 and 19.5 FPS (4.32, 4.33). More threads at once stand in line for the
//! processors the title's own fill.
//!
//! The title records most of its scenery into a few lists: a thousand and more draws behind each other, 10 to 17 ms of
//! translation on one thread (4.31's sampler), while the other translators have nothing left to do and the submission
//! waits. To the layer the title's lists are independent: any two are translated beside each other, and run in the order
//! they are submitted in. So after [`limit`] draws the recording is closed as if the title had closed it, and what
//! follows goes into a new one that begins with all the title has set so far ([`Kept`]). A submission names the pieces
//! in the title list's place, in order.
//!
//! What a list's state is made of comes through its stream, so it is kept from there: the pipeline, root arguments,
//! targets and the rest. One thing more than the last call of each kind counts: a table bound again with no fill just
//! before it means the fill its root slot had before, in the same list (`crate::draw::State::set_table`). [`Kept`] keeps
//! that fill and gives it to the next piece.
//!
//! Not cut: a list that handed out upload memory (it goes with the piece that has it, which may be done with before the
//! next one's copy is taken), one with a query open or half of a split barrier, and one with a call made outside its
//! stream or a wait or value write that ends its host list ([`super::Recording`]'s `solo`): its state is not all here.

use super::*;

/// Draws after which a list is cut. A job of compute through indirect arguments takes some three draws' time.
const DRAWS: u32 = 320;
const COMPUTE_DRAWS: u32 = 3;

/// The draws after which a list is cut; 0: never (as without `LARP_CUT_LISTS=1`; a number of 64 and more is taken as the limit).
fn limit() -> u32 {
    static LIMIT: OnceLock<u32> = OnceLock::new();
    *LIMIT.get_or_init(|| {
        let limit = limit_of(std::env::var("LARP_CUT_LISTS").ok().as_deref());
        if limit != 0 {
            tracing::info!(limit, "long lists: cut into pieces while the title records them, each translated by itself (LARP_CUT_LISTS)");
        }
        limit
    })
}

fn limit_of(asked: Option<&str>) -> u32 {
    match asked.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("" | "0" | "off" | "false" | "no") => 0,
        Some(v) => v.parse().ok().filter(|&n: &u32| n >= 64).unwrap_or(DRAWS),
    }
}

/// With `LARP_LONG_LISTS_TURNS=1`, in turns with plain frames (`crate::lab`): the draws after which only the few longest lists are cut. The 320 of 4.32
/// was judged over separate drives. In 4.77 a drive had 204 translations told of (15 ms and more), nearly all of one list of 550 to 1,350 draws, and 31
/// of 49 long frames waited 8 ms and more for the translators.
const LONGEST: u32 = 640;

pub(crate) fn in_turns() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| limit() == 0 && std::env::var("LARP_LONG_LISTS_TURNS").is_ok_and(|v| v.trim() == "1"))
}

static CUTS: AtomicU64 = AtomicU64::new(0);
/// Lists long enough and not cut: by upload memory, by a barrier or a query, by what was done outside the stream.
static KEPT_WHOLE: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// At each present: says every so often how many pieces were made.
pub(crate) fn frame() {
    const EVERY: u64 = 600;
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if limit() == 0 && !in_turns() || !(FRAMES.fetch_add(1, Relaxed) + 1).is_multiple_of(EVERY) {
        return;
    }
    let of = |n: &AtomicU64| n.swap(0, Relaxed) as f64 / EVERY as f64;
    let [uploads, open, outside] = [&KEPT_WHOLE[0], &KEPT_WHOLE[1], &KEPT_WHOLE[2]].map(of);
    tracing::info!(
        "long lists a frame: {:.1} cuts; long ones left whole: {uploads:.1} for upload memory, {open:.1} for a barrier or \
         query, {outside:.1} for work outside the stream", of(&CUTS)
    );
}

/// A root argument as the title set it last.
#[derive(Clone, Default)]
enum Root {
    #[default]
    None,
    Table,
    /// The call, whole.
    View([u64; 4], u8),
    Constants(smallvec::SmallVec<[u32; 8]>),
}

/// All that a list's stream has set so far.
#[derive(Default)]
pub(super) struct Kept {
    /// Cost since the piece began, in draws.
    draws: u32,
    /// The root argument set last is compute's.
    compute: bool,
    uploads: bool,
    open: bool,
    queries: u32,
    /// Said once a list.
    counted: bool,
    pipeline: u64,
    /// The last calls of these, header and all (empty: none).
    plain: [smallvec::SmallVec<[u64; 3]>; 4],
    long: [Vec<u64>; 6],
    roots: [Vec<Root>; 2],
    /// By root slot the table bound there last and the fill it had: handle, whether there is one, layout.
    tables: [Vec<(u64, bool, u64)>; 2],
    vertex: [[u64; 2]; 32],
    vertex_set: u32,
}

const _: () = assert!(size_of::<VertexView>() == 16);

fn at_slot<T: Default>(v: &mut Vec<T>, slot: usize) -> &mut T {
    if v.len() <= slot {
        v.resize_with(slot + 1, T::default);
    }
    &mut v[slot]
}

impl Kept {
    pub(super) fn begin(&mut self, pipeline: This) {
        self.piece();
        (self.compute, self.uploads, self.open, self.queries, self.counted) = (false, false, false, 0, false);
        self.pipeline = pipeline as u64;
        self.plain.iter_mut().for_each(|c| c.clear());
        self.long.iter_mut().for_each(|c| c.clear());
        self.roots.iter_mut().for_each(|r| r.clear());
        self.tables.iter_mut().for_each(|t| t.clear());
        self.vertex_set = 0;
    }

    fn piece(&mut self) {
        self.draws = 0;
    }

    /// A call goes into the stream: `w`, its words behind the header.
    #[inline]
    pub(super) fn note(&mut self, op: u64, w: &[u64]) {
        match op {
            plain_op::EXECUTE_INDIRECT => self.draws += if self.compute { COMPUTE_DRAWS } else { 1 },
            plain_op::DRAW | plain_op::DRAW_INDEXED | plain_op::DISPATCH_MESH | plain_op::DISPATCH_MESH_X
            | plain_op::DISPATCH | plain_op::DISPATCH_X => self.draws += 1,
            TABLE => {
                let (bp, noted, slot) = ((w[0] & 1) as usize, w[0] & 2 != 0, (w[0] >> 32) as usize);
                self.compute = bp != 0;
                let table = at_slot(&mut self.tables[bp], slot);
                // (Bound again with no fill before it: the table it had.)
                if noted || table.0 != w[1] {
                    *table = (w[1], noted, w[2]);
                }
                *at_slot(&mut self.roots[bp], slot) = Root::Table;
            }
            ROOT_VIEW => {
                let (bp, slot) = ((w[0] & 1) as usize, (w[0] >> 32) as usize);
                self.compute = bp != 0;
                *at_slot(&mut self.roots[bp], slot) = Root::View([op | 3 << 16, w[0], w[1], w[2]], 4);
            }
            plain_op::COMPUTE_VIEW | plain_op::GRAPHICS_VIEW => {
                let bp = usize::from(op == plain_op::COMPUTE_VIEW);
                self.compute = bp != 0;
                *at_slot(&mut self.roots[bp], w[0] as u32 as usize) = Root::View([op | 2 << 16, w[0], w[1], 0], 3);
            }
            plain_op::COMPUTE_CONSTANT | plain_op::GRAPHICS_CONSTANT => {
                self.constants(op == plain_op::COMPUTE_CONSTANT, w[0] as u32, &[w[1] as u32], w[2] as u32);
            }
            COMPUTE_CONSTANTS | GRAPHICS_CONSTANTS => {
                let values = at_slice::<u32>(w, 2, w[1] as usize);
                self.constants(op == COMPUTE_CONSTANTS, w[0] as u32, values, (w[0] >> 32) as u32);
            }
            _ => self.note_rare(op, w),
        }
    }

    fn note_rare(&mut self, op: u64, w: &[u64]) {
        match op {
            plain_op::SET_PIPELINE => {
                self.pipeline = w[0];
                // (A pipeline set ends the quad mask.)
                self.plain[QUAD].clear();
            }
            plain_op::TOPOLOGY => self.keep_plain(0, op, w),
            plain_op::STENCIL_REF => self.keep_plain(1, op, w),
            plain_op::DEPTH_BOUNDS => self.keep_plain(2, op, w),
            plain_op::QUAD_MASK => self.keep_plain(QUAD, op, w),
            HEAPS => self.keep_long(0, op, w),
            TARGETS => self.keep_long(1, op, w),
            VIEWPORTS => self.keep_long(2, op, w),
            SCISSORS => self.keep_long(3, op, w),
            BLEND_FACTOR => self.keep_long(4, op, w),
            INDEX_BUFFER => self.keep_long(5, op, w),
            VERTEX_BUFFERS => {
                let (start, count) = (w[0] as u32 as usize, (w[0] >> 32) as usize);
                for i in 0..count {
                    let Some(view) = self.vertex.get_mut(start + i) else { break };
                    *view = if w[1] == 0 { [0; 2] } else { [w[2 + 2 * i], w[3 + 2 * i]] };
                    self.vertex_set |= 1 << (start + i);
                }
            }
            UPLOAD => self.uploads = true,
            plain_op::BEGIN_QUERY => self.queries += 1,
            // (A time stamp, kind 2, has an end alone.)
            plain_op::END_QUERY if w.get(1) != Some(&2) => self.queries = self.queries.saturating_sub(1),
            BARRIER => {
                let halves = at_slice::<Barrier>(w, 1, w[0] as usize).iter().any(|b| b.flags & 3 != 0);
                self.open |= halves;
            }
            BARRIER_GROUPS => {
                // `D3D12_BARRIER_SYNC_SPLIT` in either half of a record's words. (Another value may look like it: then
                // the list stays whole.)
                const SPLIT: u64 = 0x8000_0000;
                self.open |= w.iter().any(|&v| v & 0xffff_ffff == SPLIT || v >> 32 == SPLIT);
            }
            _ => {}
        }
    }

    fn keep_plain(&mut self, which: usize, op: u64, w: &[u64]) {
        let kept = &mut self.plain[which];
        kept.clear();
        kept.push(op | (w.len() as u64) << 16);
        kept.extend_from_slice(w);
    }

    fn keep_long(&mut self, which: usize, op: u64, w: &[u64]) {
        let kept = &mut self.long[which];
        kept.clear();
        kept.push(op | (w.len() as u64) << 16);
        kept.extend_from_slice(w);
    }

    /// As `crate::draw::State::set_constants` keeps them.
    fn constants(&mut self, compute: bool, slot: u32, values: &[u32], offset: u32) {
        self.compute = compute;
        let root = at_slot(&mut self.roots[usize::from(compute)], slot as usize);
        if !matches!(root, Root::Constants(_)) {
            *root = Root::Constants(smallvec::SmallVec::new());
        }
        if let Root::Constants(c) = root {
            let end = offset as usize + values.len();
            if c.len() < end {
                c.resize(end, 0);
            }
            c[offset as usize..end].copy_from_slice(values);
        }
    }

    /// Whether the list is to be cut here.
    #[inline]
    fn due(&self) -> bool {
        // (Few lists come this far, so the turn is looked up for few calls.)
        let limit = limit();
        limit != 0 && self.draws >= limit
            || self.draws >= LONGEST && in_turns() && crate::lab::on(crate::lab::Idea::LongLists)
    }

    /// The calls that set all of it on a list just reset (with the pipeline).
    fn set_again(&self, words: &mut Vec<u64>) {
        self.long.iter().for_each(|c| words.extend_from_slice(c));
        self.plain.iter().for_each(|c| words.extend_from_slice(c));
        let mut left = self.vertex_set;
        while left != 0 {
            let i = left.trailing_zeros();
            left &= left - 1;
            words.extend_from_slice(&[VERTEX_BUFFERS | 4 << 16, u64::from(i) | 1 << 32, 1]);
            words.extend_from_slice(&self.vertex[i as usize]);
        }
        for bp in 0..2 {
            // Tables first, those of slots set to something else since too: one may be bound again.
            for (slot, &(handle, noted, layout)) in self.tables[bp].iter().enumerate() {
                if handle != 0 || noted {
                    words.extend_from_slice(&[
                        TABLE | 3 << 16, bp as u64 | u64::from(noted) << 1 | (slot as u64) << 32, handle, layout,
                    ]);
                }
            }
            for (slot, root) in self.roots[bp].iter().enumerate() {
                match root {
                    Root::None | Root::Table => {}
                    Root::View(call, n) => words.extend_from_slice(&call[..usize::from(*n)]),
                    Root::Constants(c) => {
                        let op = if bp == 1 { COMPUTE_CONSTANTS } else { GRAPHICS_CONSTANTS };
                        words.extend_from_slice(&[op | (2 + c.len().div_ceil(2) as u64) << 16, slot as u64, c.len() as u64]);
                        words.extend(c.chunks(2).map(|p| u64::from(p[0]) | u64::from(p.get(1).copied().unwrap_or(0)) << 32));
                    }
                }
            }
        }
    }
}

const QUAD: usize = 3;

impl Front {
    /// Behind a call written down: ends the recording here and begins the next piece, if it is long enough.
    #[inline]
    pub(super) fn cut_if_long(&mut self) {
        if self.kept.due() {
            self.cut();
        }
    }

    #[cold]
    fn cut(&mut self) {
        let Some(recording) = self.recording.clone() else { return };
        let why = if self.kept.uploads {
            Some(0)
        } else if self.kept.open || self.kept.queries != 0 {
            Some(1)
        } else if recording.solo.load(Relaxed) {
            Some(2)
        } else {
            None
        };
        if let Some(why) = why {
            // (Asked again a piece later: a query may have ended.)
            self.kept.piece();
            if !std::mem::replace(&mut self.kept.counted, true) {
                KEPT_WHOLE[why].fetch_add(1, Relaxed);
            }
            return;
        }
        CUTS.fetch_add(1, Relaxed);
        // A host list of its own, closed at its end: nothing goes on in it.
        recording.solo.store(true, Relaxed);
        self.words.push(CLOSE);
        self.hand_over();
        self.earlier.push(recording.clone());
        self.recording = Some(Arc::new(Recording::new(recording.kind)));
        self.kept.piece();
        // The pins of the piece before end with it: what the new one names is pinned for it.
        self.retained.clear();
        let pipeline = self.kept.pipeline;
        self.retain(pipeline as This);
        let heaps = &self.kept.long[0];
        let heaps: smallvec::SmallVec<[u64; 4]> =
            heaps.get(2..).unwrap_or(&[]).iter().take(heaps.get(1).map_or(0, |&n| n as usize)).copied().collect();
        for heap in heaps {
            self.retain(heap as This);
        }
        self.words.extend_from_slice(&[RESET | 1 << 16, pipeline]);
        self.kept.set_again(&mut self.words);
        // Nothing but state so far.
        self.has_work = false;
        self.handed_any = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(calls: &[(u64, Vec<u64>)]) -> Kept {
        let mut kept = Kept::default();
        kept.begin(0x70 as This);
        for (op, w) in calls {
            kept.note(*op, w);
        }
        kept
    }

    fn again(kept: &Kept) -> Vec<(u64, Vec<u64>)> {
        let mut words = Vec::new();
        kept.set_again(&mut words);
        commands(&words).map(|(op, w)| (op, w.to_vec())).collect()
    }

    #[test]
    fn a_table_bound_again_keeps_its_fill() {
        let slot = 3u64 << 32;
        let kept = told(&[
            (TABLE, vec![2 | slot, 0x1000, 77]),
            (ROOT_VIEW, vec![slot, 0x9000, 64]),
            (TABLE, vec![slot, 0x1000, 0]),
        ]);
        assert_eq!(again(&kept), [(TABLE, vec![2 | slot, 0x1000, 77])]);
        // Another table with no fill before it is another.
        let kept = told(&[(TABLE, vec![2 | slot, 0x1000, 77]), (TABLE, vec![slot, 0x2000, 0])]);
        assert_eq!(again(&kept), [(TABLE, vec![slot, 0x2000, 0])]);
    }

    #[test]
    fn what_is_set_again_sets_the_same() {
        let calls = vec![
            (HEAPS, vec![1, 0xabc0]),
            (plain_op::TOPOLOGY, vec![4]),
            (GRAPHICS_CONSTANTS, vec![2 | 1 << 32, 3, 5 | 6 << 32, 7]),
            (plain_op::GRAPHICS_CONSTANT, vec![2, 9, 0]),
            (VERTEX_BUFFERS, vec![1 | 2 << 32, 1, 0x10, 0x11, 0x20, 0x21]),
            (plain_op::COMPUTE_VIEW, vec![1, 0x5000]),
            (TABLE, vec![1 | 2 | 4 << 32, 0x3000, 12]),
        ];
        let kept = told(&calls);
        let mut twice = Kept::default();
        twice.begin(0x70 as This);
        for (op, w) in again(&kept) {
            twice.note(op, &w);
        }
        assert_eq!(again(&kept), again(&twice));
        assert!(again(&kept).contains(&(GRAPHICS_CONSTANTS, vec![2, 4, 9 | 5 << 32, 6 | 7 << 32])));
    }

    #[test]
    fn a_pipeline_ends_the_quad_mask() {
        let kept = told(&[(plain_op::QUAD_MASK, vec![5]), (plain_op::SET_PIPELINE, vec![0x80])]);
        assert!(again(&kept).is_empty());
        assert_eq!(kept.pipeline, 0x80);
    }

    #[test]
    fn asked() {
        assert_eq!((limit_of(None), limit_of(Some("0")), limit_of(Some("1")), limit_of(Some("500"))), (0, 0, DRAWS, 500));
    }
}
