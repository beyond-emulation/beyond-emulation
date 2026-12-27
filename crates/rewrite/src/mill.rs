use crate::cpu::{add, logic, pop, push, put_flag, sub, Field};
use crate::tree::*;
use session::{Put, Register, Regs, Take, FLAGS};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Number(i64),
    Local(u32),
    SetLocal(u32),
    Register(Register),
    SetRegister(Register),
    Flag(u32),
    SetFlag(u32),
    Load(u8, bool),
    Store(u8),
    Two(Op),
    Not,
    Minus,
    Flip,
    Truth,
    Again,
    Drop,
    Jump(u32),
    Unless(u32),
    Call { at: u32, takes: u32, slots: u32 },
    Return,
    Service(u32),
    Leave(u32),
    Own(Own),
    Push,
    Pop,
}

#[derive(Clone)]
pub struct Program {
    pub routine: Routine,
    pub steps: Vec<Step>,
    pub lines: Vec<u32>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Need {
    Service(usize),
    Leave(usize),
    Return,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Act {
    pub spent: u64,
    at: usize,
    base: usize,
    values: Vec<i64>,
    calls: Vec<(usize, usize)>,
}

struct Maker {
    steps: Vec<Step>,
    lines: Vec<u32>,
    line: u32,
    calls: Vec<(usize, usize)>,
    slots: Vec<(usize, usize)>,
    loops: Vec<(Vec<usize>, Vec<usize>)>,
}

impl Maker {
    fn put(&mut self, step: Step) -> usize {
        self.steps.push(step);
        self.lines.push(self.line);
        self.steps.len() - 1
    }

    fn land(&mut self, from: usize) {
        self.aim(from, self.steps.len());
    }

    fn aim(&mut self, from: usize, to: usize) {
        self.steps[from] = match self.steps[from] {
            Step::Unless(_) => Step::Unless(to as u32),
            _ => Step::Jump(to as u32),
        };
    }

    fn address(&mut self, memory: &Memory) {
        self.expr(&memory.segment);
        self.expr(&memory.offset);
    }

    fn expr(&mut self, it: &Expr) {
        match it {
            Expr::Number(value) => self.put(Step::Number(*value)),
            Expr::Local(slot) => self.put(Step::Local(*slot as u32)),
            Expr::Register(register) => self.put(Step::Register(*register)),
            Expr::Flag(flag) => self.put(Step::Flag(*flag)),
            Expr::Memory(memory) => {
                self.address(memory);
                self.put(Step::Load(memory.bytes, memory.signed))
            }
            Expr::Not(a) => {
                self.expr(a);
                self.put(Step::Not)
            }
            Expr::Minus(a) => {
                self.expr(a);
                self.put(Step::Minus)
            }
            Expr::Flip(a) => {
                self.expr(a);
                self.put(Step::Flip)
            }
            Expr::Two(op, a, b) => {
                self.expr(a);
                self.expr(b);
                self.put(Step::Two(*op))
            }
            Expr::Both(a, b) => {
                self.expr(a);
                let short = self.put(Step::Unless(0));
                self.expr(b);
                self.put(Step::Truth);
                let end = self.put(Step::Jump(0));
                self.land(short);
                let last = self.put(Step::Number(0));
                self.land(end);
                last
            }
            Expr::Either(a, b) => {
                self.expr(a);
                let other = self.put(Step::Unless(0));
                self.put(Step::Number(1));
                let end = self.put(Step::Jump(0));
                self.land(other);
                self.expr(b);
                let last = self.put(Step::Truth);
                self.land(end);
                last
            }
            Expr::Call(which, all) => {
                all.iter().for_each(|one| self.expr(one));
                let at = self.put(Step::Call { at: 0, takes: 0, slots: 0 });
                self.calls.push((at, *which));
                at
            }
            Expr::Own(own, all) => {
                all.iter().for_each(|one| self.expr(one));
                self.put(Step::Own(*own))
            }
            Expr::Pop => self.put(Step::Pop),
        };
    }

    fn set(&mut self, to: &Target, value: &mut dyn FnMut(&mut Maker)) {
        if let Target::Memory(memory) = to {
            self.address(memory);
        }
        value(self);
        match to {
            Target::Local(slot) => self.put(Step::SetLocal(*slot as u32)),
            Target::Register(register) => self.put(Step::SetRegister(*register)),
            Target::Flag(flag) => self.put(Step::SetFlag(*flag)),
            Target::Memory(memory) => self.put(Step::Store(memory.bytes)),
        };
    }

    fn body(&mut self, all: &[Stmt]) {
        all.iter().for_each(|one| self.stmt(one));
    }

    fn around(&mut self, head: usize, step: impl FnOnce(&mut Maker), all: &[Stmt], leaves: Option<usize>) {
        self.loops.push((Vec::new(), Vec::new()));
        self.body(all);
        let (breaks, continues) = self.loops.pop().unwrap_or_default();
        continues.into_iter().for_each(|from| self.land(from));
        step(self);
        self.put(Step::Jump(head as u32));
        breaks.into_iter().chain(leaves).for_each(|from| self.land(from));
    }

    fn stmt(&mut self, it: &Stmt) {
        self.line = it.line as u32;
        match &it.what {
            What::Set(to, value) => self.set(to, &mut |on| on.expr(value)),
            What::Update(to, op, value) => self.set(to, &mut |on| {
                match to {
                    Target::Local(slot) => on.put(Step::Local(*slot as u32)),
                    Target::Register(register) => on.put(Step::Register(*register)),
                    Target::Flag(flag) => on.put(Step::Flag(*flag)),
                    Target::Memory(memory) => {
                        on.put(Step::Again);
                        on.put(Step::Load(memory.bytes, memory.signed))
                    }
                };
                on.expr(value);
                on.put(Step::Two(*op));
            }),
            What::If(on, yes, no) => {
                self.expr(on);
                let other = self.put(Step::Unless(0));
                self.body(yes);
                if no.is_empty() {
                    self.land(other);
                } else {
                    let end = self.put(Step::Jump(0));
                    self.land(other);
                    self.body(no);
                    self.land(end);
                }
            }
            What::While(on, inside) => {
                let head = self.steps.len();
                self.expr(on);
                let out = self.put(Step::Unless(0));
                self.around(head, |_| {}, inside, Some(out));
            }
            What::Loop(inside) => self.around(self.steps.len(), |_| {}, inside, None),
            What::For { slot, from, to, last, body } => {
                let (slot, end) = (*slot as u32, *slot as u32 + 1);
                self.expr(from);
                self.put(Step::SetLocal(slot));
                self.expr(to);
                self.put(Step::SetLocal(end));
                let head = self.put(Step::Local(slot));
                self.put(Step::Local(end));
                self.put(Step::Two(if *last { Op::AtMost } else { Op::Less }));
                let out = self.put(Step::Unless(0));
                let up = |on: &mut Maker| {
                    [Step::Local(slot), Step::Number(1), Step::Two(Op::Add), Step::SetLocal(slot)].into_iter().for_each(|step| {
                        on.put(step);
                    });
                };
                self.around(head, up, body, Some(out));
            }
            What::Match { slot, on, arms } => {
                let slot = *slot as u32;
                self.expr(on);
                self.put(Step::SetLocal(slot));
                let mut ends = Vec::new();
                for arm in arms {
                    let mut into = Vec::new();
                    for &(from, to) in &arm.values {
                        self.put(Step::Local(slot));
                        self.put(Step::Number(from));
                        self.put(Step::Two(Op::Less));
                        let low = self.put(Step::Unless(0));
                        let next = self.put(Step::Jump(0));
                        self.land(low);
                        self.put(Step::Local(slot));
                        self.put(Step::Number(to));
                        self.put(Step::Two(Op::More));
                        into.push(self.put(Step::Unless(0)));
                        self.land(next);
                    }
                    let skip = (!arm.values.is_empty()).then(|| self.put(Step::Jump(0)));
                    into.into_iter().for_each(|from| self.land(from));
                    self.body(&arm.body);
                    ends.push(self.put(Step::Jump(0)));
                    skip.into_iter().for_each(|from| self.land(from));
                }
                ends.into_iter().for_each(|from| self.land(from));
            }
            What::Break | What::Continue => {
                let from = self.put(Step::Jump(u32::MAX));
                if let Some((breaks, continues)) = self.loops.last_mut() {
                    if it.what == What::Break { breaks } else { continues }.push(from);
                }
            }
            What::Return(value) => {
                match value {
                    Some(value) => self.expr(value),
                    None => {
                        self.put(Step::Number(0));
                    }
                }
                self.put(Step::Return);
            }
            What::Leave(which) => {
                self.put(Step::Leave(*which as u32));
            }
            What::Service(which) => {
                self.put(Step::Service(*which as u32));
            }
            What::Push(value) => {
                self.expr(value);
                self.put(Step::Push);
            }
            What::Do(value) => {
                self.expr(value);
                self.put(Step::Drop);
            }
        }
    }
}

impl Program {
    pub fn new(routine: Routine) -> Program {
        let mut maker = Maker { steps: Vec::new(), lines: Vec::new(), line: 0, calls: Vec::new(), slots: Vec::new(), loops: Vec::new() };
        for function in &routine.functions {
            maker.slots.push((maker.steps.len(), function.slots));
            maker.body(&function.body);
            maker.put(Step::Number(0));
            maker.put(Step::Return);
        }
        for (from, which) in std::mem::take(&mut maker.calls) {
            let (at, slots) = maker.slots[which];
            maker.steps[from] = Step::Call { at: at as u32, takes: routine.functions[which].takes as u32, slots: slots as u32 };
        }
        Program { routine, steps: maker.steps, lines: maker.lines }
    }

    pub fn begin(&self) -> Act {
        Act { spent: 0, at: 0, base: 0, values: vec![0; self.routine.functions[0].slots], calls: Vec::new() }
    }
}

pub fn two(op: Op, a: i64, b: i64) -> Result<i64, String> {
    Ok(match op {
        Op::Add => a.wrapping_add(b),
        Op::Sub => a.wrapping_sub(b),
        Op::Mul => a.wrapping_mul(b),
        Op::Div | Op::Rem if b == 0 => return Err("divides by zero".to_string()),
        Op::Div => a.wrapping_div(b),
        Op::Rem => a.wrapping_rem(b),
        Op::And => a & b,
        Op::Or => a | b,
        Op::Xor => a ^ b,
        Op::Shl => u32::try_from(b).ok().and_then(|by| a.checked_shl(by)).unwrap_or(0),
        Op::Shr => a >> b.clamp(0, 63),
        Op::Same => (a == b) as i64,
        Op::Other => (a != b) as i64,
        Op::Less => (a < b) as i64,
        Op::AtMost => (a <= b) as i64,
        Op::More => (a > b) as i64,
        Op::AtLeast => (a >= b) as i64,
    })
}

fn place(segment: i64, offset: i64) -> usize {
    (segment as usize & 0xFFFF) * 16 + (offset as usize & 0xFFFF)
}

impl Act {
    fn top(&mut self) -> i64 {
        self.values.pop().unwrap_or(0)
    }

    pub fn line(&self, program: &Program) -> u32 {
        program.lines.get(self.at.saturating_sub(1)).copied().unwrap_or(0)
    }

    fn own(&mut self, own: Own, regs: &mut Regs, field: &mut Field) -> i64 {
        let flags = &mut regs[FLAGS];
        let b = self.top();
        match own {
            Own::Signed => return b as i16 as i64,
            Own::Signed8 => return b as i8 as i64,
            Own::Low | Own::Byte => return b & 0xFF,
            Own::High => return b >> 8 & 0xFF,
            Own::Word => return b & 0xFFFF,
            Own::Abs => return b.abs(),
            Own::Tested => logic(flags, b as u32 & 0xFFFF, 16),
            Own::Tested8 => logic(flags, b as u32 & 0xFF, 8),
            Own::Min | Own::Max | Own::Compare | Own::Compare8 | Own::Added | Own::Added8 => {
                let a = self.top();
                let (wide, narrow) = ((a as u32 & 0xFFFF, b as u32 & 0xFFFF), (a as u32 & 0xFF, b as u32 & 0xFF));
                match own {
                    Own::Min => return a.min(b),
                    Own::Max => return a.max(b),
                    Own::Compare => sub(flags, wide.0, wide.1, 0, 16),
                    Own::Compare8 => sub(flags, narrow.0, narrow.1, 0, 8),
                    Own::Added => add(flags, wide.0, wide.1, 0, 16),
                    _ => add(flags, narrow.0, narrow.1, 0, 8),
                }
            }
            Own::Copy => {
                let (offset, segment, from, source) = (self.top(), self.top(), self.top(), self.top());
                for one in 0..b.clamp(0, 0x1_0000) {
                    let value = field.get(place(source, from + one), 1);
                    field.put(place(segment, offset + one), 1, value);
                }
                0
            }
            Own::Fill | Own::FillWords => {
                let (value, offset, segment) = (self.top(), self.top(), self.top());
                let bytes = if own == Own::Fill { 1 } else { 2 };
                (0..b.clamp(0, 0x1_0000)).for_each(|one| field.put(place(segment, offset + one * bytes), bytes as u32, value as u32));
                0
            }
        };
        0
    }

    pub fn go(&mut self, program: &Program, regs: &mut Regs, field: &mut Field, limit: u64, mut seen: Option<&mut Vec<bool>>) -> Result<Need, String> {
        let mut left = limit;
        loop {
            let step = program.steps[self.at];
            if let Some(seen) = &mut seen {
                seen[self.at] = true;
            }
            self.at += 1;
            self.spent += 1;
            left -= 1;
            if left == 0 {
                return Err("our routine does not come back".to_string());
            }
            match step {
                Step::Number(value) => self.values.push(value),
                Step::Local(slot) => self.values.push(self.values[self.base + slot as usize]),
                Step::SetLocal(slot) => {
                    let value = self.top();
                    self.values[self.base + slot as usize] = value;
                }
                Step::Register(register) => self.values.push(register.get(regs) as i64),
                Step::SetRegister(register) => register.set(regs, self.top() as u32),
                Step::Flag(flag) => self.values.push((regs[FLAGS] & flag != 0) as i64),
                Step::SetFlag(flag) => put_flag(&mut regs[FLAGS], flag, self.top() != 0),
                Step::Load(bytes, signed) => {
                    let (offset, segment) = (self.top(), self.top());
                    let value = field.get(place(segment, offset), bytes as u32);
                    self.values.push(match (bytes, signed) {
                        (1, true) => value as i8 as i64,
                        (2, true) => value as i16 as i64,
                        _ => value as i64,
                    });
                }
                Step::Store(bytes) => {
                    let (value, offset, segment) = (self.top(), self.top(), self.top());
                    field.put(place(segment, offset), bytes as u32, value as u32);
                }
                Step::Two(op) => {
                    let (b, a) = (self.top(), self.top());
                    self.values.push(two(op, a, b)?);
                }
                Step::Not => {
                    let value = self.top();
                    self.values.push((value == 0) as i64);
                }
                Step::Minus => {
                    let value = self.top();
                    self.values.push(value.wrapping_neg());
                }
                Step::Flip => {
                    let value = self.top();
                    self.values.push(!value);
                }
                Step::Truth => {
                    let value = self.top();
                    self.values.push((value != 0) as i64);
                }
                Step::Again => {
                    let from = self.values.len() - 2;
                    self.values.extend_from_within(from..);
                }
                Step::Drop => {
                    self.top();
                }
                Step::Jump(to) => self.at = to as usize,
                Step::Unless(to) => {
                    if self.top() == 0 {
                        self.at = to as usize;
                    }
                }
                Step::Call { at, takes, slots } => {
                    if self.calls.len() > 1000 {
                        return Err("our routine calls itself without end".to_string());
                    }
                    self.calls.push((self.at, self.base));
                    self.base = self.values.len() - takes as usize;
                    self.values.resize(self.base + slots as usize, 0);
                    self.at = at as usize;
                }
                Step::Return => {
                    let value = self.top();
                    let Some((at, base)) = self.calls.pop() else { return Ok(Need::Return) };
                    self.values.truncate(self.base);
                    (self.at, self.base) = (at, base);
                    self.values.push(value);
                }
                Step::Service(which) => return Ok(Need::Service(which as usize)),
                Step::Leave(which) => return Ok(Need::Leave(which as usize)),
                Step::Own(own) => {
                    let value = self.own(own, regs, field);
                    self.values.push(value);
                }
                Step::Push => {
                    let value = self.top() as u32;
                    push(regs, field, 2, value);
                }
                Step::Pop => {
                    let value = pop(regs, field, 2) as i64;
                    self.values.push(value);
                }
            }
        }
    }

    pub fn keep(&self, to: &mut Put) {
        to.list([self.at as u64, self.base as u64]);
        to.list(self.values.iter().map(|&value| value as u64));
        to.list(self.calls.iter().flat_map(|&(at, base)| [at as u64, base as u64]));
    }

    pub fn restore(program: &Program, from: &mut Take) -> Result<Act, String> {
        let odd = "the state of a rewritten routine does not fit";
        let [at, base] = from.list()?.try_into().map_err(|_| odd)?;
        let values: Vec<i64> = from.list()?.into_iter().map(|value| value as i64).collect();
        let calls: Vec<(usize, usize)> = from.list()?.chunks_exact(2).map(|call| (call[0] as usize, call[1] as usize)).collect();
        let fits = at as usize <= program.steps.len() && base as usize <= values.len() && calls.iter().all(|call| call.0 <= program.steps.len() && call.1 <= base as usize);
        if !fits {
            return Err(odd.to_string());
        }
        Ok(Act { spent: 0, at: at as usize, base: base as usize, values, calls })
    }
}
