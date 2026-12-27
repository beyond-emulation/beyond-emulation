use crate::parts::Parts;
use crate::place::Place;
use crate::record::{Area, Doer, Event, Kind, Kinds, Service, What, Where};
use machine::ear::{self, Fetch, Listen, Picks, Raw, REGISTER_SLOTS, THE_MACHINE};
use machine::{Regs, CS, EAX, LINEAR, SS};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

pub const REGISTERS_FOLLOW: u32 = 0x200;
pub const DRIVER: &str = "the driver";
const TABLE: usize = 0x11_0000;
const NOT_KNOWN: u32 = 0;
const OF_A_SERVICE: u32 = 1;
const FIRST: u32 = 2;
const SYSTEM: u32 = 0xC_0000;
const PUSHED: u32 = 6;
const MOST_PENDING: usize = 64;
const WORDS_LOOKED_AT: u32 = 96;
const ASKING: u8 = 0xCD;
const A_LOT: usize = 1 << 16;
const KIND_BITS: u32 = 15;
const AREA_SHIFT: u32 = 4;
const BYTES_SHIFT: u32 = 6;
const CYCLE_SHIFT: u32 = 10;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Lies {
    pub part: String,
    pub from: u32,
    pub at: u32,
    pub bytes: u32,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Map(pub Vec<Lies>);

#[derive(Clone, PartialEq, Debug)]
pub enum Sign {
    Ms(u64),
    Frame(u64),
    Step(u64),
    Script(u32),
    Map(Arc<Map>),
    Loaded,
}

#[derive(Default)]
pub struct Who {
    pub doers: Vec<Doer>,
    pub scripts: Vec<Place>,
}

pub struct Heard<'a> {
    pub events: &'a [Raw],
    pub signs: &'a [(u32, Sign)],
    pub registers: &'a [Regs],
    pub who: &'a Who,
}

pub type Hearer = Box<dyn FnMut(&Heard) -> Result<(), String>>;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct At {
    pub number: u64,
    pub ms: u64,
    pub frame: u64,
    pub step: u64,
    pub script: u32,
}

pub(crate) enum Noted {
    Wrote { whose: Option<usize>, area: Area, at: u32, bytes: Vec<u8> },
    Looked(u64),
}

#[derive(Default)]
struct Batch {
    events: Vec<Raw>,
    signs: Vec<(u32, Sign)>,
    registers: Vec<Regs>,
}

#[derive(Clone, Copy)]
struct Pending {
    stack: u32,
    segment: u32,
    doer: u32,
    number: u8,
}

struct Taker {
    id: usize,
    what: What,
    picks: Picks,
    to: Hearer,
}

pub(crate) struct Hearing {
    pub log: Vec<Noted>,
    pub ticks: i64,
    batch: Batch,
    who: Who,
    numbers: HashMap<Doer, u32>,
    table: Vec<u32>,
    alone: HashMap<u32, u32>,
    script_numbers: HashMap<Place, u32>,
    script_at: HashMap<u32, u32>,
    script: u32,
    pending: Vec<Pending>,
    raised: Option<u32>,
    cycle: u32,
    takers: Vec<Taker>,
    ids: usize,
}

impl Heard<'_> {
    pub fn walk(&self, at: &mut At, mut see: impl FnMut(&At, &Raw)) {
        let mut signs = self.signs.iter().peekable();
        for (which, raw) in self.events.iter().enumerate() {
            while let Some((_, sign)) = signs.next_if(|sign| sign.0 as usize <= which) {
                at.sign(sign);
            }
            see(at, raw);
            at.number += 1;
        }
        signs.for_each(|(_, sign)| at.sign(sign));
    }
}

impl Map {
    pub fn of(parts: &Parts) -> Map {
        let pieces = parts.pieces().into_iter().flat_map(|pieces| {
            pieces.lying().iter().filter_map(|lying| {
                let range = pieces.range(lying);
                let place = pieces.place_of(range.start)?;
                Some(Lies { part: place.part, from: place.at, at: range.start, bytes: range.end - range.start })
            })
        });
        let mut loaded: Vec<Lies> = parts.loaded().iter().map(|part| Lies { part: parts.name(part).to_string(), from: 0, at: part.base, bytes: part.end - part.base }).collect();
        loaded.sort_by_key(|lies| std::cmp::Reverse(lies.at));
        Map(pieces.chain(loaded).collect())
    }

    pub fn place_of(&self, linear: u32) -> Option<Place> {
        let lies = self.0.iter().find(|lies| (lies.at..lies.at + lies.bytes).contains(&linear))?;
        Some(Place::new(&lies.part, lies.from + linear - lies.at))
    }

    pub fn all<'a>(&'a self, place: &'a Place) -> impl Iterator<Item = u32> + 'a {
        let inside = |lies: &&Lies| lies.part == place.part && (lies.from..lies.from + lies.bytes).contains(&place.at);
        self.0.iter().filter(inside).map(|lies| lies.at + place.at - lies.from)
    }
}

impl At {
    pub fn sign(&mut self, sign: &Sign) {
        match sign {
            Sign::Ms(ms) => self.ms = *ms,
            Sign::Frame(frame) => self.frame = *frame,
            Sign::Step(step) => self.step = *step,
            Sign::Script(script) => self.script = *script,
            Sign::Map(_) | Sign::Loaded => {}
        }
    }

    pub fn event(&self, raw: &Raw) -> Event {
        Event {
            number: self.number,
            kind: kind_of(raw),
            area: area_of(raw),
            at: raw.at,
            bytes: raw.meta >> BYTES_SHIFT & 7,
            value: raw.value,
            by: raw.by,
            script: self.script,
            ms: self.ms,
            cycle: raw.meta >> CYCLE_SHIFT,
            frame: self.frame,
            step: self.step,
        }
    }
}

pub fn kind_of(raw: &Raw) -> Kind {
    Kind::ALL[((raw.meta & KIND_BITS) as usize).min(Kind::ALL.len() - 1)]
}

pub fn area_of(raw: &Raw) -> Area {
    Area::ALL[(raw.meta >> AREA_SHIFT & 3) as usize]
}

fn meta(kind: Kind, area: Area, bytes: u32, cycle: u32) -> u32 {
    kind as u32 | (area as u32) << AREA_SHIFT | bytes << BYTES_SHIFT | cycle << CYCLE_SHIFT
}

fn followed(raw: Raw, by: u32) -> Raw {
    Raw { by, meta: raw.meta - 1, ..raw }
}

fn registers(slots: &[Raw]) -> Regs {
    let mut regs: Regs = [0; 20];
    for (four, slot) in regs.chunks_exact_mut(4).zip(slots) {
        four.copy_from_slice(&[slot.by, slot.at, slot.value, slot.meta]);
    }
    regs
}

fn touches(ranges: &[Range<u32>], at: u32, bytes: u32) -> bool {
    ranges.iter().any(|range| at < range.end && at + bytes.max(1) > range.start)
}

pub fn picks(what: &What, all: &dyn Fn(&Place) -> Vec<u32>) -> Picks {
    let mut picks = Picks::default();
    for span in &what.only {
        let range = |at: u32| at..at.saturating_add(span.bytes);
        match &span.at {
            Where::Place(place) => picks.memory.extend(all(place).into_iter().map(range)),
            Where::Address(at) => picks.memory.push(range(*at)),
            Where::Picture(at) => picks.picture.push(range(*at)),
            Where::Port(at) => picks.port.push(range(*at)),
        }
    }
    picks
}

pub fn takes(kinds: Kinds, picks: Option<&Picks>, raw: &Raw) -> bool {
    let kind = kind_of(raw);
    let Some(picks) = picks.filter(|_| Kinds::ACCESSES.has(kind)) else { return kinds.has(kind) };
    let ranges = match area_of(raw) {
        Area::Memory | Area::Void => &picks.memory,
        Area::Picture => &picks.picture,
        Area::Port => &picks.port,
    };
    kinds.has(kind) && touches(ranges, raw.at, raw.meta >> BYTES_SHIFT & 7)
}

impl Batch {
    fn sign(&mut self, sign: Sign) {
        self.signs.push((self.events.len() as u32, sign));
    }

    fn clear(&mut self) {
        self.events.clear();
        self.signs.clear();
        self.registers.clear();
    }
}

impl Taker {
    fn take(&mut self, batch: &Batch, who: &Who) -> Result<(), String> {
        let picks = (!self.what.only.is_empty()).then_some(&self.picks);
        if picks.is_none() && self.what.kinds == Kinds::ALL {
            return (self.to)(&Heard { events: &batch.events, signs: &batch.signs, registers: &batch.registers, who });
        }
        let mut own = Batch::default();
        let (mut signs, mut registers) = (batch.signs.iter().peekable(), batch.registers.iter());
        for (at, raw) in batch.events.iter().enumerate() {
            while let Some((_, sign)) = signs.next_if(|sign| sign.0 as usize <= at) {
                own.sign(sign.clone());
            }
            let regs = (raw.meta & REGISTERS_FOLLOW != 0).then(|| registers.next()).flatten();
            if takes(self.what.kinds, picks, raw) {
                own.events.push(*raw);
                own.registers.extend(regs);
            }
        }
        signs.for_each(|(_, sign)| own.sign(sign.clone()));
        (self.to)(&Heard { events: &own.events, signs: &own.signs, registers: &own.registers, who })
    }
}

impl Hearing {
    pub fn new(ticks: i64) -> Hearing {
        Hearing {
            log: Vec::new(),
            ticks,
            batch: Batch::default(),
            who: Who::default(),
            numbers: HashMap::new(),
            table: vec![NOT_KNOWN; TABLE],
            alone: HashMap::new(),
            script_numbers: HashMap::new(),
            script_at: HashMap::new(),
            script: 0,
            pending: Vec::new(),
            raised: None,
            cycle: 0,
            takers: Vec::new(),
            ids: 0,
        }
    }

    pub fn who(&self) -> &Who {
        &self.who
    }

    pub fn is_idle(&self) -> bool {
        self.takers.is_empty()
    }

    pub fn add(&mut self, what: &What, to: Hearer, now: At, parts: &Parts) -> Result<usize, String> {
        self.flush()?;
        self.ids += 1;
        let signs = [Sign::Map(Arc::new(Map::of(parts))), Sign::Ms(now.ms), Sign::Frame(now.frame), Sign::Step(now.step), Sign::Script(self.script)];
        let first = Batch { signs: signs.into_iter().map(|sign| (0, sign)).collect(), ..Batch::default() };
        let picks = picks(what, &|place| parts.all(place).collect());
        let mut taker = Taker { id: self.ids, what: what.clone(), picks, to };
        (taker.to)(&Heard { events: &first.events, signs: &first.signs, registers: &first.registers, who: &self.who })?;
        self.takers.push(taker);
        Ok(self.ids)
    }

    pub fn remove(&mut self, id: usize) -> Result<(), String> {
        let done = self.flush();
        self.takers.retain(|taker| taker.id != id);
        done
    }

    pub fn wanted(&self, parts: &Parts) -> Listen {
        let kinds = self.takers.iter().fold(Kinds::NONE, |sum, taker| sum.plus(taker.what.kinds));
        let bits = Kind::ALL.into_iter().filter(|&kind| kinds.has(kind)).fold(0, |sum, kind| sum | 2 << kind as u32);
        let mut hear_accesses = self.takers.iter().filter(|taker| Kinds::ACCESSES.any(taker.what.kinds)).peekable();
        let only = hear_accesses.peek().is_some() && hear_accesses.all(|taker| !taker.what.only.is_empty());
        let only = only.then(|| {
            self.takers.iter().fold(Picks::default(), |mut sum, taker| {
                sum.memory.extend(taker.picks.memory.iter().cloned());
                sum.picture.extend(taker.picks.picture.iter().cloned());
                sum.port.extend(taker.picks.port.iter().cloned());
                sum
            })
        });
        let script = parts.pieces().and_then(|pieces| {
            let told = pieces.told();
            let (segment, register, more) = told.position.plain()?;
            Some(Fetch { at: parts.linear(&told.fetch)?, segment, register, more })
        });
        Listen { kinds: bits, only, script }
    }

    pub fn note(&mut self, name: impl Fn(usize) -> String) -> bool {
        let mut looked = false;
        for noted in std::mem::take(&mut self.log) {
            match noted {
                Noted::Wrote { whose, area, at, bytes } => {
                    let change = Some(whose.map_or(DRIVER.to_string(), &name));
                    let by = self.number_of(Doer { change, ..Doer::default() });
                    self.wrote(by, area, at, &bytes);
                }
                Noted::Looked(looks) => {
                    self.batch.sign(Sign::Step(looks));
                    looked = true;
                }
            }
        }
        looked
    }

    pub fn flush(&mut self) -> Result<(), String> {
        if !self.batch.events.is_empty() || !self.batch.signs.is_empty() {
            for taker in &mut self.takers {
                taker.take(&self.batch, &self.who)?;
            }
            self.batch.clear();
        }
        Ok(())
    }

    pub fn flush_if_full(&mut self) -> Result<(), String> {
        if self.batch.events.len() >= A_LOT || self.batch.signs.len() >= A_LOT { self.flush() } else { Ok(()) }
    }

    pub fn sign(&mut self, sign: Sign) {
        self.batch.sign(sign);
    }

    pub fn new_map(&mut self, parts: &Parts) -> Result<(), String> {
        self.flush()?;
        self.table.fill(NOT_KNOWN);
        self.alone.clear();
        self.script_at.clear();
        for taker in &mut self.takers {
            taker.picks = picks(&taker.what, &|place| parts.all(place).collect());
        }
        self.batch.sign(Sign::Map(Arc::new(Map::of(parts))));
        Ok(())
    }

    pub fn number_of(&mut self, doer: Doer) -> u32 {
        if let Some(&number) = self.numbers.get(&doer) {
            return number;
        }
        let number = self.who.doers.len() as u32;
        self.who.doers.push(doer.clone());
        self.numbers.insert(doer, number);
        number
    }

    fn learn(&mut self, by: u32, parts: &Parts) -> u32 {
        let known = match parts.place_of(by) {
            Some(place) => FIRST + self.number_of(Doer { place: Some(place), address: by, ..Doer::default() }),
            None => OF_A_SERVICE,
        };
        if let Some(room) = self.table.get_mut(by as usize) {
            *room = known;
        }
        known
    }

    fn known(&mut self, by: u32, parts: &Parts) -> u32 {
        match self.table.get(by as usize) {
            Some(&NOT_KNOWN) => self.learn(by, parts),
            Some(&known) => known,
            None => OF_A_SERVICE,
        }
    }

    fn by(&mut self, by: u32, parts: &Parts) -> u32 {
        if by == THE_MACHINE {
            let raised = self.raised;
            return raised.unwrap_or_else(|| self.number_of(Doer { service: Some(Service { number: 0, function: 0, hardware: true }), ..Doer::default() }));
        }
        self.raised = None;
        match self.known(by, parts) {
            OF_A_SERVICE => match self.pending.last() {
                Some(pending) if by >= SYSTEM => pending.doer,
                _ => match self.alone.get(&by) {
                    Some(&number) => number,
                    None => {
                        let number = self.number_of(Doer { address: by, ..Doer::default() });
                        self.alone.insert(by, number);
                        number
                    }
                },
            },
            known => known - FIRST,
        }
    }

    fn asked_by(&mut self, raw: &Raw, function: u8, parts: &Parts) -> u32 {
        let (number, hardware) = (raw.at as u8, raw.bytes() == 0);
        let service = Some(Service { number, function: if hardware { 0 } else { function }, hardware });
        if hardware {
            return self.number_of(Doer { service, ..Doer::default() });
        }
        match self.known(raw.by, parts) {
            OF_A_SERVICE => match self.pending.last() {
                Some(pending) if raw.by >= SYSTEM => pending.doer,
                _ => self.number_of(Doer { service, address: raw.by, ..Doer::default() }),
            },
            known => {
                let place = self.who.doers[(known - FIRST) as usize].place.clone();
                self.number_of(Doer { place, service, address: raw.by, ..Doer::default() })
            }
        }
    }

    pub fn follow(&mut self, raws: &[Raw], parts: &Parts) {
        let mut at = 0;
        let (mut last, mut number) = (THE_MACHINE, 0);
        while let Some(&raw) = raws.get(at) {
            at += 1;
            let what = raw.what();
            if what.wrapping_sub(ear::READ) <= ear::OUT - ear::READ {
                if raw.by != last || last == THE_MACHINE {
                    (last, number) = (raw.by, self.by(raw.by, parts));
                }
                self.batch.events.push(followed(raw, number));
                self.cycle = raw.cycle();
                continue;
            }
            match what {
                ear::CALL => {
                    let regs = registers(&raws[at..(at + REGISTER_SLOTS).min(raws.len())]);
                    at += REGISTER_SLOTS;
                    last = THE_MACHINE;
                    self.pending.retain(|pending| pending.segment != regs[SS] || raw.value <= pending.stack.wrapping_sub(PUSHED));
                    let doer = self.asked_by(&raw, (regs[EAX] >> 8) as u8, parts);
                    self.raised = (raw.bytes() == 0).then_some(doer);
                    if self.pending.len() >= MOST_PENDING {
                        self.pending.remove(0);
                    }
                    self.pending.push(Pending { stack: raw.value, segment: regs[SS], doer, number: raw.at as u8 });
                    self.served(Kind::Call, doer, raw.at, &raw, regs);
                }
                ear::BACK | ear::LEFT if raw.has_registers() => {
                    let regs = registers(&raws[at..(at + REGISTER_SLOTS).min(raws.len())]);
                    at += REGISTER_SLOTS;
                    last = THE_MACHINE;
                    match self.pending.iter().rposition(|pending| pending.stack.wrapping_sub(PUSHED) == raw.value) {
                        Some(which) => {
                            let Pending { doer, number, .. } = self.pending[which];
                            self.pending.truncate(which);
                            self.served(Kind::Back, doer, number as u32, &raw, regs);
                        }
                        None => {
                            let by = self.by(raw.by, parts);
                            self.batch.events.push(Raw { by, meta: meta(Kind::Leave, Area::Memory, 0, raw.cycle()), ..raw });
                        }
                    }
                }
                ear::ENTERED | ear::LEFT | ear::RAN => {
                    let by = self.by(raw.by, parts);
                    self.batch.events.push(followed(raw, by));
                }
                ear::TICK => self.batch.sign(Sign::Ms((raw.at as i64 + self.ticks) as u64)),
                ear::SCRIPT => {
                    let script = self.script_number(raw.at, parts);
                    if script != self.script {
                        self.script = script;
                        self.batch.sign(Sign::Script(script));
                    }
                }
                _ => {}
            }
        }
    }

    fn served(&mut self, kind: Kind, by: u32, at: u32, raw: &Raw, regs: Regs) {
        self.batch.events.push(Raw { by, at, value: regs[EAX] & 0xFFFF, meta: meta(kind, Area::Memory, 0, raw.cycle()) | REGISTERS_FOLLOW });
        self.batch.registers.push(regs);
    }

    fn script_number(&mut self, at: u32, parts: &Parts) -> u32 {
        if let Some(&number) = self.script_at.get(&at) {
            return number;
        }
        let number = parts.place_of(at).map_or(0, |place| match self.script_numbers.get(&place) {
            Some(&number) => number,
            None => {
                self.who.scripts.push(place.clone());
                let number = self.who.scripts.len() as u32;
                self.script_numbers.insert(place, number);
                number
            }
        });
        self.script_at.insert(at, number);
        number
    }

    fn wrote(&mut self, by: u32, area: Area, at: u32, bytes: &[u8]) {
        let mut done = 0;
        while done < bytes.len() {
            let some = [4, 2, 1].into_iter().find(|&some| done + some <= bytes.len()).unwrap_or(1);
            let mut value = [0; 4];
            value[..some].copy_from_slice(&bytes[done..done + some]);
            let meta = meta(Kind::Write, area, some as u32, self.cycle);
            self.batch.events.push(Raw { by, at: at + done as u32, value: u32::from_le_bytes(value), meta });
            done += some;
        }
    }

    pub fn find_pending(&mut self, regs: &Regs, ram: &[u8], parts: &Parts) {
        self.pending.clear();
        self.raised = None;
        self.script = 0;
        if regs[LINEAR] < SYSTEM || parts.place_of(regs[LINEAR]).is_some() || regs[CS] == 0 {
            return;
        }
        let word = |at: u32| ram.get(at as usize..at as usize + 2).map_or(0, |two| u16::from_le_bytes([two[0], two[1]]) as u32);
        let stack = regs[SS] * 16 + (regs[machine::ESP] & 0xFFFF);
        let found = (0..WORDS_LOOKED_AT).map(|which| stack + which * 2).find_map(|at| {
            let back = word(at + 2) * 16 + word(at);
            let asked = back.checked_sub(2)?;
            let place = parts.place_of(asked).filter(|_| ram.get(asked as usize) == Some(&ASKING))?;
            Some((at, asked, place, ram[asked as usize + 1]))
        });
        if let Some((at, address, place, number)) = found {
            let service = Some(Service { number, function: (regs[EAX] >> 8) as u8, hardware: false });
            let doer = self.number_of(Doer { place: Some(place), service, change: None, address });
            self.pending.push(Pending { stack: at + PUSHED, segment: regs[SS], doer, number });
        }
    }
}
