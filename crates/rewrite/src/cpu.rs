use iced_x86::{Code as Shape, ConditionCode, Decoder, DecoderOptions, FlowControl, Instruction, Mnemonic, OpKind, Register, RflagsBits};
use session::{Regs, CS, EAX, EBP, EBX, ECX, EDI, EDX, EIP, ES, ESI, ESP, FLAGS, SS};
use std::collections::HashSet;
use std::ops::Range;

pub const CARRY: u32 = 0x001;
pub const PARITY: u32 = 0x004;
pub const ADJUST: u32 = 0x010;
pub const ZERO: u32 = 0x040;
pub const SIGN: u32 = 0x080;
pub const INTERRUPTS: u32 = 0x200;
pub const DIRECTION: u32 = 0x400;
pub const OVERFLOW: u32 = 0x800;
pub const ARITHMETIC: u32 = CARRY | PARITY | ADJUST | ZERO | SIGN | OVERFLOW;
pub const WORLD: usize = 0x11_0000;
pub const VIDEO: Range<usize> = 0xA_0000..0xC_0000;
const LONGEST: usize = 15;
const MOST_PAIRS: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Border {
    Call,
    Interrupt,
    Return,
    Device,
    Away,
    Lent,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Read {
    pub at: u32,
    pub bytes: u8,
    pub value: u32,
    pub leg: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Pair {
    pub from: u32,
    pub a: u32,
    pub b: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Walk {
    pub way: u32,
    pub order: u32,
    pub at: u32,
    pub bytes: u8,
}

pub struct Ears {
    known: Vec<u64>,
    touched: Vec<u64>,
    now: u32,
    pub walks: Vec<Walk>,
    pub leg: u16,
    pub reads: Vec<Read>,
    pub written: Vec<(u32, u16)>,
    pub pairs: Vec<Pair>,
    met: HashSet<Pair>,
    ways: Vec<u8>,
    pub branches: Vec<(u32, u8)>,
    pub passed: Vec<u32>,
    pub jumps: Vec<Jump>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Jump {
    pub from: u32,
    pub word: Option<u32>,
    pub to: u32,
}

impl Default for Ears {
    fn default() -> Ears {
        let none = vec![0; WORLD / 64 + 1];
        Ears {
            known: none.clone(),
            touched: none,
            now: 0,
            walks: Vec::new(),
            leg: 0,
            reads: Vec::new(),
            written: Vec::new(),
            pairs: Vec::new(),
            met: HashSet::new(),
            ways: vec![0; 0x1_0000],
            branches: Vec::new(),
            passed: Vec::new(),
            jumps: Vec::new(),
        }
    }
}

impl Ears {
    pub fn clear(&mut self) {
        self.known.fill(0);
        self.touched.fill(0);
        self.leg = 0;
        self.walks.clear();
        self.reads.clear();
        self.written.clear();
        self.pairs.clear();
        self.met.clear();
        self.jumps.clear();
        self.branches.drain(..).for_each(|(at, _)| self.ways[at as usize] = 0);
        self.passed.drain(..).for_each(|at| self.ways[at as usize] = 0);
    }

    fn fresh(&mut self, at: usize) -> bool {
        let Some(row) = self.known.get_mut(at / 64) else { return false };
        let bit = 1 << (at % 64);
        let fresh = *row & bit == 0;
        *row |= bit;
        self.touched[at / 64] |= bit;
        fresh
    }

    fn walked(&mut self, at: usize, bytes: u32, writes: bool) {
        self.walks.push(Walk { way: self.now << 1 | writes as u32, order: self.walks.len() as u32, at: at as u32, bytes: bytes as u8 });
    }

    pub fn is_touched(&self, at: u32) -> bool {
        self.touched.get(at as usize / 64).is_some_and(|row| row >> (at % 64) & 1 == 1)
    }

    pub fn forget(&mut self, at: u32) {
        if let Some(row) = self.known.get_mut(at as usize / 64) {
            *row &= !(1 << (at % 64));
        }
    }

    pub fn beside(&self) -> Vec<u32> {
        let row = |which: usize| self.touched.get(which).copied().unwrap_or(0);
        let mut all = Vec::new();
        for which in 0..self.touched.len() {
            let (before, here, after) = (if which == 0 { 0 } else { row(which - 1) }, row(which), row(which + 1));
            if before | here | after == 0 {
                continue;
            }
            let near = here << 1 | here << 2 | here >> 1 | here >> 2 | before >> 63 | before >> 62 | after << 63 | after << 62;
            let mut left = near & !here;
            while left != 0 {
                all.push(which as u32 * 64 + left.trailing_zeros());
                left &= left - 1;
            }
        }
        all
    }

    fn compared(&mut self, from: u32, a: u32, b: u32) {
        let pair = Pair { from, a, b };
        if self.pairs.len() < MOST_PAIRS && a != b && self.met.insert(pair) {
            self.pairs.push(pair);
        }
    }

    fn pass(&mut self, at: u32) {
        self.now = at & 0xFFFF;
        let row = &mut self.ways[at as usize & 0xFFFF];
        if *row & 0x80 == 0 {
            *row |= 0x80;
            self.passed.push(at & 0xFFFF);
        }
    }

    fn went(&mut self, from: u32, way: u8) {
        let row = &mut self.ways[from as usize & 0xFFFF];
        if *row & 1 << way == 0 {
            *row |= 1 << way;
            self.branches.push((from, way));
        }
    }
}

pub struct Field<'a> {
    pub ram: &'a mut [u8],
    pub log: Vec<(u32, u8)>,
    pub ears: Option<Ears>,
    pub saw_video: bool,
    pub drawn: Vec<(u32, u8)>,
}

impl<'a> Field<'a> {
    pub fn new(ram: &'a mut [u8]) -> Field<'a> {
        Field { ram, log: Vec::new(), ears: None, saw_video: false, drawn: Vec::new() }
    }

    pub fn get(&mut self, at: usize, bytes: u32) -> u32 {
        let value = (0..bytes as usize).rev().fold(0, |sum, one| sum << 8 | self.ram.get(at + one).map_or(0xFF, |&byte| byte as u32));
        if let Some(ears) = &mut self.ears {
            let fresh = (at..at + bytes as usize).filter(|&one| ears.fresh(one)).count();
            if fresh > 0 {
                ears.reads.push(Read { at: at as u32, bytes: bytes as u8, value, leg: ears.leg });
                ears.walked(at, bytes, false);
            }
        }
        self.saw_video |= VIDEO.contains(&at);
        value
    }

    pub fn put(&mut self, at: usize, bytes: u32, value: u32) {
        let mut heard = 0;
        if VIDEO.contains(&at) {
            self.drawn.push((at as u32, bytes as u8));
        }
        for one in 0..bytes as usize {
            if let Some(byte) = self.ram.get_mut(at + one) {
                self.log.push(((at + one) as u32, *byte));
                *byte = (value >> (one * 8)) as u8;
            }
            if let Some(ears) = &mut self.ears {
                if ears.fresh(at + one) {
                    ears.written.push(((at + one) as u32, ears.leg));
                    heard += 1;
                }
            }
        }
        if let Some(ears) = self.ears.as_mut().filter(|_| heard > 0) {
            ears.walked(at, bytes, true);
        }
    }

    pub fn undo(&mut self, to: usize) {
        while self.log.len() > to {
            let (at, old) = self.log.pop().unwrap_or_default();
            self.ram[at as usize] = old;
        }
    }

    pub fn changes(&self, from: usize) -> Vec<(u32, u8)> {
        let mut first: Vec<(u32, u32, u8)> = self.log[from..].iter().enumerate().map(|(order, &(at, old))| (at, order as u32, old)).collect();
        first.sort_unstable();
        first.dedup_by_key(|one| one.0);
        let now = |at: u32| self.ram[at as usize];
        first.into_iter().filter(|&(at, _, old)| VIDEO.contains(&(at as usize)) || now(at) != old).map(|(at, _, _)| (at, now(at))).collect()
    }
}

fn mask(bits: u32) -> u32 {
    u32::MAX >> (32 - bits)
}

fn top(value: u32, bits: u32) -> bool {
    value >> (bits - 1) & 1 == 1
}

pub fn put_flag(flags: &mut u32, which: u32, on: bool) {
    *flags = if on { *flags | which } else { *flags & !which };
}

fn result(flags: &mut u32, value: u32, bits: u32) {
    put_flag(flags, ZERO, value & mask(bits) == 0);
    put_flag(flags, SIGN, top(value, bits));
    put_flag(flags, PARITY, (value as u8).count_ones() % 2 == 0);
}

pub fn add(flags: &mut u32, a: u32, b: u32, carry: u32, bits: u32) -> u32 {
    let whole = a as u64 + b as u64 + carry as u64;
    let value = whole as u32 & mask(bits);
    result(flags, value, bits);
    put_flag(flags, CARRY, whole > mask(bits) as u64);
    put_flag(flags, ADJUST, (a ^ b ^ value) & 0x10 != 0);
    put_flag(flags, OVERFLOW, top((a ^ value) & (b ^ value), bits));
    value
}

pub fn sub(flags: &mut u32, a: u32, b: u32, carry: u32, bits: u32) -> u32 {
    let value = a.wrapping_sub(b).wrapping_sub(carry) & mask(bits);
    result(flags, value, bits);
    put_flag(flags, CARRY, (a as u64) < b as u64 + carry as u64);
    put_flag(flags, ADJUST, (a ^ b ^ value) & 0x10 != 0);
    put_flag(flags, OVERFLOW, top((a ^ b) & (a ^ value), bits));
    value
}

pub fn logic(flags: &mut u32, value: u32, bits: u32) -> u32 {
    result(flags, value, bits);
    *flags &= !(CARRY | ADJUST | OVERFLOW);
    value & mask(bits)
}

fn shift(flags: &mut u32, how: Mnemonic, value: u32, count: u32, bits: u32) -> u32 {
    if count == 0 {
        return value;
    }
    let mut now = value;
    let mut carry = *flags & CARRY != 0;
    let turns = match how {
        Mnemonic::Rcl | Mnemonic::Rcr => count % (bits + 1),
        Mnemonic::Rol | Mnemonic::Ror => count % bits + if count % bits == 0 { bits } else { 0 },
        _ => count,
    };
    for _ in 0..turns {
        let (high, low) = (top(now, bits), now & 1 == 1);
        let into = |bit: bool, at: u32| (bit as u32) << at;
        (now, carry) = match how {
            Mnemonic::Rol => (now << 1 | into(high, 0), high),
            Mnemonic::Ror => (now >> 1 | into(low, bits - 1), low),
            Mnemonic::Rcl => (now << 1 | into(carry, 0), high),
            Mnemonic::Rcr => (now >> 1 | into(carry, bits - 1), low),
            Mnemonic::Shr => (now >> 1, low),
            Mnemonic::Sar => (now >> 1 | into(high, bits - 1), low),
            _ => (now << 1, high),
        };
        now &= mask(bits);
    }
    if !matches!(how, Mnemonic::Rol | Mnemonic::Ror | Mnemonic::Rcl | Mnemonic::Rcr) {
        result(flags, now, bits);
    }
    let over = match how {
        Mnemonic::Shl | Mnemonic::Sal | Mnemonic::Rol | Mnemonic::Rcl => top(now, bits) != carry,
        Mnemonic::Shr => top(value, bits),
        Mnemonic::Sar => false,
        _ => top(now ^ now << 1, bits),
    };
    put_flag(flags, OVERFLOW, over);
    put_flag(flags, CARRY, carry);
    now
}

fn holds(flags: u32, condition: ConditionCode) -> bool {
    let on = |which: u32| flags & which != 0;
    let less = on(SIGN) != on(OVERFLOW);
    match condition {
        ConditionCode::o => on(OVERFLOW),
        ConditionCode::no => !on(OVERFLOW),
        ConditionCode::b => on(CARRY),
        ConditionCode::ae => !on(CARRY),
        ConditionCode::e => on(ZERO),
        ConditionCode::ne => !on(ZERO),
        ConditionCode::be => on(CARRY) || on(ZERO),
        ConditionCode::a => !on(CARRY) && !on(ZERO),
        ConditionCode::s => on(SIGN),
        ConditionCode::ns => !on(SIGN),
        ConditionCode::p => on(PARITY),
        ConditionCode::np => !on(PARITY),
        ConditionCode::l => less,
        ConditionCode::ge => !less,
        ConditionCode::le => less || on(ZERO),
        ConditionCode::g => !less && !on(ZERO),
        _ => true,
    }
}

fn register(regs: &Regs, which: Register) -> u32 {
    let number = which.number();
    match () {
        _ if which.is_gpr8() => regs[number % 4] >> (number / 4 * 8) & 0xFF,
        _ if which.is_gpr16() => regs[number] & 0xFFFF,
        _ if which.is_gpr32() => regs[number],
        _ if which.is_segment_register() => regs[ES + number],
        _ => 0,
    }
}

fn set_register(regs: &mut Regs, which: Register, value: u32) {
    let number = which.number();
    match () {
        _ if which.is_gpr8() => {
            let shift = number / 4 * 8;
            regs[number % 4] = regs[number % 4] & !(0xFF << shift) | (value & 0xFF) << shift;
        }
        _ if which.is_gpr16() => regs[number] = regs[number] & 0xFFFF_0000 | value & 0xFFFF,
        _ if which.is_gpr32() => regs[number] = value,
        _ if which.is_segment_register() => regs[ES + number] = value & 0xFFFF,
        _ => {}
    }
}

pub fn stack(regs: &Regs) -> usize {
    regs[SS] as usize * 16 + (regs[ESP] as usize & 0xFFFF)
}

pub fn push(regs: &mut Regs, field: &mut Field, bytes: u32, value: u32) {
    regs[ESP] = regs[ESP] & 0xFFFF_0000 | regs[ESP].wrapping_sub(bytes) & 0xFFFF;
    field.put(stack(regs), bytes, value);
}

pub fn pop(regs: &mut Regs, field: &mut Field, bytes: u32) -> u32 {
    let value = field.get(stack(regs), bytes);
    regs[ESP] = regs[ESP] & 0xFFFF_0000 | regs[ESP].wrapping_add(bytes) & 0xFFFF;
    value
}

struct Doing<'a, 'f> {
    regs: &'a mut Regs,
    field: &'a mut Field<'f>,
    ins: &'a Instruction,
}

impl Doing<'_, '_> {
    fn bits(&self, which: u32) -> u32 {
        match self.ins.op_kind(which) {
            OpKind::Register => self.ins.op_register(which).size() as u32 * 8,
            OpKind::Immediate8 | OpKind::Immediate8_2nd => 8,
            OpKind::Immediate16 | OpKind::Immediate8to16 => 16,
            OpKind::Immediate32 | OpKind::Immediate8to32 => 32,
            _ => (self.ins.memory_size().size() as u32 * 8).clamp(8, 32),
        }
    }

    fn address(&self, which: u32) -> usize {
        let value = |one: Register, _: usize, _: usize| {
            let value = register(self.regs, one) as u64;
            Some(if one.is_segment_register() { value * 16 } else { value })
        };
        self.ins.virtual_address(which, 0, value).unwrap_or(0) as usize
    }

    fn get(&mut self, which: u32) -> u32 {
        match self.ins.op_kind(which) {
            OpKind::Register => register(self.regs, self.ins.op_register(which)),
            OpKind::Memory => self.field.get(self.address(which), self.bits(which) / 8),
            _ => self.ins.immediate(which) as u32 & mask(self.bits(which)),
        }
    }

    fn set(&mut self, which: u32, value: u32) {
        match self.ins.op_kind(which) {
            OpKind::Register => set_register(self.regs, self.ins.op_register(which), value),
            _ => self.field.put(self.address(which), self.bits(which) / 8, value),
        }
    }

    fn peek(&self, which: u32) -> u32 {
        match self.ins.op_kind(which) {
            OpKind::Register => register(self.regs, self.ins.op_register(which)),
            OpKind::Memory => {
                let (at, bytes) = (self.address(which), self.bits(which) as usize / 8);
                (0..bytes).rev().fold(0, |sum, one| sum << 8 | self.field.ram.get(at + one).map_or(0, |&byte| byte as u32))
            }
            _ => self.ins.immediate(which) as u32 & mask(self.bits(which)),
        }
    }

    fn general(&self, which: usize, bits: u32) -> u32 {
        self.regs[which] & mask(bits)
    }

    fn set_general(&mut self, which: usize, bits: u32, value: u32) {
        self.regs[which] = self.regs[which] & !mask(bits) | value & mask(bits);
    }

    fn two(&mut self, how: fn(&mut u32, u32, u32, u32) -> u32, keep: bool) {
        let (bits, a, b) = (self.bits(0), self.get(0), self.get(1));
        let value = how(&mut self.regs[FLAGS], a, b & mask(bits), bits);
        if keep {
            self.set(0, value);
        }
    }

    fn string(&mut self) -> u64 {
        use Mnemonic::*;
        let how = self.ins.mnemonic();
        let bytes: u32 = match how {
            Movsb | Stosb | Lodsb | Scasb | Cmpsb => 1,
            Movsw | Stosw | Lodsw | Scasw | Cmpsw => 2,
            _ => 4,
        };
        let wide = (0..self.ins.op_count()).any(|which| matches!(self.ins.op_kind(which), OpKind::MemorySegESI | OpKind::MemoryESEDI));
        let bits = if wide { 32 } else { 16 };
        let step = if self.regs[FLAGS] & DIRECTION != 0 { bytes.wrapping_neg() } else { bytes };
        let segment = register(self.regs, self.ins.memory_segment()) as usize * 16;
        let extra = self.regs[ES] as usize * 16;
        let repeats = self.ins.has_rep_prefix() || self.ins.has_repne_prefix();
        let compares = matches!(how, Scasb | Scasw | Scasd | Cmpsb | Cmpsw | Cmpsd);
        let mut left = if repeats { self.general(ECX, bits) } else { 1 };
        let mut done = 0;
        while left > 0 {
            let (from, to) = (segment + self.general(ESI, bits) as usize, extra + self.general(EDI, bits) as usize);
            let (mut moved_from, mut moved_to) = (false, true);
            match how {
                Movsb | Movsw | Movsd => {
                    let value = self.field.get(from, bytes);
                    self.field.put(to, bytes, value);
                    moved_from = true;
                }
                Stosb | Stosw | Stosd => self.field.put(to, bytes, self.general(EAX, bytes * 8)),
                Lodsb | Lodsw | Lodsd => {
                    let value = self.field.get(from, bytes);
                    self.set_general(EAX, bytes * 8, value);
                    (moved_from, moved_to) = (true, false);
                }
                Scasb | Scasw | Scasd => {
                    let value = self.field.get(to, bytes);
                    let have = self.general(EAX, bytes * 8);
                    sub(&mut self.regs[FLAGS], have, value, 0, bytes * 8);
                }
                _ => {
                    let (a, b) = (self.field.get(from, bytes), self.field.get(to, bytes));
                    sub(&mut self.regs[FLAGS], a, b, 0, bytes * 8);
                    moved_from = true;
                }
            }
            if moved_from {
                self.set_general(ESI, bits, self.regs[ESI].wrapping_add(step));
            }
            if moved_to {
                self.set_general(EDI, bits, self.regs[EDI].wrapping_add(step));
            }
            (left, done) = (left - 1, done + 1);
            if compares && repeats && (self.regs[FLAGS] & ZERO != 0) != self.ins.has_repe_prefix() {
                break;
            }
        }
        match repeats {
            true => {
                self.set_general(ECX, bits, left);
                done
            }
            false => 1 + compares as u64,
        }
    }

    fn multiply(&mut self, signed: bool) {
        let bits = self.bits(0);
        let (a, b) = (self.general(EAX, bits), self.get(0));
        let whole = match signed {
            true => (widen(a, bits) * widen(b, bits)) as u64,
            false => a as u64 * b as u64,
        };
        let (low, high) = (whole as u32 & mask(bits), (whole >> bits) as u32 & mask(bits));
        let wide = if signed { widen(low, bits) != whole as i64 } else { high != 0 };
        if bits == 8 {
            self.set_general(EAX, 16, low | high << 8);
        } else {
            self.set_general(EAX, bits, low);
            self.set_general(EDX, bits, high);
        }
        put_flag(&mut self.regs[FLAGS], CARRY | OVERFLOW, wide);
    }

    fn divide(&mut self, signed: bool) -> Result<(), String> {
        let bits = self.bits(0);
        let by = self.get(0);
        let whole = match bits {
            8 => self.general(EAX, 16) as u64,
            _ => (self.general(EDX, bits) as u64) << bits | self.general(EAX, bits) as u64,
        };
        if by == 0 {
            return Err("divides by zero".to_string());
        }
        let (value, rest, fits) = if signed {
            let whole = (whole << (64 - bits * 2)) as i64 >> (64 - bits * 2);
            let by = widen(by, bits);
            let (value, rest) = (whole.wrapping_div(by), whole.wrapping_rem(by));
            (value as u64, rest as u64, widen(value as u32 & mask(bits), bits) == value)
        } else {
            (whole / by as u64, whole % by as u64, whole / by as u64 <= mask(bits) as u64)
        };
        if !fits {
            return Err("the result of a division does not fit".to_string());
        }
        if bits == 8 {
            self.set_general(EAX, 16, value as u32 & 0xFF | (rest as u32 & 0xFF) << 8);
        } else {
            self.set_general(EAX, bits, value as u32);
            self.set_general(EDX, bits, rest as u32);
        }
        Ok(())
    }

    fn decimal(&mut self) {
        use Mnemonic::*;
        let how = self.ins.mnemonic();
        let mut flags = self.regs[FLAGS];
        let (al, ah) = (self.regs[EAX] & 0xFF, self.regs[EAX] >> 8 & 0xFF);
        let low = al & 0xF > 9 || flags & ADJUST != 0;
        let value = match how {
            Daa | Das => {
                let high = al > 0x99 || flags & CARRY != 0;
                let by = if low { 6 } else { 0 } + if high { 0x60 } else { 0 };
                let value = if how == Daa { al + by } else { al.wrapping_sub(by) } & 0xFF;
                result(&mut flags, value, 8);
                put_flag(&mut flags, ADJUST, low);
                put_flag(&mut flags, CARRY, high || how == Das && low && al < 6);
                ah << 8 | value
            }
            Aaa | Aas => {
                put_flag(&mut flags, ADJUST | CARRY, low);
                let word = ah << 8 | al;
                let word = match (low, how) {
                    (true, Aaa) => word + 0x106,
                    (true, _) => word.wrapping_sub(0x106),
                    _ => word,
                };
                word & 0xFF0F
            }
            Aam => {
                let by = (self.ins.immediate(0) as u32 & 0xFF).max(1);
                result(&mut flags, al % by, 8);
                (al / by) << 8 | al % by
            }
            _ => {
                let value = (al + ah * (self.ins.immediate(0) as u32 & 0xFF)) & 0xFF;
                result(&mut flags, value, 8);
                value
            }
        };
        self.regs[FLAGS] = flags;
        self.set_general(EAX, 16, value);
    }
}

fn widen(value: u32, bits: u32) -> i64 {
    ((value << (32 - bits)) as i32 >> (32 - bits)) as i64
}

pub fn step(regs: &mut Regs, field: &mut Field, ins: &Instruction) -> Result<u64, String> {
    use Mnemonic::*;
    let mut on = Doing { regs, field, ins };
    let mut next = ins.next_ip() as u32 & 0xFFFF;
    let mut cost = 1;
    match ins.mnemonic() {
        Nop => {}
        Mov => {
            let value = on.get(1);
            on.set(0, value);
        }
        Movzx => {
            let value = on.get(1);
            on.set(0, value);
        }
        Movsx => {
            let value = widen(on.get(1), on.bits(1)) as u32;
            on.set(0, value);
        }
        Lea => {
            let value = |one: Register, _: usize, _: usize| Some(if one.is_segment_register() { 0 } else { register(on.regs, one) as u64 });
            let offset = ins.virtual_address(1, 0, value).unwrap_or(0) as u32;
            on.set(0, offset);
        }
        Les | Lds | Lss | Lfs | Lgs => {
            let (at, bytes) = (on.address(1), on.bits(0) / 8);
            let (offset, segment) = (on.field.get(at, bytes), on.field.get(at + bytes as usize, 2));
            on.set(0, offset);
            let which = match ins.mnemonic() {
                Les => Register::ES,
                Lds => Register::DS,
                Lss => Register::SS,
                Lfs => Register::FS,
                _ => Register::GS,
            };
            set_register(on.regs, which, segment);
        }
        Xchg => {
            let (a, b) = (on.get(0), on.get(1));
            on.set(0, b);
            on.set(1, a);
        }
        Xlatb => {
            let value = on.field.get(on.address(0), 1);
            on.set_general(EAX, 8, value);
        }
        Push => {
            let value = on.get(0);
            push(on.regs, on.field, ins.stack_pointer_increment().unsigned_abs(), value);
        }
        Pop => {
            let value = pop(on.regs, on.field, ins.stack_pointer_increment().unsigned_abs());
            on.set(0, value);
        }
        Pusha | Pushad => {
            let bytes = if ins.mnemonic() == Pusha { 2 } else { 4 };
            let before = *on.regs;
            (EAX..=EDI).for_each(|which| push(on.regs, on.field, bytes, before[which]));
        }
        Popa | Popad => {
            let bytes = if ins.mnemonic() == Popa { 2 } else { 4 };
            for which in (EAX..=EDI).rev() {
                let value = pop(on.regs, on.field, bytes);
                if which != ESP {
                    on.set_general(which, bytes * 8, value);
                }
            }
        }
        Pushf | Pushfd => {
            let (bytes, flags) = (if ins.mnemonic() == Pushf { 2 } else { 4 }, on.regs[FLAGS]);
            push(on.regs, on.field, bytes, flags);
        }
        Popf | Popfd => {
            let bytes = if ins.mnemonic() == Popf { 2 } else { 4 };
            let value = pop(on.regs, on.field, bytes);
            on.regs[FLAGS] = on.regs[FLAGS] & !0x0FD5 | value & 0x0FD5;
        }
        Lahf => {
            let flags = on.regs[FLAGS] & 0xD5 | 2;
            on.regs[EAX] = on.regs[EAX] & !0xFF00 | flags << 8;
        }
        Sahf => on.regs[FLAGS] = on.regs[FLAGS] & !0xD5 | on.regs[EAX] >> 8 & 0xD5,
        Add => on.two(|flags, a, b, bits| add(flags, a, b, 0, bits), true),
        Adc => on.two(|flags, a, b, bits| add(flags, a, b, *flags & CARRY, bits), true),
        Sub => on.two(|flags, a, b, bits| sub(flags, a, b, 0, bits), true),
        Sbb => on.two(|flags, a, b, bits| sub(flags, a, b, *flags & CARRY, bits), true),
        Cmp => on.two(|flags, a, b, bits| sub(flags, a, b, 0, bits), false),
        And => on.two(|flags, a, b, bits| logic(flags, a & b, bits), true),
        Or => on.two(|flags, a, b, bits| logic(flags, a | b, bits), true),
        Xor => on.two(|flags, a, b, bits| logic(flags, a ^ b, bits), true),
        Test => on.two(|flags, a, b, bits| logic(flags, a & b, bits), false),
        Not => {
            let value = !on.get(0) & mask(on.bits(0));
            on.set(0, value);
        }
        Neg => {
            let (value, bits) = (on.get(0), on.bits(0));
            let value = sub(&mut on.regs[FLAGS], 0, value, 0, bits);
            on.set(0, value);
        }
        Inc | Dec => {
            let (value, bits, carry) = (on.get(0), on.bits(0), on.regs[FLAGS] & CARRY);
            let how = if ins.mnemonic() == Inc { add } else { sub };
            let value = how(&mut on.regs[FLAGS], value, 1, 0, bits);
            on.regs[FLAGS] = on.regs[FLAGS] & !CARRY | carry;
            on.set(0, value);
        }
        how @ (Shl | Sal | Shr | Sar | Rol | Ror | Rcl | Rcr) => {
            let (value, count, bits) = (on.get(0), on.get(1) & 0x1F, on.bits(0));
            let value = shift(&mut on.regs[FLAGS], how, value, count, bits);
            on.set(0, value);
        }
        Shld | Shrd => {
            let (bits, count) = (on.bits(0), on.get(2) & 0x1F);
            let (a, b) = (on.get(0) as u64, on.get(1) as u64);
            if count > 0 {
                let (value, carry) = match ins.mnemonic() {
                    Shld => ((a << bits | b) >> (bits - count % bits), a >> (bits - count) & 1),
                    _ => ((b << bits | a) >> count, a >> (count - 1) & 1),
                };
                let value = value as u32 & mask(bits);
                result(&mut on.regs[FLAGS], value, bits);
                put_flag(&mut on.regs[FLAGS], CARRY, carry == 1);
                on.set(0, value);
            }
        }
        Mul => on.multiply(false),
        Imul if ins.op_count() == 1 => on.multiply(true),
        Imul => {
            let bits = on.bits(0);
            let (a, b) = if ins.op_count() == 3 { (on.get(1), on.get(2)) } else { (on.get(0), on.get(1)) };
            let whole = widen(a, bits) * widen(b & mask(bits), bits);
            put_flag(&mut on.regs[FLAGS], CARRY | OVERFLOW, widen(whole as u32 & mask(bits), bits) != whole);
            on.set(0, whole as u32);
        }
        Div => on.divide(false)?,
        Idiv => on.divide(true)?,
        Cbw => on.set_general(EAX, 16, widen(on.general(EAX, 8), 8) as u32),
        Cwde => on.regs[EAX] = widen(on.general(EAX, 16), 16) as u32,
        Cwd => on.set_general(EDX, 16, if top(on.regs[EAX], 16) { 0xFFFF } else { 0 }),
        Cdq => on.regs[EDX] = if top(on.regs[EAX], 32) { u32::MAX } else { 0 },
        Daa | Das | Aaa | Aas | Aam | Aad => on.decimal(),
        Salc => on.set_general(EAX, 8, if on.regs[FLAGS] & CARRY != 0 { 0xFF } else { 0 }),
        Bt | Bts | Btr | Btc if ins.op_kind(0) == OpKind::Register || ins.op_kind(1) == OpKind::Immediate8 => {
            let (value, bits) = (on.get(0), on.bits(0));
            let bit = 1u32 << (on.get(1) % bits);
            put_flag(&mut on.regs[FLAGS], CARRY, value & bit != 0);
            match ins.mnemonic() {
                Bts => on.set(0, value | bit),
                Btr => on.set(0, value & !bit),
                Btc => on.set(0, value ^ bit),
                _ => {}
            }
        }
        Bsf | Bsr => {
            let value = on.get(1);
            put_flag(&mut on.regs[FLAGS], ZERO, value == 0);
            if value != 0 {
                on.set(0, if ins.mnemonic() == Bsf { value.trailing_zeros() } else { 31 - value.leading_zeros() });
            }
        }
        Clc => put_flag(&mut on.regs[FLAGS], CARRY, false),
        Stc => put_flag(&mut on.regs[FLAGS], CARRY, true),
        Cmc => on.regs[FLAGS] ^= CARRY,
        Cld => put_flag(&mut on.regs[FLAGS], DIRECTION, false),
        Std => put_flag(&mut on.regs[FLAGS], DIRECTION, true),
        Cli => put_flag(&mut on.regs[FLAGS], INTERRUPTS, false),
        Sti => put_flag(&mut on.regs[FLAGS], INTERRUPTS, true),
        Enter if ins.immediate(1) == 0 => {
            let frame = on.regs[EBP];
            push(on.regs, on.field, 2, frame);
            on.set_general(EBP, 16, on.regs[ESP]);
            on.set_general(ESP, 16, on.regs[ESP].wrapping_sub(ins.immediate(0) as u32));
        }
        Leave => {
            on.set_general(ESP, 16, on.regs[EBP]);
            let frame = pop(on.regs, on.field, 2);
            on.set_general(EBP, 16, frame);
        }
        Loop | Loope | Loopne | Jcxz | Jecxz => {
            let wide = matches!(ins.code(), Shape::Jecxz_rel8_16 | Shape::Loop_rel8_16_ECX | Shape::Loope_rel8_16_ECX | Shape::Loopne_rel8_16_ECX);
            let bits = if wide { 32 } else { 16 };
            let counts = matches!(ins.mnemonic(), Loop | Loope | Loopne);
            if counts {
                on.set_general(ECX, bits, on.regs[ECX].wrapping_sub(1));
            }
            let empty = on.general(ECX, bits) == 0;
            let zero = on.regs[FLAGS] & ZERO != 0;
            let goes = match ins.mnemonic() {
                Loop => !empty,
                Loope => !empty && zero,
                Loopne => !empty && !zero,
                _ => empty,
            };
            if goes {
                next = ins.near_branch_target() as u32 & 0xFFFF;
            }
        }
        Jmp if matches!(ins.op_kind(0), OpKind::NearBranch16 | OpKind::NearBranch32) => next = ins.near_branch_target() as u32 & 0xFFFF,
        Jmp if ins.flow_control() == FlowControl::IndirectBranch && !ins.is_jmp_far_indirect() => next = on.get(0) & 0xFFFF,
        Movsb | Movsw | Movsd | Stosb | Stosw | Stosd | Lodsb | Lodsw | Lodsd | Scasb | Scasw | Scasd | Cmpsb | Cmpsw | Cmpsd => cost = on.string(),
        _ if ins.is_jcc_short_or_near() => {
            if holds(on.regs[FLAGS], ins.condition_code()) {
                next = ins.near_branch_target() as u32 & 0xFFFF;
            }
        }
        _ if ins.op_count() == 1 && ins.condition_code() != ConditionCode::None => {
            let value = holds(on.regs[FLAGS], ins.condition_code()) as u32;
            on.set(0, value);
        }
        other => return Err(format!("{other:?} is an instruction the kit does not cover")),
    }
    on.regs[EIP] = next;
    Ok(cost)
}

fn travel(regs: &mut Regs, field: &mut Field, ins: &Instruction, border: Border) -> Result<(), String> {
    let next = ins.next_ip() as u32 & 0xFFFF;
    match (border, ins.mnemonic()) {
        (Border::Call, _) => {
            let far = ins.op_kind(0) == OpKind::FarBranch16 || ins.is_call_far_indirect();
            let (segment, offset) = match ins.op_kind(0) {
                OpKind::FarBranch16 => (ins.far_branch_selector() as u32, ins.far_branch16() as u32),
                OpKind::NearBranch16 => (regs[CS], ins.near_branch_target() as u32),
                _ => {
                    let on = Doing { regs, field, ins };
                    let (at, held) = (on.address(0), on.ins.op_kind(0) == OpKind::Register);
                    let offset = if held { register(on.regs, ins.op0_register()) } else { on.field.get(at, 2) };
                    let segment = if far { on.field.get(at + 2, 2) } else { on.regs[CS] };
                    (segment, offset)
                }
            };
            if far {
                let from = regs[CS];
                push(regs, field, 2, from);
            }
            push(regs, field, 2, next);
            (regs[CS], regs[EIP]) = (segment, offset & 0xFFFF);
        }
        (Border::Return, how) => {
            regs[EIP] = pop(regs, field, 2);
            if how != Mnemonic::Ret {
                regs[CS] = pop(regs, field, 2);
            }
            if how == Mnemonic::Iret {
                regs[FLAGS] = pop(regs, field, 2);
            } else if ins.op_count() == 1 {
                regs[ESP] = regs[ESP] & 0xFFFF_0000 | (regs[ESP] + ins.immediate16() as u32) & 0xFFFF;
            }
        }
        _ => return Err("the way goes on outside the program".to_string()),
    }
    Ok(())
}

fn border_of(ins: &Instruction) -> Option<Border> {
    use Mnemonic::*;
    match ins.flow_control() {
        FlowControl::Call | FlowControl::IndirectCall => Some(Border::Call),
        FlowControl::Interrupt => Some(Border::Interrupt),
        FlowControl::Return => Some(Border::Return),
        FlowControl::UnconditionalBranch if ins.op_kind(0) == OpKind::FarBranch16 => Some(Border::Away),
        FlowControl::IndirectBranch if ins.is_jmp_far_indirect() => Some(Border::Away),
        _ => match ins.mnemonic() {
            In | Out | Insb | Insw | Insd | Outsb | Outsw | Outsd | Hlt => Some(Border::Device),
            _ => None,
        },
    }
}

pub struct Known {
    pub ins: Instruction,
    pub border: Option<Border>,
    bytes: [u8; LONGEST],
}

pub struct Code {
    slots: Vec<u32>,
    known: Vec<Known>,
    pub lent: Vec<u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Way {
    pub count: u64,
    pub lowest: u32,
    pub border: Border,
}

pub fn in_planes(at: usize) -> usize {
    let at = at - VIDEO.start;
    (at & !3) << 2 | at & 3
}

pub fn here(regs: &Regs) -> usize {
    regs[CS] as usize * 16 + (regs[EIP] as usize & 0xFFFF)
}

impl Code {
    pub fn new(lent: Vec<u32>) -> Code {
        Code { slots: vec![0; WORLD], known: Vec::new(), lent }
    }

    pub fn at(&mut self, ram: &[u8], regs: &Regs) -> Result<usize, String> {
        let (at, ip) = (here(regs), regs[EIP] & 0xFFFF);
        let bytes = ram.get(at..at + LONGEST).ok_or("the way leaves the memory")?;
        let slot = *self.slots.get(at).ok_or("the way leaves the memory")? as usize;
        if let Some(known) = slot.checked_sub(1).map(|slot| &self.known[slot]) {
            let same = known.bytes[..known.ins.len()].iter().zip(bytes).all(|(a, b)| a == b);
            if same && known.ins.ip() as u32 == ip {
                return Ok(slot - 1);
            }
        }
        let ins = Decoder::with_ip(16, bytes, ip as u64, DecoderOptions::NONE).decode();
        if ins.is_invalid() {
            return Err(format!("no instruction at {ip:04X}"));
        }
        let border = if self.lent.contains(&(at as u32)) { Some(Border::Lent) } else { border_of(&ins) };
        self.known.push(Known { ins, border, bytes: bytes.try_into().unwrap() });
        self.slots[at] = self.known.len() as u32;
        Ok(self.known.len() - 1)
    }

    pub fn constant(&mut self, ram: &[u8], regs: &Regs) -> Option<(usize, usize)> {
        let (at, ip) = (here(regs), regs[EIP] & 0xFFFF);
        let mut decoder = Decoder::with_ip(16, ram.get(at..at + LONGEST)?, ip as u64, DecoderOptions::NONE);
        let ins = decoder.decode();
        let place = decoder.get_constant_offsets(&ins);
        place.has_immediate().then(|| (at + place.immediate_offset(), place.immediate_size()))
    }

    pub fn known(&self, which: usize) -> &Known {
        &self.known[which]
    }

    pub fn run(&mut self, regs: &mut Regs, field: &mut Field, limit: u64) -> Result<Way, String> {
        let mut way = Way { count: 0, lowest: regs[ESP] & 0xFFFF, border: Border::Lent };
        loop {
            let which = self.at(field.ram, regs)?;
            let known = &self.known[which];
            if let Some(ears) = &mut field.ears {
                ears.pass(regs[EIP]);
            }
            if let Some(border) = known.border {
                return Ok(Way { border, ..way });
            }
            let from = regs[EIP] & 0xFFFF;
            let listens = field.ears.is_some();
            if listens && known.ins.mnemonic() == Mnemonic::Cmp {
                let ins = known.ins;
                let on = Doing { regs, field, ins: &ins };
                let (a, b, bits) = (on.peek(0), on.peek(1), on.bits(0));
                let relation = match a.wrapping_sub(b) & mask(bits) {
                    0 => 2,
                    1 => 3,
                    apart if apart == mask(bits) => 4,
                    _ => 5 + (a > b) as u8,
                };
                let ears = field.ears.as_mut().unwrap();
                ears.went(from, relation);
                ears.compared(from, a & mask(bits), b & mask(bits));
            }
            let known = &self.known[which];
            let jumps = listens && known.ins.flow_control() == FlowControl::IndirectBranch;
            let word = (jumps && known.ins.op_kind(0) == OpKind::Memory).then(|| Doing { regs, field, ins: &known.ins }.address(0) as u32);
            let (branches, after) = (known.ins.flow_control() == FlowControl::ConditionalBranch, known.ins.next_ip() as u32 & 0xFFFF);
            way.count += step(regs, field, &known.ins).map_err(|why| format!("at {from:04X} it {why}"))?;
            way.lowest = way.lowest.min(regs[ESP] & 0xFFFF);
            if listens && branches {
                let goes = regs[EIP] != after;
                field.ears.as_mut().unwrap().went(from, goes as u8);
            }
            if jumps {
                field.ears.as_mut().unwrap().jumps.push(Jump { from, word, to: regs[EIP] & 0xFFFF });
            }
            if way.count > limit {
                return Err("it does not come back".to_string());
            }
        }
    }

    pub fn flags_read(&mut self, regs: &Regs, field: &mut Field) -> u32 {
        let from = field.log.len();
        let (mut regs, mut open, mut read) = (*regs, ARITHMETIC, 0);
        for _ in 0..200 {
            let Ok(which) = self.at(field.ram, &regs) else { break };
            let (ins, border) = (self.known[which].ins, self.known[which].border);
            read |= of_iced(ins.rflags_read()) & open;
            open &= !of_iced(ins.rflags_modified());
            if open == 0 || border == Some(Border::Interrupt) {
                break;
            }
            let went = match border {
                Some(border @ (Border::Call | Border::Return)) => travel(&mut regs, field, &ins, border),
                Some(Border::Device) => {
                    regs[EIP] = ins.next_ip() as u32 & 0xFFFF;
                    Ok(())
                }
                Some(Border::Away) => break,
                _ => step(&mut regs, field, &ins).map(|_| ()),
            };
            if went.is_err() {
                break;
            }
        }
        field.undo(from);
        read
    }

    pub fn flags_ahead(&mut self, ram: &[u8], regs: &Regs) -> u32 {
        let mut read = 0;
        let mut left = vec![(regs[EIP] & 0xFFFF, ARITHMETIC)];
        let mut seen = HashSet::new();
        while let Some((ip, open)) = left.pop() {
            if seen.len() > 120 || !seen.insert((ip, open)) {
                continue;
            }
            let mut there = *regs;
            there[EIP] = ip;
            let Ok(which) = self.at(ram, &there) else { continue };
            let ins = self.known[which].ins;
            read |= of_iced(ins.rflags_read()) & open;
            let open = open & !of_iced(ins.rflags_modified());
            if open == 0 {
                continue;
            }
            match ins.flow_control() {
                FlowControl::Next => left.push((ins.next_ip() as u32 & 0xFFFF, open)),
                FlowControl::ConditionalBranch => left.extend([(ins.next_ip() as u32 & 0xFFFF, open), (ins.near_branch_target() as u32 & 0xFFFF, open)]),
                FlowControl::UnconditionalBranch if ins.op_kind(0) == OpKind::NearBranch16 => left.push((ins.near_branch_target() as u32 & 0xFFFF, open)),
                _ => {}
            }
        }
        read
    }
}

fn of_iced(bits: u32) -> u32 {
    let pairs = [
        (RflagsBits::CF, CARRY),
        (RflagsBits::PF, PARITY),
        (RflagsBits::AF, ADJUST),
        (RflagsBits::ZF, ZERO),
        (RflagsBits::SF, SIGN),
        (RflagsBits::OF, OVERFLOW),
    ];
    pairs.into_iter().filter(|(iced, _)| bits & iced != 0).fold(0, |sum, (_, ours)| sum | ours)
}

pub const KEPT: [usize; 14] = [EAX, ECX, EDX, EBX, ESP, EBP, ESI, EDI, ES, CS, SS, session::DS, session::FS, session::GS];
