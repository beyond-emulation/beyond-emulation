use crate::parse::{self, Expr, Function, Join, One, Pattern, Statement, Two, What};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

pub const FIXED: [&str; 58] = [
    "ax", "cx", "dx", "bx", "sp", "bp", "si", "di", "es", "cs", "ss", "ds", "al", "cl", "dl", "bl", "ah", "ch", "dh", "bh", "cf", "zf", "base", "r8", "r16", "bytes", "s8", "s16", "w8", "w16", "length", "push", "pop",
    "set", "get", "has", "subarray", "slice", "fill", "indexOf", "includes", "some", "every", "find", "filter", "map", "forEach", "sort", "from", "floor", "min", "max", "message", "join", "reverse", "concat", "copyWithin", "size",
];

const fn alike(one: &str, two: &str) -> bool {
    let (one, two) = (one.as_bytes(), two.as_bytes());
    let mut at = 0;
    while at < one.len() && at < two.len() && one[at] == two[at] {
        at += 1;
    }
    at == one.len() && at == two.len()
}

pub const fn fixed(name: &str) -> u32 {
    let mut at = 0;
    while at < FIXED.len() {
        if alike(FIXED[at], name) {
            return at as u32;
        }
        at += 1;
    }
    panic!()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Known {
    Math,
    List,
    Bytes,
    Map,
    Error,
    Number,
    Text,
}

const KNOWN: [(&str, Known); 7] =
    [("Math", Known::Math), ("Array", Known::List), ("Uint8Array", Known::Bytes), ("Map", Known::Map), ("Error", Known::Error), ("Number", Known::Number), ("String", Known::Text)];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Number(u32),
    Text(u32),
    Undefined,
    Null,
    Bool(bool),
    Known(Known),
    Get(u16),
    Put(u16),
    Raise(u16, i8),
    Cell(u16),
    Wrap(u16),
    Again(u16),
    GetCell(u16),
    PutCell(u16),
    GetUp(u16),
    PutUp(u16),
    Drop,
    Twice,
    Both,
    Two(Two),
    One(One),
    Member(u32),
    SetMember(u32),
    StepMember(u32, i8, bool),
    Index,
    SetIndex,
    StepIndex(i8, bool),
    StepUp(u16, i8, bool),
    StepCell(u16, i8, bool),
    StepLocal(u16, i8, bool),
    List(u32),
    Push,
    Spill,
    Dict,
    Field(u32),
    Closure(u32),
    Call(u8),
    CallAll,
    Method(u32, u8),
    MethodAll(u32),
    New(Known, u8),
    Go(u32),
    If(u32),
    Not(u32),
    IfKeep(u32),
    NotKeep(u32),
    SomeKeep(u32),
    Each,
    Next(u32),
    Return,
    Throw,
    Try(u32),
    Tried,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Up {
    Cell(u16),
    Up(u16),
}

#[derive(Clone, Debug, Default)]
pub struct Body {
    pub ops: Vec<Op>,
    pub lines: Vec<u32>,
    pub params: u16,
    pub slots: u16,
    pub ups: Vec<Up>,
}

#[derive(Clone, Debug, Default)]
pub struct Program {
    pub bodies: Vec<Body>,
    pub names: Vec<String>,
    pub known: HashMap<String, u32>,
    pub texts: Vec<Rc<str>>,
    pub numbers: Vec<f64>,
    print: u64,
}

#[derive(Clone, Copy)]
struct Var {
    slot: u16,
    cell: bool,
}

struct Loop {
    breaks: Vec<usize>,
    nexts: Option<Vec<usize>>,
    tries: usize,
}

#[derive(Default)]
struct Making {
    body: Body,
    scopes: Vec<(HashMap<String, Var>, u16)>,
    slots: u16,
    named: Vec<String>,
    inner: HashSet<String>,
    loops: Vec<Loop>,
    tries: usize,
    line: u32,
}

#[derive(Default)]
struct Maker {
    program: Program,
    open: Vec<Making>,
    numbers: HashMap<u64, u32>,
}

type Made<T> = Result<T, String>;

enum At {
    Local(Var),
    Up(u16),
}

fn names(pattern: &Pattern, to: &mut Vec<String>) {
    match pattern {
        Pattern::Name(name) => to.push(name.clone()),
        Pattern::List(parts) => parts.iter().flatten().for_each(|part| names(part, to)),
        Pattern::Object(parts) => parts.iter().for_each(|part| names(&part.1, to)),
    }
}

impl Maker {
    fn now(&mut self) -> &mut Making {
        self.open.last_mut().unwrap()
    }

    fn odd<T>(&mut self, what: &str) -> Made<T> {
        Err(format!("line {}: {what}", self.now().line))
    }

    fn add(&mut self, op: Op) -> usize {
        let now = self.now();
        now.body.ops.push(op);
        now.body.lines.push(now.line);
        now.body.ops.len() - 1
    }

    fn here(&mut self) -> u32 {
        self.now().body.ops.len() as u32
    }

    fn land(&mut self, at: usize) {
        let here = self.here();
        self.aim(at, here);
    }

    fn aim(&mut self, at: usize, to: u32) {
        let op = &mut self.now().body.ops[at];
        *op = match *op {
            Op::Go(_) => Op::Go(to),
            Op::If(_) => Op::If(to),
            Op::Not(_) => Op::Not(to),
            Op::IfKeep(_) => Op::IfKeep(to),
            Op::NotKeep(_) => Op::NotKeep(to),
            Op::SomeKeep(_) => Op::SomeKeep(to),
            Op::Next(_) => Op::Next(to),
            Op::Try(_) => Op::Try(to),
            other => other,
        };
    }

    fn name(&mut self, name: &str) -> u32 {
        if let Some(&at) = self.program.known.get(name) {
            return at;
        }
        let at = self.program.names.len() as u32;
        self.program.names.push(name.to_string());
        self.program.known.insert(name.to_string(), at);
        at
    }

    fn number(&mut self, value: f64) -> Op {
        let next = self.program.numbers.len() as u32;
        let at = *self.numbers.entry(value.to_bits()).or_insert(next);
        if at == next {
            self.program.numbers.push(value);
        }
        Op::Number(at)
    }

    fn text(&mut self, text: &str) -> Op {
        let found = self.program.texts.iter().position(|known| &**known == text);
        let at = found.unwrap_or_else(|| {
            self.program.texts.push(text.into());
            self.program.texts.len() - 1
        });
        Op::Text(at as u32)
    }

    fn declare(&mut self, name: &str) -> Made<Var> {
        let now = self.now();
        let var = Var { slot: now.slots, cell: now.inner.contains(name) };
        now.slots = now.slots.checked_add(1).ok_or("too many variables")?;
        now.body.slots = now.body.slots.max(now.slots);
        let twice = now.scopes.last_mut().unwrap().0.insert(name.to_string(), var).is_some();
        if twice { self.odd(&format!("{name} is declared twice")) } else { Ok(var) }
    }

    fn enter(&mut self) {
        let now = self.now();
        let slots = now.slots;
        now.scopes.push((HashMap::new(), slots));
    }

    fn leave(&mut self) {
        let now = self.now();
        if let Some((_, slots)) = now.scopes.pop() {
            now.slots = slots;
        }
    }

    fn declare_all(&mut self, statements: &[Statement]) -> Made<()> {
        let mut all = Vec::new();
        for statement in statements {
            match &statement.what {
                What::Let(parts) => parts.iter().for_each(|part| names(&part.0, &mut all)),
                What::Function(name, _) => all.push(name.clone()),
                _ => {}
            }
        }
        for name in &all {
            let var = self.declare(name)?;
            if var.cell {
                self.add(Op::Cell(var.slot));
            } else {
                self.add(Op::Undefined);
                self.add(Op::Put(var.slot));
            }
        }
        for statement in statements {
            if let What::Function(name, function) = &statement.what {
                self.now().line = statement.line;
                self.function(function)?;
                self.store(name)?;
            }
        }
        Ok(())
    }

    fn up(&mut self, level: usize, name: &str) -> Option<u16> {
        if let Some(at) = self.open[level].named.iter().position(|known| known == name) {
            return Some(at as u16);
        }
        let outer = level.checked_sub(1)?;
        let var = self.open[outer].scopes.iter().rev().find_map(|scope| scope.0.get(name).copied());
        let up = match var {
            Some(var) => Up::Cell(var.slot),
            None => Up::Up(self.up(outer, name)?),
        };
        let here = &mut self.open[level];
        here.named.push(name.to_string());
        here.body.ups.push(up);
        Some(here.named.len() as u16 - 1)
    }

    fn find(&mut self, name: &str) -> Option<At> {
        let level = self.open.len() - 1;
        if let Some(var) = self.open[level].scopes.iter().rev().find_map(|scope| scope.0.get(name).copied()) {
            return Some(At::Local(var));
        }
        self.up(level, name).map(At::Up)
    }

    fn load(&mut self, name: &str) -> Made<()> {
        let op = match self.find(name) {
            Some(At::Local(var)) => if var.cell { Op::GetCell(var.slot) } else { Op::Get(var.slot) },
            Some(At::Up(at)) => Op::GetUp(at),
            None => match (KNOWN.iter().find(|known| known.0 == name), name) {
                (Some(known), _) => Op::Known(known.1),
                (_, "NaN") => self.number(f64::NAN),
                (_, "Infinity") => self.number(f64::INFINITY),
                _ => return self.odd(&format!("{name} is not known")),
            },
        };
        self.add(op);
        Ok(())
    }

    fn store(&mut self, name: &str) -> Made<()> {
        let op = match self.find(name) {
            Some(At::Local(var)) => if var.cell { Op::PutCell(var.slot) } else { Op::Put(var.slot) },
            Some(At::Up(at)) => Op::PutUp(at),
            None => return self.odd(&format!("{name} is not known")),
        };
        self.add(op);
        Ok(())
    }

    fn pattern(&mut self, pattern: &Pattern) -> Made<()> {
        match pattern {
            Pattern::Name(name) => return self.store(name),
            Pattern::List(parts) => {
                for (at, part) in parts.iter().enumerate() {
                    if let Some(part) = part {
                        self.add(Op::Twice);
                        let op = self.number(at as f64);
                        self.add(op);
                        self.add(Op::Index);
                        self.pattern(part)?;
                    }
                }
            }
            Pattern::Object(parts) => {
                for (name, part) in parts {
                    self.add(Op::Twice);
                    let name = self.name(name);
                    self.add(Op::Member(name));
                    self.pattern(part)?;
                }
            }
        }
        self.add(Op::Drop);
        Ok(())
    }

    fn function(&mut self, function: &Function) -> Made<()> {
        let line = self.now().line;
        self.open.push(Making { inner: function.inner.clone(), line, ..Making::default() });
        self.enter();
        self.now().body.params = function.params.len() as u16;
        let mut parts = Vec::new();
        for (at, (pattern, _)) in function.params.iter().enumerate() {
            let hidden = format!("({at}");
            let name = if let Pattern::Name(name) = pattern { name } else { &hidden };
            parts.push(self.declare(name)?);
        }
        for (var, (pattern, usual)) in parts.iter().zip(&function.params) {
            if let Some(usual) = usual {
                self.add(Op::Get(var.slot));
                self.add(Op::Undefined);
                self.add(Op::Two(Two::Same));
                let past = self.add(Op::Not(0));
                self.expr(usual, true)?;
                self.add(Op::Put(var.slot));
                self.land(past);
            }
            if var.cell {
                self.add(Op::Wrap(var.slot));
            }
            if !matches!(pattern, Pattern::Name(_)) {
                let mut all = Vec::new();
                names(pattern, &mut all);
                for name in &all {
                    let var = self.declare(name)?;
                    if var.cell {
                        self.add(Op::Cell(var.slot));
                    }
                }
                self.add(Op::Get(var.slot));
                self.pattern(pattern)?;
            }
        }
        self.block(&function.body)?;
        self.add(Op::Undefined);
        self.add(Op::Return);
        let made = self.open.pop().unwrap();
        self.program.bodies.push(made.body);
        let at = self.program.bodies.len() as u32 - 1;
        self.add(Op::Closure(at));
        Ok(())
    }

    fn block(&mut self, statements: &[Statement]) -> Made<()> {
        self.enter();
        self.declare_all(statements)?;
        statements.iter().try_for_each(|statement| self.statement(statement))?;
        self.leave();
        Ok(())
    }

    fn jump_out(&mut self, tries: usize) -> usize {
        for _ in tries..self.now().tries {
            self.add(Op::Tried);
        }
        self.add(Op::Go(0))
    }

    fn round(&mut self, body: &Statement, into: impl FnOnce(&mut Maker, Vec<usize>) -> Made<()>) -> Made<()> {
        let tries = self.now().tries;
        self.now().loops.push(Loop { breaks: Vec::new(), nexts: Some(Vec::new()), tries });
        self.statement(body)?;
        let nexts = self.now().loops.last_mut().unwrap().nexts.take().unwrap_or_default();
        into(self, nexts)?;
        let breaks = self.now().loops.pop().unwrap().breaks;
        breaks.into_iter().for_each(|at| self.land(at));
        Ok(())
    }

    fn statement(&mut self, statement: &Statement) -> Made<()> {
        self.now().line = statement.line;
        match &statement.what {
            What::Function(..) => {}
            What::Let(parts) => {
                for (pattern, value) in parts {
                    match value {
                        Some(value) => self.expr(value, true)?,
                        None => {
                            self.add(Op::Undefined);
                        }
                    }
                    self.pattern(pattern)?;
                }
            }
            What::Expr(expr) => self.expr(expr, false)?,
            What::Block(all) => self.block(all)?,
            What::If(test, yes, no) => {
                self.expr(test, true)?;
                let past = self.add(Op::Not(0));
                self.statement(yes)?;
                if let Some(no) = no {
                    let end = self.add(Op::Go(0));
                    self.land(past);
                    self.statement(no)?;
                    self.land(end);
                } else {
                    self.land(past);
                }
            }
            What::While(test, body) => {
                let top = self.here();
                self.expr(test, true)?;
                let out = self.add(Op::Not(0));
                self.round(body, |maker, nexts| {
                    nexts.into_iter().for_each(|at| maker.aim(at, top));
                    maker.add(Op::Go(top));
                    maker.land(out);
                    Ok(())
                })?;
            }
            What::Until(body, test) => {
                let top = self.here();
                self.round(body, |maker, nexts| {
                    nexts.into_iter().for_each(|at| maker.land(at));
                    maker.expr(test, true)?;
                    maker.add(Op::If(top));
                    Ok(())
                })?;
            }
            What::For(first, test, step, body) => {
                self.enter();
                let mut cells = Vec::new();
                if let Some(first) = first {
                    self.declare_all(std::slice::from_ref(&**first))?;
                    self.statement(first)?;
                    let vars: BTreeSet<u16> = self.now().scopes.last().unwrap().0.values().filter(|var| var.cell).map(|var| var.slot).collect();
                    cells.extend(vars);
                }
                let top = self.here();
                let out = match test {
                    Some(test) => {
                        self.expr(test, true)?;
                        Some(self.add(Op::Not(0)))
                    }
                    None => None,
                };
                self.round(body, |maker, nexts| {
                    nexts.into_iter().for_each(|at| maker.land(at));
                    cells.iter().for_each(|&slot| {
                        maker.add(Op::Again(slot));
                    });
                    if let Some(step) = step {
                        maker.expr(step, false)?;
                    }
                    maker.add(Op::Go(top));
                    if let Some(out) = out {
                        maker.land(out);
                    }
                    Ok(())
                })?;
                self.leave();
            }
            What::Each(pattern, over, body) => {
                self.expr(over, true)?;
                self.add(Op::Each);
                let top = self.here();
                let out = self.add(Op::Next(0));
                self.enter();
                let mut all = Vec::new();
                names(pattern, &mut all);
                for name in &all {
                    let var = self.declare(name)?;
                    if var.cell {
                        self.add(Op::Cell(var.slot));
                    }
                }
                self.pattern(pattern)?;
                self.round(body, |maker, nexts| {
                    nexts.into_iter().for_each(|at| maker.aim(at, top));
                    maker.add(Op::Go(top));
                    maker.land(out);
                    Ok(())
                })?;
                self.leave();
                self.add(Op::Drop);
                self.add(Op::Drop);
            }
            What::Return(value) => {
                match value {
                    Some(value) => self.expr(value, true)?,
                    None => {
                        self.add(Op::Undefined);
                    }
                }
                self.add(Op::Return);
            }
            What::Break => {
                let Some(tries) = self.now().loops.last().map(|round| round.tries) else { return self.odd("break outside of a loop") };
                let at = self.jump_out(tries);
                self.now().loops.last_mut().unwrap().breaks.push(at);
            }
            What::Continue => {
                let Some(which) = self.now().loops.iter().rposition(|round| round.nexts.is_some()) else { return self.odd("continue outside of a loop") };
                let tries = self.now().loops[which].tries;
                let at = self.jump_out(tries);
                self.now().loops[which].nexts.as_mut().unwrap().push(at);
            }
            What::Throw(value) => {
                self.expr(value, true)?;
                self.add(Op::Throw);
            }
            What::Try(tried, name, caught) => {
                let begins = self.add(Op::Try(0));
                self.now().tries += 1;
                self.block(tried)?;
                self.now().tries -= 1;
                self.add(Op::Tried);
                let past = self.add(Op::Go(0));
                self.land(begins);
                self.enter();
                match name {
                    Some(name) => {
                        let var = self.declare(name)?;
                        if var.cell {
                            self.add(Op::Cell(var.slot));
                        }
                        self.store(name)?;
                    }
                    None => {
                        self.add(Op::Drop);
                    }
                }
                self.block(caught)?;
                self.leave();
                self.land(past);
            }
            What::Switch(of, cases) => {
                self.enter();
                let var = self.declare("(switch")?;
                self.expr(of, true)?;
                self.add(Op::Put(var.slot));
                let mut jumps = Vec::new();
                for (test, _) in cases {
                    jumps.push(match test {
                        Some(test) => {
                            self.add(Op::Get(var.slot));
                            self.expr(test, true)?;
                            self.add(Op::Two(Two::Same));
                            Some(self.add(Op::If(0)))
                        }
                        None => None,
                    });
                }
                let otherwise = self.add(Op::Go(0));
                let tries = self.now().tries;
                self.now().loops.push(Loop { breaks: Vec::new(), nexts: None, tries });
                let mut has_default = false;
                for ((_, all), jump) in cases.iter().zip(&jumps) {
                    has_default |= jump.is_none();
                    self.land(jump.unwrap_or(otherwise));
                    self.block(all)?;
                }
                if !has_default {
                    self.land(otherwise);
                }
                let breaks = self.now().loops.pop().unwrap().breaks;
                breaks.into_iter().for_each(|at| self.land(at));
                self.leave();
            }
        }
        Ok(())
    }

    fn given(&mut self, given: &[Expr]) -> Made<Option<u8>> {
        if given.iter().any(|one| matches!(one, Expr::Spread(_))) {
            self.list(given)?;
            return Ok(None);
        }
        given.iter().try_for_each(|one| self.expr(one, true))?;
        match u8::try_from(given.len()) {
            Ok(count) => Ok(Some(count)),
            Err(_) => self.odd("too many arguments"),
        }
    }

    fn list(&mut self, items: &[Expr]) -> Made<()> {
        if !items.iter().any(|one| matches!(one, Expr::Spread(_))) {
            items.iter().try_for_each(|one| self.expr(one, true))?;
            self.add(Op::List(items.len() as u32));
            return Ok(());
        }
        self.add(Op::List(0));
        for item in items {
            match item {
                Expr::Spread(of) => {
                    self.expr(of, true)?;
                    self.add(Op::Spill);
                }
                item => {
                    self.expr(item, true)?;
                    self.add(Op::Push);
                }
            }
        }
        Ok(())
    }

    fn assign(&mut self, two: Option<Two>, target: &Expr, value: &Expr, wanted: bool) -> Made<()> {
        match target {
            Expr::Name(name) => {
                if two.is_some() {
                    self.load(name)?;
                }
                self.expr(value, true)?;
                two.map(|two| self.add(Op::Two(two)));
                if wanted {
                    self.add(Op::Twice);
                }
                return self.store(name);
            }
            Expr::Member(of, name) => {
                self.expr(of, true)?;
                let name = self.name(name);
                if two.is_some() {
                    self.add(Op::Twice);
                    self.add(Op::Member(name));
                }
                self.expr(value, true)?;
                two.map(|two| self.add(Op::Two(two)));
                self.add(Op::SetMember(name));
            }
            Expr::Index(of, at) => {
                self.expr(of, true)?;
                self.expr(at, true)?;
                if two.is_some() {
                    self.add(Op::Both);
                    self.add(Op::Index);
                }
                self.expr(value, true)?;
                two.map(|two| self.add(Op::Two(two)));
                self.add(Op::SetIndex);
            }
            _ => return self.odd("this cannot be set"),
        }
        if !wanted {
            self.add(Op::Drop);
        }
        Ok(())
    }

    fn step(&mut self, target: &Expr, by: i8, before: bool, wanted: bool) -> Made<()> {
        match target {
            Expr::Name(name) => {
                let op = match self.find(name) {
                    Some(At::Local(var)) if var.cell => Op::StepCell(var.slot, by, before),
                    Some(At::Local(var)) if !wanted => {
                        self.add(Op::Raise(var.slot, by));
                        return Ok(());
                    }
                    Some(At::Local(var)) => Op::StepLocal(var.slot, by, before),
                    Some(At::Up(at)) => Op::StepUp(at, by, before),
                    None => return self.odd(&format!("{name} is not known")),
                };
                self.add(op);
            }
            Expr::Member(of, name) => {
                self.expr(of, true)?;
                let name = self.name(name);
                self.add(Op::StepMember(name, by, before));
            }
            Expr::Index(of, at) => {
                self.expr(of, true)?;
                self.expr(at, true)?;
                self.add(Op::StepIndex(by, before));
            }
            _ => return self.odd("this cannot be set"),
        }
        if !wanted {
            self.add(Op::Drop);
        }
        Ok(())
    }

    fn expr(&mut self, expr: &Expr, wanted: bool) -> Made<()> {
        match expr {
            Expr::Assign(two, target, value) => return self.assign(*two, target, value, wanted),
            Expr::Step { target, by, before } => return self.step(target, *by as i8, *before, wanted),
            Expr::Number(value) => {
                let op = self.number(*value);
                self.add(op);
            }
            Expr::Text(text) => {
                let op = self.text(text);
                self.add(op);
            }
            Expr::Bool(value) => drop(self.add(Op::Bool(*value))),
            Expr::Null => drop(self.add(Op::Null)),
            Expr::Undefined => drop(self.add(Op::Undefined)),
            Expr::Name(name) => self.load(name)?,
            Expr::List(items) => self.list(items)?,
            Expr::Spread(_) => return self.odd("... stands in a wrong place"),
            Expr::Object(fields) => {
                self.add(Op::Dict);
                for (name, value) in fields {
                    self.expr(value, true)?;
                    let name = self.name(name);
                    self.add(Op::Field(name));
                }
            }
            Expr::Function(function) => self.function(function)?,
            Expr::One(one, of) => {
                self.expr(of, true)?;
                self.add(Op::One(*one));
            }
            Expr::Two(two, left, right) => {
                self.expr(left, true)?;
                self.expr(right, true)?;
                self.add(Op::Two(*two));
            }
            Expr::Join(join, left, right) => {
                self.expr(left, true)?;
                let past = self.add(match join {
                    Join::And => Op::NotKeep(0),
                    Join::Or => Op::IfKeep(0),
                    Join::Else => Op::SomeKeep(0),
                });
                self.expr(right, true)?;
                self.land(past);
            }
            Expr::Choice(test, yes, no) => {
                self.expr(test, true)?;
                let other = self.add(Op::Not(0));
                self.expr(yes, true)?;
                let past = self.add(Op::Go(0));
                self.land(other);
                self.expr(no, true)?;
                self.land(past);
            }
            Expr::Member(of, name) => {
                self.expr(of, true)?;
                let name = self.name(name);
                self.add(Op::Member(name));
            }
            Expr::Index(of, at) => {
                self.expr(of, true)?;
                self.expr(at, true)?;
                self.add(Op::Index);
            }
            Expr::Call(of, given) => {
                if let Expr::Member(of, name) = &**of {
                    self.expr(of, true)?;
                    let name = self.name(name);
                    match self.given(given)? {
                        Some(count) => self.add(Op::Method(name, count)),
                        None => self.add(Op::MethodAll(name)),
                    };
                } else {
                    self.expr(of, true)?;
                    match self.given(given)? {
                        Some(count) => self.add(Op::Call(count)),
                        None => self.add(Op::CallAll),
                    };
                }
            }
            Expr::New(name, given) => {
                let Some(known) = KNOWN.iter().find(|known| known.0 == name) else { return self.odd(&format!("new {name} is not known")) };
                match self.given(given)? {
                    Some(count) => self.add(Op::New(known.1, count)),
                    None => return self.odd("... stands in a wrong place"),
                };
            }
        }
        if !wanted {
            self.add(Op::Drop);
        }
        Ok(())
    }
}

pub fn compile(text: &str) -> Result<Program, String> {
    let statements = parse::parse(text)?;
    let [Statement { what: What::Function(_, function), line }] = statements.as_slice() else {
        return Err("a statement is one function and nothing beside it".to_string());
    };
    let mut maker = Maker::default();
    FIXED.iter().for_each(|name| {
        maker.name(name);
    });
    maker.open.push(Making { line: *line, ..Making::default() });
    maker.enter();
    maker.function(function)?;
    if maker.open[0].body.ops.len() != 1 {
        return Err("the statement leans on something outside of itself".to_string());
    }
    maker.program.print = text.bytes().fold(0xCBF2_9CE4_8422_2325, |print, byte| (print ^ byte as u64).wrapping_mul(0x100_0000_01B3));
    Ok(maker.program)
}

impl Program {
    pub fn print(&self) -> u64 {
        self.print
    }

    pub fn main(&self) -> u32 {
        self.bodies.len() as u32 - 1
    }
}
