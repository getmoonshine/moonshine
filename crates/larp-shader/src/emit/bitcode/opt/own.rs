//! Moonshine: a lane of a wave goes through its own lights only (`LARP_OWN_LIGHTS=1`).
//!
//! The title lights a point with the lights of its cell, whose bits stand in a mask. A wave ORs its lanes' masks and walks
//! the bits of that, and a lane whose own mask lacks a bit sits the light out. On the console, and for the points of a
//! picture that lie side by side, the lanes have nearly the same lights. The points where bounced light lands lie all over
//! the town, and there a wave walks through the lights of thirty-two places, one after another, each for a lane or two.
//!
//! Where every lane tests its own bit, it may as well walk its own mask: the same lights in the same order, with nothing
//! left to sit out. What is a light's was read with the wave's one light in mind: a view or a value that comes of
//! the light is now a lane's.
//!
//! `IrradianceCache_Shade` runs as two host waves that must stand together for the title's wave of 64 ([`super`]'s
//! `WaveWide`): they meet twice for the OR and four times more for every light. With a mask of its own no lane has to know
//! another's, and those meetings go with it.
//!
//! Loops where a lane works at bits that are not its own (the volumes) are left as they are.

use super::*;

const FIRST_LANE: &str = "dx.op.waveReadLaneFirst";
const OR: i64 = 1;

/// A walk over the wave's lights.
struct Walk {
    /// The OR of the masks, and what stands for it.
    all: u32,
    mine: V,
    /// The bits left as the wave has them, and as a lane has them.
    left: u32,
    phi: u32,
    header: usize,
    /// What the halves of a wave meet for: gone.
    meets: Vec<(usize, u32)>,
}

impl Module {
    fn named(&self, i: u32) -> &str {
        match &self.insts[i as usize].op {
            Op::Call(f, _) => &self.funcs[*f as usize].name,
            _ => "",
        }
    }

    fn args_of(&self, i: u32) -> &[V] {
        match &self.insts[i as usize].op {
            Op::Call(_, args) => args,
            _ => &[],
        }
    }

    /// What of `b` from `from` to `to` two halves meet with: barriers and writes to what they share.
    fn meetings(&self, b: usize, from: usize, to: usize) -> Vec<(usize, u32)> {
        self.blocks[b].body[from..to]
            .iter()
            .filter(|&&i| matches!(self.insts[i as usize].op, Op::Store(..)) || self.named(i) == "dx.op.barrier")
            .map(|&i| (b, i))
            .collect()
    }

    /// The blocks of the loop headed by `h`.
    fn loop_of(&self, h: usize, before: &[Vec<usize>]) -> HashSet<usize> {
        // The blocks come to without it: from them the loop is entered, and from the others gone round.
        let mut outside = HashSet::from([0]);
        let mut work = if h == 0 { Vec::new() } else { vec![0] };
        while let Some(b) = work.pop() {
            let next = match self.blocks[b].term {
                Some(Term::Br(t)) => vec![t],
                Some(Term::CondBr(_, t, f)) => vec![t, f],
                _ => Vec::new(),
            };
            work.extend(next.into_iter().filter(|&n| n != h && outside.insert(n)));
        }
        let mut within = HashSet::from([h]);
        let mut work: Vec<usize> = before[h].iter().copied().filter(|b| !outside.contains(b)).collect();
        while let Some(b) = work.pop() {
            if within.insert(b) {
                work.extend(before[b].iter().copied());
            }
        }
        within
    }

    fn walk_at(&self, b: usize, pos: usize, home: &[usize], users: &[Vec<u32>]) -> Option<Walk> {
        let or = self.blocks[b].body[pos];
        let &[_, masks, how] = self.args_of(or) else { return None };
        if self.int_value(how) != Some(OR) {
            return None;
        }
        let stored = users[or as usize].iter().any(|&u| matches!(self.insts[u as usize].op, Op::Store(..)));
        let (all, own, meets) = if stored {
            // Two halves: the OR of what each left for the other.
            let is_load = |v: V| matches!(v, V::Inst(i) if home[i as usize] == b && matches!(self.insts[i as usize].op, Op::Load(_)));
            let (at, all) = self.blocks[b].body.iter().copied().enumerate().skip(pos)
                .find(|&(_, i)| matches!(self.insts[i as usize].op, Op::Bin(Bin::Or, l, r) if is_load(l) && is_load(r)))?;
            let Op::Select(_, own, none) = *self.op_of(masks)? else { return None };
            (self.int_value(none) == Some(0)).then_some(())?;
            (all, own, self.meetings(b, pos, at))
        } else {
            (or, masks, Vec::new())
        };
        // The bits left, from round to round.
        let from_all = |v: V| match v {
            V::Inst(i) if i == all => true,
            V::Inst(i) => matches!(self.insts[i as usize].op, Op::Select(_, V::Inst(t), _) if t == all),
            _ => false,
        };
        let mut phis = users[all as usize].iter().flat_map(|&u| std::iter::once(u).chain(users[u as usize].iter().copied()))
            .filter(|&u| matches!(&self.insts[u as usize].op, Op::Phi(from) if from.len() == 2 && from.iter().any(|&(v, _)| from_all(v))));
        phis.find_map(|phi| {
            let header = home[phi as usize];
            // The test of a lane's own bit, and the bits it was found among.
            let left = self.blocks[header].body.iter().find_map(|&i| {
                let Op::Bin(Bin::And, a, c) = self.insts[i as usize].op else { return None };
                let bit = if a == own { c } else if c == own { a } else { return None };
                let &Op::Bin(Bin::Shl, one, by) = self.op_of(bit)? else { return None };
                (self.int_value(one) == Some(1)).then_some(())?;
                let by = match *self.op_of(by)? {
                    Op::Bin(Bin::And, v, k) if self.int_value(k) == Some(31) => v,
                    _ => by,
                };
                let V::Inst(f) = by else { return None };
                let &[op, V::Inst(left)] = self.args_of(f) else { return None };
                (self.int_value(op) == Some(32) && home[left as usize] == header).then_some(left)
            })?;
            let mut meets = meets.clone();
            if stored {
                let to = self.blocks[header].body.iter().position(|&i| i == left)?;
                matches!(self.insts[left as usize].op, Op::Select(..)).then_some(())?;
                meets.extend(self.meetings(header, 0, to));
            } else if !self.named(left).starts_with(FIRST_LANE) || self.args_of(left).get(1) != Some(&V::Inst(phi)) {
                return None;
            }
            Some(Walk { all, mine: masks, left, phi, header, meets })
        })
    }

    /// How many walks went over to the lanes.
    pub(super) fn own_lights(&mut self) -> usize {
        let nb = self.blocks.len();
        let mut walks = 0;
        // One at a time: each changes who uses what.
        let mut tried = HashSet::new();
        loop {
            let mut before = vec![Vec::new(); nb];
            let mut home = vec![usize::MAX; self.insts.len()];
            let mut users: Vec<Vec<u32>> = vec![Vec::new(); self.insts.len()];
            for (b, blk) in self.blocks.iter().enumerate() {
                match blk.term {
                    Some(Term::Br(t)) => before[t].push(b),
                    Some(Term::CondBr(_, t, f)) => {
                        before[t].push(b);
                        before[f].push(b);
                    }
                    _ => {}
                }
                for &i in blk.phis.iter().chain(&blk.body) {
                    home[i as usize] = b;
                    for_each_operand(&self.insts[i as usize].op, |v| {
                        if let V::Inst(u) = v {
                            users[u as usize].push(i);
                        }
                    });
                }
            }
            let Some((b, pos, or)) = (0..nb)
                .flat_map(|b| self.blocks[b].body.iter().enumerate().map(move |(pos, &i)| (b, pos, i)))
                .find(|&(_, _, i)| self.named(i) == "dx.op.waveActiveBit.i32" && !tried.contains(&i))
            else {
                break;
            };
            tried.insert(or);
            let Some(walk) = self.walk_at(b, pos, &home, &users) else { continue };
            let within = self.loop_of(walk.header, &before);
            // All that comes of the light.
            let mut lights = HashSet::from([walk.left]);
            let mut work = vec![walk.left];
            while let Some(i) = work.pop() {
                work.extend(users[i as usize].iter().copied().filter(|&u| within.contains(&home[u as usize]) && lights.insert(u)));
            }
            let gone: HashSet<u32> = walk.meets.iter().map(|m| m.1).collect();
            let last = self.blocks[walk.header].body.iter().position(|&i| i == walk.left).unwrap_or(0);
            let head: HashSet<u32> = self.blocks[walk.header].body[..=last].iter().copied().collect();
            let effects = self.effects();
            let mut firsts = Vec::new();
            let mut views = Vec::new();
            let mut fits = true;
            for &b in &within {
                for &i in &self.blocks[b].body {
                    let name = self.named(i);
                    if head.contains(&i) || gone.contains(&i) {
                        continue;
                    }
                    if name.starts_with(FIRST_LANE) {
                        if lights.contains(&i) {
                            firsts.push(i);
                        }
                    } else if name.starts_with("dx.op.createHandleFrom") {
                        if lights.contains(&i) {
                            views.push(i);
                        }
                    } else if name.starts_with("dx.op.quad")
                        || name.starts_with("dx.op.waveReadLaneAt")
                        || name.starts_with("dx.op.waveActiveBallot")
                        || name.starts_with("dx.op.wavePrefix")
                        || self.has_effect(&effects, i)
                    {
                        fits = false;
                    }
                }
            }
            if !fits {
                continue;
            }
            let yes = self.bool(true);
            for i in views {
                if let Op::Call(_, args) = &mut self.insts[i as usize].op
                    && let Some(last) = args.last_mut()
                {
                    *last = yes;
                }
            }
            for &(b, i) in &walk.meets {
                self.blocks[b].body.retain(|&x| x != i);
            }
            let mut put: Vec<(V, V)> = vec![(V::Inst(walk.all), walk.mine), (V::Inst(walk.left), V::Inst(walk.phi))];
            put.extend(firsts.iter().map(|&i| (V::Inst(i), self.args_of(i)[1])));
            self.put_for(&put);
            walks += 1;
        }
        if walks != 0 {
            self.drop_dead();
        }
        walks
    }

    /// Every use of each first is one of its second.
    fn put_for(&mut self, put: &[(V, V)]) {
        let now = |mut v: V| {
            for _ in 0..=put.len() {
                match put.iter().find(|p| p.0 == v) {
                    Some(p) => v = p.1,
                    None => break,
                }
            }
            v
        };
        for i in 0..self.insts.len() {
            let op = &mut self.insts[i].op;
            match op {
                Op::Bin(_, a, b) | Op::Cmp(_, a, b) | Op::Store(a, b) | Op::AtomicRmw(_, a, b) => {
                    *a = now(*a);
                    *b = now(*b);
                }
                Op::Cast(_, a) | Op::Extract(a, _) | Op::Load(a) => *a = now(*a),
                Op::Select(a, b, c) | Op::CmpXchg(a, b, c) => {
                    *a = now(*a);
                    *b = now(*b);
                    *c = now(*c);
                }
                Op::Call(_, args) => args.iter_mut().for_each(|a| *a = now(*a)),
                Op::Phi(from) => from.iter_mut().for_each(|f| f.0 = now(f.0)),
                Op::Gep(_, p, at) => {
                    *p = now(*p);
                    at.iter_mut().for_each(|a| *a = now(*a));
                }
            }
        }
        for b in &mut self.blocks {
            if let Some(Term::CondBr(c, ..)) = &mut b.term {
                *c = now(*c);
            }
        }
    }
}

std::thread_local! {
    static AT_HAND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The program this thread translates from now on.
pub(crate) fn program(hash: u64) {
    AT_HAND.set(crate::emit::tricks::OWN_PROGRAMS.binary_search(&hash).is_ok());
}

/// Asked for, for the program at hand; a race asks for it anywhere.
pub(super) fn owns() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = *ON.get_or_init(|| std::env::var("LARP_OWN_LIGHTS").is_ok_and(|v| v.trim() == "1")) && AT_HAND.get();
    crate::emit::tricks::turned(crate::emit::tricks::OWN_LIGHTS, on)
}
