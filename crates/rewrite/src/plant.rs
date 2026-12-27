use crate::cpu::ARITHMETIC;
use crate::tree::*;
use session::Register;
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    Constant,
    Branch,
    Order,
    ByOne,
}

pub const KINDS: [(Kind, &str); 4] = [(Kind::Constant, "a wrong constant"), (Kind::Branch, "a missed branch"), (Kind::Order, "a swapped order"), (Kind::ByOne, "off by one")];

#[derive(Clone)]
pub struct Fault {
    pub kind: Kind,
    pub line: usize,
    pub what: String,
    pub routine: Routine,
}

#[derive(Clone, Default)]
struct Names {
    read: BTreeSet<String>,
    written: BTreeSet<String>,
}

const DEEPEST: usize = 6;
const FAMILIES: [(&str, &[&str]); 4] = [("ax", &["al", "ah", "eax"]), ("bx", &["bl", "bh", "ebx"]), ("cx", &["cl", "ch", "ecx"]), ("dx", &["dl", "dh", "edx"])];

fn halves(register: Register) -> Vec<String> {
    let same = |name: &&str| name.parse::<Register>().is_ok_and(|other| other == register);
    for (whole, parts) in FAMILIES {
        if same(&whole) || same(&parts[2]) {
            return vec![format!("{whole} low"), format!("{whole} high")];
        }
        if let Some(which) = parts[..2].iter().position(|part| same(&part)) {
            return vec![format!("{whole} {}", ["low", "high"][which])];
        }
    }
    vec![format!("{register:?}")]
}

fn place(memory: &Memory) -> String {
    format!("{} {:?} {:?}", memory.bytes, memory.segment, memory.offset)
}

struct Known<'a> {
    functions: &'a [Function],
    effects: &'a [Names],
    deep: usize,
}

impl Known<'_> {
    fn everything(names: &mut Names) {
        names.read.insert("everything".to_string());
        names.written.insert("everything".to_string());
    }

    fn call(&self, which: usize, names: &mut Names) {
        let own = |name: String| match name.starts_with("local") {
            true => None,
            false => Some(if name.contains("Local(") { format!("{name} in {which}") } else { name }),
        };
        let mut inner = Names::default();
        match (self.effects.get(which), self.functions.get(which)) {
            (Some(known), _) => inner = known.clone(),
            (None, Some(function)) if self.deep < DEEPEST => Known { deep: self.deep + 1, ..*self }.body(&function.body, &mut inner),
            _ => Known::everything(&mut inner),
        }
        names.read.extend(inner.read.into_iter().filter_map(own));
        names.written.extend(inner.written.into_iter().filter_map(own));
    }

    fn body(&self, all: &[Stmt], names: &mut Names) {
        for it in all {
            match &it.what {
                What::If(on, yes, no) => {
                    self.reads(on, names);
                    self.body(yes, names);
                    self.body(no, names);
                }
                What::While(on, inside) => {
                    self.reads(on, names);
                    self.body(inside, names);
                }
                What::Loop(inside) => self.body(inside, names),
                What::For { from, to, body, .. } => {
                    self.reads(from, names);
                    self.reads(to, names);
                    self.body(body, names);
                }
                What::Match { on, arms, .. } => {
                    self.reads(on, names);
                    arms.iter().for_each(|arm| self.body(&arm.body, names));
                }
                What::Return(Some(value)) => self.reads(value, names),
                What::Return(None) | What::Break | What::Continue => {}
                What::Leave(_) => Known::everything(names),
                _ => {
                    self.plain(it, names);
                }
            }
        }
    }

    fn plain(&self, it: &Stmt, names: &mut Names) -> bool {
        match &it.what {
            What::Set(to, value) => {
                self.writes(to, names);
                self.reads(value, names);
            }
            What::Update(to, _, value) => {
                let mut target = Names::default();
                self.writes(to, &mut target);
                names.read.extend(target.written.iter().cloned());
                names.read.extend(target.read);
                names.written.extend(target.written);
                self.reads(value, names);
            }
            What::Push(value) => {
                self.reads(value, names);
                names.written.insert("stack".to_string());
                names.read.insert("stack".to_string());
            }
            What::Do(value) => self.reads(value, names),
            What::Service(_) => Known::everything(names),
            _ => return false,
        }
        true
    }

    fn reads(&self, it: &Expr, names: &mut Names) {
        match it {
            Expr::Local(slot) => {
                names.read.insert(format!("local {slot}"));
            }
            Expr::Register(register) => names.read.extend(halves(*register)),
            Expr::Flag(flag) => {
                names.read.insert(format!("flag {flag}"));
            }
            Expr::Memory(memory) => {
                names.read.insert(place(memory));
                self.reads(&memory.segment, names);
                self.reads(&memory.offset, names);
            }
            Expr::Not(a) | Expr::Minus(a) | Expr::Flip(a) => self.reads(a, names),
            Expr::Two(_, a, b) | Expr::Both(a, b) | Expr::Either(a, b) => {
                self.reads(a, names);
                self.reads(b, names);
            }
            Expr::Call(which, all) => {
                all.iter().for_each(|one| self.reads(one, names));
                self.call(*which, names);
            }
            Expr::Own(own, all) => {
                all.iter().for_each(|one| self.reads(one, names));
                match own {
                    Own::Compare | Own::Compare8 | Own::Added | Own::Added8 | Own::Tested | Own::Tested8 => {
                        names.written.extend((0..12).filter(|bit| ARITHMETIC >> bit & 1 == 1).map(|bit| format!("flag {}", 1u32 << bit)));
                    }
                    Own::Copy | Own::Fill | Own::FillWords => {
                        names.written.insert("memory".to_string());
                    }
                    _ => {}
                }
            }
            Expr::Pop => {
                names.written.insert("stack".to_string());
                names.read.insert("stack".to_string());
            }
            Expr::Number(_) => {}
        }
    }

    fn writes(&self, to: &Target, names: &mut Names) {
        match to {
            Target::Local(slot) => {
                names.written.insert(format!("local {slot}"));
            }
            Target::Register(register) => names.written.extend(halves(*register)),
            Target::Flag(flag) => {
                names.written.insert(format!("flag {flag}"));
            }
            Target::Memory(memory) => {
                names.written.insert(place(memory));
                self.reads(&memory.segment, names);
                self.reads(&memory.offset, names);
            }
        }
    }
}

fn effects(functions: &[Function]) -> Vec<Names> {
    let known = Known { functions, effects: &[], deep: 0 };
    functions
        .iter()
        .map(|function| {
            let mut names = Names::default();
            known.body(&function.body, &mut names);
            names
        })
        .collect()
}

fn seen_outside(name: &str) -> bool {
    !name.starts_with("local")
}

fn meet(a: &BTreeSet<String>, b: &BTreeSet<String>) -> bool {
    a.intersection(b).next().is_some() || a.contains("everything") && b.iter().any(|name| seen_outside(name)) || b.contains("everything") && a.iter().any(|name| seen_outside(name))
}

fn tied(a: &Stmt, b: &Stmt, effects: &[Names]) -> bool {
    let known = Known { functions: &[], effects, deep: 0 };
    let (mut one, mut two) = (Names::default(), Names::default());
    known.plain(a, &mut one)
        && known.plain(b, &mut two)
        && a.what != b.what && (meet(&one.written, &two.read) || meet(&one.read, &two.written) || meet(&one.written, &two.written))
}

struct Planter<'a> {
    effects: &'a [Names],
    at: usize,
    goal: usize,
    skip: bool,
    found: Option<(Kind, usize, String)>,
}

impl Planter<'_> {
    fn turn(&mut self) -> bool {
        self.at += 1;
        self.found.is_none() && self.at - 1 == self.goal
    }

    fn expr(&mut self, it: &mut Expr, line: usize) {
        if let Expr::Number(value) = it {
            if !std::mem::take(&mut self.skip) && self.turn() {
                self.found = Some((Kind::Constant, line, format!("{value:#x} becomes {:#x}", *value + 1)));
                *value += 1;
            }
        }
        if let Expr::Two(op, ..) = it {
            let other = match op {
                Op::Less => Some((Op::AtMost, "< becomes <=")),
                Op::AtMost => Some((Op::Less, "<= becomes <")),
                Op::More => Some((Op::AtLeast, "> becomes >=")),
                Op::AtLeast => Some((Op::More, ">= becomes >")),
                _ => None,
            };
            if let Some((other, what)) = other {
                if self.turn() {
                    self.found = Some((Kind::ByOne, line, what.to_string()));
                    *op = other;
                }
            }
        }
        if let Expr::Both(a, b) | Expr::Either(a, b) = it {
            for (left, what) in [(true, "the second half of a condition is forgotten"), (false, "the first half of a condition is forgotten")] {
                if self.turn() {
                    self.found = Some((Kind::Branch, line, what.to_string()));
                    *it = if left { (**a).clone() } else { (**b).clone() };
                    return;
                }
            }
        }
    }

    fn stmt(&mut self, it: &mut Stmt) {
        let line = it.line;
        match &mut it.what {
            What::Set(Target::Flag(_), Expr::Number(value)) => {
                self.skip = true;
                if self.turn() {
                    self.found = Some((Kind::Constant, line, "a flag is set the wrong way".to_string()));
                    *value = (*value == 0) as i64;
                }
            }
            What::If(on, yes, no) => {
                if self.turn() {
                    self.found = Some((Kind::Branch, line, "the branch is never taken".to_string()));
                    *on = Expr::Number(0);
                    yes.clear();
                } else if self.turn() {
                    self.found = Some((Kind::Branch, line, "the branch is always taken".to_string()));
                    *on = Expr::Number(1);
                    no.clear();
                }
            }
            What::While(on, _) => {
                if self.turn() {
                    self.found = Some((Kind::Branch, line, "the loop is never entered".to_string()));
                    *on = Expr::Number(0);
                }
            }
            What::Match { arms, .. } => {
                for which in 0..arms.len() {
                    if self.turn() {
                        self.found = Some((Kind::Branch, line, format!("case {} is forgotten", which + 1)));
                        arms.remove(which);
                        return;
                    }
                }
                for which in 0..arms.len() {
                    for value in 0..arms[which].values.len() {
                        if self.turn() {
                            self.found = Some((Kind::Constant, line, format!("case {} is one higher", which + 1)));
                            let (from, to) = arms[which].values[value];
                            arms[which].values[value] = (from + 1, to + 1);
                            return;
                        }
                    }
                }
            }
            What::For { last, .. } => {
                if self.turn() {
                    self.found = Some((Kind::ByOne, line, if *last { "the last round is missing" } else { "one round too many" }.to_string()));
                    *last = !*last;
                }
            }
            _ => {}
        }
    }

    fn body(&mut self, all: &mut [Stmt]) {
        for which in 1..all.len() {
            if tied(&all[which - 1], &all[which], self.effects) && self.turn() {
                self.found = Some((Kind::Order, all[which - 1].line, format!("lines {} and {} change places", all[which - 1].line, all[which].line)));
                all.swap(which - 1, which);
                return;
            }
        }
    }
}

pub fn faults(routine: &Routine) -> Vec<Fault> {
    let (mut all, effects) = (Vec::new(), effects(&routine.functions));
    loop {
        let mut planter = Planter { effects: &effects, at: 0, goal: all.len(), skip: false, found: None };
        let mut changed = routine.clone();
        changed.walk(&mut |node| match node {
            Node::Expr(it, line) => planter.expr(it, line),
            Node::Stmt(it) => planter.stmt(it),
            Node::Body(it) => planter.body(it),
        });
        let Some((kind, line, what)) = planter.found else { return all };
        all.push(Fault { kind, line, what, routine: changed });
    }
}
