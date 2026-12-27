use crate::listen::{reel_wanted, Ear, Inside, Looked};
use crate::mind::{Given, Mind, Need};
use crate::plant::{Fault, Plant, Planner, Planter};
use crate::plays::{Act, Driver, Play, Pointer};
use crate::screen::{Inks, Screen, COLOUR_TEXT, LAST_ROW, MODE};
use crate::request::{code, dos_differs, empty, into_mind, masks, named, Request, ORDER, REGISTERS};
use crate::stage::{clock_marks, colours, in_planes, Chips, Latches, Mark, Stage, View, ALL, COLOUR, COLOURS, DONE, PLANES, VISIBLE, WORLD};
use crate::sound::Write;
use crate::stated::{Back, Statement};
use crate::tick::{Moment, Tick};
use game::Game;
use machine::{RAM, VIDEO};
use session::{Area, Event, Kind as Did, Kinds, Moment as Kept, Parts, Place, Regs, Session, Span, Step, What, Where, CS, DS, EAX, EBX, ECX, EDX, EIP, ES, ESP, FLAGS, LINEAR, SS};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::{Range, RangeInclusive};

pub const DEAD: u32 = 4096;
const LONGEST: usize = 6;
const PREFIXES: [u8; 9] = [0x26, 0x2E, 0x36, 0x3E, 0x66, 0x67, 0xF0, 0xF2, 0xF3];
const WITH_FORM: [RangeInclusive<u8>; 15] = [0x00..=0x01, 0x08..=0x09, 0x10..=0x11, 0x18..=0x19, 0x20..=0x21, 0x28..=0x29, 0x30..=0x31, 0x80..=0x83, 0x86..=0x89, 0x8C..=0x8C, 0x8F..=0x8F, 0xC0..=0xC1, 0xC6..=0xC7, 0xD0..=0xD3, 0xF6..=0xFF];
pub const STEPS: u64 = 400_000_000;
pub const OLD_CLOCK: u32 = 0xF_FEA5;
mod cut;
mod witness;
pub use cut::cut;
pub use witness::Shaded;
use witness::{Ground, Witness};

const TICKS: usize = 18;
const HARDWARE: [u8; 9] = [0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0F, 0x74, 0x75];
const SERVICES: [u8; 4] = [0x10, 0x16, 0x21, 0x33];
const LOW: Range<u32> = 0x400..0x600;
const PIECE: usize = 4096;
const PROVED: usize = 8;
const MASKS: usize = 64;
const BOOTING: usize = 256;
const EXAMPLES: usize = 6;
const PARAMETERS: [usize; 9] = [0, 1, 2, 3, 5, 6, 7, 8, 11];
const AUDIBLE: [RangeInclusive<u16>; 4] = [0x388..=0x38B, 0x220..=0x22C, 0x42..=0x43, 0x61..=0x61];
const TIMED: [u16; 3] = [0x42, 0x43, 0x61];
const STACK_KEPT: Range<u32> = 0x2E..0x32;
const POINTER: [u8; 2] = [0x33, 0x74];
const DRIVER: u32 = 32;
const SCREEN_PORTS: Range<u32> = 0x3B0..0x3E0;
const FILE_READ: Kind = Kind::Service(0x21, 0x3F);
const KNOWN_WELL: u64 = 64;
const FAST: u64 = 1000;

#[derive(Clone, Debug)]
pub struct Made {
    pub at: u64,
    pub until: u64,
    pub regs: Regs,
    pub pushed: u16,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Real { need: u8, made: Vec<Made>, given: Given },
    Same(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Broken {
    pub from: u64,
    pub until: u64,
    pub stack: (u32, u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Port {
    pub time: u64,
    pub ms: u64,
    pub cycle: u32,
    pub port: u16,
    pub value: u8,
    pub mark: Option<Mark>,
}

#[derive(Clone, Debug, Default)]
pub struct Told {
    pub which: usize,
    pub begins: u64,
    pub ends: u64,
    pub stack: (u32, u32),
    pub asks: Vec<Asked>,
    pub left: Vec<(u8, u16)>,
    pub loose: Vec<(u32, u8)>,
    pub firm: Vec<u32>,
    pub broken: Vec<Broken>,
    pub writes: Vec<Port>,
    pub unseen: Option<String>,
    pub lost: bool,
    pub dots: u64,
    pub flags: u32,
    pub spare: (u32, u32),
    pub waits: f64,
    pub refreshes: u32,
    pub changed: bool,
}

#[derive(Default)]
pub struct Frame {
    pub spans: Vec<(u32, u32)>,
    pub bytes: Vec<u8>,
    pub dots: Vec<(u32, u32)>,
    pub colours: Vec<u8>,
    pub drawn: Vec<u8>,
    pub sound: u64,
    pub time: u64,
    pub ahead: u32,
    pub spot: (u32, u32),
    pub either: Vec<(u32, u8)>,
    pub tick: Option<Moment>,
    pub samples: Vec<i16>,
    pub inside: Option<Inside>,
    pub inks: [u8; 16],
}

#[derive(Default)]
pub struct Trace {
    pub from: u64,
    pub speed: u64,
    pub start: Vec<u8>,
    pub picture: Vec<u8>,
    pub inks: Inks,
    pub colours: Vec<u8>,
    pub frames: Vec<Frame>,
    pub calls: Vec<Told>,
    pub loud: Vec<Port>,
    pub asked: Vec<Write>,
    pub acts: Vec<(u64, Act)>,
    pub end: u64,
    pub tally: Vec<Tally>,
    pub outside: BTreeMap<String, u64>,
    pub reached: Option<bool>,
    pub missed: BTreeMap<String, u64>,
    pub stops: u64,
    pub busy: BTreeMap<String, u64>,
    pub watched: Vec<(u64, String)>,
    pub left: Option<(Kept, Pointer, Vec<(u32, u8)>)>,
    pub pointer: BTreeMap<String, u64>,
    pub shaded: BTreeMap<String, Shaded>,
}

#[derive(Clone, Default)]
pub struct Tally {
    pub calls: u64,
    pub inner: u64,
    pub equal: u64,
    pub wrong: u64,
    pub faults: BTreeMap<String, (u64, String)>,
    pub unseen: BTreeMap<String, u64>,
    pub left: BTreeMap<u8, u64>,
    pub loose: BTreeMap<String, u64>,
    pub odd: BTreeMap<String, u64>,
    pub extra: BTreeMap<String, u64>,
    pub lost: u64,
    pub cost: Vec<(u64, u64)>,
}

struct Mirror {
    memory: Vec<u8>,
    picture: Vec<u8>,
    colours: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Interrupt,
    OldClock,
    Nested,
    Service(u8, u8),
}

struct Foreign {
    kind: Kind,
    back: u32,
    ss: u32,
    after: u32,
    began: u64,
    regs: Regs,
    pushed: u16,
}

struct Open {
    call: usize,
    which: usize,
    back: u32,
    ss: u32,
    sp: u32,
    after: u32,
    low: u32,
    firm: BTreeSet<u32>,
    mind: Mind,
    stage: Box<Stage>,
    need: Need,
    request: Request,
    made: Vec<Made>,
    held: Vec<Broken>,
    fresh: bool,
    told: Told,
    seen: bool,
    fault: String,
    plant: Option<Plant>,
    witness: Option<Box<Witness>>,
}

enum Layer {
    Call(Box<Open>),
    Foreign(Foreign),
}

pub struct Shadow<'a> {
    statements: &'a [Statement],
    layers: Vec<Layer>,
    entries: HashMap<u32, usize>,
    kept: BTreeSet<u32>,
    beats: HashMap<usize, (u64, bool)>,
    asking: bool,
    pointed: HashMap<u32, u8>,
    looks: Vec<bool>,
    now_set: BTreeSet<u32>,
    changed: bool,
    vectors: Vec<u32>,
    loaded: Vec<session::Loaded>,
    pool: Vec<Box<Stage>>,
    mirror: Mirror,
    chips: Chips,
    latches: Latches,
    last: Vec<u8>,
    last_picture: Vec<u8>,
    pages: [Vec<bool>; 2],
    met: [Vec<u32>; 2],
    round: u32,
    last_colours: Vec<u8>,
    offset: i64,
    tick: Option<Tick>,
    ear: Option<Ear>,
    looked: Looked,
    listens: bool,
    hot: HashMap<u32, u64>,
    watch: Option<Span>,
    planner: Option<&'a mut Planner>,
    pub trace: Trace,
}

pub fn spot(parts: &Parts, linear: u32) -> Option<Place> {
    parts.place_of(linear).or_else(|| {
        let first = parts.loaded().first()?;
        Some(Place { part: parts.name(first).to_string(), at: linear.wrapping_sub(first.base) })
    })
}

pub fn word(ram: &[u8], at: u32) -> u32 {
    let at = at as usize;
    ram[at] as u32 | (ram[at + 1] as u32) << 8
}

pub fn differing(old: &[u8], new: &[u8], see: &mut dyn FnMut(usize)) {
    for (piece, (one, two)) in old.chunks(PIECE).zip(new.chunks(PIECE)).enumerate() {
        if one != two {
            for at in (0..one.len()).filter(|&at| one[at] != two[at]) {
                see(piece * PIECE + at);
            }
        }
    }
}

pub fn mix(sum: u64, value: u64) -> u64 {
    (sum.rotate_left(5) ^ value).wrapping_mul(0x517C_C1B7_2722_0A95)
}

pub fn print_of(sound: &[i16]) -> u64 {
    sound.iter().fold(0, |sum, &one| mix(sum, one as u16 as u64))
}

fn spans(old: &mut [u8], new: &[u8], pages: &mut [bool], to: &mut Vec<(u32, u32)>, bytes: &mut Vec<u8>) {
    let mut run: Option<(usize, usize)> = None;
    let mut close = |run: (usize, usize)| {
        to.push((run.0 as u32, (run.1 - run.0) as u32));
        bytes.extend(&new[run.0..run.1]);
    };
    for page in (0..pages.len()).filter(|&page| std::mem::take(&mut pages[page])) {
        let from = (page * PIECE).min(old.len());
        let until = (from + PIECE).min(old.len());
        differing(&old[from..until], &new[from..until], &mut |at| match &mut run {
            Some(run) if from + at <= run.1 + 6 => run.1 = from + at + 1,
            _ => {
                if let Some(done) = run.replace((from + at, from + at + 1)) {
                    close(done);
                }
            }
        });
    }
    if let Some(done) = run {
        close(done);
    }
    let mut from = 0;
    for &(at, many) in to.iter() {
        old[at as usize..(at + many) as usize].copy_from_slice(&bytes[from..from + many as usize]);
        from += many as usize;
    }
}

pub fn of_the_pointer(session: &Session, event: &Event, outside: bool, asked: bool) -> Option<String> {
    let on_screen = event.area == Area::Picture || event.kind == Did::Out && SCREEN_PORTS.contains(&event.at);
    if !on_screen {
        return None;
    }
    let what = if event.area == Area::Picture { "dots" } else { "ports" };
    if outside {
        return Some(format!("{what} between two frames"));
    }
    let who = session.who(event)?;
    let number = match &who.service {
        Some(_) if asked => POINTER[0],
        Some(service) => service.number,
        None => {
            let ram = session.machine.memory(RAM);
            let vector = POINTER[0] as u32 * 4;
            let driver = word(ram, vector + 2) * 16 + word(ram, vector);
            (driver..driver + DRIVER).contains(&who.address).then_some(POINTER[0])?
        }
    };
    POINTER.contains(&number).then(|| format!("{what} by service {number:02X}"))
}

fn without_pointer<'a>(there: &'a [u8], pointed: &HashMap<u32, u8>, own: &[u8]) -> Cow<'a, [u8]> {
    if pointed.is_empty() {
        return Cow::Borrowed(there);
    }
    let mut there = there.to_vec();
    for (&at, &value) in pointed {
        if there[at as usize] == value {
            there[at as usize] = own[at as usize];
        }
    }
    Cow::Owned(there)
}

pub fn told_at(parts: &Parts, at: u32) -> String {
    parts.place_of(at).map_or_else(|| format!("@{at:05X}"), |place| place.to_string())
}

impl<'a> Shadow<'a> {
    pub fn new(statements: &'a [Statement]) -> Shadow<'a> {
        Shadow {
            statements,
            layers: Vec::new(),
            entries: HashMap::new(),
            kept: BTreeSet::new(),
            beats: HashMap::new(),
            asking: false,
            pointed: HashMap::new(),
            looks: statements.iter().map(witness::looks).collect(),
            now_set: BTreeSet::new(),
            changed: true,
            vectors: Vec::new(),
            loaded: Vec::new(),
            pool: Vec::new(),
            mirror: Mirror { memory: Vec::new(), picture: Vec::new(), colours: Vec::new() },
            chips: Chips::default(),
            latches: Latches::default(),
            last: Vec::new(),
            last_picture: Vec::new(),
            pages: [vec![true; WORLD / PIECE], vec![true; VISIBLE / PIECE]],
            met: [vec![0; WORLD], vec![0; VISIBLE]],
            round: 0,
            last_colours: Vec::new(),
            offset: 0,
            tick: None,
            ear: None,
            looked: Looked::default(),
            listens: reel_wanted().is_some(),
            hot: HashMap::new(),
            watch: None,
            planner: None,
            trace: Trace { tally: vec![Tally::default(); statements.len()], ..Trace::default() },
        }
    }

    fn vectors(session: &mut Session) -> Vec<u32> {
        let ram = session.machine.ram();
        HARDWARE.iter().chain(&SERVICES).map(|&number| word(ram, number as u32 * 4 + 2) * 16 + word(ram, number as u32 * 4)).collect()
    }

    fn want(&mut self, at: u32) {
        self.changed |= !self.now_set.contains(&at);
    }

    fn refresh(&mut self, session: &Session) {
        if session.parts().loaded() != &self.loaded[..] {
            self.loaded = session.parts().loaded().to_vec();
            self.changed = true;
            self.entries.clear();
            for (which, statement) in self.statements.iter().enumerate() {
                self.entries.extend(session.parts().all(&statement.place).map(|at| (at, which)));
            }
        }
    }

    fn renew(&mut self, session: &mut Session) -> Result<(), String> {
        self.refresh(session);
        let vectors = Shadow::vectors(session);
        if vectors == self.vectors && !self.changed {
            return Ok(());
        }
        self.changed = false;
        self.vectors = vectors;
        self.now_set.clear();
        let alone = self.on_a_beat();
        if !self.entries.is_empty() {
            let asks = self.layers.iter().any(|layer| matches!(layer, Layer::Call(open) if self.statements[open.which].back != Back::Interrupt));
            self.asking = asks && !alone;
            let vectors = if self.asking { &self.vectors[..] } else { &self.vectors[..HARDWARE.len()] };
            self.now_set.extend(vectors.iter().filter(|&&at| at != 0));
            if !alone {
                self.now_set.insert(OLD_CLOCK);
            }
            if !self.beats.values().any(|beat| beat.0 > FAST) {
                self.now_set.extend(&self.kept);
            }
            for layer in &self.layers {
                match layer {
                    Layer::Call(open) => {
                        self.now_set.insert(open.back);
                        if let Need::Call { segment, offset, .. } = open.need {
                            self.now_set.insert(segment as u32 * 16 + offset as u32);
                        }
                    }
                    Layer::Foreign(foreign) => drop(self.now_set.insert(foreign.back)),
                }
            }
        }
        let mut places: Vec<Place> = if alone { Vec::new() } else { self.statements.iter().map(|statement| statement.place.clone()).collect() };
        places.extend(self.now_set.iter().filter_map(|&at| spot(session.parts(), at)));
        session.probe(&places)
    }

    fn on_a_beat(&self) -> bool {
        let Some(Layer::Call(open)) = self.layers.last() else { return false };
        let known = self.beats.get(&open.which).is_some_and(|&(many, asks)| many > KNOWN_WELL && !asks);
        known && open.need == Need::Done
    }

    fn wrote(&mut self, session: &Session, event: &Event, outside: bool) {
        let limit = match event.area {
            Area::Memory => WORLD,
            Area::Picture => VISIBLE,
            _ => return,
        };
        let near = event.area == Area::Memory && self.layers.iter().any(|layer| matches!(layer, Layer::Call(open) if open.is_under(event.at)));
        let by_stack = near && is_of_the_stack(session, event);
        let from_file = event.area == Area::Picture && matches!(self.layers.last(), Some(Layer::Foreign(foreign)) if foreign.kind == FILE_READ);
        for n in 0..event.bytes {
            let (at, new) = ((event.at + n) as usize, (event.value >> (8 * n)) as u8);
            if at >= limit {
                return;
            }
            let mut from_file = from_file;
            let pointed = if event.area == Area::Picture && !self.pointed.is_empty() { self.pointed.remove(&(at as u32)) } else { None };
            let there = if event.area == Area::Memory { &mut self.mirror.memory } else { &mut self.mirror.picture };
            let old = std::mem::replace(&mut there[at], new);
            self.pages[(event.area != Area::Memory) as usize][at / PIECE] = true;
            let mut own = !outside;
            for layer in self.layers.iter_mut().rev() {
                match layer {
                    Layer::Call(open) => {
                        let in_memory = event.area == Area::Memory;
                        let asked = std::mem::take(&mut from_file) && matches!(open.need, Need::Read { .. });
                        let hides = in_memory && open.keeps(at as u32, by_stack) || own || asked;
                        if in_memory && !hides && open.is_under(at as u32) {
                            open.firm.insert(at as u32);
                        }
                        let witness = open.witness.as_mut().map(|one| (&mut one.stage, pointed.unwrap_or(old)));
                        for (stage, old) in std::iter::once((&mut open.stage, old)).chain(witness) {
                            let cells = if in_memory { &mut stage.memory } else { &mut stage.picture };
                            if hides {
                                cells.hide(at, old);
                            } else if let Some(hidden) = cells.adopt(at, new).filter(|_| in_memory) {
                                stage.hidden.entry(at as u32).or_insert(hidden);
                            }
                        }
                    }
                    Layer::Foreign(_) => own = false,
                }
            }
        }
    }

    fn point(&mut self, event: &Event, who: String) {
        *self.trace.pointer.entry(who).or_default() += 1;
        if event.kind != Did::Write {
            return;
        }
        for n in 0..event.bytes {
            let (at, new) = (event.at + n, (event.value >> (8 * n)) as u8);
            match self.mirror.picture.get(at as usize) {
                Some(&own) if own == new => drop(self.pointed.remove(&at)),
                Some(_) => drop(self.pointed.insert(at, new)),
                None => {}
            }
        }
    }

    fn put_out(&mut self, session: &Session, event: &Event) {
        let time = (event.ms as i64 - self.offset) as u64 * self.trace.speed + event.cycle as u64;
        for n in 0..event.bytes.max(1) {
            let (port, value) = ((event.at + n) as u16, (event.value >> (8 * n)) as u8);
            let mark = self.latches.decode(port, value);
            let heard = Port { time, ms: event.ms, cycle: event.cycle, port, value, mark };
            if AUDIBLE.iter().any(|ports| ports.contains(&port)) {
                self.trace.loud.push(heard);
            }
            if self.layers.is_empty() {
                let who = session.who(event).map_or_else(String::new, |doer| doer.to_string());
                *self.trace.outside.entry(format!("port {port:03X} by {who}")).or_default() += 1;
            }
            if mark.is_none() && !TIMED.contains(&port) {
                continue;
            }
            let colour = mark.and_then(|mark| {
                self.chips.hear(mark);
                self.latches.colour(mark)
            });
            if let Some((at, colour)) = colour {
                self.mirror.colours[at..at + 3].copy_from_slice(&colour);
            }
            let mut own = true;
            for layer in self.layers.iter_mut().rev() {
                match layer {
                    Layer::Call(open) if own => open.told.writes.push(heard),
                    Layer::Call(open) => {
                        for stage in std::iter::once(&mut open.stage).chain(open.witness.as_mut().map(|one| &mut one.stage)) {
                            if let Some(mark) = mark {
                                stage.chips.hear(mark);
                            }
                            if let Some((at, colour)) = colour {
                                stage.colours[at..at + 3].copy_from_slice(&colour);
                            }
                        }
                    }
                    Layer::Foreign(_) => own = false,
                }
            }
        }
    }

    fn hear(&mut self, session: &mut Session, outside: bool) -> Result<(), String> {
        for event in session.guarded()? {
            if let Some(told) = self.watch.as_ref().and_then(|span| watched(session, span, &event, self.offset, self.trace.speed)) {
                self.trace.watched.push(told);
            }
            if let Some(who) = of_the_pointer(session, &event, outside, false) {
                self.point(&event, who);
                continue;
            }
            let look = self.looked.hear(&event, self.trace.speed);
            match event.kind {
                Did::Write => self.wrote(session, &event, outside),
                Did::Out => self.put_out(session, &event),
                Did::In if SCREEN_PORTS.contains(&event.at) => self.latches.looked(event.at),
                Did::In => self.trace.asked.extend(look),
                _ => {}
            }
        }
        Ok(())
    }

    fn push(&mut self, session: &mut Session, kind: Kind, bytes: u32) {
        let regs = session.registers();
        let stack = regs[SS] * 16 + (regs[ESP] & 0xFFFF);
        let ram = session.machine.ram();
        let ip = word(ram, stack);
        let cs = if bytes == 2 { regs[CS] } else { word(ram, stack + 2) };
        let pushed = word(ram, stack + 4) as u16;
        if let Some(Layer::Call(open)) = self.layers.last_mut().filter(|_| kind != Kind::Interrupt) {
            open.low = open.low.min(stack);
        }
        let back = cs * 16 + ip;
        let began = session.machine.time().unwrap_or(0);
        if ![Kind::Interrupt, Kind::OldClock].contains(&kind) {
            self.kept.insert(back);
        }
        self.want(back);
        self.layers.push(Layer::Foreign(Foreign { kind, back, ss: regs[SS], after: (regs[ESP] + bytes) & 0xFFFF, began, regs, pushed }));
    }

    fn screen(&self) -> Screen {
        Screen::of(self.mirror.memory[MODE], self.mirror.memory[LAST_ROW])
    }

    fn is_pointed(&self, which: usize) -> bool {
        !self.pointed.is_empty() && (self.looks[which] || self.screen().dots_a_byte() > 1)
    }

    fn visible(&self) -> bool {
        match self.layers.last() {
            None => true,
            Some(Layer::Call(open)) => open.seen && matches!(open.need, Need::Unseen(_)),
            Some(Layer::Foreign(foreign)) if foreign.kind == Kind::Interrupt => true,
            Some(Layer::Foreign(_)) => self.layers.iter().rev().find_map(|layer| if let Layer::Call(open) = layer { Some(open.seen) } else { None }).unwrap_or(true),
        }
    }

    fn enter(&mut self, session: &mut Session, which: usize) -> Result<(), String> {
        let regs = session.registers();
        if let Some(Layer::Call(open)) = self.layers.last() {
            if (open.which, open.ss, open.sp) == (which, regs[SS], regs[ESP] & 0xFFFF) {
                return Ok(());
            }
        }
        let statement = &self.statements[which];
        for layer in &self.layers {
            if let Layer::Call(open) = layer {
                self.beats.entry(open.which).and_modify(|beat| beat.1 = true);
            }
        }
        if statement.back == Back::Interrupt {
            self.beats.entry(which).or_default().0 += 1;
        }
        let stack = regs[SS] * 16 + (regs[ESP] & 0xFFFF);
        let (cs, ip) = statement.way_back(&regs, session.machine.ram());
        let back = cs * 16 + ip;
        let after = (regs[ESP] + statement.taken_off() as u32) & 0xFFFF;
        if statement.back != Back::Interrupt {
            self.kept.insert(back);
            self.changed |= !self.asking;
        }
        self.want(back);
        let seen = self.visible();
        let begins = session.machine.time().ok_or("this core tells no time")?;
        let spare = (session.machine.left().unwrap_or(0), 0);
        let told = Told { which, begins, spare, stack: (regs[SS], regs[ESP] & 0xFFFF), ..Told::default() };
        let call = self.trace.calls.len();
        if seen {
            self.trace.calls.push(Told { which, begins, lost: true, ..Told::default() });
        }
        let mut stage = self.pool.pop().unwrap_or_else(|| Box::new(Stage::new()));
        stage.take(&self.mirror.colours, &self.chips);
        let mut mind = Mind::new(statement.program.clone());
        into_mind(&regs, &mut mind);
        mind.base = statement.segment(session.parts()).ok_or("the part of the statement is not there")?;
        let mut open = Box::new(Open {
            call,
            which,
            back,
            ss: regs[SS],
            sp: regs[ESP] & 0xFFFF,
            after,
            low: stack,
            firm: BTreeSet::new(),
            mind,
            stage,
            need: Need::More,
            request: Request::default(),
            made: Vec::new(),
            held: Vec::new(),
            fresh: false,
            told,
            seen,
            fault: String::new(),
            plant: if seen { self.planner.as_deref_mut().and_then(|planner| planner.next(which)) } else { None },
            witness: None,
        });
        let pointed = self.is_pointed(which);
        open.advance(session, &mut Ground { own: &self.mirror.picture, pointed, pool: &mut self.pool });
        self.want_need(&open.need);
        self.layers.push(Layer::Call(open));
        Ok(())
    }

    fn want_need(&mut self, need: &Need) {
        if let Need::Call { segment, offset, .. } = need {
            self.want(*segment as u32 * 16 + *offset as u32);
        }
    }

    fn leave_foreign(&mut self, session: &mut Session, foreign: Foreign) {
        let now = session.machine.time().unwrap_or(0);
        let regs = session.registers();
        self.changed |= foreign.kind == Kind::OldClock;
        if foreign.kind == Kind::Interrupt {
            self.changed = true;
            return self.broke(&foreign, now);
        }
        let pointed = matches!(self.layers.last(), Some(Layer::Call(open)) if self.is_pointed(open.which));
        if let Some(Layer::Call(open)) = self.layers.last_mut() {
            let ground = &mut Ground { own: &self.mirror.picture, pointed, pool: &mut self.pool };
            open.answered(&foreign, &regs, now, session, ground);
            let need = open.need.clone();
            self.want_need(&need);
        }
    }

    fn broke(&mut self, foreign: &Foreign, until: u64) {
        let broken = Broken { from: foreign.began, until, stack: (foreign.ss, foreign.after) };
        if let [.., Layer::Call(open), Layer::Foreign(Foreign { kind: Kind::Service(..), .. })] = &mut self.layers[..] {
            open.held.push(broken);
            return;
        }
        for layer in self.layers.iter_mut().rev() {
            match layer {
                Layer::Call(open) => open.told.broken.push(broken),
                Layer::Foreign(_) => break,
            }
        }
    }

    fn cut(&mut self) {
        while let Some(layer) = self.layers.pop() {
            match layer {
                Layer::Foreign(foreign) if foreign.kind == Kind::Interrupt => self.broke(&foreign, u64::MAX),
                Layer::Foreign(foreign) => {
                    if let Some(Layer::Call(open)) = self.layers.last_mut() {
                        open.made.push(Made { at: foreign.began, until: u64::MAX, regs: foreign.regs, pushed: foreign.pushed });
                    }
                }
                Layer::Call(mut open) if open.seen => {
                    if !open.made.is_empty() {
                        open.told.asks.push(Asked::Real { need: code(&open.need), made: open.made, given: Given::Nothing });
                    }
                    let unseen = if let Need::Unseen(why) = open.need { Some(why) } else { None };
                    self.trace.calls[open.call] = Told { ends: u64::MAX, unseen, ..open.told };
                }
                Layer::Call(_) => {}
            }
        }
    }

    fn leave_call(&mut self, session: &mut Session, mut open: Box<Open>, lost: bool) {
        let now = session.machine.time().unwrap_or(0);
        let regs = session.registers();
        let screen = self.screen();
        self.changed |= self.statements[open.which].back == Back::Interrupt;
        let tally = &mut self.trace.tally[open.which];
        if open.seen { tally.calls += 1 } else { tally.inner += 1 }
        open.told.ends = now;
        open.told.flags = regs[FLAGS];
        open.told.spare.1 = session.machine.left().unwrap_or(0);
        open.told.dots = open.stage.dots;
        open.told.changed = open.stage.memory.touched.iter().any(|&at| open.stage.memory.claimed(at as usize));
        let witness = open.witness.take();
        if lost {
            tally.lost += 1;
            open.told.lost = true;
        } else if let Need::Unseen(why) = &open.need {
            *tally.unseen.entry(why.clone()).or_default() += 1;
            open.told.unseen = Some(why.clone());
        } else {
            let mut faults: Vec<(String, String)> = Vec::new();
            if open.need != Need::Done {
                faults.push((format!("asks for {}", code(&open.need)), format!("it asks for {}, the original does not", named(&open.need))));
            }
            if !open.fault.is_empty() {
                faults.push((open.fault.split_whitespace().take(3).collect::<Vec<_>>().join(" "), open.fault.clone()));
            }
            open.told.firm = std::mem::take(&mut open.firm).into_iter().collect();
            let own_program = session.parts().loaded().iter().map(|part| part.base).min().unwrap_or(0);
            let place = |at: u32| told_at(session.parts(), at);
            let mut wrong_bytes = Vec::new();
            for &at in &open.stage.memory.touched {
                let (ours, theirs) = (open.stage.memory.get(at as usize).unwrap_or(0), self.mirror.memory[at as usize]);
                if ours == theirs || open.stage.is_hidden(at, theirs) {
                    continue;
                }
                let under = open.is_under(at);
                if open.stage.memory.claimed(at as usize) && !under {
                    wrong_bytes.push((at, ours, theirs));
                    continue;
                }
                open.told.loose.push((at, theirs));
                if under {
                    continue;
                }
                let system = LOW.contains(&at) || at + 0x100 < own_program || (at + 0x100).checked_sub(own_program).is_some_and(|at| STACK_KEPT.contains(&at));
                *if system { &mut tally.odd } else { &mut tally.loose }.entry(place(at)).or_default() += 1;
            }
            if !wrong_bytes.is_empty() {
                let some: Vec<String> = wrong_bytes.iter().take(EXAMPLES).map(|(at, ours, theirs)| format!("{} {ours:02X}/{theirs:02X}", place(*at))).collect();
                faults.push(("bytes".to_string(), format!("{} bytes said otherwise: {}", wrong_bytes.len(), some.join(" "))));
            }
            let drawn = &witness.as_ref().map_or(&open.stage, |one| &one.stage).picture;
            let wrong_dots: Vec<(usize, u8, u8)> = drawn.touched.iter().map(|&at| (at as usize, drawn.get(at as usize).unwrap_or(0), self.mirror.picture[at as usize])).filter(|dot| dot.1 != dot.2).collect();
            if !wrong_dots.is_empty() {
                let some: Vec<String> = wrong_dots.iter().take(EXAMPLES).map(|&(at, ours, theirs)| format!("{} {ours:02X}/{theirs:02X}", screen.told_dot(at))).collect();
                faults.push(("dots".to_string(), format!("{} dots differ: {}", wrong_dots.len(), some.join(" "))));
            }
            let mut wrong_colours = Vec::new();
            differing(&open.stage.colours, &self.mirror.colours, &mut |at| wrong_colours.push((at, open.stage.colours[at], self.mirror.colours[at])));
            if !wrong_colours.is_empty() {
                let some: Vec<String> = wrong_colours.iter().take(EXAMPLES).map(|(at, ours, theirs)| format!("{}.{} {ours}/{theirs}", at / 3, at % 3)).collect();
                faults.push(("colours".to_string(), format!("{} colour parts differ: {}", wrong_colours.len(), some.join(" "))));
            }
            for (which, from) in ORDER.into_iter().enumerate().filter(|one| ![4, 9, 10].contains(&one.0)) {
                if open.mind.registers[which] != regs[from] as u16 {
                    open.told.left.push((which as u8, regs[from] as u16));
                }
            }
            for (which, bit) in [(12u8, 0), (13, 6)] {
                let theirs = regs[FLAGS] >> bit & 1 != 0;
                if self.statements[open.which].back != Back::Interrupt && open.mind.flags[which as usize - 12] != theirs {
                    open.told.left.push((which, theirs as u16));
                }
            }
            for &(which, _) in &open.told.left {
                *tally.left.entry(which).or_default() += 1;
            }
            forget_unfinished(&mut open.told.writes);
            let unlike = unlike(&open.stage.marks, &open.told.writes);
            if !unlike.is_empty() {
                let shape: Vec<String> = unlike.iter().take(3).map(|one| format!("{:04X}", one.0)).collect();
                let some: Vec<String> = unlike.iter().take(EXAMPLES).map(|(port, said, heard)| format!("{port:04X} said {said:02X?} heard {heard:02X?}")).collect();
                faults.push((format!("ports {}", shape.join(" ")), format!("{} ports unlike: {}", unlike.len(), some.join(", "))));
            }
            if let Some(mut plant) = open.plant.take() {
                if plant.fault == Fault::Register {
                    plant.done = open.mind.set_ones().iter().any(|&which| open.told.left.iter().all(|one| one.0 as usize != which));
                    faults.push((String::new(), "left to run B".to_string()));
                }
                let texts: Vec<String> = faults.drain(..).map(|one| one.1).collect();
                if let Some(planner) = self.planner.as_deref_mut() {
                    planner.judged(open.which, open.call, plant, (!texts.is_empty()).then(|| texts.join("; ")));
                }
            }
            if let Some(witness) = witness.as_ref().filter(|_| wrong_dots.is_empty()) {
                let shaded = witness::settle(&open.stage.picture, &witness.stage.picture, &mut self.mirror.picture, &mut self.pointed);
                for &(at, ours) in &shaded {
                    self.pages[1][at as usize / PIECE] = true;
                    for layer in &mut self.layers {
                        if let Layer::Call(outer) = layer {
                            outer.stage.picture.adopt(at as usize, ours);
                        }
                    }
                }
                if !shaded.is_empty() {
                    let statement = &self.statements[open.which];
                    self.trace.shaded.entry(format!("{} {}", statement.place, statement.name)).or_default().add(screen, &shaded, &witness.pointer, session.now());
                }
            }
            let tally = &mut self.trace.tally[open.which];
            if faults.is_empty() {
                tally.equal += 1;
                if tally.cost.len() < 4000 {
                    let broken: u64 = open.told.broken.iter().map(|one| one.until - one.from).sum();
                    tally.cost.push((open.stage.dots, (now - open.told.begins).saturating_sub(broken)));
                }
            } else {
                tally.wrong += 1;
                let (shapes, texts): (Vec<String>, Vec<String>) = faults.into_iter().unzip();
                let fault = tally.faults.entry(shapes.join(", ")).or_insert_with(|| (0, format!("at {} ms: {}", session.now(), texts.join("; "))));
                fault.0 += 1;
            }
        }
        if open.seen {
            self.trace.calls[open.call] = std::mem::take(&mut open.told);
        }
        self.pool.push(open.stage);
        self.pool.extend(witness.map(|one| one.stage));
    }

    fn drop_stale(&mut self, session: &mut Session, regs: &Regs) {
        loop {
            let stale = match self.layers.last() {
                Some(Layer::Call(open)) => open.ss == regs[SS] && (regs[ESP] & 0xFFFF) > open.after,
                Some(Layer::Foreign(foreign)) => foreign.ss == regs[SS] && (regs[ESP] & 0xFFFF) > foreign.after,
                None => false,
            };
            if !stale {
                return;
            }
            if let Some(Layer::Call(open)) = self.layers.pop() {
                self.leave_call(session, open, true);
            }
        }
    }

    pub fn stop(&mut self, session: &mut Session) -> Result<(), String> {
        self.trace.stops += 1;
        self.hear(session, false)?;
        self.refresh(session);
        let regs = session.registers();
        let here = regs[LINEAR];
        *self.hot.entry(here).or_default() += 1;
        let sp = regs[ESP] & 0xFFFF;
        loop {
            match self.layers.last() {
                Some(Layer::Foreign(foreign)) if foreign.back == here && foreign.ss == regs[SS] && foreign.after == sp => {
                    let Some(Layer::Foreign(foreign)) = self.layers.pop() else { unreachable!() };
                    self.leave_foreign(session, foreign);
                }
                Some(Layer::Call(open)) if open.back == here && open.ss == regs[SS] && open.after == sp => {
                    let Some(Layer::Call(open)) = self.layers.pop() else { unreachable!() };
                    self.leave_call(session, open, false);
                }
                _ => break,
            }
        }
        self.drop_stale(session, &regs);
        let need = match self.layers.last() {
            Some(Layer::Call(open)) => Some(open.need.clone()),
            _ => None,
        };
        if let Some(Need::Call { segment, offset, far }) = &need {
            if *segment as u32 * 16 + *offset as u32 == here {
                self.compare_registers(&regs);
                self.push(session, Kind::Nested, if *far { 4 } else { 2 });
            }
        }
        if here == OLD_CLOCK && need == Some(Need::SystemTick) {
            self.push(session, Kind::OldClock, 6);
        } else if let Some(which) = self.vectors.iter().position(|&at| at == here) {
            if which < HARDWARE.len() {
                if !self.layers.is_empty() {
                    self.push(session, Kind::Interrupt, 6);
                }
            } else if let Some(need) = need {
                self.service(session, SERVICES[which - HARDWARE.len()], &regs, need)?;
            }
        }
        if let Some(&which) = self.entries.get(&here) {
            self.enter(session, which)?;
        }
        self.renew(session)
    }

    fn compare_registers(&mut self, regs: &Regs) {
        let Some(Layer::Call(open)) = self.layers.last() else { return };
        for which in PARAMETERS {
            if open.mind.registers[which] != regs[ORDER[which]] as u16 {
                *self.trace.tally[open.which].extra.entry(format!("calls with another {}", REGISTERS[which])).or_default() += 1;
            }
        }
    }

    fn service(&mut self, session: &mut Session, number: u8, regs: &Regs, need: Need) -> Result<(), String> {
        let (high, low) = ((regs[EAX] >> 8) as u8, regs[EAX] as u8);
        let kind = Kind::Service(number, high);
        let Some(Layer::Call(open)) = self.layers.last_mut() else { return Ok(()) };
        let meant = match (number, high, &need) {
            (0x21, 0x06, Need::Key) => regs[EDX] as u8 == 0xFF,
            (0x33, 0x00, Need::Clicks(button)) => low == 5 && regs[EBX] as u16 == *button,
            (0x33, 0x00, Need::Mouse) => low == 3,
            (0x33, 0x00, Need::PlaceMouse(x, y)) if low == 4 => {
                if (regs[ECX] as u16, regs[EDX] as u16) != (*x as u16, *y as u16) {
                    open.fault = format!("places the mouse at {x},{y}, the original at {},{}", regs[ECX] as u16, regs[EDX] as u16);
                }
                true
            }
            (0x33, 0x00, Need::Pointer { x, y, dots }) if low == 9 => {
                let at = regs[ES] as usize * 16 + regs[EDX] as u16 as usize;
                let there = seen_by_dos(session, at, MASKS);
                if ((regs[EBX] as i16, regs[ECX] as i16) != (*x, *y) || there != masks(dots)) && open.fault.is_empty() {
                    open.fault = "gives the mouse pointer another shape".to_string();
                }
                true
            }
            (0x10, 0x00, Need::Mode(mode)) => low == *mode,
            (0x10, 0x05, Need::Page(page)) => low == *page,
            (0x10, 0x02, Need::Cursor { page, x, y }) => {
                if ((regs[EBX] >> 8) as u8, regs[EDX] as u16) != (*page, u16::from_be_bytes([*y, *x])) && open.fault.is_empty() {
                    open.fault = format!("sets the cursor at {x},{y}, the original at {},{}", regs[EDX] as u8, (regs[EDX] >> 8) as u8);
                }
                true
            }
            (0x10, 0x01, Need::CursorRows(first, last)) => regs[ECX] as u16 == u16::from_be_bytes([*first, *last]),
            (0x21, _, Need::Dos) if open.mind.registers[0] >> 8 == high as u16 => {
                let wrong = dos_differs(&open.mind.registers, regs);
                if !wrong.is_empty() && open.fault.is_empty() {
                    open.fault = format!("DOS {high:02X} with another {}", wrong.join(" "));
                }
                true
            }
            (0x21, 0x40, Need::Write { handle, bytes }) if regs[EBX] as u16 == *handle => {
                let (at, many) = (regs[DS] as usize * 16 + regs[EDX] as u16 as usize, regs[ECX] as u16 as usize);
                let done = open.request.done;
                let with = open.witness.as_ref().and_then(|one| if let Need::Write { bytes, .. } = &one.need { Some(bytes) } else { None });
                if with.unwrap_or(bytes).get(done..done + many) != Some(&seen_by_dos(session, at, many)[..]) && open.fault.is_empty() {
                    open.fault = format!("writes other bytes into the file, from byte {done} of {}", bytes.len());
                }
                if with.is_some_and(|with| with != bytes) && open.fault.is_empty() {
                    open.fault = "writes its mouse pointer into the file".to_string();
                }
                true
            }
            (0x21, 0x3F, Need::Read { handle, .. }) => regs[EBX] as u16 == *handle,
            _ => false,
        };
        if meant {
            self.push(session, kind, 6);
        } else {
            let what = if number == 0x21 { format!("{number:02X}:{high:02X}") } else { format!("{number:02X}:{high:02X}{low:02X}") };
            *self.trace.tally[open.which].extra.entry(format!("asks {what}")).or_default() += 1;
        }
        Ok(())
    }

    pub fn begin(&mut self, session: &mut Session, under: &[(u32, u8)]) -> Result<(), String> {
        self.trace.speed = session.machine.cycles().ok_or("this core tells no speed")? as u64;
        self.mirror = Mirror { memory: session.machine.memory(RAM)[..WORLD].to_vec(), picture: session.machine.memory(VIDEO)[..VISIBLE].to_vec(), colours: colours(session) };
        for &(at, value) in under {
            let there = std::mem::replace(&mut self.mirror.picture[at as usize], value);
            self.pointed.insert(at, there);
        }
        self.last = self.mirror.memory.clone();
        self.last_picture = self.mirror.picture[..PLANES].to_vec();
        self.last_colours = self.mirror.colours.clone();
        if let Some(inks) = session.machine.inks() {
            self.chips.inks = Inks::of(inks);
        }
        self.trace.inks = self.chips.inks;
        self.trace.from = session.now();
        self.trace.start = self.last.clone();
        self.trace.picture = self.last_picture.clone();
        self.trace.colours = self.last_colours.clone();
        self.set_time(session);
        Ok(())
    }

    pub fn set_time(&mut self, session: &Session) {
        self.offset = session.machine.ms() as i64 - session.registers()[TICKS] as i64;
    }

    fn prove(&mut self, session: &Session) {
        let there = colours(session);
        let picture = without_pointer(&session.machine.memory(VIDEO)[..VISIBLE], &self.pointed, &self.mirror.picture);
        for (what, ours, theirs) in [("", &mut self.mirror.memory, &session.machine.memory(RAM)[..WORLD]), ("picture", &mut self.mirror.picture, &picture), ("colour", &mut self.mirror.colours, &there[..])] {
            if ours[..] != *theirs {
                let missed = &mut self.trace.missed;
                differing(ours, theirs, &mut |at| *missed.entry(if what.is_empty() { told_at(session.parts(), at as u32) } else { format!("{what} {at}") }).or_default() += 1);
                ours.copy_from_slice(theirs);
                self.pages.iter_mut().for_each(|pages| pages.fill(true));
            }
        }
        let screen = self.screen();
        if let Some(inks) = session.machine.inks().filter(|inks| !screen.same_inks(inks, &self.chips.inks.table())) {
            *self.trace.missed.entry(format!("inks {:02X?} for {inks:02X?}", self.chips.inks.table())).or_default() += 1;
            self.chips.inks = Inks::of(inks);
        }
    }

    pub fn frame(&mut self, session: &mut Session) -> Result<(), String> {
        self.hear(session, false)?;
        if self.trace.frames.len() < BOOTING || self.trace.frames.len() % PROVED == 0 {
            self.prove(session);
        }
        let regs = session.registers();
        let mut frame = Frame { sound: print_of(session.sound()), time: session.machine.time().unwrap_or(0), spot: (regs[CS], regs[EIP] & 0xFFFF), tick: self.tick.and_then(Tick::next), inside: self.ear.map(Ear::inside), inks: session.machine.inks().unwrap_or_else(|| self.chips.inks.table()), samples: if self.listens { session.sound().to_vec() } else { Vec::new() }, ..Frame::default() };
        for layer in &mut self.layers {
            if let Layer::Call(open) = layer {
                open.fresh = true;
            }
        }
        let mut held = [Vec::new(), Vec::new()];
        self.round += 1;
        for layer in self.layers.iter().rev() {
            let Layer::Call(open) = layer else { continue };
            if !open.seen || matches!(open.need, Need::Unseen(_)) {
                continue;
            }
            frame.either.extend(open.stage.hidden.iter().filter(|one| open.stage.is_hidden(*one.0, *one.1)).map(|(&at, &value)| (at, value)));
            for (which, (cells, there)) in [(&open.stage.memory, &mut self.mirror.memory), (&open.stage.picture, &mut self.mirror.picture)].into_iter().enumerate() {
                for &at in &cells.touched {
                    let ours = cells.get(at as usize).unwrap_or(0);
                    let unmet = std::mem::replace(&mut self.met[which][at as usize], self.round) != self.round;
                    if unmet && there[at as usize] != ours {
                        self.pages[which][at as usize / PIECE] = true;
                        held[which].push((at, std::mem::replace(&mut there[at as usize], ours)));
                    }
                }
            }
        }
        spans(&mut self.last, &self.mirror.memory, &mut self.pages[0], &mut frame.spans, &mut frame.bytes);
        spans(&mut self.last_picture, &self.mirror.picture[..PLANES], &mut self.pages[1], &mut frame.dots, &mut frame.drawn);
        frame.ahead = held[1].len() as u32;
        for (at, value) in held[0].drain(..) {
            self.mirror.memory[at as usize] = value;
            self.pages[0][at as usize / PIECE] = true;
        }
        for (at, value) in held[1].drain(..) {
            self.mirror.picture[at as usize] = value;
            self.pages[1][at as usize / PIECE] = true;
        }
        if self.mirror.colours != self.last_colours {
            frame.colours = self.mirror.colours.clone();
            self.last_colours = self.mirror.colours.clone();
        }
        self.trace.frames.push(frame);
        Ok(())
    }
}

fn forget_unfinished(heard: &mut [Port]) {
    let mut is_finished = [false; COLOURS / 3];
    for port in heard.iter_mut().rev() {
        let Some(part) = port.mark.and_then(|mark| mark.0.checked_sub(COLOUR)).map(usize::from).filter(|&part| part < COLOURS) else { continue };
        is_finished[part / 3] |= part % 3 == 2;
        if !is_finished[part / 3] {
            port.mark = None;
        }
    }
}

fn unlike(said: &[Mark], heard: &[Port]) -> Vec<(u16, Vec<u8>, Vec<u8>)> {
    let mut both: BTreeMap<u16, (Vec<u8>, Vec<u8>)> = BTreeMap::new();
    said.iter().for_each(|mark| both.entry(mark.0).or_default().0.push(mark.1));
    heard.iter().filter_map(|heard| heard.mark).for_each(|mark| both.entry(mark.0).or_default().1.push(mark.1));
    both.into_iter().filter(|(_, (said, heard))| said != heard).map(|(port, (said, heard))| (port, said, heard)).collect()
}

impl Open {
    fn is_under(&self, at: u32) -> bool {
        let dead = self.ss * 16 + self.after;
        at < dead && at + DEAD >= dead
    }

    fn keeps(&mut self, at: u32, by_stack: bool) -> bool {
        if by_stack {
            self.low = self.low.min(at);
        }
        self.is_under(at) && (by_stack || at >= self.low)
    }
}

fn is_of_the_stack(session: &Session, event: &Event) -> bool {
    let Some(who) = session.who(event) else { return true };
    if who.service.as_ref().is_some_and(|service| service.hardware) {
        return true;
    }
    let ram = session.machine.memory(RAM);
    let mut code = ram[who.address as usize..].iter().copied().take(LONGEST).skip_while(|byte| PREFIXES.contains(byte));
    let (Some(first), Some(second)) = (code.next(), code.next()) else { return false };
    let (kind, form, base) = (second >> 6, second >> 3 & 7, second & 7);
    let by_frame = matches!((kind, base), (0..=2, 2 | 3) | (1..=2, 6));
    match first {
        0x06 | 0x0E | 0x16 | 0x1E | 0x50..=0x57 | 0x60 | 0x68 | 0x6A | 0x9A | 0x9C | 0xC8 | 0xCC..=0xCE | 0xE8 => true,
        0xFF if [2, 3, 6].contains(&form) => true,
        _ => by_frame && WITH_FORM.iter().any(|codes| codes.contains(&first)),
    }
}

pub fn seen_by_dos(session: &Session, at: usize, many: usize) -> Vec<u8> {
    let picture = WORLD..WORLD + 0x1_0000;
    let low = COLOUR_TEXT..COLOUR_TEXT + 0x8000;
    let ram = session.machine.memory(RAM);
    let screen = Screen::of(ram[MODE], ram[LAST_ROW]);
    (at..at + many)
        .map(|at| if picture.contains(&at) { session.machine.memory(VIDEO)[in_planes(at - WORLD)] } else if low.contains(&at) { session.machine.memory(VIDEO)[screen.stored(at - COLOUR_TEXT)] } else { ram[at] })
        .collect()
}

impl Open {
    fn ask(&mut self, need: u8, given: Given) {
        let made = std::mem::take(&mut self.made);
        let mut held = std::mem::take(&mut self.held);
        let before = self.told.asks.iter().rev().find_map(|asked| match asked {
            Asked::Real { need: other, given, .. } if *other == need || !empty(given) => Some((*other, given)),
            _ => None,
        });
        if !self.fresh && empty(&given) && before == Some((need, &given)) {
            self.told.broken.append(&mut held);
            match self.told.asks.last_mut() {
                Some(Asked::Same(many)) => *many += 1,
                _ => self.told.asks.push(Asked::Same(1)),
            }
        } else {
            self.told.asks.push(Asked::Real { need, made, given });
        }
        self.fresh = false;
    }

    fn advance(&mut self, session: &Session, ground: &mut Ground) {
        let (memory, picture) = (&session.machine.memory(RAM)[..ALL], session.machine.memory(VIDEO));
        if ground.pointed && self.witness.is_none() && self.plant.is_none() {
            self.witness = Some(Witness::of(&self.mind, &self.stage, ground, picture));
        }
        let own = if self.witness.is_some() { ground.own } else { picture };
        self.need = run_on(&mut self.mind, &mut self.stage, &mut self.plant, (memory, own), self.seen, (&mut self.told.waits, &mut self.told.refreshes));
        if let Some(witness) = &mut self.witness {
            witness.need = run_on(&mut witness.mind, &mut witness.stage, &mut None, (memory, picture), false, (&mut 0.0, &mut 0));
            if !witness.goes_with(&self.need) && self.fault.is_empty() {
                self.fault = format!("goes another way without the mouse pointer in its picture: {} for {}", named(&self.need), named(&witness.need));
            }
        }
    }

    fn answered(&mut self, foreign: &Foreign, regs: &Regs, now: u64, session: &Session, ground: &mut Ground) {
        self.made.push(Made { at: foreign.began, until: now, regs: foreign.regs, pushed: foreign.pushed });
        let read = |at: usize, many: usize| seen_by_dos(session, at, many);
        if let Some(witness) = &mut self.witness {
            if let Some(given) = witness.request.answered(&witness.need, &mut witness.mind, &foreign.regs, regs, &read) {
                witness.mind.give(given);
            }
        }
        let Some(given) = self.request.answered(&self.need, &mut self.mind, &foreign.regs, regs, &read) else { return };
        self.ask(code(&self.need), given.clone());
        self.mind.give(given);
        self.advance(session, ground);
    }
}

fn run_on(mind: &mut Mind, stage: &mut Stage, plant: &mut Option<Plant>, (memory, picture): (&[u8], &[u8]), seen: bool, (waits, refreshes): (&mut f64, &mut u32)) -> Need {
    loop {
        let mut view = View { stage: &mut *stage, memory, picture };
        let need = match plant {
            Some(plant) => mind.run(&mut Planter { host: &mut view, plant }, STEPS),
            None => mind.run(&mut crate::sharp::show::Heard { view: &mut view, seen }, STEPS),
        };
        match &need {
            Need::Wait(ms) => *waits += ms,
            Need::WaitFrame => *refreshes += 1,
            Need::TickDone => stage.marks.push((DONE, DONE as u8)),
            Need::Clock(divisor) => stage.marks.extend(clock_marks(*divisor)),
            _ => return need,
        }
        mind.give(Given::Nothing);
    }
}

pub fn watched(session: &Session, span: &Span, event: &Event, offset: i64, speed: u64) -> Option<(u64, String)> {
    let Where::Place(place) = &span.at else { return None };
    let at = session.parts().linear(place)?;
    let touches = event.area == Area::Memory && event.at < at + span.bytes && at < event.at + event.bytes;
    let time = (event.ms as i64 - offset) as u64 * speed + event.cycle as u64;
    let who = session.who(event).map_or_else(String::new, |who| who.to_string());
    touches.then(|| (time, format!("{} {who}: {:0width$X} at {}", event.kind.word(), event.value, told_at(session.parts(), event.at), width = event.bytes as usize * 2)))
}

pub fn shadow<'a>(game: &Game, play: &Play, statements: &'a [Statement], watch: Option<&Span>, planner: Option<&'a mut Planner>) -> Result<Trace, String> {
    let mut session = play.open(game, true)?;
    let kinds = if watch.is_some() { "read,write,in,out" } else { "write,in,out" };
    session.guard(Some(&What { kinds: kinds.parse::<Kinds>()?, only: Vec::new() }))?;
    let mut driver = Driver::new(play)?;
    let mut shadow = Shadow::new(statements);
    shadow.watch = watch.cloned();
    shadow.planner = planner;
    shadow.tick = play.tick();
    shadow.ear = play.ear();
    shadow.begin(&mut session, &play.under)?;
    'play: loop {
        if !session.mid_frame() {
            while !driver.drive(&mut session)? {
                if play.leave.is_none() || shadow.layers.is_empty() && driver.rests(&session) {
                    break 'play;
                }
                driver.longer();
            }
            shadow.hear(&mut session, true)?;
            shadow.renew(&mut session)?;
            shadow.set_time(&session);
        }
        match session.next()? {
            Step::Frame => shadow.frame(&mut session).map(|_| crate::sharp::show::frame(&mut session))?,
            Step::Before(_) => shadow.stop(&mut session)?,
            Step::After(_) => {}
        }
    }
    shadow.prove(&session);
    let under: Vec<(u32, u8)> = shadow.pointed.keys().map(|&at| (at, shadow.mirror.picture[at as usize])).collect();
    shadow.cut();
    let mut trace = shadow.trace;
    trace.busy = shadow.hot.iter().map(|(&at, &many)| (told_at(session.parts(), at), many)).collect();
    trace.reached = play.reached(&session).or_else(|| play.ended(&session, true));
    if play.leave.is_some() {
        trace.left = Some((session.save()?, driver.pointer, under));
    }
    trace.end = session.now();
    trace.acts = driver.done;
    Ok(trace)
}
