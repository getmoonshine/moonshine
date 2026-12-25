//! Moonshine: a program without its texture reads or without its reads of memory, to see on the card what each
//! costs (`larp-gpu`'s `parts`). Its picture is wrong, and that is all that may be wrong: a read goes only where its
//! value ends in arithmetic and outputs. One that chooses a view or an address, that ends in a discard or a store,
//! or that decides whether a block with a view or a read in it runs, stays.
//!
//! A read's value becomes an input of the program times a number of its own, so that the driver cannot work out
//! ahead what comes of it.

use super::*;
use crate::emit::bitcode::Block;

/// A program with a way back in it could go round for ever on a wrong value: none is changed.
fn order(blocks: &[Block]) -> Option<Vec<usize>> {
    let next = |b: usize| -> Vec<usize> {
        match blocks[b].term {
            Some(Term::Br(t)) => vec![t],
            Some(Term::CondBr(_, t, f)) => vec![t, f],
            _ => Vec::new(),
        }
    };
    // 1: on the way, 2: done.
    let mut state = vec![0u8; blocks.len()];
    let mut done = Vec::new();
    let mut work = vec![(0usize, 0usize)];
    state[0] = 1;
    while let Some((b, i)) = work.pop() {
        match next(b).get(i) {
            Some(&n) => {
                work.push((b, i + 1));
                match state[n] {
                    0 => {
                        state[n] = 1;
                        work.push((n, 0));
                    }
                    1 => return None,
                    _ => {}
                }
            }
            None => {
                state[b] = 2;
                done.push(b);
            }
        }
    }
    Some(done)
}

impl Module {
    /// Leaves out reads as the module's words say. How many went.
    pub(super) fn leave_out_reads(&mut self, textures: bool, memory: bool) -> usize {
        if self.blocks.is_empty() {
            return 0;
        }
        let Some(order) = order(&self.blocks) else { return 0 };
        let nb = self.blocks.len();
        // By block: those that may run after it, and those that always do (itself too).
        let mut after = vec![vec![false; nb]; nb];
        let mut always = vec![vec![false; nb]; nb];
        for &b in &order {
            let next: Vec<usize> = match self.blocks[b].term {
                Some(Term::Br(t)) => vec![t],
                Some(Term::CondBr(_, t, f)) => vec![t, f],
                _ => Vec::new(),
            };
            for x in 0..nb {
                after[b][x] = next.iter().any(|&n| n == x || after[n][x]);
                always[b][x] = x == b || (!next.is_empty() && next.iter().all(|&n| always[n][x]));
            }
        }
        let name = |m: &Module, i: u32| -> String {
            match &m.insts[i as usize].op {
                Op::Call(f, _) => m.funcs[*f as usize].name.trim_start_matches("dx.op.").to_owned(),
                _ => String::new(),
            }
        };
        let mut users: Vec<Vec<u32>> = vec![Vec::new(); self.insts.len()];
        let mut decides: Vec<Vec<usize>> = vec![Vec::new(); self.insts.len()];
        // Blocks where a wrong turn could do harm.
        let mut touchy = vec![false; nb];
        let mut names = vec![String::new(); self.insts.len()];
        let mut writes = vec![false; self.insts.len()];
        let mut input = None;
        let effects = self.effects();
        for &b in &order {
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Inst(u) = v {
                        users[u as usize].push(i);
                    }
                });
                let n = name(self, i);
                writes[i as usize] = self.has_effect(&effects, i) && !n.starts_with("storeOutput");
                touchy[b] |= writes[i as usize]
                    || n.starts_with("createHandle")
                    || n.contains("BufferLoad")
                    || n.starts_with("cbufferLoad");
                if n == "loadInput.f32" {
                    input = Some(i);
                }
                names[i as usize] = n;
            }
            if let Some(Term::CondBr(V::Inst(c), ..)) = self.blocks[b].term {
                decides[c as usize].push(b);
            }
        }
        let Some(input) = input else { return 0 };
        let harmless = |read: u32| -> bool {
            let mut seen = HashSet::from([read]);
            let mut work = vec![read];
            while let Some(i) = work.pop() {
                for &b in &decides[i as usize] {
                    let either = |x: usize| after[b][x] && !always[b][x];
                    if (0..nb).any(|x| either(x) && touchy[x]) {
                        return false;
                    }
                    // Where the ways meet, the value taken is another.
                    for x in (0..nb).filter(|&x| after[b][x]) {
                        for &p in &self.blocks[x].phis {
                            if let Op::Phi(from) = &self.insts[p as usize].op
                                && from.iter().any(|&(_, f)| f == b || either(f))
                                && seen.insert(p)
                            {
                                work.push(p);
                            }
                        }
                    }
                }
                for &u in &users[i as usize] {
                    let n = &names[u as usize];
                    if writes[u as usize]
                        || matches!(self.insts[u as usize].op, Op::Gep(..) | Op::Load(_))
                        || n.contains("Handle")
                        || n.contains("BufferLoad")
                        || n.starts_with("cbufferLoad")
                    {
                        return false;
                    }
                    if seen.insert(u) {
                        work.push(u);
                    }
                }
            }
            true
        };
        let mut gone: FxHashMap<u32, u32> = FxHashMap::default();
        for &b in &order {
            for &i in &self.blocks[b].body {
                let n = &names[i as usize];
                let wanted = (textures && (n.starts_with("sample") || n.starts_with("textureLoad") || n.starts_with("textureGather")) && n.ends_with(".f32"))
                    || (memory && n == "rawBufferLoad.f32");
                let floats = || users[i as usize].iter().all(|&u| matches!(self.insts[u as usize].op, Op::Extract(_, 0..=3)));
                if wanted && floats() && harmless(i) {
                    gone.insert(i, gone.len() as u32);
                }
            }
        }
        if gone.is_empty() {
            return 0;
        }
        // The input at the top, for all of them.
        let copy = self.insts.len() as u32;
        let (ty, op) = (self.insts[input as usize].ty, self.insts[input as usize].op.clone());
        self.insts.push(Inst { ty, op });
        self.blocks[0].body.insert(0, copy);
        for i in 0..copy {
            if let Op::Extract(V::Inst(read), lane) = self.insts[i as usize].op
                && let Some(&n) = gone.get(&read)
            {
                let k = self.f32((0.31 + 0.013 * (n * 4 + lane) as f32).to_bits());
                self.insts[i as usize].op = Op::Bin(Bin::Mul, V::Inst(copy), k);
            }
        }
        self.drop_dead();
        gone.len()
    }
}
