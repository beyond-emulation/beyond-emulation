use crate::code::{read, Do, Op, BYTES, MEMORY, NONE, NUMBER, SEGMENTS};

pub const AX: usize = 0;
pub const CX: usize = 1;
pub const DX: usize = 2;
pub const BX: usize = 3;
pub const SP: usize = 4;
pub const BP: usize = 5;
pub const SI: usize = 6;
pub const DI: usize = 7;
pub const ES: usize = 0;
pub const CS: usize = 1;
pub const SS: usize = 2;
pub const DS: usize = 3;
pub const REACH: usize = 0x110000;

const HELD: u32 = 0x8000_0000;
const PAGE: u32 = 10;
const FAR_OFF: f64 = 65536.0;
const HAIR: f64 = 1.0e-20;
const LEAST: f64 = 1.0e-4;
const ONE_BYTE: f64 = 256.0;
const LOW: u8 = BYTES + AX as u8;
const HIGH: u8 = LOW + 4;
const NEXT: u8 = BYTES + DX as u8;
const STACK_END: u16 = 0xFFFC;
const UNKNOWN: f64 = f64::NAN;
const ONE_WORD: f64 = 65536.0;
const TWO_WORDS: f64 = ONE_WORD * ONE_WORD;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Go,
    Return,
    ReturnFar,
    Stop,
}

pub trait Watch {
    const TRACES: bool = false;
    fn at(&mut self, which: usize, side: &mut Side) -> Act;
    fn wrote(&mut self, _at: usize, _bytes: usize, _by: usize) {}
    fn about(&mut self, _op: &Op, _at: usize, _side: &mut Side) {}
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Curve {
    Sine { turn: f64, one: f64 },
    Even,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Table {
    pub from: usize,
    pub after: usize,
    pub curve: Curve,
}

pub struct Side {
    pub tables: Vec<Table>,
    pub ram: Vec<u8>,
    pub real: Vec<f32>,
    pub r: [u32; 8],
    pub d: [f32; 8],
    pub s: [u16; 6],
    pub ip: u16,
    pub steps: u64,
    pub fine: bool,
    pub settled: bool,
    pub window: (usize, usize),
    b: [u32; 6],
    carry: bool,
    turned: bool,
    zero: bool,
    sign: bool,
    over: bool,
    down: bool,
    allowed: bool,
    low: u8,
    under: f64,
    lifted: f64,
    ops: Vec<Op>,
    index: Vec<u32>,
    held: Vec<(usize, u32)>,
    seen: Vec<(u32, u8)>,
    copy: Vec<u8>,
    stained: Vec<bool>,
    stains: Vec<u32>,
}

fn mask(wide: u8) -> u32 {
    match wide {
        1 => 0xFF,
        2 => 0xFFFF,
        _ => u32::MAX,
    }
}

fn top(wide: u8) -> u32 {
    1 << (wide as u32 * 8 - 1)
}

fn signed(value: u32, wide: u8) -> i64 {
    match wide {
        1 => value as u8 as i8 as i64,
        2 => value as u16 as i16 as i64,
        _ => value as i32 as i64,
    }
}

fn known(real: f64) -> f64 {
    if real == 0.0 {
        HAIR
    } else {
        real
    }
}

fn joined(da: f64, db: f64, real: f64) -> f64 {
    if da == 0.0 && db == 0.0 {
        0.0
    } else {
        known(real)
    }
}

impl Default for Side {
    fn default() -> Side {
        Side {
            tables: Vec::new(),
            ram: vec![0; REACH],
            real: vec![0.0; REACH + 4],
            r: [0; 8],
            d: [0.0; 8],
            s: [0; 6],
            ip: 0,
            steps: 0,
            fine: true,
            settled: false,
            window: (0, 0),
            b: [0; 6],
            carry: false,
            turned: false,
            zero: false,
            sign: false,
            over: false,
            down: false,
            allowed: true,
            low: 0,
            under: UNKNOWN,
            lifted: UNKNOWN,
            ops: Vec::new(),
            index: vec![0; REACH],
            held: Vec::new(),
            seen: Vec::new(),
            copy: Vec::new(),
            stained: vec![false; (REACH >> PAGE) + 1],
            stains: Vec::new(),
        }
    }
}

impl Side {
    pub fn take(&mut self, ram: &[u8]) {
        let reach = ram.len().min(REACH);
        self.ram[..reach].copy_from_slice(&ram[..reach]);
        self.clean();
        let same = self.seen.iter().zip(self.copy.chunks_exact(16)).all(|((at, len), was)| {
            let (at, len) = (*at as usize, *len as usize);
            self.ram[at..at + len] == was[..len]
        });
        if !same {
            self.forget();
        }
    }

    pub fn clean(&mut self) {
        for page in std::mem::take(&mut self.stains) {
            self.stained[page as usize] = false;
            let from = (page as usize) << PAGE;
            let to = (from + (1 << PAGE)).min(self.real.len());
            self.real[from..to].fill(0.0);
        }
        self.d = [0.0; 8];
    }

    fn forget(&mut self) {
        for (at, _) in std::mem::take(&mut self.seen) {
            self.index[at as usize] = 0;
        }
        self.ops.clear();
        self.copy.clear();
        for (which, (at, op)) in self.held.iter_mut().enumerate() {
            *op = 0;
            self.index[*at] = HELD | which as u32;
        }
    }

    pub fn hold(&mut self, places: &[usize]) {
        for (at, _) in &self.held {
            self.index[*at] = 0;
        }
        self.held = places.iter().map(|at| (*at, 0)).collect();
        self.forget();
    }

    pub fn begin(&mut self, r: [u32; 8], s: [u16; 6], ip: u16, flags: u32) {
        self.settled = false;
        self.r = r;
        self.d = [0.0; 8];
        for (which, segment) in s.into_iter().enumerate() {
            self.segment(which, segment);
        }
        self.ip = ip;
        self.set_flags(flags as u16);
    }

    pub fn segment(&mut self, which: usize, value: u16) {
        self.s[which] = value;
        self.b[which] = (value as u32) << 4;
    }

    pub fn base(&self, which: usize) -> usize {
        self.b[which] as usize
    }

    pub fn here(&self) -> usize {
        (self.b[CS] + self.ip as u32) as usize
    }

    pub fn word(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.ram[at], self.ram[at + 1]])
    }

    pub fn settled_word(&self, register: usize) -> i16 {
        self.whole(self.r[register] & 0xFFFF, self.d[register] as f64, 2) as i16
    }

    pub fn long(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.ram[at..at + 4].try_into().unwrap())
    }

    pub fn put_word(&mut self, at: usize, value: u16, real: f32) {
        self.ram[at..at + 2].copy_from_slice(&value.to_le_bytes());
        self.stain(at, real);
    }

    fn stain(&mut self, at: usize, real: f32) {
        self.real[at] = real;
        if real != 0.0 {
            let page = at >> PAGE;
            if !self.stained[page] {
                self.stained[page] = true;
                self.stains.push(page as u32);
            }
        }
    }

    fn flags(&self) -> u16 {
        let bit = |on: bool, at: u16| (on as u16) << at;
        let even = self.low.count_ones() % 2 == 0;
        2 | bit(self.carry, 0) | bit(even, 2) | bit(self.zero, 6) | bit(self.sign, 7) | bit(self.allowed, 9) | bit(self.down, 10) | bit(self.over, 11)
    }

    fn set_flags(&mut self, flags: u16) {
        let bit = |at: u16| flags >> at & 1 == 1;
        self.carry = bit(0);
        self.turned = false;
        self.low = !bit(2) as u8;
        self.zero = bit(6);
        self.sign = bit(7);
        self.allowed = bit(9);
        self.down = bit(10);
        self.over = bit(11);
    }

    fn holds(&self, which: u8) -> bool {
        let yes = match which >> 1 {
            0 => self.over,
            1 => self.carry != self.turned,
            2 => self.zero,
            3 => self.carry != self.turned || self.zero,
            4 => self.sign,
            5 => self.low.count_ones() % 2 == 0,
            6 => self.sign != self.over,
            _ => self.zero || self.sign != self.over,
        };
        yes != (which & 1 == 1)
    }

    #[inline]
    pub fn offset(&self, op: &Op) -> u16 {
        let mut at = op.away;
        if op.base != NONE {
            at = at.wrapping_add(self.r[op.base as usize] as u16);
        }
        if op.index != NONE {
            at = at.wrapping_add(self.r[op.index as usize] as u16);
        }
        at
    }

    #[inline]
    fn load(&self, at: usize, wide: u8) -> u32 {
        match wide {
            1 => self.ram[at] as u32,
            2 => u16::from_le_bytes([self.ram[at], self.ram[at + 1]]) as u32,
            _ => u32::from_le_bytes([self.ram[at], self.ram[at + 1], self.ram[at + 2], self.ram[at + 3]]),
        }
    }

    #[inline]
    fn get(&self, code: u8, at: usize, op: &Op, wide: u8) -> u32 {
        match code {
            MEMORY => self.load(at, wide),
            NUMBER => op.number & mask(wide),
            0..=7 => self.r[code as usize] & mask(wide),
            8..=15 => {
                let which = (code - BYTES) as usize;
                self.r[which & 3] >> ((which >> 2) * 8) & 0xFF
            }
            _ => self.s[(code - SEGMENTS) as usize] as u32,
        }
    }

    #[inline]
    fn rest(&self, code: u8, at: usize, wide: u8) -> f64 {
        if wide == 1 {
            return 0.0;
        }
        match code {
            MEMORY => self.real[at] as f64,
            0..=7 => self.d[code as usize] as f64,
            _ => 0.0,
        }
    }

    #[inline]
    fn table(&self, at: usize) -> Option<&Table> {
        self.tables.iter().find(|table| at >= table.from && at < table.after)
    }

    fn along(&self, table: &Table, op: &Op, at: usize, value: u32) -> (u32, f32) {
        let more: f32 = [op.base, op.index].iter().filter(|part| **part != NONE).map(|part| self.d[*part as usize]).sum();
        if op.wide != 2 || more == 0.0 {
            return (value, 0.0);
        }
        let (more, whole) = (more as f64, signed(value, 2) as f64);
        let exact = match table.curve {
            Curve::Sine { turn, one } => (((at - table.from) as f64 + more) / turn * std::f64::consts::TAU).sin() * one,
            Curve::Even => whole + (signed(self.load(at + 2, 2), 2) as f64 - whole) * more / 2.0,
        };
        let whole = if self.settled { exact.floor() } else { whole };
        (whole as i32 as u32 & 0xFFFF, known(exact - whole) as f32)
    }

    #[inline]
    fn store<W: Watch>(&mut self, at: usize, wide: u8, value: u32, real: f32, watch: &mut W, by: usize) {
        match wide {
            1 => {
                self.ram[at] = value as u8;
                self.real[at] = 0.0;
                self.real[at.wrapping_sub(1).min(REACH)] = 0.0;
            }
            2 => {
                self.ram[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
                self.real[at + 1] = 0.0;
                self.stain(at, real);
            }
            _ => {
                self.ram[at..at + 4].copy_from_slice(&value.to_le_bytes());
                self.real[at + 1..at + 4].fill(0.0);
                self.stain(at, real);
            }
        }
        if at >= self.window.0 && at < self.window.1 {
            watch.wrote(at, wide as usize, by);
        }
    }

    #[inline]
    fn set<W: Watch>(&mut self, code: u8, at: usize, wide: u8, value: u32, real: f32, watch: &mut W, by: usize) {
        match code {
            MEMORY => self.store(at, wide, value, real, watch, by),
            0..=7 => {
                let which = code as usize;
                self.r[which] = if wide == 4 { value } else { self.r[which] & 0xFFFF_0000 | value & 0xFFFF };
                self.d[which] = real;
            }
            8..=15 => {
                let which = (code - BYTES) as usize;
                let (register, by) = (which & 3, (which >> 2) * 8);
                self.r[register] = self.r[register] & !(0xFF << by) | (value & 0xFF) << by;
                self.d[register] = 0.0;
            }
            _ => self.segment((code - SEGMENTS) as usize, value as u16),
        }
    }

    fn told(&mut self, value: u32, wide: u8) {
        self.under = UNKNOWN;
        self.turned = false;
        let value = value & mask(wide);
        self.zero = value == 0;
        self.sign = value & top(wide) != 0;
        self.low = value as u8;
    }

    fn below(&mut self, value: u32, real: f64, wide: u8) {
        self.under = if wide == 2 { (value as f64 + real) / ONE_WORD } else { UNKNOWN };
    }

    fn judge(&mut self, value: u32, real: f64, wide: u8, [with_sign, without]: [i64; 2]) {
        if !self.settled || wide != 2 || (0.0..1.0).contains(&real) {
            return;
        }
        let more = real.floor() as i64;
        let value = (value as i64 + more) as u32 & mask(wide);
        self.zero = value == 0;
        self.sign = value & top(wide) != 0;
        self.low = value as u8;
        self.over = with_sign + more != (with_sign + more) as i16 as i64;
        self.turned = (0..=mask(wide) as i64).contains(&(without + more)) == self.carry;
    }

    fn normal(&self, value: u32, real: f64) -> (u32, f64) {
        if self.settled && !(0.0..1.0).contains(&real) { (self.whole(value, real, 2), known(real - real.floor())) } else { (value, real) }
    }

    fn whole(&self, value: u32, real: f64, wide: u8) -> u32 {
        if self.settled && wide == 2 { (value as i64 + real.floor() as i64) as u32 & mask(wide) } else { value }
    }

    fn plus(&mut self, a: u32, b: u32, more: bool, wide: u8) -> u32 {
        let sum = a as u64 + b as u64 + more as u64;
        let value = sum as u32 & mask(wide);
        self.carry = sum > mask(wide) as u64;
        self.over = (a ^ value) & (b ^ value) & top(wide) != 0;
        self.told(value, wide);
        value
    }

    fn minus(&mut self, a: u32, b: u32, more: bool, wide: u8) -> u32 {
        let value = a.wrapping_sub(b).wrapping_sub(more as u32) & mask(wide);
        self.carry = (a as u64) < b as u64 + more as u64;
        self.over = (a ^ b) & (a ^ value) & top(wide) != 0;
        self.told(value, wide);
        value
    }

    fn logic(&mut self, value: u32, wide: u8) -> u32 {
        self.carry = false;
        self.over = false;
        self.told(value, wide);
        value
    }

    fn push<W: Watch>(&mut self, value: u32, real: f32, wide: u8, watch: &mut W) {
        let sp = (self.r[SP] as u16).wrapping_sub(wide as u16);
        self.r[SP] = self.r[SP] & 0xFFFF_0000 | sp as u32;
        let at = (self.b[SS] + sp as u32) as usize;
        self.store(at, wide, value, real, watch, 0);
    }

    fn pop(&mut self, wide: u8) -> (u32, f32) {
        let sp = self.r[SP] as u16;
        let at = (self.b[SS] + sp as u32) as usize;
        self.r[SP] = self.r[SP] & 0xFFFF_0000 | sp.wrapping_add(wide as u16) as u32;
        (self.load(at, wide), self.real[at])
    }

    fn shifted(&mut self, op: &Op, a: u32, count: u32, da: f64) -> (u32, f32) {
        let wide = op.wide;
        let bits = wide as u32 * 8;
        let whole = mask(wide);
        let mut real = 0.0;
        let value = match op.does {
            Do::Shl => {
                let far = (a as u64) << count;
                self.carry = far >> bits & 1 == 1;
                let value = far as u32 & whole;
                self.over = (value & top(wide) != 0) != self.carry;
                real = da * (1u64 << count) as f64;
                self.told(value, wide);
                self.judge(value, real, wide, [signed(value, wide), value as i64]);
                self.turned = self.settled && wide == 2 && ((far as i64 + real.floor() as i64) >> bits & 1 == 1) != self.carry;
                self.below(value, real, if count == 1 { wide } else { 0 });
                value
            }
            Do::Shr | Do::Sar => {
                let (a, da) = if op.does == Do::Shr && wide == 2 { self.normal(a, da) } else { (a, da) };
                let from = if op.does == Do::Shr { a as i64 } else { signed(a, wide) };
                self.carry = from >> (count - 1) & 1 == 1;
                let value = (from >> count) as u32 & whole;
                self.over = op.does == Do::Shr && a & top(wide) != 0;
                let parts = (1u64 << count) as f64;
                let left = (da + (from & ((1i64 << count) - 1)) as f64) / parts;
                real = if da == 0.0 { left } else { known(left) };
                self.told(value, wide);
                self.judge(value, real, wide, [signed(value, wide), value as i64]);
                self.turned = false;
                value
            }
            Do::Rol | Do::Ror => {
                let count = count % bits;
                let left = if op.does == Do::Rol { count } else { (bits - count) % bits };
                let value = if left == 0 { a } else { (a << left | a >> (bits - left)) & whole };
                self.carry = if op.does == Do::Rol { value & 1 == 1 } else { value & top(wide) != 0 };
                self.over = (value & top(wide) != 0) != self.carry;
                value
            }
            _ => {
                let (mut value, under) = (a, self.under);
                for _ in 0..count % (bits + 1) {
                    let into = self.carry as u32;
                    if op.does == Do::Rcl {
                        self.carry = value & top(wide) != 0;
                        value = (value << 1 | into) & whole;
                    } else {
                        self.carry = value & 1 == 1;
                        value = value >> 1 | into << (bits - 1);
                    }
                }
                if count == 1 && op.does == Do::Rcl {
                    let into = (value & 1) as f64;
                    real = if da != 0.0 {
                        known(2.0 * da - into)
                    } else if under.is_finite() {
                        under
                    } else {
                        0.0
                    };
                    self.below(value, real, wide);
                } else if count == 1 {
                    let left = ((a & 1) as f64 + da) / 2.0;
                    real = if da == 0.0 { left } else { known(left) };
                    self.under = UNKNOWN;
                }
                self.over = (value & top(wide) != 0) != self.carry;
                value
            }
        };
        (value, real as f32)
    }

    fn text<W: Watch>(&mut self, op: &Op, watch: &mut W, by: usize) {
        let step = if self.down { (op.wide as u16).wrapping_neg() } else { op.wide as u16 };
        let bump = |r: &mut u32| *r = *r & 0xFFFF_0000 | (*r as u16).wrapping_add(step) as u32;
        let mut count = if op.again == 0 { 1 } else { self.r[CX] & 0xFFFF };
        while count > 0 {
            let from = (self.b[op.segment as usize] + (self.r[SI] & 0xFFFF)) as usize;
            let to = (self.b[ES] + (self.r[DI] & 0xFFFF)) as usize;
            let mut same = None;
            match op.does {
                Do::Movs => {
                    let (value, real) = (self.load(from, op.wide), self.real[from]);
                    let more = if op.wide == 4 { self.real[from + 2] } else { 0.0 };
                    self.store(to, op.wide, value, real, watch, by);
                    if more != 0.0 {
                        self.stain(to + 2, more);
                    }
                    bump(&mut self.r[SI]);
                    bump(&mut self.r[DI]);
                }
                Do::Stos => {
                    let value = self.r[AX] & mask(op.wide);
                    let real = if op.wide == 2 { self.d[AX] } else { 0.0 };
                    self.store(to, op.wide, value, real, watch, by);
                    bump(&mut self.r[DI]);
                }
                Do::Lods => {
                    let (value, real) = (self.load(from, op.wide), self.real[from]);
                    match op.wide {
                        1 => self.r[AX] = self.r[AX] & 0xFFFF_FF00 | value,
                        2 => self.r[AX] = self.r[AX] & 0xFFFF_0000 | value,
                        _ => self.r[AX] = value,
                    }
                    self.d[AX] = if op.wide == 1 { 0.0 } else { real };
                    bump(&mut self.r[SI]);
                }
                Do::Scas => {
                    let (a, b) = (self.r[AX] & mask(op.wide), self.load(to, op.wide));
                    self.minus(a, b, false, op.wide);
                    same = Some(self.zero);
                    bump(&mut self.r[DI]);
                }
                _ => {
                    let (a, b) = (self.load(from, op.wide), self.load(to, op.wide));
                    self.minus(a, b, false, op.wide);
                    same = Some(self.zero);
                    bump(&mut self.r[SI]);
                    bump(&mut self.r[DI]);
                }
            }
            count -= 1;
            if op.again != 0 {
                self.r[CX] = self.r[CX] & 0xFFFF_0000 | count;
                if same.is_some_and(|same| same != (op.again == 1)) {
                    break;
                }
            }
        }
    }

    fn times(&mut self, op: &Op, b: u32, db: f64) {
        let with_sign = op.does == Do::Imul;
        let value = |x: u32, wide: u8| if with_sign { signed(x, wide) } else { x as i64 };
        match op.wide {
            1 => {
                let p = value(self.r[AX] & 0xFF, 1) * value(b, 1);
                self.r[AX] = self.r[AX] & 0xFFFF_0000 | p as u32 & 0xFFFF;
                self.d[AX] = 0.0;
                self.carry = if with_sign { p != p as i8 as i64 } else { p > 0xFF };
            }
            2 => {
                let (mut a, mut da, mut b, mut db) = (self.r[AX] & 0xFFFF, self.d[AX] as f64, b, db);
                if !with_sign {
                    ((a, da), (b, db)) = (self.normal(a, da), self.normal(b, db));
                }
                let (x, y) = (value(a, 2), value(b, 2));
                let p = x * y;
                let dp = joined(da, db, x as f64 * db + y as f64 * da + da * db);
                let more = if self.settled && with_sign && op.far == 0 { dp.floor() } else { 0.0 };
                let (p, dp) = if more == 0.0 { (p, dp) } else { (p + more as i64, known(dp - more)) };
                let low = p as u32 & 0xFFFF;
                self.r[AX] = self.r[AX] & 0xFFFF_0000 | low;
                self.r[DX] = self.r[DX] & 0xFFFF_0000 | (p >> 16) as u32 & 0xFFFF;
                self.d[AX] = dp as f32;
                self.d[DX] = joined(low as f64, dp, (low as f64 + dp) / ONE_WORD) as f32;
                self.carry = if with_sign { p != p as i16 as i64 } else { p > 0xFFFF };
            }
            _ => {
                let p = if with_sign { (self.r[AX] as i32 as i64 * b as i32 as i64) as u64 } else { self.r[AX] as u64 * b as u64 };
                self.r[AX] = p as u32;
                self.r[DX] = (p >> 32) as u32;
                self.d[AX] = 0.0;
                self.d[DX] = 0.0;
                self.carry = p >> 32 != 0;
            }
        }
        self.over = self.carry;
        self.turned = false;
    }

    fn divided(&mut self, op: &Op, b: u32, db: f64) -> Result<(), String> {
        let with_sign = op.does == Do::Idiv;
        let bad = || Err("a division without an answer".to_string());
        let (b, db) = (self.whole(b, db, op.wide), if self.settled { db - db.floor() } else { db });
        let is_hair = self.settled && op.wide == 2 && db > LEAST;
        if b == 0 && !is_hair {
            return bad();
        }
        match op.wide {
            1 => {
                let n = if with_sign { signed(self.r[AX] & 0xFFFF, 2) } else { self.r[AX] as i64 & 0xFFFF };
                let b = if with_sign { signed(b, 1) } else { b as i64 };
                let (q, rest) = (n / b, n % b);
                if with_sign && q != q as i8 as i64 || !with_sign && q > 0xFF {
                    return bad();
                }
                self.r[AX] = self.r[AX] & 0xFFFF_0000 | (rest as u32 & 0xFF) << 8 | q as u32 & 0xFF;
                self.d[AX] = 0.0;
            }
            2 => {
                let (low, high) = (self.r[AX] & 0xFFFF, self.r[DX] & 0xFFFF);
                let long = high << 16 | low;
                let n = if with_sign { long as i32 as i64 } else { long as i64 };
                let by = if with_sign { signed(b, 2) } else { b as i64 };
                let (mut q, rest) = if by == 0 { (0, 0) } else { (n / by, n % by) };
                let mut is_bad = with_sign && q != q as i16 as i64 || !with_sign && q > 0xFFFF;
                let mut real = 0.0;
                if self.fine {
                    let (da, dd) = (self.d[AX] as f64, self.d[DX] as f64);
                    let dn = if dd == 0.0 { da } else { dd * ONE_WORD - low as f64 };
                    let whole = by as f64 + db;
                    let all = n as f64 + dn;
                    let exact = if self.settled && !with_sign { all.rem_euclid(TWO_WORDS) } else { all } / whole;
                    let is_sound = whole * by as f64 > 0.0 || whole.abs() > (by as f64).abs();
                    if self.settled {
                        q = exact.floor() as i64;
                        is_bad = with_sign && q != q as i16 as i64 || !with_sign && !(0..=0xFFFF).contains(&q);
                    }
                    if is_sound && exact.abs() < FAR_OFF {
                        real = known(exact - q as f64);
                    }
                }
                if is_bad {
                    return bad();
                }
                self.r[AX] = self.r[AX] & 0xFFFF_0000 | q as u32 & 0xFFFF;
                self.r[DX] = self.r[DX] & 0xFFFF_0000 | rest as u32 & 0xFFFF;
                self.d[AX] = real as f32;
                self.d[DX] = 0.0;
            }
            _ => {
                let long = (self.r[DX] as u64) << 32 | self.r[AX] as u64;
                let (q, rest) = if with_sign {
                    let (n, b) = (long as i64, b as i32 as i64);
                    let q = n.checked_div(b).ok_or("a division without an answer")?;
                    if q != q as i32 as i64 {
                        return bad();
                    }
                    (q as u32, (n % b) as u32)
                } else {
                    let q = long / b as u64;
                    if q > u32::MAX as u64 {
                        return bad();
                    }
                    (q as u32, (long % b as u64) as u32)
                };
                self.r[AX] = q;
                self.r[DX] = rest;
                self.d[AX] = 0.0;
                self.d[DX] = 0.0;
            }
        }
        Ok(())
    }

    fn refused<W: Watch>(&mut self, op: &Op, watch: &mut W) -> Option<()> {
        let (offset, segment) = (self.word(0), self.word(2));
        if segment == 0 {
            return None;
        }
        self.push(self.flags() as u32, 0.0, 2, watch);
        self.push(self.s[CS] as u32, 0.0, 2, watch);
        self.push(self.ip.wrapping_sub(op.len as u16) as u32, 0.0, 2, watch);
        self.allowed = false;
        self.d[AX] = 0.0;
        self.d[DX] = 0.0;
        self.segment(CS, segment);
        self.ip = offset;
        Some(())
    }

    fn learn(&mut self, at: usize) -> Result<u32, String> {
        let bytes = &self.ram[at..(at + 16).min(REACH)];
        let mut op = read(bytes, self.ip).ok_or_else(|| format!("an instruction this part does not know: {:02X?} at {at:05X}", &bytes[..bytes.len().min(8)]))?;
        let len = op.len;
        if matches!(op.does, Do::Jump | Do::Call | Do::When(_) | Do::Loop(_)) {
            op.number = (op.number as u16).wrapping_sub(self.ip.wrapping_add(len as u16)) as u32;
        }
        if op.does == Do::Not {
            op.far = self.is_upper(at + len as usize, self.ip.wrapping_add(len as u16), &op) as u16;
        }
        if op.does == Do::Cwd {
            op.far = self.is_lift(at + len as usize) as u16;
        }
        if op.does == Do::Imul {
            op.far = self.is_place(at + len as usize) as u16;
        }
        self.ops.push(op);
        self.seen.push((at as u32, len));
        let mut kept = [0u8; 16];
        kept[..len as usize].copy_from_slice(&self.ram[at..at + len as usize]);
        self.copy.extend_from_slice(&kept);
        Ok(self.ops.len() as u32)
    }

    fn is_upper(&self, mut at: usize, mut ip: u16, not: &Op) -> bool {
        for _ in 0..6 {
            let Some(next) = self.ram.get(at..at + 16).and_then(|bytes| read(bytes, ip)) else { return false };
            let same = next.to == not.to && next.from == NUMBER && (not.to != MEMORY || (next.base, next.index, next.away) == (not.base, not.index, not.away));
            match next.does {
                Do::Adc if same && next.number == 0 => return true,
                Do::Add if same => return false,
                _ => {}
            }
            at += next.len as usize;
            ip = ip.wrapping_add(next.len as u16);
        }
        false
    }

    fn is_place(&self, mut at: usize) -> bool {
        for _ in 0..6 {
            let Some(next) = self.ram.get(at..at + 16).and_then(|bytes| read(bytes, 0)) else { return false };
            match next.does {
                Do::Add | Do::Mov if next.from == AX as u8 && [SI as u8, DI as u8].contains(&next.to) => return true,
                Do::Mov if next.to == AX as u8 => return false,
                Do::Jump | Do::When(_) | Do::Loop(_) | Do::Call | Do::CallFar | Do::Ret | Do::RetFar => return false,
                _ => {}
            }
            at += next.len as usize;
        }
        false
    }

    fn is_lift(&self, mut at: usize) -> bool {
        [(Do::Mov, NEXT, HIGH), (Do::Mov, HIGH, LOW), (Do::Xor, LOW, LOW)].iter().all(|like| {
            let next = self.ram.get(at..at + 16).and_then(|bytes| read(bytes, 0));
            at += next.map_or(0, |next| next.len as usize);
            next.is_some_and(|next| (next.does, next.to, next.from) == *like)
        })
    }

    fn lift(&mut self) {
        let exact = std::mem::replace(&mut self.lifted, UNKNOWN);
        let now = (self.r[DX] << 16 | self.r[AX] & 0xFFFF) as i32;
        let whole = if self.settled { exact.floor() as i32 } else { now };
        let (low, high) = (whole as u32 & 0xFFFF, whole as u32 >> 16);
        self.r[AX] = self.r[AX] & 0xFFFF_0000 | low;
        self.r[DX] = self.r[DX] & 0xFFFF_0000 | high;
        let rest = known(exact - whole as f64);
        self.d[AX] = rest as f32;
        self.d[DX] = known((low as f64 + rest) / ONE_WORD) as f32;
    }

    fn leave(&mut self, far: bool) {
        let (ip, _) = self.pop(2);
        self.ip = ip as u16;
        if far {
            let (cs, _) = self.pop(2);
            self.segment(CS, cs as u16);
        }
    }

    pub fn call<W: Watch>(&mut self, segment: u16, offset: u16, most: u64, watch: &mut W) -> Result<(), String> {
        self.push(STACK_END as u32, 0.0, 2, watch);
        self.push(STACK_END as u32, 0.0, 2, watch);
        self.segment(CS, segment);
        self.ip = offset;
        self.run((STACK_END, STACK_END), most, watch)
    }

    pub fn run<W: Watch>(&mut self, until: (u16, u16), most: u64, watch: &mut W) -> Result<(), String> {
        let end = self.steps + most;
        loop {
            if (self.s[CS], self.ip) == until {
                return Ok(());
            }
            let at = self.here();
            let mut slot = self.index[at];
            if slot & HELD != 0 {
                let which = (slot & !HELD) as usize;
                match watch.at(which, self) {
                    Act::Go => {}
                    Act::Return => {
                        self.leave(false);
                        continue;
                    }
                    Act::ReturnFar => {
                        self.leave(true);
                        continue;
                    }
                    Act::Stop => return Ok(()),
                }
                slot = self.held[which].1;
                if slot == 0 {
                    slot = self.learn(at)?;
                    self.held[which].1 = slot;
                }
            } else if slot == 0 {
                slot = self.learn(at)?;
                self.index[at] = slot;
            }
            let op = self.ops[slot as usize - 1];
            self.steps += 1;
            if self.steps > end {
                return Err(format!("no end after {most} instructions, at {at:05X}"));
            }
            if W::TRACES {
                watch.about(&op, at, self);
            }
            self.one(&op, at, watch)?;
        }
    }

    #[inline]
    fn one<W: Watch>(&mut self, op: &Op, by: usize, watch: &mut W) -> Result<(), String> {
        let wide = op.wide;
        self.ip = self.ip.wrapping_add(op.len as u16);
        let place = if op.to == MEMORY || op.from == MEMORY { (self.b[op.segment as usize] + self.offset(op) as u32) as usize } else { 0 };
        match op.does {
            Do::Mov => {
                let value = self.get(op.from, place, op, wide);
                let (value, real) = match self.table(place).filter(|_| op.from == MEMORY) {
                    Some(table) => self.along(table, op, place, value),
                    None => (value, self.rest(op.from, place, wide) as f32),
                };
                self.set(op.to, place, wide, value, real, watch, by);
            }
            Do::Add => {
                let (a, b) = (self.get(op.to, place, op, wide), self.get(op.from, place, op, wide));
                let (da, db) = (self.rest(op.to, place, wide), self.rest(op.from, place, wide));
                let real = joined(da, db, da + db);
                let value = self.plus(a, b, false, wide);
                self.judge(value, real, wide, [signed(a, wide) + signed(b, wide), a as i64 + b as i64]);
                self.below(value, real, wide);
                self.set(op.to, place, wide, value, real as f32, watch, by);
            }
            Do::Sub => {
                let (a, b) = (self.get(op.to, place, op, wide), self.get(op.from, place, op, wide));
                let (da, db) = (self.rest(op.to, place, wide), self.rest(op.from, place, wide));
                let real = if op.to == op.from { 0.0 } else { joined(da, db, da - db) };
                let value = self.minus(a, b, false, wide);
                self.judge(value, real, wide, [signed(a, wide) - signed(b, wide), a as i64 - b as i64]);
                self.below(value, real, wide);
                self.set(op.to, place, wide, value, real as f32, watch, by);
            }
            Do::Adc | Do::Sbb => {
                let (a, b) = (self.get(op.to, place, op, wide), self.get(op.from, place, op, wide));
                let (da, db) = (self.rest(op.to, place, wide), self.rest(op.from, place, wide));
                let (carry, under) = (self.carry != (self.turned && op.to == op.from), self.under);
                let more = carry as i64;
                let (value, sum, sums) = if op.does == Do::Adc {
                    (self.plus(a, b, carry, wide), da + db - more as f64, [signed(a, wide) + signed(b, wide) + more, a as i64 + b as i64 + more])
                } else {
                    (self.minus(a, b, carry, wide), da - db + more as f64, [signed(a, wide) - signed(b, wide) - more, a as i64 - b as i64 - more])
                };
                let real = if op.from != NUMBER && op.from != op.to && (da == 0.0 || db == 0.0) && under.is_finite() {
                    under
                } else if op.does == Do::Sbb && op.from == op.to {
                    0.0
                } else {
                    joined(da, db, sum)
                };
                self.judge(value, real, wide, sums);
                self.below(value, real, wide);
                self.set(op.to, place, wide, value, real as f32, watch, by);
            }
            Do::Cmp => {
                let [a, b] = [op.to, op.from].map(|code| self.whole(self.get(code, place, op, wide), self.rest(code, place, wide), wide));
                self.minus(a, b, false, wide);
            }
            Do::Test => {
                let [a, b] = [op.to, op.from].map(|code| self.whole(self.get(code, place, op, wide), self.rest(code, place, wide), wide));
                self.logic(a & b, wide);
            }
            Do::And => {
                let (a, b) = (self.get(op.to, place, op, wide), self.get(op.from, place, op, wide));
                let real = if op.from == NUMBER && b & b.wrapping_add(1) == 0 || op.to == op.from {
                    self.rest(op.to, place, wide)
                } else if op.from == NUMBER && b & 1 == 0 && (b | 1) & (b | 1).wrapping_add(1) == 0 {
                    self.rest(op.to, place, wide) + (a & 1) as f64
                } else {
                    0.0
                };
                let [x, y] = [(a, op.to), (b, op.from)].map(|(value, code)| self.whole(value, self.rest(code, place, wide), wide));
                self.logic(x & y, wide);
                self.set(op.to, place, wide, a & b, real as f32, watch, by);
            }
            Do::Or => {
                let (a, b) = (self.get(op.to, place, op, wide), self.get(op.from, place, op, wide));
                let real = if op.to == op.from || b == 0 { self.rest(op.to, place, wide) } else { 0.0 };
                let [x, y] = [(a, op.to), (b, op.from)].map(|(value, code)| self.whole(value, self.rest(code, place, wide), wide));
                self.logic(x | y, wide);
                self.set(op.to, place, wide, if real == 0.0 && op.from != NUMBER { x | y } else { a | b }, real as f32, watch, by);
            }
            Do::Xor => {
                let (a, b) = (self.get(op.to, place, op, wide), self.get(op.from, place, op, wide));
                let [x, y] = [(a, op.to), (b, op.from)].map(|(value, code)| self.whole(value, self.rest(code, place, wide), wide));
                self.logic(x ^ y, wide);
                self.set(op.to, place, wide, a ^ b, 0.0, watch, by);
                if self.lifted.is_finite() && op.to == LOW {
                    self.lift();
                }
            }
            Do::Not => {
                let value = !self.get(op.to, place, op, wide) & mask(wide);
                let was = self.rest(op.to, place, wide);
                let real = if op.far == 1 && was != 0.0 { 1.0 - was } else { -was };
                self.set(op.to, place, wide, value, real as f32, watch, by);
            }
            Do::Neg => {
                let a = self.get(op.to, place, op, wide);
                let real = -self.rest(op.to, place, wide);
                let value = self.minus(0, a, false, wide);
                self.judge(value, real, wide, [-signed(a, wide), -(a as i64)]);
                self.set(op.to, place, wide, value, real as f32, watch, by);
            }
            Do::Inc | Do::Dec => {
                let a = self.get(op.to, place, op, wide);
                let real = self.rest(op.to, place, wide) as f32;
                let (carry, turned) = (self.carry, self.turned);
                let one = if op.does == Do::Inc { 1 } else { -1 };
                let value = if one > 0 { self.plus(a, 1, false, wide) } else { self.minus(a, 1, false, wide) };
                self.judge(value, real as f64, wide, [signed(a, wide) + one, a as i64 + one]);
                (self.carry, self.turned) = (carry, turned);
                self.set(op.to, place, wide, value, real, watch, by);
            }
            Do::Xchg => {
                let (a, b) = (self.get(op.to, place, op, wide), self.get(op.from, place, op, wide));
                let (da, db) = (self.rest(op.to, place, wide) as f32, self.rest(op.from, place, wide) as f32);
                self.set(op.to, place, wide, b, db, watch, by);
                self.set(op.from, place, wide, a, da, watch, by);
            }
            Do::Lea => {
                let mut real = 0.0;
                for part in [op.base, op.index] {
                    if part != NONE {
                        real += self.d[part as usize];
                    }
                }
                let value = self.offset(op) as u32;
                self.set(op.to, 0, wide, value, real, watch, by);
            }
            Do::LoadFar(which) => {
                let (offset, segment) = (self.load(place, 2), self.load(place + 2, 2));
                self.set(op.to, 0, 2, offset, 0.0, watch, by);
                self.segment(which as usize, segment as u16);
            }
            Do::Push => {
                let (value, real) = (self.get(op.to, place, op, wide), self.rest(op.to, place, wide) as f32);
                self.push(value, real, wide, watch);
            }
            Do::Pop => {
                let (value, real) = self.pop(wide);
                let place = if op.to == MEMORY && op.base == SP as u8 { (self.b[op.segment as usize] + self.offset(op) as u32) as usize } else { place };
                self.set(op.to, place, wide, value, real, watch, by);
            }
            Do::PushAll => {
                let was = self.r[SP];
                for which in 0..8 {
                    let value = if which == SP { was } else { self.r[which] };
                    self.push(value & 0xFFFF, self.d[which], 2, watch);
                }
            }
            Do::PopAll => {
                for which in (0..8).rev() {
                    let (value, real) = self.pop(2);
                    if which != SP {
                        self.set(which as u8, 0, 2, value, real, watch, by);
                    }
                }
            }
            Do::PushFlags => self.push(self.flags() as u32, 0.0, 2, watch),
            Do::PopFlags => {
                let (value, _) = self.pop(2);
                self.set_flags(value as u16);
            }
            Do::Mul | Do::Imul => {
                let (b, db) = (self.get(op.to, place, op, wide), self.rest(op.to, place, wide));
                self.times(op, b, db);
            }
            Do::ImulTo => {
                let (code, other) = if op.again == 1 { (op.from, NUMBER) } else { (op.to, op.from) };
                let (a, b) = (signed(self.get(code, place, op, wide), wide), signed(self.get(other, place, op, wide), wide));
                let (da, db) = (self.rest(code, place, wide), self.rest(other, place, wide));
                let p = a.wrapping_mul(b);
                self.carry = p != signed(p as u32 & mask(wide), wide);
                self.over = self.carry;
                let real = a as f64 * db + b as f64 * da + da * db;
                self.set(op.to, 0, wide, p as u32 & mask(wide), real as f32, watch, by);
            }
            Do::Div | Do::Idiv => {
                let (b, db) = (self.get(op.to, place, op, wide), self.rest(op.to, place, wide));
                if let Err(why) = self.divided(op, b, db) {
                    self.refused(op, watch).ok_or_else(|| format!("{why} at {by:05X}"))?;
                }
            }
            Do::Shl | Do::Shr | Do::Sar | Do::Rol | Do::Ror | Do::Rcl | Do::Rcr => {
                let count = self.get(op.from, place, op, 1) & 31;
                if count > 0 {
                    let (a, da) = (self.get(op.to, place, op, wide), self.rest(op.to, place, wide));
                    let (value, real) = self.shifted(op, a, count, da);
                    self.set(op.to, place, wide, value, real, watch, by);
                }
            }
            Do::Cbw => {
                self.r[AX] = self.r[AX] & 0xFFFF_0000 | self.r[AX] as u8 as i8 as u16 as u32;
                self.d[AX] = 0.0;
            }
            Do::Cwd => {
                let ax = self.r[AX] & 0xFFFF;
                self.r[DX] = self.r[DX] & 0xFFFF_0000 | if ax & 0x8000 != 0 { 0xFFFF } else { 0 };
                let da = self.d[AX] as f64;
                self.d[DX] = if da == 0.0 { 0.0 } else { known((ax as f64 + da) / ONE_WORD) as f32 };
                self.lifted = if op.far == 1 && da != 0.0 { (signed(ax, 2) as f64 + da) * ONE_BYTE } else { UNKNOWN };
            }
            Do::Cwde => {
                self.r[AX] = self.r[AX] as u16 as i16 as i32 as u32;
            }
            Do::Cdq => {
                self.r[DX] = if (self.r[AX] as i32) < 0 { u32::MAX } else { 0 };
                self.d[DX] = 0.0;
            }
            Do::Movzx | Do::Movsx => {
                let from = op.far as u8;
                let value = self.get(op.from, place, op, from);
                let value = if op.does == Do::Movzx { value } else { signed(value, from) as u32 & mask(wide) };
                self.set(op.to, 0, wide, value, 0.0, watch, by);
            }
            Do::Xlat => {
                let at = (self.b[op.segment as usize] + (self.r[BX] as u16).wrapping_add(self.r[AX] as u8 as u16) as u32) as usize;
                self.r[AX] = self.r[AX] & 0xFFFF_FF00 | self.ram[at] as u32;
                self.d[AX] = 0.0;
            }
            Do::Jump => self.ip = self.ip.wrapping_add(op.number as u16),
            Do::JumpBy => self.ip = self.get(op.to, place, op, 2) as u16,
            Do::JumpFar => {
                self.segment(CS, op.far);
                self.ip = op.number as u16;
            }
            Do::JumpFarBy => {
                let (ip, cs) = (self.load(place, 2), self.load(place + 2, 2));
                self.segment(CS, cs as u16);
                self.ip = ip as u16;
            }
            Do::Call => {
                self.push(self.ip as u32, 0.0, 2, watch);
                self.ip = self.ip.wrapping_add(op.number as u16);
            }
            Do::CallBy => {
                let to = self.get(op.to, place, op, 2);
                self.push(self.ip as u32, 0.0, 2, watch);
                self.ip = to as u16;
            }
            Do::CallFar => {
                self.push(self.s[CS] as u32, 0.0, 2, watch);
                self.push(self.ip as u32, 0.0, 2, watch);
                self.segment(CS, op.far);
                self.ip = op.number as u16;
            }
            Do::CallFarBy => {
                let (ip, cs) = (self.load(place, 2), self.load(place + 2, 2));
                self.push(self.s[CS] as u32, 0.0, 2, watch);
                self.push(self.ip as u32, 0.0, 2, watch);
                self.segment(CS, cs as u16);
                self.ip = ip as u16;
            }
            Do::Ret | Do::RetFar => {
                self.leave(op.does == Do::RetFar);
                if op.to == NUMBER {
                    self.r[SP] = self.r[SP] & 0xFFFF_0000 | (self.r[SP] as u16).wrapping_add(op.number as u16) as u32;
                }
            }
            Do::Back => {
                self.leave(true);
                let (flags, _) = self.pop(2);
                self.set_flags(flags as u16);
            }
            Do::When(which) => {
                if self.holds(which) {
                    self.ip = self.ip.wrapping_add(op.number as u16);
                }
            }
            Do::Loop(kind) => {
                let mut left = self.r[CX] as u16;
                if kind < 3 {
                    left = left.wrapping_sub(1);
                    self.r[CX] = self.r[CX] & 0xFFFF_0000 | left as u32;
                    self.d[CX] = 0.0;
                }
                let go = match kind {
                    0 => left != 0,
                    1 => left != 0 && self.zero,
                    2 => left != 0 && !self.zero,
                    _ => left == 0,
                };
                if go {
                    self.ip = self.ip.wrapping_add(op.number as u16);
                }
            }
            Do::Movs | Do::Stos | Do::Lods | Do::Scas | Do::Cmps => self.text(op, watch, by),
            Do::Clc => (self.carry, self.turned) = (false, false),
            Do::Stc => (self.carry, self.turned) = (true, false),
            Do::Cmc => self.carry = !self.carry,
            Do::Cld => self.down = false,
            Do::Std => self.down = true,
            Do::Cli => self.allowed = false,
            Do::Sti => self.allowed = true,
            Do::Sahf => {
                let kept = self.flags() & 0xFF00 | self.r[AX] as u16 >> 8;
                self.set_flags(kept);
            }
            Do::Lahf => {
                self.r[AX] = self.r[AX] & 0xFFFF_00FF | (self.flags() as u32 & 0xFF) << 8;
                self.d[AX] = 0.0;
            }
            Do::Nop => {}
        }
        Ok(())
    }
}
