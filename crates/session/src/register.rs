use machine::{Regs, EIP, ES, REG_NAMES};
use std::str::FromStr;

const ALL: u32 = u32::MAX;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Register {
    which: usize,
    shift: u32,
    mask: u32,
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum Term {
    Register(Register),
    Number(u32),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pointer {
    segment: Term,
    offset: Vec<(bool, Term)>,
}

impl Register {
    pub fn get(self, regs: &Regs) -> u32 {
        regs[self.which] >> self.shift & self.mask
    }

    pub fn set(self, regs: &mut Regs, value: u32) {
        regs[self.which] = regs[self.which] & !(self.mask << self.shift) | (value & self.mask) << self.shift;
    }

    pub fn largest(self) -> u32 {
        self.mask
    }
}

impl FromStr for Register {
    type Err = String;

    fn from_str(text: &str) -> Result<Register, String> {
        let name = text.trim().to_ascii_lowercase();
        let find = |name: &str, shift, mask| REG_NAMES.iter().position(|known| *known == name).map(|which| Register { which, shift, mask });
        let short = || match name.as_bytes() {
            [_, b'l'] => find(&format!("e{}x", &name[..1]), 0, 0xFF),
            [_, b'h'] => find(&format!("e{}x", &name[..1]), 8, 0xFF),
            [_, _] => find(&format!("e{name}"), 0, 0xFFFF),
            _ => None,
        };
        find(&name, 0, ALL).or_else(short).ok_or(format!("{text} is no register"))
    }
}

impl Term {
    fn get(&self, regs: &Regs) -> u32 {
        match self {
            Term::Register(register) => register.get(regs),
            Term::Number(number) => *number,
        }
    }
}

impl FromStr for Term {
    type Err = String;

    fn from_str(text: &str) -> Result<Term, String> {
        let text = text.trim();
        let number = || u32::from_str_radix(text, 16).map(Term::Number).map_err(|_| format!("{text} is no register and no hex number"));
        text.parse().map(Term::Register).or_else(|_| number())
    }
}

impl Pointer {
    pub fn segment(&self) -> Option<Register> {
        match self.segment {
            Term::Register(register) => Some(register),
            Term::Number(_) => None,
        }
    }

    pub fn register(&self) -> Option<Register> {
        self.offset.iter().find_map(|term| match term {
            (false, Term::Register(register)) => Some(*register),
            _ => None,
        })
    }

    pub fn start(&self, regs: &Regs) -> usize {
        (self.segment.get(regs) & 0xFFFF) as usize * 16
    }

    pub(crate) fn plain(&self) -> Option<(u32, u32, u32)> {
        let segment = self.segment()?.which.checked_sub(ES)?;
        let mut registers = self.offset.iter().filter_map(|(less, term)| match term {
            Term::Register(register) => Some((*less, *register)),
            Term::Number(_) => None,
        });
        let (less, register) = registers.next()?;
        let more = self.offset.iter().fold(0u32, |sum, (less, term)| match (less, term) {
            (true, Term::Number(number)) => sum.wrapping_sub(*number),
            (false, Term::Number(number)) => sum.wrapping_add(*number),
            _ => sum,
        });
        (!less && registers.next().is_none() && register.which < EIP && register.shift == 0 && register.mask >= 0xFFFF).then_some((segment as u32, register.which as u32, more))
    }

    pub fn linear(&self, regs: &Regs) -> usize {
        let offset = self.offset.iter().fold(0u32, |sum, (less, term)| match less {
            true => sum.wrapping_sub(term.get(regs)),
            false => sum.wrapping_add(term.get(regs)),
        });
        self.start(regs) + (offset & 0xFFFF) as usize
    }
}

impl FromStr for Pointer {
    type Err = String;

    fn from_str(text: &str) -> Result<Pointer, String> {
        let (segment, rest) = text.split_once(':').ok_or(format!("{text} is no SEGMENT:OFFSET"))?;
        let mut offset = Vec::new();
        let mut rest = rest;
        let mut less = false;
        loop {
            let end = rest.find(['+', '-']);
            offset.push((less, rest[..end.unwrap_or(rest.len())].parse()?));
            let Some(end) = end else { break };
            less = rest.as_bytes()[end] == b'-';
            rest = &rest[end + 1..];
        }
        Ok(Pointer { segment: segment.parse()?, offset })
    }
}
