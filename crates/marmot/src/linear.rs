//! Integer linear forms `c + Σ k·atom` and the small entailment test that the termination
//! checks share (recursion in `decreases.rs`, loops in `loops.rs`).

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lin<A: Ord + Clone> {
    pub c: i64,
    pub terms: BTreeMap<A, i64>,
}

impl<A: Ord + Clone> Lin<A> {
    pub fn konst(c: i64) -> Self {
        Lin { c, terms: BTreeMap::new() }
    }

    pub fn atom(a: A) -> Self {
        Lin { c: 0, terms: BTreeMap::from([(a, 1)]) }
    }

    /// `self + sign · o`; `None` on overflow.
    pub fn add(&self, o: &Lin<A>, sign: i64) -> Option<Lin<A>> {
        let mut r = self.clone();
        r.c = r.c.checked_add(o.c.checked_mul(sign)?)?;
        for (a, k) in &o.terms {
            let e = r.terms.entry(a.clone()).or_insert(0);
            *e = e.checked_add(k.checked_mul(sign)?)?;
        }
        r.terms.retain(|_, k| *k != 0);
        Some(r)
    }

    pub fn scale(&self, s: i64) -> Option<Lin<A>> {
        let mut r = Lin::konst(self.c.checked_mul(s)?);
        for (a, k) in &self.terms {
            r.terms.insert(a.clone(), k.checked_mul(s)?);
        }
        r.terms.retain(|_, k| *k != 0);
        Some(r)
    }

    pub fn as_const(&self) -> Option<i64> {
        self.terms.is_empty().then_some(self.c)
    }

    /// Source-like text (`n - i - 1`), atoms named by `name`.
    pub fn show(&self, name: &dyn Fn(&A) -> String) -> String {
        let mut s = String::new();
        // terms with a positive factor first: `n - i`, not `-i + n`
        let pos = self.terms.iter().filter(|(_, k)| **k > 0);
        for (a, k) in pos.chain(self.terms.iter().filter(|(_, k)| **k < 0)) {
            let (neg, k) = (*k < 0, k.unsigned_abs());
            let term = if k == 1 { name(a) } else { format!("{k} * {}", name(a)) };
            if s.is_empty() {
                s = if neg { format!("-{term}") } else { term };
            } else {
                s = format!("{s} {} {term}", if neg { "-" } else { "+" });
            }
        }
        match (s.is_empty(), self.c) {
            (true, c) => c.to_string(),
            (false, 0) => s,
            (false, c) if c < 0 => format!("{s} - {}", c.unsigned_abs()),
            (false, c) => format!("{s} + {c}"),
        }
    }

    /// `self >= 0` as the reader would write it (`n >= 1`).
    pub fn show_fact(&self, name: &dyn Fn(&A) -> String) -> String {
        let rest = Lin { c: 0, terms: self.terms.clone() };
        format!("{} >= {}", rest.show(name), -i128::from(self.c))
    }
}

/// `l >= 0` follows from the facts (each `f >= 0`): `l` minus some of them, each taken at most
/// twice, is a constant `>= 0` plus atoms with positive factors that are never negative
/// (`nonneg`, e.g. lengths). Only the first 8 facts are tried.
pub fn provable<A: Ord + Clone>(l: &Lin<A>, facts: &[Lin<A>], nonneg: &dyn Fn(&A) -> bool) -> bool {
    let done = |d: &Lin<A>| d.c >= 0 && d.terms.iter().all(|(a, k)| *k > 0 && nonneg(a));
    let facts = &facts[..facts.len().min(8)];
    fn go<A: Ord + Clone>(l: &Lin<A>, facts: &[Lin<A>], done: &dyn Fn(&Lin<A>) -> bool) -> bool {
        let Some((f, rest)) = facts.split_first() else { return done(l) };
        let mut cur = l.clone();
        for _ in 0..3 {
            if go(&cur, rest, done) {
                return true;
            }
            match cur.add(f, -1) {
                Some(next) => cur = next,
                None => return false,
            }
        }
        false
    }
    go(l, facts, &done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(name: &str, k: i64, c: i64) -> Lin<String> {
        Lin::atom(name.to_string()).scale(k).and_then(|l| l.add(&Lin::konst(c), 1)).unwrap_or(Lin::konst(0))
    }

    #[test]
    fn entailment_uses_facts_and_lengths() {
        let no = |_: &String| false;
        // i < n, i.e. n - i - 1 >= 0, gives n - i >= 0
        let fact = v("n", 1, -1).add(&v("i", -1, 0), 1).unwrap_or(Lin::konst(-1));
        let m = v("n", 1, 0).add(&v("i", -1, 0), 1).unwrap_or(Lin::konst(-1));
        assert!(provable(&m, std::slice::from_ref(&fact), &no));
        assert!(!provable(&m, &[], &no));
        assert!(provable(&v("xs.length", 1, 0), &[], &|a: &String| a.ends_with(".length")));
        assert_eq!(m.show(&|a| a.clone()), "n - i");
        assert_eq!(fact.show_fact(&|a| a.clone()), "n - i >= 1");
    }
}
