//! Unique local names and liveness, on the structured IR of one function.

use std::collections::{BTreeMap, BTreeSet};

use crate::ir::{ArrElem, Block, Expr, ExprKind, ForPat, LambdaBody, RecField, Stmt, StmtKind};

pub type Set = BTreeSet<String>;

/// Live sets at the targets of `break` and `continue` (`None` outside loops and switches).
#[derive(Clone, Default)]
pub struct Jumps {
    pub brk: Option<Set>,
    pub cont: Option<Set>,
    /// Inside `try`: live where its `catch` starts. An exception may jump there from any
    /// statement, so these stay live throughout the `try` body.
    pub exc: Option<Set>,
}

// ---------- renaming: every binding gets a name of its own ----------

pub struct Renamer {
    scopes: Vec<BTreeMap<String, String>>,
    n: usize,
}

impl Renamer {
    pub fn new() -> Self {
        Renamer { scopes: vec![BTreeMap::new()], n: 0 }
    }
    pub fn bind(&mut self, name: &str) -> String {
        self.n += 1;
        let id = format!("{name}'{}", self.n);
        if let Some(s) = self.scopes.last_mut() {
            s.insert(name.to_string(), id.clone());
        }
        id
    }
    fn get(&self, name: &str) -> Option<String> {
        self.scopes.iter().rev().find_map(|s| s.get(name).cloned())
    }
    pub fn block(&mut self, b: &mut Block) {
        self.scopes.push(BTreeMap::new());
        for s in b {
            self.stmt(s);
        }
        self.scopes.pop();
    }
    fn stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Let { name, value, .. } => {
                self.expr(value);
                *name = self.bind(name);
            }
            StmtKind::Assign { name, value, .. } => {
                self.expr(value);
                if let Some(id) = self.get(name) {
                    *name = id;
                }
            }
            StmtKind::If { cond, then, els } => {
                self.expr(cond);
                self.block(then);
                if let Some(e) = els {
                    self.block(e);
                }
            }
            StmtKind::ForRange { var, start, end, body } => {
                self.expr(start);
                self.scopes.push(BTreeMap::new());
                *var = self.bind(var);
                self.expr(end);
                self.block(body);
                self.scopes.pop();
            }
            StmtKind::ForOf { pat, iter, body } => {
                self.expr(iter);
                self.scopes.push(BTreeMap::new());
                match pat {
                    ForPat::One(n) => *n = self.bind(n),
                    ForPat::Pair(k, v) => {
                        *k = self.bind(k);
                        *v = self.bind(v);
                    }
                }
                self.block(body);
                self.scopes.pop();
            }
            StmtKind::While { cond, body, .. } => {
                // the body's names are its own: a `do…while` condition cannot see them
                self.block(body);
                self.expr(cond);
            }
            StmtKind::Switch { on, cases, default } => {
                self.expr(on);
                for c in cases {
                    self.block(&mut c.body);
                }
                if let Some(d) = default {
                    self.block(d);
                }
            }
            StmtKind::Return(e) | StmtKind::Expr(e) | StmtKind::Throw(e) => self.expr(e),
            StmtKind::Try { body, catch, finally } => {
                self.block(body);
                if let Some(c) = catch {
                    self.scopes.push(BTreeMap::new());
                    c.name = self.bind(&c.name);
                    self.block(&mut c.body);
                    self.scopes.pop();
                }
                if let Some(f) = finally {
                    self.block(f);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
    fn expr(&mut self, e: &mut Expr) {
        match &mut e.kind {
            ExprKind::Var(n) => {
                if let Some(id) = self.get(n) {
                    *n = id;
                }
            }
            ExprKind::Lambda { params, body, .. } => {
                self.scopes.push(BTreeMap::new());
                for p in params {
                    p.name = self.bind(&p.name);
                }
                match body {
                    LambdaBody::Expr(x) => self.expr(x),
                    LambdaBody::Block(b) => self.block(b),
                }
                self.scopes.pop();
            }
            _ => for_children_mut(e, &mut |c| self.expr(c)),
        }
    }
}

fn for_children_mut(e: &mut Expr, f: &mut dyn FnMut(&mut Expr)) {
    match &mut e.kind {
        ExprKind::Field(b, _) | ExprKind::Unary(_, b) => f(b),
        ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) => {
            f(a);
            f(b);
        }
        ExprKind::Cond(c, a, b) => {
            f(c);
            f(a);
            f(b);
        }
        ExprKind::Call { args, .. } | ExprKind::StdCall { args, .. } => args.iter_mut().for_each(f),
        ExprKind::Method { recv, args, .. } => {
            f(recv);
            args.iter_mut().for_each(f);
        }
        ExprKind::Template { exprs, .. } => exprs.iter_mut().for_each(f),
        ExprKind::Record(fs) => {
            for x in fs {
                match x {
                    RecField::Field(_, v) | RecField::Spread(v) => f(v),
                }
            }
        }
        ExprKind::Array(items) => {
            for x in items {
                match x {
                    ArrElem::Item(v) | ArrElem::Spread(v) => f(v),
                }
            }
        }
        ExprKind::Apply { callee, args } => {
            f(callee);
            args.iter_mut().for_each(f);
        }
        ExprKind::Closure { captures, .. } => captures.iter_mut().for_each(f),
        _ => {}
    }
}

// ---------- uses ----------

/// How often each name is mentioned (lambda bodies included).
pub fn count_vars(e: &Expr, out: &mut BTreeMap<String, usize>) {
    match &e.kind {
        ExprKind::Var(n) => *out.entry(n.clone()).or_default() += 1,
        ExprKind::Lambda { body, .. } => match body {
            LambdaBody::Expr(x) => count_vars(x, out),
            LambdaBody::Block(b) => {
                let mut s = Set::new();
                block_uses(b, &mut s);
                for n in s {
                    *out.entry(n).or_default() += 1;
                }
            }
        },
        _ => {
            let mut kids: Vec<&Expr> = Vec::new();
            children(e, &mut kids);
            for k in kids {
                count_vars(k, out);
            }
        }
    }
}

pub fn children<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
    match &e.kind {
        ExprKind::Field(b, _) | ExprKind::Unary(_, b) => out.push(b),
        ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) => out.extend([&**a, &**b]),
        ExprKind::Cond(c, a, b) => out.extend([&**c, &**a, &**b]),
        ExprKind::Call { args, .. } | ExprKind::StdCall { args, .. } => out.extend(args.iter()),
        ExprKind::Method { recv, args, .. } => {
            out.push(recv);
            out.extend(args.iter());
        }
        ExprKind::Template { exprs, .. } => out.extend(exprs.iter()),
        ExprKind::Record(fs) => out.extend(fs.iter().map(|f| match f {
            RecField::Field(_, v) | RecField::Spread(v) => v,
        })),
        ExprKind::Array(items) => out.extend(items.iter().map(|x| match x {
            ArrElem::Item(v) | ArrElem::Spread(v) => v,
        })),
        ExprKind::Apply { callee, args } => {
            out.push(callee);
            out.extend(args.iter());
        }
        ExprKind::Closure { captures, .. } => out.extend(captures.iter()),
        _ => {}
    }
}

pub fn uses(e: &Expr, out: &mut Set) {
    let mut m = BTreeMap::new();
    count_vars(e, &mut m);
    out.extend(m.into_keys());
}

/// Every name mentioned in a block (a superset of what it needs from outside).
fn block_uses(b: &Block, out: &mut Set) {
    for s in b {
        match &s.kind {
            StmtKind::Let { value, .. } | StmtKind::Assign { value, .. } => uses(value, out),
            StmtKind::If { cond, then, els } => {
                uses(cond, out);
                block_uses(then, out);
                if let Some(e) = els {
                    block_uses(e, out);
                }
            }
            StmtKind::ForRange { start, end, body, .. } => {
                uses(start, out);
                uses(end, out);
                block_uses(body, out);
            }
            StmtKind::ForOf { iter, body, .. } => {
                uses(iter, out);
                block_uses(body, out);
            }
            StmtKind::While { cond, body, .. } => {
                uses(cond, out);
                block_uses(body, out);
            }
            StmtKind::Switch { on, cases, default } => {
                uses(on, out);
                cases.iter().for_each(|c| block_uses(&c.body, out));
                if let Some(d) = default {
                    block_uses(d, out);
                }
            }
            StmtKind::Return(e) | StmtKind::Expr(e) | StmtKind::Throw(e) => uses(e, out),
            StmtKind::Try { body, catch, finally } => {
                block_uses(body, out);
                if let Some(c) = catch {
                    block_uses(&c.body, out);
                }
                if let Some(f) = finally {
                    block_uses(f, out);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

// ---------- liveness ----------

/// Names live before `stmts`, given those live after.
pub fn live_block(stmts: &[Stmt], after: &Set, j: &Jumps) -> Set {
    let mut live = after.clone();
    for s in stmts.iter().rev() {
        live = live_stmt(s, &live, j);
    }
    live
}

fn live_stmt(s: &Stmt, after: &Set, j: &Jumps) -> Set {
    let mut l = live_stmt_here(s, after, j);
    if let Some(x) = &j.exc {
        l.extend(x.iter().cloned());
    }
    l
}

/// Names live where the `catch` of `try { body } catch (name) { handler }` starts.
pub fn catch_live(c: &crate::ir::CatchClause, after: &Set, j: &Jumps) -> Set {
    let mut l = live_block(&c.body, after, j);
    l.remove(&c.name);
    l
}

fn live_stmt_here(s: &Stmt, after: &Set, j: &Jumps) -> Set {
    match &s.kind {
        StmtKind::Let { name, value, .. } | StmtKind::Assign { name, value, .. } => {
            let mut l = after.clone();
            l.remove(name);
            uses(value, &mut l);
            l
        }
        StmtKind::If { cond, then, els } => {
            let mut l = live_block(then, after, j);
            match els {
                Some(e) => l.extend(live_block(e, after, j)),
                None => l.extend(after.iter().cloned()),
            }
            uses(cond, &mut l);
            l
        }
        StmtKind::ForRange { var, start, end, body } => {
            let mut l = loop_head(&[var.as_str()], Some(end), body, after, j);
            uses(start, &mut l);
            l
        }
        StmtKind::ForOf { pat, iter, body } => {
            let mut l = loop_head(&pat_names(pat), None, body, after, j);
            uses(iter, &mut l);
            l
        }
        StmtKind::While { cond, body, do_while } => {
            // live at the test; a `do…while` enters at the body
            let head = loop_head(&[], Some(cond), body, after, j);
            if *do_while {
                live_block(body, &head, &loop_jumps(after, &head, j))
            } else {
                head
            }
        }
        StmtKind::Switch { on, cases, default } => {
            let inner = Jumps { brk: Some(after.clone()), cont: j.cont.clone(), exc: j.exc.clone() };
            let mut l = Set::new();
            for c in cases {
                l.extend(live_block(&c.body, after, &inner));
            }
            if let Some(d) = default {
                l.extend(live_block(d, after, &inner));
            }
            uses(on, &mut l);
            l
        }
        StmtKind::Return(e) => {
            let mut l = Set::new();
            uses(e, &mut l);
            l
        }
        StmtKind::Break => j.brk.clone().unwrap_or_default(),
        StmtKind::Continue => j.cont.clone().unwrap_or_default(),
        StmtKind::Expr(e) => {
            let mut l = after.clone();
            uses(e, &mut l);
            l
        }
        // where it goes is in `j.exc` (added by `live_stmt`) or out of the function
        StmtKind::Throw(e) => {
            let mut l = Set::new();
            uses(e, &mut l);
            l
        }
        // (`finally` is rewritten into `catch` before code generation)
        StmtKind::Try { body, catch, .. } => match catch {
            Some(c) => {
                let entry = catch_live(c, after, j);
                let inner = Jumps { brk: j.brk.clone(), cont: j.cont.clone(), exc: Some(entry.clone()) };
                let mut l = live_block(body, after, &inner);
                l.extend(entry);
                l
            }
            None => live_block(body, after, j),
        },
    }
}

pub fn pat_names(p: &ForPat) -> Vec<&str> {
    match p {
        ForPat::One(n) => vec![n.as_str()],
        ForPat::Pair(k, v) => vec![k.as_str(), v.as_str()],
    }
}

/// Names live at a loop's head (before its test): a fixpoint over the back edge.
pub fn loop_head(vars: &[&str], end: Option<&Expr>, body: &[Stmt], after: &Set, j: &Jumps) -> Set {
    let mut head = after.clone();
    loop {
        let inner = Jumps { brk: Some(after.clone()), cont: Some(head.clone()), exc: j.exc.clone() };
        let mut next = live_block(body, &head, &inner);
        next.extend(after.iter().cloned());
        if let Some(e) = end {
            uses(e, &mut next);
        }
        for v in vars {
            next.remove(*v);
        }
        if next == head {
            return head;
        }
        head = next;
    }
}

/// The jumps seen inside a loop body.
pub fn loop_jumps(after: &Set, head: &Set, j: &Jumps) -> Jumps {
    Jumps { brk: Some(after.clone()), cont: Some(head.clone()), exc: j.exc.clone() }
}
