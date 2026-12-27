use crate::check::{Fault, SCREEN};
use crate::tape::{Memory, Tape};
use session::{area_of, kind_of, Area, Kind, Raw};
use std::collections::HashMap;

const DOS: u8 = 0x21;
const PREFIXES: [u8; 6] = [0x26, 0x2E, 0x36, 0x3E, 0x66, 0x67];
const REPEATS: [u8; 2] = [0xF2, 0xF3];
const MOVES_AND_STORES: [u8; 4] = [0xA4, 0xA5, 0xAA, 0xAB];

pub enum Act {
    Keep,
    Drop,
    Instead(Raw),
}

pub struct Planter<'a> {
    tape: &'a Tape,
    fault: Fault,
    from: u64,
    repeated: Option<u32>,
    stored: Option<(u32, u32)>,
    pub planted: Option<u64>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Left {
    pub out: u64,
    pub caught: u64,
    pub same: u64,
    pub unread: u64,
}

pub struct LeftOut {
    every: u64,
    seen: u64,
    lies: HashMap<(bool, u32), (usize, u8)>,
    open: HashMap<usize, u32>,
    pub left: Left,
}

fn there<'a>(memory: &'a Memory, raw: &Raw) -> Option<&'a [u8]> {
    let area = match area_of(raw) {
        Area::Memory if !SCREEN.contains(&raw.at) => &memory.ram,
        Area::Picture => &memory.picture,
        _ => return None,
    };
    area.get(raw.at as usize..raw.at as usize + (raw.meta >> 6 & 7) as usize)
}

fn changes(memory: &Memory, raw: &Raw) -> bool {
    kind_of(raw) == Kind::Write && there(memory, raw).is_some_and(|there| *there != raw.value.to_le_bytes()[..there.len()])
}

impl<'a> Planter<'a> {
    pub fn new(tape: &'a Tape, fault: Fault) -> Planter<'a> {
        let from = if fault == Fault::ServiceWritesDropped { 0 } else { tape.about().events / 2 };
        Planter { tape, fault, from, repeated: None, stored: None, planted: None }
    }

    fn repeats(&self, raw: &Raw, memory: &Memory) -> bool {
        let at = self.tape.doers()[raw.by as usize].address as usize;
        let Some(code) = memory.ram.get(at..at + 8) else { return false };
        let mut code = code.iter().filter(|byte| !PREFIXES.contains(byte));
        code.next().is_some_and(|byte| REPEATS.contains(byte)) && code.next().is_some_and(|byte| MOVES_AND_STORES.contains(byte))
    }

    pub fn act(&mut self, events: &[Raw], which: usize, number: u64, memory: &Memory) -> Act {
        let raw = &events[which];
        let kind = kind_of(raw);
        let is_a_habit = matches!(self.fault, Fault::RepeatsOnce | Fault::ServiceWritesDropped);
        if number < self.from || self.planted.is_some() && !is_a_habit {
            return Act::Keep;
        }
        let next = events.get(which + 1);
        let act = match self.fault {
            Fault::WriteDropped if changes(memory, raw) => Act::Drop,
            Fault::SecondByteDropped => {
                let second = Raw { at: raw.at + 1, value: raw.value >> 8, meta: raw.meta & !(7 << 6) | 1 << 6, ..*raw };
                if raw.meta >> 6 & 7 != 2 || !changes(memory, &second) {
                    return Act::Keep;
                }
                Act::Instead(Raw { value: raw.value & 0xFF, meta: raw.meta & !(7 << 6) | 1 << 6, ..*raw })
            }
            Fault::RepeatsOnce if kind == Kind::Write => {
                let before = self.stored.replace((raw.by, raw.at));
                let bytes = raw.meta >> 6 & 7;
                let goes_on = before.is_some_and(|(by, at)| by == raw.by && raw.at.abs_diff(at) == bytes);
                let is_it = || self.repeated.map_or_else(|| changes(memory, raw) && self.repeats(raw, memory), |by| by == raw.by);
                if !goes_on || !is_it() {
                    return Act::Keep;
                }
                self.repeated = Some(raw.by);
                Act::Drop
            }
            Fault::ServiceWritesDropped if kind == Kind::Write => {
                let service = self.tape.doers()[raw.by as usize].service;
                let is_dos = service.is_some_and(|service| service.number == DOS && !service.hardware);
                if !is_dos || self.planted.is_none() && !changes(memory, raw) {
                    return Act::Keep;
                }
                Act::Drop
            }
            Fault::StackWriteDropped if changes(memory, raw) => {
                if !next.is_some_and(|next| kind_of(next) == Kind::Enter && next.value == raw.at && next.by == raw.by) {
                    return Act::Keep;
                }
                Act::Drop
            }
            Fault::ReadAfterWrite if kind == Kind::Read && there(memory, raw).is_some() => {
                let bytes = 0x3F << 4;
                let after = next.filter(|next| kind_of(next) == Kind::Write && (next.by, next.at, next.meta & bytes) == (raw.by, raw.at, raw.meta & bytes) && next.value != raw.value);
                let Some(after) = after else { return Act::Keep };
                Act::Instead(Raw { value: after.value, ..*raw })
            }
            _ => return Act::Keep,
        };
        self.planted.get_or_insert(number);
        act
    }
}

impl LeftOut {
    pub fn new(writes: u64, how_many: u64) -> LeftOut {
        LeftOut { every: (writes / how_many.max(1)).max(1), seen: 0, lies: HashMap::new(), open: HashMap::new(), left: Left::default() }
    }

    fn close(&mut self, which: usize, caught: bool) {
        self.lies.retain(|_, lie| lie.0 != which);
        self.open.remove(&which);
        if caught {
            self.left.caught += 1;
        } else {
            self.left.unread += 1;
        }
    }

    pub fn see(&mut self, raw: &Raw, memory: &Memory) {
        let kind = kind_of(raw);
        if !matches!(kind, Kind::Read | Kind::Write) {
            return;
        }
        let Some(old) = there(memory, raw) else { return };
        let picture = area_of(raw) == Area::Picture;
        let places = (raw.at..raw.at + old.len() as u32).map(|at| (picture, at));
        if kind == Kind::Read {
            if !self.lies.is_empty() {
                let caught: Vec<usize> = places.filter_map(|place| Some(self.lies.get(&place)?.0)).collect();
                caught.into_iter().for_each(|which| if self.open.contains_key(&which) { self.close(which, true) });
            }
            return;
        }
        let over: Vec<usize> = if self.lies.is_empty() { Vec::new() } else { places.clone().filter_map(|place| Some(self.lies.remove(&place)?.0)).collect() };
        for which in over {
            let left = self.open.get_mut(&which).map(|left| {
                *left -= 1;
                *left
            });
            if left == Some(0) {
                self.close(which, false);
            }
        }
        self.seen += 1;
        if self.seen % self.every != 0 {
            return;
        }
        let which = self.left.out as usize;
        self.left.out += 1;
        let mut wrong = 0;
        for ((place, new), old) in places.zip(raw.value.to_le_bytes()).zip(old) {
            if new != *old {
                self.lies.insert(place, (which, *old));
                wrong += 1;
            }
        }
        if wrong == 0 {
            self.left.same += 1;
        } else {
            self.open.insert(which, wrong);
        }
    }

    pub fn end(&mut self) -> Left {
        self.left.caught += self.open.len() as u64;
        self.open.clear();
        self.left
    }
}
