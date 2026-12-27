use session::{area_of, kind_of, Area, At, Doer, Heard, Kind, Raw};
use std::collections::HashMap;

pub const CUTS: [&str; 2] = ["pass", "look"];
pub const AREAS: [&str; 2] = ["memory", "picture"];
pub const MINS: usize = 4;
pub const BY_SERVICE: u8 = 1;
pub const BY_GAME: u8 = 2;
pub const BY_MACHINE: u8 = 4;
pub const BY_OURS: u8 = 8;
pub const MANY_WRITERS: u8 = 16;
pub const IN_INTERRUPT: u8 = 32;
pub const OUTSIDE: u8 = 64;
const WORLD: u8 = BY_MACHINE | IN_INTERRUPT;
const KEY: u64 = 1;
const PORT: u64 = 2;
const MEMORY: u64 = 3;
const MOST_SEEN: usize = 256;
pub const NO_MIN: u32 = u32::MAX;
const SCREEN: std::ops::Range<u32> = 0xA0000..0xC0000;
const DEEPEST: usize = 4096;
const ONE_STACK: u32 = 0x1_0000;
const LONGEST_INSIDE: u64 = 4_000_000;

#[derive(Clone, Copy)]
pub struct Cell {
    pub wrote: u32,
    pub by: u32,
    pub carries: u32,
    pub changes: u32,
    pub writers: [u32; 2],
    pub mins: [u32; MINS],
    pub last: u8,
    pub class: u8,
    pub flags: u8,
    pub fresh: bool,
}

const EMPTY: Cell = Cell { wrote: 0, by: 0, carries: 0, changes: 0, writers: [u32::MAX; 2], mins: [NO_MIN; MINS], last: 0, class: 0, flags: 0, fresh: false };

pub fn mix(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^ x >> 16
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Plant {
    None,
    Forget(u32),
}

pub struct Ledger {
    pub cells: [Vec<Cell>; 2],
    pub step: u32,
    pub plant: Plant,
}

impl Ledger {
    pub fn new(ram: &[u8]) -> Ledger {
        let memory = ram.iter().map(|&value| Cell { last: value, ..EMPTY }).collect();
        Ledger { cells: [memory, Vec::new()], step: 0, plant: Plant::None }
    }

    fn cell(&mut self, area: usize, at: usize) -> &mut Cell {
        let cells = &mut self.cells[area];
        if at >= cells.len() {
            cells.resize(at + 1, EMPTY);
        }
        &mut cells[at]
    }

    pub fn write(&mut self, area: usize, at: usize, by: u32, class: u8) {
        let step = self.step;
        let cell = self.cell(area, at);
        cell.wrote = step + 1;
        cell.by = by;
        cell.class = class;
        cell.flags |= class & OUTSIDE;
        cell.fresh = true;
    }

    pub fn own(&self) -> impl Iterator<Item = usize> + '_ {
        self.cells[0].iter().enumerate().filter(|(_, cell)| cell.flags & OUTSIDE != 0).map(|(at, _)| at)
    }

    pub fn read(&mut self, area: usize, at: usize, value: u8, time: u32) {
        let step = self.step;
        if self.plant == Plant::Forget(at as u32) && area == 0 {
            return;
        }
        let cell = self.cell(area, at);
        if !cell.fresh || cell.wrote == 0 || cell.wrote > step {
            return;
        }
        cell.fresh = false;
        cell.carries += 1;
        cell.flags |= cell.class;
        if !cell.writers.contains(&cell.by) {
            match cell.writers.iter().position(|&one| one == u32::MAX) {
                Some(free) => cell.writers[free] = cell.by,
                None => cell.flags |= MANY_WRITERS,
            }
        }
        if value != cell.last {
            cell.last = value;
            cell.changes += 1;
            for (seed, min) in cell.mins.iter_mut().enumerate() {
                *min = (*min).min(mix(time ^ (seed as u32).wrapping_mul(0x9E37_79B9)));
            }
        }
    }

    pub fn carried(&self, area: usize) -> impl Iterator<Item = (usize, &Cell)> {
        self.cells[area].iter().enumerate().filter(|(_, cell)| cell.carries > 0)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Chain {
    pub looks: u64,
    pub cuts: u64,
    pub top: u32,
    pub depth: u32,
    pub what: u64,
    pub at: u32,
}

pub struct Tracker {
    pub ledgers: Vec<Ledger>,
    pub doers: Vec<Doer>,
    classes: Vec<u8>,
    stack: Vec<(u32, u32)>,
    seen: Vec<u64>,
    look: Option<u64>,
    pub looks: u64,
    pub chains: HashMap<u64, Chain>,
    pub events: u64,
    pub accesses: u64,
    inside: u32,
    since: u64,
    key: u32,
    at: At,
}

pub fn class_of(doer: &Doer) -> u8 {
    match (&doer.change, &doer.service) {
        (Some(_), _) => BY_OURS,
        (None, Some(service)) if service.hardware => BY_MACHINE,
        (None, Some(_)) => BY_SERVICE,
        (None, None) => BY_GAME,
    }
}

impl Tracker {
    pub fn new(ram: &[u8], play: u32) -> Tracker {
        Tracker {
            ledgers: CUTS.iter().map(|_| Ledger::new(ram)).collect(),
            doers: Vec::new(),
            classes: Vec::new(),
            stack: Vec::new(),
            seen: Vec::new(),
            look: None,
            looks: 0,
            chains: HashMap::new(),
            events: 0,
            accesses: 0,
            inside: 0,
            since: 0,
            key: play << 20,
            at: At::default(),
        }
    }

    fn signature(&self) -> u64 {
        self.stack.iter().fold(0xCBF2_9CE4_8422_2325u64, |sum, frame| (sum ^ frame.0 as u64).wrapping_mul(0x100_0000_01B3))
    }

    fn looked(&mut self, what: u64, at: u32) {
        let signature = (self.signature() ^ what << 56 ^ at as u64).wrapping_mul(0x100_0000_01B3);
        let again = self.seen.contains(&signature);
        let chain = self.chains.entry(signature).or_default();
        chain.looks += 1;
        chain.top = self.stack.last().map_or(0, |frame| frame.0);
        chain.depth = self.stack.len() as u32;
        chain.what = what;
        chain.at = at;
        if again || self.seen.len() >= MOST_SEEN {
            chain.cuts += 1;
            self.seen.clear();
            self.ledgers[0].step += 1;
        }
        self.seen.push(signature);
        if what == KEY {
            self.looks += 1;
            self.ledgers[1].step += 1;
        }
    }

    pub fn see(&mut self, step: u64, ms: u64, raw: &Raw) {
        if self.look != Some(step) {
            for _ in 0..self.look.map_or(0, |before| step.saturating_sub(before).min(1 << 20)) {
                self.looked(KEY, 0);
            }
            self.look = Some(step);
        }
        self.events += 1;
        let kind = kind_of(raw);
        match kind {
            Kind::Enter => {
                while self.stack.last().is_some_and(|frame| frame.1 <= raw.value && raw.value - frame.1 < ONE_STACK) {
                    self.stack.pop();
                }
                if self.stack.len() >= DEEPEST {
                    self.stack.drain(..DEEPEST / 2);
                }
                self.stack.push((raw.at, raw.value));
            }
            Kind::Leave => {
                if let Some(frame) = self.stack.iter().rposition(|frame| frame.1 == raw.value) {
                    self.stack.truncate(frame);
                }
            }
            Kind::Call | Kind::Back => {
                if self.classes.get(raw.by as usize).is_some_and(|class| class & BY_MACHINE != 0) {
                    self.inside = if kind == Kind::Call { self.inside + 1 } else { self.inside.saturating_sub(1) };
                    self.since = self.events;
                }
            }
            Kind::In => {
                if self.inside == 0 {
                    self.looked(PORT, raw.at);
                }
            }
            Kind::Read | Kind::Write => {
                let area = match area_of(raw) {
                    Area::Memory if !SCREEN.contains(&raw.at) => 0,
                    Area::Picture => 1,
                    _ => return,
                };
                self.accesses += 1;
                if self.inside > 0 && self.events - self.since > LONGEST_INSIDE {
                    self.inside = 0;
                }
                let bytes = (raw.meta >> 6 & 7) as usize;
                let time = self.key | (ms / 1000) as u32 & 0xF_FFFF;
                let mut class = self.classes.get(raw.by as usize).copied().unwrap_or(BY_GAME);
                if self.inside > 0 {
                    class |= IN_INTERRUPT;
                } else if kind == Kind::Read && area == 0 && self.ledgers[0].cells[0].get(raw.at as usize).is_some_and(|cell| cell.wrote != 0 && cell.class & WORLD != 0) {
                    self.looked(MEMORY, raw.at);
                } else if kind == Kind::Write && class & (BY_MACHINE | BY_OURS) == 0 {
                    class |= OUTSIDE;
                }
                for ledger in self.ledgers.iter_mut() {
                    for byte in 0..bytes {
                        let at = raw.at as usize + byte;
                        if kind == Kind::Write {
                            ledger.write(area, at, raw.by, class);
                        } else {
                            ledger.read(area, at, (raw.value >> (8 * byte)) as u8, time);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub fn hear(&mut self, batch: &Heard) {
        if batch.who.doers.len() > self.doers.len() {
            let known = self.doers.len();
            self.doers.extend(batch.who.doers[known..].iter().cloned());
            self.classes = self.doers.iter().map(class_of).collect();
        }
        let mut at = self.at;
        batch.walk(&mut at, |at, raw| self.see(at.step, at.ms, raw));
        self.at = at;
    }

    pub fn doer(&self, by: u32) -> String {
        match self.doers.get(by as usize) {
            None => "?".into(),
            Some(doer) => {
                let place = doer.place.as_ref().map_or("-".to_string(), |place| place.to_string());
                match (&doer.change, &doer.service) {
                    (Some(change), _) => format!("change:{change}"),
                    (None, Some(service)) if service.hardware => format!("machine:{:02X}", service.number),
                    (None, Some(service)) => format!("{place}:int{:02X}/{:02X}", service.number, service.function),
                    (None, None) => place,
                }
            }
        }
    }
}

fn raw(kind: Kind, area: Area, at: u32, bytes: u32, value: u32) -> Raw {
    Raw { at, value, by: 2, meta: kind as u32 | (area as u32) << 4 | bytes << 6 }
}

pub fn planted() -> Result<(), String> {
    let ram = vec![0u8; 16];
    let mut tracker = Tracker::new(&ram, 0);
    let mut step = 0;
    let feed = |tracker: &mut Tracker, step: u64, kind, at, bytes, value| tracker.see(step, 0, &raw(kind, Area::Memory, at, bytes, value));
    feed(&mut tracker, step, Kind::Write, 1, 2, 0x0201);
    feed(&mut tracker, step, Kind::Read, 1, 1, 0x01);
    feed(&mut tracker, step, Kind::Write, 3, 1, 7);
    step += 1;
    feed(&mut tracker, step, Kind::Write, 3, 1, 8);
    feed(&mut tracker, step, Kind::Read, 2, 2, 0x0802);
    feed(&mut tracker, step, Kind::Read, 5, 1, 0);
    step += 1;
    feed(&mut tracker, step, Kind::Read, 3, 1, 8);
    feed(&mut tracker, step, Kind::Read, 3, 1, 8);
    feed(&mut tracker, step, Kind::Read, 0xA0000, 1, 8);
    let got: Vec<(usize, u32, u32)> = tracker.ledgers[1].carried(0).map(|(at, cell)| (at, cell.carries, cell.changes)).collect();
    if got != [(2, 1, 1), (3, 1, 1)] {
        return Err(format!("the ledger does not tell same-step, overwritten, unwritten and carried bytes apart: {got:?}"));
    }
    Ok(())
}
