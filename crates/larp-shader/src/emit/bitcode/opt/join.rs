//! Moonshine: reads of memory beside each other become one, where each is held inside its buffer by a check of its
//! own; and the flakes in a car's paint end sooner far off.
//!
//! *Joined reads* (`LARP_JOIN_READS=1`): a read at `min(base + offset, last) + start` hides from the passes that join
//! reads that it lies beside another with the same `base`, `last` and `start`. Up to four dwords within sixteen bytes become
//! one read, held inside the buffer by its own end. Inside the buffer each lane is what its read gave. Past its end the
//! title reads what it may, here as before: another dword of the buffer.
//!
//! *Far sparkle* (`LARP_FAR_SPARKLE=1`): the car paints work out the flakes in the paint from random points, nine cells round,
//! twice over where a pixel holds more than one flake. The title fades them out by the flakes a pixel holds and gives
//! what they lose to the roughness, but goes on working them out until a hundredth is left. They end at a quarter.

use super::*;

/// The most bytes one read gives.
const WIDE: u32 = 16;
/// Reads further apart than this in a block stay: what was read early would be held long.
const NEAR: usize = 256;
/// Of the flakes' detail level (each halves them) from which they are left out.
const FLAKES_END: f32 = 2.0;
/// A factor of the random numbers the cells come from, in no other kind of program.
const CELLS: u32 = 0x00c0_83c5;

/// A read's place: `min(base + offset, last) + start`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Place {
    base: V,
    last: V,
    start: Option<V>,
}

struct Read {
    pos: usize,
    id: u32,
    offset: u32,
    lanes: u32,
}

impl Module {
    fn place_of(&self, index: V) -> Option<(Place, u32)> {
        let held = |v: V| -> Option<(V, V)> { self.binary_i32_operands(self.op_of(v)?, 40) };
        let (inside, start) = match held(index) {
            Some(h) => (h, None),
            None => {
                let &Op::Bin(Bin::Add, a, b) = self.op_of(index)? else { return None };
                match (held(a), held(b)) {
                    (Some(h), None) => (h, Some(b)),
                    (None, Some(h)) => (h, Some(a)),
                    _ => return None,
                }
            }
        };
        let (at, last) = inside;
        // (A fixed last place is the other passes'.)
        if matches!(last, V::Const(_)) || matches!(at, V::Const(_)) {
            return None;
        }
        let (base, offset) = match self.op_of(at) {
            Some(&Op::Bin(Bin::Add, a, b)) => match (self.int_k(a), self.int_k(b)) {
                (None, Some((32, k))) => (a, k as u32),
                (Some((32, k)), None) => (b, k as u32),
                _ => (at, 0),
            },
            _ => (at, 0),
        };
        (offset < 1 << 28).then_some((Place { base, last, start }, offset))
    }

    /// How many reads went into others.
    pub(super) fn join_held_reads(&mut self) -> usize {
        let mut users: Vec<Vec<u32>> = vec![Vec::new(); self.insts.len()];
        let mut kept = vec![false; self.insts.len()];
        for blk in &self.blocks {
            for &i in blk.phis.iter().chain(&blk.body) {
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Inst(u) = v {
                        users[u as usize].push(i);
                        kept[u as usize] |= !matches!(self.insts[i as usize].op, Op::Extract(_, 0..=3));
                    }
                });
            }
        }
        let effects = self.effects();
        let mut gone = 0;
        for b in 0..self.blocks.len() {
            let mut region = 0u32;
            let mut groups: BTreeMap<(u32, u32), Vec<Read>> = BTreeMap::new();
            let mut keys: HashMap<(u32, V, u32, Place), u32> = HashMap::new();
            for (pos, &id) in self.blocks[b].body.iter().enumerate() {
                if self.class(&effects, id) == Effect::Writes {
                    region += u32::from(self.may_change_buffers(id));
                    continue;
                }
                let Some((f, args, _)) = self.raw_srv_load(id) else { continue };
                let &[_, handle, index, _, mask, align] = args else { continue };
                let (Some((8, mask)), Some((32, 4))) = (self.int_k(mask), self.int_k(align)) else { continue };
                if kept[id as usize] || !matches!(mask, 1 | 3 | 7) {
                    continue;
                }
                let Some((place, offset)) = self.place_of(index) else { continue };
                let n = keys.len() as u32;
                let key = *keys.entry((f, handle, region, place)).or_insert(n);
                groups.entry((key, 0)).or_default().push(Read { pos, id, offset, lanes: (mask as u32).count_ones() });
            }
            let mut put: Vec<(usize, u32)> = Vec::new();
            for mut reads in groups.into_values() {
                reads.sort_by_key(|r| (r.offset, r.pos));
                let mut from = 0;
                while from < reads.len() {
                    let start = reads[from].offset;
                    let (mut first, mut last_pos, mut end, mut to) = (reads[from].pos, reads[from].pos, start + 4 * reads[from].lanes, from + 1);
                    while to < reads.len() {
                        let r = &reads[to];
                        let (f, l, e) = (first.min(r.pos), last_pos.max(r.pos), end.max(r.offset + 4 * r.lanes));
                        if (r.offset - start) % 4 != 0 || e - start > WIDE || l - f > NEAR {
                            break;
                        }
                        (first, last_pos, end) = (f, l, e);
                        to += 1;
                    }
                    let run = &reads[from..to];
                    from = to;
                    if run.len() < 2 {
                        continue;
                    }
                    // The earliest one's parts are all there where it stands.
                    let lead = run.iter().find(|r| r.pos == first).expect("one of them").id;
                    let Op::Call(f, args) = self.insts[lead as usize].op.clone() else { continue };
                    let Some((place, _)) = self.place_of(args[2]) else { continue };
                    // A read's last place leaves room for its own lanes; the wide one ends `spare` bytes sooner.
                    let least = run.iter().map(|r| r.lanes).min().unwrap_or(1);
                    let spare = end - start - 4 * least;
                    let address = self.held_address(place, start, spare, first, &mut put);
                    let wide = self.insts.len() as u32;
                    let ty = self.insts[lead as usize].ty;
                    let mut args = args;
                    args[2] = address;
                    args[4] = self.i8(((1u32 << ((end - start) / 4)) - 1) as u8);
                    self.insts.push(Inst { ty, op: Op::Call(f, args) });
                    put.push((first, wide));
                    for r in run {
                        let shift = (r.offset - start) / 4;
                        for &u in &users[r.id as usize] {
                            if let Op::Extract(from, lane) = &mut self.insts[u as usize].op {
                                (*from, *lane) = (V::Inst(wide), *lane + shift);
                            }
                        }
                    }
                    gone += run.len() - 1;
                }
            }
            if !put.is_empty() {
                put.sort_by_key(|p| p.0);
                let mut body = Vec::with_capacity(self.blocks[b].body.len() + put.len());
                let mut next = put.into_iter().peekable();
                for (pos, &id) in self.blocks[b].body.iter().enumerate() {
                    while let Some((_, new)) = next.next_if(|p| p.0 == pos) {
                        body.push(new);
                    }
                    body.push(id);
                }
                self.blocks[b].body = body;
            }
        }
        if gone > 0 {
            self.drop_dead();
        }
        gone
    }

    /// `min(base + offset, max(last, spare) - spare) + start`, its steps put at `pos`.
    fn held_address(&mut self, place: Place, offset: u32, spare: u32, pos: usize, put: &mut Vec<(usize, u32)>) -> V {
        let i32_ty = self.int(32);
        let sig = self.func_ty(i32_ty, vec![i32_ty; 3]);
        self.ptr(sig);
        let V::Func(two) = self.function("dx.op.binary.i32", sig, Some(Attr::ReadNone), false) else { unreachable!() };
        let mut step = |m: &mut Self, op: Op| {
            let id = m.insts.len() as u32;
            m.insts.push(Inst { ty: i32_ty, op });
            put.push((pos, id));
            V::Inst(id)
        };
        let mut last = place.last;
        if spare != 0 {
            let (umax, spare_k, less) = (self.i32(39), self.i32(spare), self.i32(spare.wrapping_neg()));
            let at_least = step(self, Op::Call(two, vec![umax, last, spare_k]));
            last = step(self, Op::Bin(Bin::Add, at_least, less));
        }
        let mut at = place.base;
        if offset != 0 {
            let offset = self.i32(offset);
            at = step(self, Op::Bin(Bin::Add, at, offset));
        }
        let umin = self.i32(40);
        let held = step(self, Op::Call(two, vec![umin, at, last]));
        place.start.map_or(held, |start| step(self, Op::Bin(Bin::Add, held, start)))
    }

    /// Ends the paint's flakes where they are a quarter of themselves. How many places.
    pub(super) fn end_flakes_sooner(&mut self) -> usize {
        let mut places = Vec::new();
        for b in 0..self.blocks.len() {
            let Some(Term::CondBr(V::Inst(c), yes, no)) = self.blocks[b].term else { continue };
            let Op::Cmp(_, x, y) = self.insts[c as usize].op else { continue };
            // The title's own end of them: a ten thousandth, of a square.
            if yes == no || ![x, y].into_iter().any(|v| self.f32_value(v) == Some(f32::from_bits(0x38d1_b717))) {
                continue;
            }
            let cells = |s: usize| {
                let mut found = false;
                for &i in &self.blocks[s].body {
                    for_each_operand(&self.insts[i as usize].op, |v| found |= self.int_k(v) == Some((32, CELLS.into())));
                }
                found
            };
            // The detail level: the first thing rounded down there, and made before.
            let level = |s: usize| {
                let body = &self.blocks[s].body;
                let v = body.iter().find_map(|&i| self.unary_arg(V::Inst(i), "dx.op.unary.f32", 27))?;
                matches!(v, V::Inst(i) if !body.contains(&i)).then_some(v)
            };
            match (cells(yes), cells(no)) {
                (true, false) => places.extend(level(yes).map(|l| (b, l, true))),
                (false, true) => places.extend(level(no).map(|l| (b, l, false))),
                _ => {}
            }
        }
        let bool_ty = self.int(1);
        for &(b, level, when) in &places {
            let Some(Term::CondBr(c, yes, no)) = self.blocks[b].term else { continue };
            let end = self.f32(FLAKES_END.to_bits());
            let next = self.insts.len() as u32;
            // Ordered: a level that is no number ends them too.
            let code = if when { FCMP_OLT } else { FCMP_UGE };
            self.insts.push(Inst { ty: bool_ty, op: Op::Cmp(code, level, end) });
            self.insts.push(Inst { ty: bool_ty, op: Op::Bin(if when { Bin::And } else { Bin::Or }, c, V::Inst(next)) });
            self.blocks[b].body.extend([next, next + 1]);
            self.blocks[b].term = Some(Term::CondBr(V::Inst(next + 1), yes, no));
        }
        places.len()
    }
}

const FCMP_OLT: u8 = 4;
const FCMP_UGE: u8 = 11;

pub(super) fn joins() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::emit::tricks::turned(crate::emit::tricks::JOINED, *ON.get_or_init(|| asked("LARP_JOIN_READS")))
}

pub(super) fn far_sparkle() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::emit::tricks::turned(crate::emit::tricks::SPARKLE, *ON.get_or_init(|| asked("LARP_FAR_SPARKLE")))
}

/// (Not while `LARP_PARTS_TURNS=1` sets them against programs without them.)
fn asked(name: &str) -> bool {
    let is = |n: &str| std::env::var(n).is_ok_and(|v| v.trim() == "1");
    is(name) && !is("LARP_PARTS_TURNS")
}
