//! Moonshine: a lane boolean in a variable order that keeps it small (`LARP_SMALL_CONDITIONS`, on unless `0`).
//!
//! A decision diagram's size depends on the order its variables are tested in. "Not (a and x), and not (b and y), and
//! not (c and z)" is a node or two a term with each pair together, and doubles with every pair where a, b and c all
//! come before x, y and z. Code is made from the table's one order for everything ([`super::Reordered`]), and the
//! vehicle and paint shaders of the game had 240 instructions for two such booleans. [`Small::of`] finds a better order
//! for one boolean by sifting (Rudell, 1993): each variable in turn goes through every place, by exchanges of
//! neighbours that leave the function as it is, and stays where the diagram was smallest.

use super::Map;

const NONE: u32 = u32::MAX;
/// A diagram that grows past this while a variable moves is not followed further.
const MOST: usize = 4096;

#[derive(Clone, Copy)]
struct Node {
    var: u32,
    lo: u32,
    hi: u32,
    refs: u32,
}

/// A reduced ordered decision diagram of one function. Nodes 0 and 1 are the constants.
pub(crate) struct Small {
    nodes: Vec<Node>,
    unique: Vec<Map<(u32, u32), u32>>,
    order: Vec<u32>,
    live: usize,
    pub root: u32,
}

impl Small {
    /// The function of `root`, whose node `n` tests variable `node(n).0` (a lower one nearer the root) and goes to
    /// `node(n).1` where it is false, `.2` where true; nodes 0 and 1 are false and true. Made small.
    pub(crate) fn of(root: u32, node: impl Fn(u32) -> (u32, u32, u32)) -> (Self, Vec<u32>) {
        // The nodes with those below them first.
        let mut seen: Map<u32, u32> = Map::default();
        seen.insert(0, 0);
        seen.insert(1, 1);
        let (mut found, mut stack) = (Vec::new(), vec![(root, false)]);
        while let Some((n, below)) = stack.pop() {
            if below {
                found.push(n);
            } else if !seen.contains_key(&n) {
                seen.insert(n, NONE);
                let (_, lo, hi) = node(n);
                stack.extend([(n, true), (hi, false), (lo, false)]);
            }
        }
        let mut names: Vec<u32> = found.iter().map(|&n| node(n).0).collect();
        names.sort_unstable();
        names.dedup();
        let end = Node { var: NONE, lo: 0, hi: 0, refs: 1 };
        let mut s = Small {
            nodes: vec![end, end],
            unique: vec![Map::default(); names.len()],
            order: (0..names.len() as u32).collect(),
            live: 0,
            root: 0,
        };
        for n in found {
            let (var, lo, hi) = node(n);
            let var = names.binary_search(&var).expect("a variable of the function") as u32;
            let id = s.nodes.len() as u32;
            let (lo, hi) = (seen[&lo], seen[&hi]);
            s.nodes.push(Node { var, lo, hi, refs: 0 });
            s.nodes[lo as usize].refs += 1;
            s.nodes[hi as usize].refs += 1;
            s.unique[var as usize].insert((lo, hi), id);
            s.live += 1;
            seen.insert(n, id);
        }
        s.root = seen[&root];
        s.nodes[s.root as usize].refs += 1;
        for _ in 0..3 {
            let before = s.live;
            s.sift();
            if s.live == before {
                break;
            }
        }
        (s, names)
    }

    /// How many tests it makes.
    pub(crate) fn len(&self) -> usize {
        self.live
    }

    /// (variable's place in the names, where false, where true) of a node that is not a constant.
    pub(crate) fn node(&self, n: u32) -> Option<(usize, u32, u32)> {
        let n = &self.nodes[n as usize];
        (n.var != NONE).then_some((n.var as usize, n.lo, n.hi))
    }

    fn sift(&mut self) {
        let mut vars: Vec<u32> = (0..self.unique.len() as u32).collect();
        vars.sort_by_key(|&v| (usize::MAX - self.unique[v as usize].len(), v));
        for v in vars {
            let last = self.order.len() - 1;
            let start = self.order.iter().position(|&o| o == v).expect("every variable has a place");
            let (mut at, mut best, mut least) = (start, start, self.live);
            while at < last && self.live < MOST {
                self.exchange(at);
                at += 1;
                if self.live < least {
                    (best, least) = (at, self.live);
                }
            }
            while at > 0 && self.live < MOST {
                self.exchange(at - 1);
                at -= 1;
                if self.live < least {
                    (best, least) = (at, self.live);
                }
            }
            while at < best {
                self.exchange(at);
                at += 1;
            }
            while at > best {
                self.exchange(at - 1);
                at -= 1;
            }
        }
    }

    /// The variables at places `i` and `i + 1` change places.
    fn exchange(&mut self, i: usize) {
        let (x, y) = (self.order[i], self.order[i + 1]);
        self.order.swap(i, i + 1);
        let mut above: Vec<u32> = self.unique[x as usize].values().copied().collect();
        above.sort_unstable();
        for n in above {
            let Node { lo, hi, .. } = self.nodes[n as usize];
            let parts = |c: u32| {
                let c_ = &self.nodes[c as usize];
                if c_.var == y { (c_.lo, c_.hi) } else { (c, c) }
            };
            let ((f00, f01), (f10, f11)) = (parts(lo), parts(hi));
            if self.nodes[lo as usize].var != y && self.nodes[hi as usize].var != y {
                continue;
            }
            self.unique[x as usize].remove(&(lo, hi));
            let a = self.get(x, f00, f10);
            let b = self.get(x, f01, f11);
            let node = &mut self.nodes[n as usize];
            (node.var, node.lo, node.hi) = (y, a, b);
            self.unique[y as usize].insert((a, b), n);
            self.drop_ref(lo);
            self.drop_ref(hi);
        }
    }

    /// The node, with one reference more.
    fn get(&mut self, var: u32, lo: u32, hi: u32) -> u32 {
        let id = if lo == hi {
            lo
        } else if let Some(&id) = self.unique[var as usize].get(&(lo, hi)) {
            id
        } else {
            let id = self.nodes.len() as u32;
            self.nodes.push(Node { var, lo, hi, refs: 0 });
            self.nodes[lo as usize].refs += 1;
            self.nodes[hi as usize].refs += 1;
            self.unique[var as usize].insert((lo, hi), id);
            self.live += 1;
            id
        };
        self.nodes[id as usize].refs += 1;
        id
    }

    fn drop_ref(&mut self, n: u32) {
        let mut stack = vec![n];
        while let Some(n) = stack.pop() {
            let node = &mut self.nodes[n as usize];
            node.refs -= 1;
            if node.refs == 0 && node.var != NONE {
                let Node { var, lo, hi, .. } = *node;
                self.unique[var as usize].remove(&(lo, hi));
                self.live -= 1;
                stack.extend([lo, hi]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A full tree over `vars` variables for the truth table `t`, reduced.
    fn table(vars: u32, t: impl Fn(u32) -> bool) -> (u32, Vec<(u32, u32, u32)>) {
        fn go(v: u32, vars: u32, set: u32, t: &dyn Fn(u32) -> bool, nodes: &mut Vec<(u32, u32, u32)>) -> u32 {
            if v == vars {
                return u32::from(t(set));
            }
            let lo = go(v + 1, vars, set, t, nodes);
            let hi = go(v + 1, vars, set | 1 << v, t, nodes);
            if lo == hi {
                return lo;
            }
            if let Some(i) = nodes.iter().position(|&n| n == (v, lo, hi)) {
                return i as u32;
            }
            nodes.push((v, lo, hi));
            nodes.len() as u32 - 1
        }
        let mut nodes = vec![(NONE, 0, 0), (NONE, 1, 1)];
        (go(0, vars, 0, &t, &mut nodes), nodes)
    }

    fn check(vars: u32, t: impl Fn(u32) -> bool) -> (usize, usize) {
        let (root, nodes) = table(vars, &t);
        let (s, names) = Small::of(root, |n| nodes[n as usize]);
        for set in 0..1 << vars {
            let mut n = s.root;
            while let Some((v, lo, hi)) = s.node(n) {
                n = if set >> names[v] & 1 == 1 { hi } else { lo };
            }
            assert_eq!(n == 1, t(set), "{set:b}");
        }
        // As many as can be reached.
        let (mut seen, mut stack) = (std::collections::HashSet::new(), vec![s.root]);
        while let Some(n) = stack.pop() {
            if let Some((_, lo, hi)) = s.node(n)
                && seen.insert(n)
            {
                stack.extend([lo, hi]);
            }
        }
        assert_eq!(seen.len(), s.len());
        (nodes.len() - 2, s.len())
    }

    #[test]
    fn pairs_far_apart_come_together() {
        let (before, after) = check(12, |s| (0..6).all(|i| s >> i & s >> (i + 6) & 1 == 0));
        assert!(before > 120 && after <= 12, "{before} {after}");
    }

    #[test]
    fn any_function_stays_the_same() {
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        for round in 0..400 {
            let vars = 1 + round % 8;
            let bits: Vec<bool> = (0..1 << vars)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    x % (2 + u64::from(round) % 5) == 0
                })
                .collect();
            let (before, after) = check(vars, |s| bits[s as usize]);
            assert!(after <= before);
        }
    }
}
