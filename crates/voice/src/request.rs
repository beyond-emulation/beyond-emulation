use crate::mind::{Given, Mind, Need};
use session::{Regs, CS, DS, EAX, EBP, EBX, ECX, EDI, EDX, ES, ESI, ESP, FLAGS, SS};

pub const ORDER: [usize; 12] = [EAX, ECX, EDX, EBX, ESP, EBP, ESI, EDI, ES, CS, SS, DS];
pub const REGISTERS: [&str; 14] = ["ax", "cx", "dx", "bx", "sp", "bp", "si", "di", "es", "cs", "ss", "ds", "cf", "zf"];
pub const PLACES: [usize; 3] = [4, 9, 10];
const CARRY: u32 = 1;
const ZERO: u32 = 0x40;
const DOS: u8 = 0x21;
const MOUSE: u8 = 0x33;
const SCREEN: u8 = 0x10;
const KEYBOARD: u16 = 0x60;
const LOW_COUNTS: [u8; 8] = [0x25, 0x35, 0x3D, 0x42, 0x43, 0x44, 0x4B, 0x57];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum To {
    Service(u8),
    Near(u16),
    Far(u16, u16),
    OldClock,
    Port(u16),
}

#[derive(Clone, Default, Debug)]
pub struct Request {
    pub half: bool,
    pub done: usize,
    pub file: Vec<u8>,
}

pub fn code(need: &Need) -> u8 {
    match need {
        Need::Key => 1,
        Need::KeyCode => 2,
        Need::Clicks(_) => 3,
        Need::Mouse => 4,
        Need::PlaceMouse(..) => 5,
        Need::Call { .. } => 6,
        Need::Mode(_) => 7,
        Need::Page(_) => 12,
        Need::Cursor { .. } => 13,
        Need::CursorRows(..) => 14,
        Need::Pointer { .. } => 15,
        Need::Dos => 8,
        Need::Write { .. } => 9,
        Need::Read { .. } => 10,
        Need::SystemTick => 11,
        _ => 0,
    }
}

pub fn named(need: &Need) -> String {
    match need {
        Need::Write { handle, bytes } => format!("a file write of {} bytes to {handle}", bytes.len()),
        Need::Call { segment, offset, .. } => format!("a call of {segment:04X}:{offset:04X}"),
        other => format!("{other:?}"),
    }
}

pub fn masks(dots: &[u8]) -> Vec<u8> {
    let half = |bit: u8| dots.chunks(16).flat_map(move |row| row.iter().fold(0u16, |word, dot| word << 1 | (dot >> bit & 1) as u16).to_le_bytes());
    half(1).chain(half(0)).collect()
}

pub fn into_mind(regs: &Regs, mind: &mut Mind) {
    for (to, from) in mind.registers.iter_mut().zip(ORDER) {
        *to = regs[from] as u16;
    }
    mind.flags = [regs[FLAGS] & CARRY != 0, regs[FLAGS] & ZERO != 0];
}

pub fn out_of_mind(mind: &Mind, regs: &mut Regs) {
    for (which, to) in ORDER.into_iter().enumerate().filter(|one| !PLACES.contains(&one.0)) {
        regs[to] = regs[to] & 0xFFFF_0000 | mind.registers[which] as u32;
    }
    regs[FLAGS] = regs[FLAGS] & !(CARRY | ZERO) | if mind.flags[0] { CARRY } else { 0 } | if mind.flags[1] { ZERO } else { 0 };
}

pub fn low(regs: &mut Regs, which: usize, value: u16) {
    regs[which] = regs[which] & 0xFFFF_0000 | value as u32;
}

pub fn dos_differs(wanted: &[u16; 12], regs: &Regs) -> Vec<&'static str> {
    let function = (regs[EAX] >> 8) as u8;
    let mask = |which: usize| match (function, which) {
        (0x0E, 2) => 0xFF,
        (0x25 | 0x3D | 0x41 | 0x43 | 0x09, 2 | 11) | (0x3E | 0x44, 3) | (0x3F | 0x40, 1 | 2 | 3 | 11) | (0x48, 3) | (0x4A | 0x49, 3 | 8) => 0xFFFF,
        (_, 0) if LOW_COUNTS.contains(&function) => 0xFFFF,
        _ => 0,
    };
    (0..12).filter(|&which| (wanted[which] ^ regs[ORDER[which]] as u16) & mask(which) != 0).map(|which| REGISTERS[which]).collect()
}

pub fn empty(given: &Given) -> bool {
    matches!(given, Given::Key(None) | Given::Clicks { count: 0, .. } | Given::Mouse { .. })
}

impl Request {
    pub fn next(&self, need: &Need, mind: &Mind, regs: &mut Regs, buffer: (u16, u16), most: usize) -> Option<To> {
        out_of_mind(mind, regs);
        Some(match need {
            Need::Key => {
                low(regs, EAX, 0x0600);
                low(regs, EDX, regs[EDX] as u16 | 0xFF);
                To::Service(DOS)
            }
            Need::KeyCode => To::Port(KEYBOARD),
            Need::Clicks(button) => {
                low(regs, EAX, 5);
                low(regs, EBX, *button);
                To::Service(MOUSE)
            }
            Need::Mouse => {
                low(regs, EAX, 3);
                To::Service(MOUSE)
            }
            Need::PlaceMouse(x, y) => {
                low(regs, EAX, 4);
                low(regs, ECX, *x as u16);
                low(regs, EDX, *y as u16);
                To::Service(MOUSE)
            }
            Need::Pointer { x, y, .. } => {
                low(regs, EAX, 9);
                low(regs, EBX, *x as u16);
                low(regs, ECX, *y as u16);
                low(regs, EDX, buffer.1);
                regs[ES] = buffer.0 as u32;
                To::Service(MOUSE)
            }
            Need::Mode(mode) => {
                low(regs, EAX, *mode as u16);
                To::Service(SCREEN)
            }
            Need::Page(page) => {
                low(regs, EAX, 0x0500 | *page as u16);
                To::Service(SCREEN)
            }
            Need::Cursor { page, x, y } => {
                low(regs, EAX, 0x0200);
                low(regs, EBX, regs[EBX] as u16 & 0xFF | (*page as u16) << 8);
                low(regs, EDX, u16::from_be_bytes([*y, *x]));
                To::Service(SCREEN)
            }
            Need::CursorRows(first, last) => {
                low(regs, EAX, 0x0100);
                low(regs, ECX, u16::from_be_bytes([*first, *last]));
                To::Service(SCREEN)
            }
            Need::Dos => To::Service(DOS),
            Need::Write { handle, .. } | Need::Read { handle, .. } => {
                low(regs, EAX, if matches!(need, Need::Write { .. }) { 0x4000 } else { 0x3F00 });
                low(regs, EBX, *handle);
                low(regs, ECX, most as u16);
                regs[DS] = buffer.0 as u32;
                low(regs, EDX, buffer.1);
                To::Service(DOS)
            }
            Need::Call { offset, far: false, .. } => To::Near(*offset),
            Need::Call { segment, offset, far: true } => To::Far(*segment, *offset),
            Need::SystemTick => To::OldClock,
            _ => return None,
        })
    }

    pub fn answered(&mut self, need: &Need, mind: &mut Mind, before: &Regs, after: &Regs, read: &dyn Fn(usize, usize) -> Vec<u8>) -> Option<Given> {
        let (ax, bx, cx, dx) = (after[EAX] as u16, after[EBX] as u16, after[ECX] as u16, after[EDX] as u16);
        let given = match need {
            Need::Key => match (after[FLAGS] & ZERO != 0, ax as u8, self.half) {
                (true, ..) => Given::Key(None),
                (_, scan, true) => Given::Key(Some((0, scan))),
                (_, 0, false) => {
                    self.half = true;
                    return None;
                }
                (_, ascii, false) => Given::Key(Some((ascii, 0))),
            },
            Need::KeyCode => Given::Number((ax & 0xFF) as f64),
            Need::Clicks(_) => Given::Clicks { buttons: ax, count: bx, x: cx, y: dx },
            Need::Mouse => Given::Mouse { buttons: bx, x: cx, y: dx },
            Need::Write { bytes, .. } => {
                self.done += ax as usize;
                if self.done < bytes.len() && ax == before[ECX] as u16 && ax > 0 {
                    return None;
                }
                Given::Number(self.done as f64)
            }
            Need::Read { count, .. } => {
                let at = before[DS] as usize * 16 + before[EDX] as u16 as usize;
                self.file.extend(read(at, ax as usize));
                if self.file.len() < *count as usize && ax == before[ECX] as u16 && ax > 0 {
                    return None;
                }
                Given::Bytes(std::mem::take(&mut self.file))
            }
            Need::Call { .. } | Need::Dos => {
                for (which, from) in ORDER.into_iter().enumerate().filter(|one| !PLACES.contains(&one.0)) {
                    if before[from] as u16 != after[from] as u16 {
                        mind.registers[which] = after[from] as u16;
                    }
                }
                mind.flags = [after[FLAGS] & CARRY != 0, after[FLAGS] & ZERO != 0];
                Given::Nothing
            }
            _ => Given::Nothing,
        };
        *self = Request::default();
        Some(given)
    }
}

pub fn stack_of(regs: &Regs) -> (u16, u16) {
    (regs[SS] as u16, regs[ESP] as u16)
}
