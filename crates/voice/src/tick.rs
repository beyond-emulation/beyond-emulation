use std::path::Path;

const QUEUE: &str = "_ZL9pic_queue";
const TICK: &str = "_ZL15cmos_timereventm";
const ENTRY: usize = 48;
const HANDLER: usize = 24;
const NEXT: usize = 32;
const MOST: usize = 8192;
const TAIL: usize = 16;
const NUMBER: usize = 10;
const NEAR: f64 = 1.0;

pub type Moment = [u8; NUMBER];

#[derive(Clone, Copy)]
pub struct Tick {
    first: usize,
    handler: usize,
}

fn number(from: &[u8], at: usize, size: usize) -> Option<usize> {
    Some(from.get(at..at + size)?.iter().rev().fold(0, |sum, &byte| sum << 8 | byte as usize))
}

pub fn symbol(core: &[u8], name: &str) -> Option<(usize, usize)> {
    let (sections, count) = (number(core, 40, 8)?, number(core, 60, 2)?);
    let section = |i: usize| {
        let at = sections + i * 64;
        Some((number(core, at + 4, 4)?, number(core, at + 24, 8)?, number(core, at + 32, 8)?, number(core, at + 40, 4)?))
    };
    let (_, from, size, texts) = (0..count).filter_map(section).find(|section| section.0 == 2)?;
    let text = section(texts)?.1;
    (from..from + size).step_by(24).find_map(|at| {
        let named = text + number(core, at, 4)?;
        let end = named + name.len();
        (core.get(named..end)? == name.as_bytes() && core.get(end) == Some(&0)).then(|| Some((number(core, at + 8, 8)?, number(core, at + 16, 8)?)))?
    })
}

pub fn plain(moment: &Moment) -> f64 {
    let whole = u64::from_le_bytes(moment[..8].try_into().unwrap_or_default()) as f64;
    let sign = u16::from_le_bytes([moment[8], moment[9]]);
    let size = whole * 2f64.powi((sign & 0x7FFF) as i32 - 16383 - 63);
    if sign & 0x8000 != 0 { -size } else { size }
}

impl Tick {
    pub fn of(core: &Path) -> Option<Tick> {
        let core = std::fs::read(core).ok()?;
        let (queue, size) = symbol(&core, QUEUE)?;
        let (handler, _) = symbol(&core, TICK)?;
        (size == ENTRY * MOST + TAIL).then_some(Tick { first: queue + size - 8, handler })
    }

    fn entry(self) -> Option<usize> {
        let read = |at: usize| unsafe { std::ptr::read_volatile(at as *const usize) };
        let mut entry = read(self.first);
        for _ in 0..MOST {
            if entry == 0 {
                return None;
            }
            if read(entry + HANDLER) == self.handler {
                return Some(entry);
            }
            entry = read(entry + NEXT);
        }
        None
    }

    pub fn next(self) -> Option<Moment> {
        self.entry().map(|at| unsafe { std::ptr::read_volatile(at as *const Moment) })
    }

    pub fn agree(self, wanted: &Moment) -> bool {
        let Some(at) = self.entry() else { return false };
        let ours = unsafe { std::ptr::read_volatile(at as *const Moment) };
        let set = ours != *wanted && (plain(&ours) - plain(wanted)).abs() < NEAR;
        if set {
            unsafe { std::ptr::write_volatile(at as *mut Moment, *wanted) };
        }
        set
    }
}
