use crate::change::{linear, Ask, Canvas, Change, Laid, Layout, Live, Number, Own, Pen, Picture, Press, Room, Taken, World, NOTHING};
use crate::heard::{At, Hearer, Hearing, Sign};
use crate::kept::{Put, Take};
use crate::moment::{Moment, Origin};
use crate::parts::{Loaded, Parts};
use crate::pieces::Lying;
use crate::place::Place;
use crate::record::{Doer, Event, What};
use crate::script::Script;
use machine::disk::spans_of;
use machine::{key_name, key_number, Input, Joystick, Keys, Machine, Mouse, Regs, CS, DISK, DS, EAX, ECX, EDX, EIP, ESP, FRAME_MS, KEY_COUNT, LINEAR, NO_KEYS, RAM, SOUND_RATE, SS};
use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DOS: u8 = 0x21;
const BIOS_KEYS: u8 = 0x16;
const MOUSE: u8 = 0x33;
const CALLS: [u8; 3] = [DOS, BIOS_KEYS, MOUSE];
const LOAD_PROGRAM: u8 = 0x4B;
const READ_FILE: u8 = 0x3F;
const OWN_HANDLER: [u8; 3] = [0xFB, 0xFE, 0x38];
const OWN_WAYS_OUT: [u32; 2] = [5, 6];
const MOST_RETURNS: usize = 16;
const DEEP: usize = 512;
const ONE_WORK: usize = 64;
const NEAR_CALL: (usize, u8) = (3, 0xE8);
const FAR_CALL: (usize, u8) = (5, 0x9A);
const OF_FLAGS: (u16, u16) = (0x822A, 0x0202);
const WORK_MS: u64 = 500;
const TURNS: u64 = 30;
const SLICE_MS: u64 = 200;
const FINER: Duration = Duration::from_millis(150);
const VIDEO_MEMORY: u32 = 0xA0000;
const MOUSE_FIELD: (i32, i32) = (800, 600);
const SCREEN_MODE: usize = 0x449;
const TICKS: usize = 18;
const NO_RECORDER: &str = "this core has no recorder: start the game afresh on the recording core (PORTKIT_CORE=recording)";
const FRAME_SAMPLES: usize = SOUND_RATE * FRAME_MS as usize / 1000 * 2;
static SILENCE: [i16; FRAME_SAMPLES] = [0; FRAME_SAMPLES];

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Step {
    Frame,
    Before(Place),
    After(Place),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Halt {
    Time,
    Place,
    Mark(String),
    End,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Change(usize, usize),
    Watch(usize),
    Probe(usize),
    Call(u8),
    Loaded,
    Fetch,
    Pieces,
    Read,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Reading {
    back: u32,
    to: u32,
    bytes: u32,
}

struct Written {
    at: u32,
    old: Vec<u8>,
    new: Vec<u8>,
}

struct Slot {
    change: Box<dyn Change>,
    name: String,
    on: bool,
    leaving: bool,
    first: (bool, Vec<u8>),
    written: Vec<Written>,
    laid: Vec<Laid>,
}

struct Onlooker {
    change: Box<dyn Change>,
    first: Vec<u8>,
    file: Vec<u8>,
}

impl Onlooker {
    fn open(&mut self, machine: &Machine) {
        self.file.clear();
        let Some(name) = self.change.reads() else { return };
        let image = machine.memory(DISK);
        let spans = spans_of(image, name).unwrap_or_default();
        self.file.extend(spans.into_iter().filter_map(|span| image.get(span)).flatten());
    }
}

pub struct Session {
    pub machine: Machine,
    parts: Parts,
    up: String,
    origin: Origin,
    slots: Vec<Slot>,
    onlookers: Vec<Onlooker>,
    taken: Vec<Taken>,
    asks: Vec<Ask>,
    presses: Vec<Press>,
    held: Keys,
    joysticks: [Joystick; 2],
    mouse: Mouse,
    stops: HashMap<u32, Vec<Target>>,
    scripted: HashMap<u32, Vec<Target>>,
    readings: Vec<Reading>,
    vectors: [u32; CALLS.len()],
    dirty: bool,
    returns: Vec<u32>,
    watched: Vec<(Place, u64)>,
    probes: Vec<Place>,
    looks: u64,
    waits: bool,
    second_byte: bool,
    phase: Step,
    standing: bool,
    stood: u64,
    fold: Fold,
    hearing: Option<Box<Hearing>>,
    guard: Option<Guard>,
    late: Vec<(String, bool)>,
    unmet: Vec<Unmet>,
    asked_at: u64,
    ahead: bool,
    quiet: Option<Quiet>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Unmet {
    pub name: String,
    pub wish: bool,
    pub why: String,
}

struct Quiet {
    lookers: Vec<usize>,
    until: u64,
}

struct Guard {
    id: usize,
    kept: Rc<RefCell<(At, Vec<Event>)>>,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Fold {
    of: (usize, usize, u8),
    by: (usize, usize),
}

macro_rules! world {
    ($s:expr) => {{
        let (now, cycles, regs, reach, palette) = ($s.machine.ms(), $s.machine.cycles(), $s.machine.registers(), $s.machine.reach(), $s.machine.palette());
        let (ram, dots) = $s.machine.both();
        let log = $s.hearing.as_mut().map(|hearing| &mut hearing.log);
        World { now, clock: now + $s.stood, cycles, pulse: (regs[TICKS], regs[TICKS + 1]), parts: &$s.parts, up: &$s.up, disk: &$s.origin.disk, file: &[], asks: &mut $s.asks, presses: &mut $s.presses, ram, own: None, dots, reach, palette, looks: &mut $s.looks, log }
    }};
}

macro_rules! pen {
    ($s:expr, $whose:expr) => {
        Pen { whose: $whose, log: $s.hearing.as_mut().map(|hearing| &mut hearing.log), ram: $s.machine.ram() }
    };
}

macro_rules! hand {
    ($s:expr, $which:expr) => {{
        let whose = $which;
        let Slot { change, on, laid, .. } = &mut $s.slots[whose];
        (change, World { own: Some(Own { whose, on: *on, taken: &mut $s.taken, laid }), ..world!($s) })
    }};
}

fn kept(change: &dyn Change) -> Vec<u8> {
    let mut to = Put::default();
    change.keep(&mut to);
    to.into_bytes()
}

impl Slot {
    fn write(&mut self, parts: &Parts, pen: &mut Pen) {
        for Number { place, old, new } in self.change.numbers() {
            for at in parts.all(&place) {
                let Some(there) = pen.ram.get(at as usize..at as usize + old.len()) else { continue };
                if old.len() == new.len() && there == old.as_slice() && parts.is_intact(pen.ram, at, old.len()) {
                    pen.put(at as usize, &new);
                    self.written.retain(|written| written.at != at);
                    self.written.push(Written { at, old: old.clone(), new: new.clone() });
                }
            }
        }
    }

    fn take_back(&mut self, parts: &Parts, pen: &mut Pen) {
        self.written.drain(..).for_each(|written| written.undo(parts, pen));
    }
}

impl Written {
    fn undo(self, parts: &Parts, pen: &mut Pen) {
        let there = pen.ram.get(self.at as usize..self.at as usize + self.new.len());
        if parts.is_intact(pen.ram, self.at, self.new.len()) && there == Some(&self.new) {
            pen.put(self.at as usize, &self.old);
        }
    }
}

impl Session {
    pub fn new(machine: Machine, parts: Parts, up: &str, origin: Origin) -> Session {
        Session {
            machine,
            parts,
            up: up.to_string(),
            origin,
            slots: Vec::new(),
            onlookers: Vec::new(),
            taken: Vec::new(),
            asks: Vec::new(),
            presses: Vec::new(),
            held: NO_KEYS,
            joysticks: Default::default(),
            mouse: Mouse::default(),
            stops: HashMap::new(),
            scripted: HashMap::new(),
            readings: Vec::new(),
            vectors: [0; CALLS.len()],
            dirty: true,
            returns: Vec::new(),
            watched: Vec::new(),
            probes: Vec::new(),
            looks: 0,
            waits: false,
            second_byte: false,
            phase: Step::Frame,
            standing: false,
            stood: 0,
            fold: Fold::default(),
            hearing: None,
            guard: None,
            late: Vec::new(),
            unmet: Vec::new(),
            asked_at: 0,
            ahead: false,
            quiet: None,
        }
    }

    pub fn origin(&self) -> &Origin {
        &self.origin
    }

    pub fn parts(&self) -> &Parts {
        &self.parts
    }

    pub fn world(&mut self) -> World<'_> {
        world!(self)
    }

    pub fn now(&self) -> u64 {
        self.machine.ms()
    }

    pub fn clock(&self) -> u64 {
        self.machine.ms() + self.stood
    }

    pub fn is_up(&self) -> bool {
        self.parts.base(&self.up).is_some()
    }

    pub fn stops(&self) -> usize {
        self.stops.len()
    }

    pub fn looks(&self) -> u64 {
        self.looks
    }

    pub fn waits_for_a_key(&self) -> bool {
        self.waits && !self.in_the_program()
    }

    fn in_the_program(&self) -> bool {
        self.parts.base(&self.up).is_some_and(|up| (up..VIDEO_MEMORY).contains(&self.machine.registers()[LINEAR]))
    }

    pub fn stands(&self) -> bool {
        self.standing
    }

    pub fn park(&mut self) -> Result<(), String> {
        self.machine.park()
    }

    pub fn wake(&mut self) -> Result<(), String> {
        self.machine.wake()
    }

    pub fn add(&mut self, change: Box<dyn Change>, on: bool) -> Result<(), String> {
        let name = change.name().to_string();
        if self.slots.iter().any(|slot| slot.name == name) {
            return Err(format!("two changes are named {name}"));
        }
        if change.is_onlooker() {
            let first = kept(&*change);
            self.onlookers.push(Onlooker { change, first, file: Vec::new() });
            return Ok(());
        }
        let first = (on, kept(&*change));
        self.slots.push(Slot { change, name, on, leaving: false, first, written: Vec::new(), laid: Vec::new() });
        if on {
            self.tell(self.slots.len() - 1);
        }
        self.renew()
    }

    fn those_on(&self) -> Vec<usize> {
        (0..self.slots.len()).filter(|&which| self.slots[which].on).collect()
    }

    fn tell(&mut self, which: usize) {
        let parts = self.parts.loaded().iter().map(|loaded| self.parts.name(loaded).to_string());
        let pieces = self.parts.pieces().filter(|pieces| !pieces.lying().is_empty()).map(|pieces| pieces.told().file.clone());
        for part in parts.chain(pieces).collect::<Vec<_>>() {
            let (change, mut world) = hand!(self, which);
            change.loaded(&mut world, &part);
        }
    }

    fn let_go(&mut self, which: usize) -> bool {
        let slot = &mut self.slots[which];
        if !slot.leaving || slot.change.inside() {
            return false;
        }
        slot.leaving = false;
        slot.laid.drain(..).rev().for_each(|laid| laid.take_back(&self.parts, &mut pen!(self, Some(which))));
        slot.change.left();
        self.give_back(|whose| whose == Some(which));
        true
    }

    fn give_back(&mut self, whose: impl Fn(Option<usize>) -> bool) {
        let mut pen = pen!(self, None);
        for taken in self.taken.iter_mut().filter(|taken| taken.whose.is_some() && whose(taken.whose)) {
            taken.whose = None;
            taken.clear(&mut pen);
        }
        while let Some(taken) = self.taken.pop_if(|taken| taken.whose.is_none()) {
            taken.give_back(&mut pen);
        }
    }

    pub fn rooms(&self) -> Vec<Range<usize>> {
        let ram = self.machine.memory(RAM);
        let own = self.taken.iter().map(|taken| taken.at..taken.at + if taken.whose.is_some() { taken.was.len() } else { 16 });
        let before = self.taken.last().and_then(|taken| taken.before(ram)).map(|at| at..at + 16);
        own.chain(before).collect()
    }

    pub fn is_untouched(&self) -> bool {
        self.taken.is_empty() && !self.slots.iter().any(|slot| slot.on || slot.leaving)
    }

    pub fn switches(&self) -> Vec<(String, bool)> {
        let on = |slot: &Slot| self.late.iter().find(|late| late.0 == slot.name).map_or(slot.on, |late| late.1);
        self.slots.iter().map(|slot| (slot.name.clone(), on(slot))).collect()
    }

    pub fn unmet(&self) -> &[Unmet] {
        &self.unmet
    }

    pub fn wishes(&self, mut switches: Vec<(String, bool)>) -> Vec<(String, bool)> {
        for (name, on) in &mut switches {
            *on = self.unmet.iter().find(|unmet| unmet.name == *name).map_or(*on, |unmet| unmet.wish);
        }
        switches
    }

    pub fn told(&self) -> Vec<String> {
        let told = |slot: &Slot| {
            let numbers: Vec<Number> = slot.change.numbers();
            let in_place = numbers.iter().filter(|number| self.parts.all(&number.place).any(|at| slot.written.iter().any(|written| written.at == at))).count();
            let counted = (!numbers.is_empty()).then(|| format!("{in_place} of {} numbers in place", numbers.len()));
            let own = Some(slot.change.told()).filter(|told| !told.is_empty());
            let state = if slot.on { "on" } else { "off" };
            [Some(format!("{} {state}", slot.name)), counted, own].into_iter().flatten().collect::<Vec<_>>().join("; ")
        };
        self.slots.iter().map(told).collect()
    }

    fn slot(&self, name: &str) -> Result<usize, String> {
        self.slots.iter().position(|slot| slot.name == name).ok_or_else(|| {
            let known: Vec<&str> = self.slots.iter().map(|slot| slot.name.as_str()).collect();
            format!("no change is named {name}; there are: {}", known.join(", "))
        })
    }

    pub fn switch(&mut self, name: &str, on: bool) -> Result<(), String> {
        let index = self.slot(name)?;
        self.late.retain(|late| late.0 != name);
        self.unmet.retain(|unmet| unmet.name != name);
        if self.slots[index].on == on {
            return Ok(());
        }
        self.quiet.take_if(|quiet| quiet.lookers.contains(&index));
        let slot = &mut self.slots[index];
        (slot.on, slot.leaving) = (on, !on);
        if on {
            self.tell(index);
        } else {
            slot.take_back(&self.parts, &mut pen!(self, Some(index)));
        }
        let (change, mut world) = hand!(self, index);
        change.switched(&mut world, on);
        self.let_go(index);
        self.renew()
    }

    fn at_work(&mut self) -> Vec<usize> {
        let regs = self.machine.registers();
        let world = world!(self);
        let (code, top) = (regs[CS] as u16, regs[SS] as usize * 16 + (regs[ESP] as usize & 0xFFFF));
        let words: Vec<u16> = (0..DEEP).map(|word| top + word * 2).filter(|at| at + 2 <= world.ram.len()).map(|at| world.word(at)).collect();
        let is_call = |at: usize, (back, call): (usize, u8)| at.checked_sub(back).and_then(|from| world.ram.get(from)) == Some(&call);
        let near = words.iter().map(|&offset| linear(code, offset)).filter(|&at| is_call(at, NEAR_CALL));
        let far = words.windows(2).map(|two| linear(two[1], two[0])).filter(|&at| is_call(at, FAR_CALL));
        let broken_off = words.windows(3).filter(|three| three[2] & OF_FLAGS.0 == OF_FLAGS.1).map(|three| linear(three[1], three[0]));
        [regs[LINEAR] as usize].into_iter().chain(near).chain(far).chain(broken_off).collect()
    }

    fn is_strange(&self, which: usize, written: &Written) -> bool {
        let is_known = |number: &Number| (&number.old, &number.new) == (&written.old, &written.new) && self.parts.all(&number.place).any(|at| at == written.at);
        !self.slots[which].change.numbers().iter().any(is_known)
    }

    fn waits_for_its_bytes(&self, which: usize) -> bool {
        let ram = self.machine.memory(RAM);
        let is_old = |number: &Number, at: usize| ram.get(at..at + number.old.len()) == Some(&number.old) && self.parts.is_intact(ram, at as u32, number.old.len());
        self.slots[which].change.numbers().iter().any(|number| self.parts.all(&number.place).any(|at| is_old(number, at as usize)))
    }

    fn misfit(&self, which: usize) -> Option<Place> {
        let (slot, ram) = (&self.slots[which], self.machine.memory(RAM));
        let is_other = |number: &Number, at: usize| {
            let there = ram.get(at..at + number.old.len());
            there != Some(&number.old) && there != Some(&number.new) && self.parts.is_intact(ram, at as u32, number.old.len())
        };
        let numbers = if slot.written.is_empty() { slot.change.numbers() } else { Vec::new() };
        let other = numbers.into_iter().find(|number| self.parts.all(&number.place).any(|at| is_other(number, at as usize)));
        other.map(|number| number.place)
    }

    fn is_at_work(&self, which: usize, at_work: &[usize]) -> bool {
        let numbers = self.slots[which].change.numbers();
        let there = numbers.iter().flat_map(|number| self.parts.all(&number.place).map(|at| at as usize..at as usize + number.old.len()));
        let mut all: Vec<Range<usize>> = there.chain(self.slots[which].written.iter().map(|written| written.at as usize..written.at as usize + written.new.len())).collect();
        all.sort_by_key(|one| one.start);
        all.dedup_by(|next, one| {
            let is_one = next.start <= one.end + ONE_WORK;
            if is_one { one.end = one.end.max(next.end) }
            is_one
        });
        all.iter().any(|one| at_work.iter().any(|&at| one.start < at && at < one.end))
    }

    pub fn settle(&mut self, switches: &[(String, bool)]) -> Result<(), String> {
        self.asked_at = self.now();
        self.unmet.clear();
        self.turn(switches)?;
        self.look_around()
    }

    fn turn(&mut self, switches: &[(String, bool)]) -> Result<(), String> {
        let wanted = |(which, slot): (usize, &Slot)| Some((which, slot.name.clone(), switches.iter().find(|one| one.0 == slot.name)?.1));
        let wanted: Vec<(usize, String, bool)> = self.slots.iter().enumerate().filter_map(wanted).collect();
        let mut at_work = self.at_work();
        if self.now() >= self.asked_at + WORK_MS {
            at_work.truncate(1);
        }
        self.late.clear();
        for turn in [false, true] {
            for (which, name, on) in wanted.iter().filter(|one| one.2 == turn) {
                let which = *which;
                let is_strange = self.slots[which].written.iter().any(|written| self.is_strange(which, written));
                if self.slots[which].on == *on && !is_strange && !(*on && (self.waits_for_its_bytes(which) || self.misfit(which).is_some())) {
                    continue;
                }
                if self.is_at_work(which, &at_work) {
                    self.slots[which].on &= !on;
                    self.late.push((name.clone(), *on));
                    continue;
                }
                let (strange, known) = std::mem::take(&mut self.slots[which].written).into_iter().partition(|written| self.is_strange(which, written));
                self.slots[which].written = known;
                let strange: Vec<Written> = strange;
                strange.into_iter().rev().for_each(|written| written.undo(&self.parts, &mut pen!(self, Some(which))));
                let misfit = self.misfit(which).filter(|_| *on).map(|place| format!("other bytes lie at {place}"));
                let Some(why) = misfit.or_else(|| self.switch(name, *on).err()) else { continue };
                self.switch(name, !on)?;
                self.unmet.push(Unmet { name: name.clone(), wish: *on, why });
            }
        }
        self.renew()
    }

    fn is_quiet(&self, which: usize) -> bool {
        self.quiet.as_ref().is_some_and(|quiet| quiet.lookers.contains(&which))
    }

    pub fn has_looked_ahead(&self) -> bool {
        self.quiet.is_some()
    }

    fn lookers(&self) -> Option<(Vec<usize>, Place, Place)> {
        let is_one = |&which: &usize| {
            let change = &self.slots[which].change;
            self.slots[which].on && change.numbers().is_empty() && !change.places().is_empty() && kept(&**change).is_empty()
        };
        let places = self.slots[(0..self.slots.len()).find(is_one)?].change.places();
        let lookers = (0..self.slots.len()).filter(is_one).filter(|&which| self.slots[which].change.places() == places).collect();
        Some((lookers, places.first()?.clone(), places.last()?.clone()))
    }

    fn look(&mut self, lookers: &[usize]) {
        for &which in lookers {
            let (change, mut world) = hand!(self, which);
            change.tick(&mut world);
        }
    }

    fn see(&mut self, lookers: &[usize], stations: [&Place; 3], most_ms: u64, patience: Duration) -> Result<bool, String> {
        let start = self.clock();
        let end = start + most_ms;
        while self.clock() < start + TURNS {
            self.live();
            self.advance()?;
        }
        for station in stations {
            loop {
                self.live();
                if self.clock() >= end {
                    return Ok(false);
                }
                if self.run_to(station, SLICE_MS)? {
                    break;
                }
            }
        }
        let begun = Instant::now();
        let mut whole = None;
        while begun.elapsed() < patience {
            self.look(lookers);
            if self.live().is_some() {
                if self.finer() > 1 || whole.get_or_insert_with(Instant::now).elapsed() >= FINER {
                    return Ok(true);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(false)
    }

    pub fn look_ahead(&mut self, most_ms: u64, patience: Duration) -> Result<bool, String> {
        let Some((lookers, first, last)) = self.lookers().filter(|_| !self.mid_frame()) else { return Ok(false) };
        self.look_around()?;
        let (here, asks, late) = (self.save()?, std::mem::take(&mut self.asks), std::mem::take(&mut self.late));
        for &which in &lookers {
            self.slots[which].change.restore(&mut Take::new(&[]))?;
        }
        (self.ahead, self.quiet) = (true, None);
        let seen = self.see(&lookers, [&first, &last, &first], most_ms, patience).unwrap_or(false);
        self.ahead = false;
        let until = self.now();
        self.open(&here, &lookers)?;
        (self.asks, self.late) = (asks, late);
        if seen {
            self.quiet = Some(Quiet { lookers, until });
        } else {
            for which in lookers {
                self.slots[which].change.restore(&mut Take::new(&[]))?;
            }
        }
        Ok(seen)
    }

    pub fn change<T: Change>(&self, name: &str) -> Option<&T> {
        let any: &dyn Any = &*self.slots[self.slot(name).ok()?].change;
        any.downcast_ref()
    }

    pub fn change_mut<T: Change>(&mut self, name: &str) -> Option<&mut T> {
        let index = self.slot(name).ok()?;
        let any: &mut dyn Any = &mut *self.slots[index].change;
        any.downcast_mut()
    }

    pub fn onlooker<T: Change>(&self) -> Option<&T> {
        self.onlookers.iter().find_map(|one| (&*one.change as &dyn Any).downcast_ref())
    }

    pub fn asked(&mut self) -> Vec<Ask> {
        std::mem::take(&mut self.asks)
    }

    pub fn watch(&mut self, places: &[Place]) -> Result<(), String> {
        self.watched = places.iter().map(|place| (place.clone(), 0)).collect();
        self.set_stops()
    }

    pub fn passed(&self) -> &[(Place, u64)] {
        &self.watched
    }

    pub fn probe(&mut self, places: &[Place]) -> Result<(), String> {
        self.probes = places.to_vec();
        self.set_stops()
    }

    fn vectors(&mut self) -> [u32; CALLS.len()] {
        let world = world!(self);
        CALLS.map(|number| linear(world.word(number as usize * 4 + 2), world.word(number as usize * 4)) as u32)
    }

    fn set_stops(&mut self) -> Result<(), String> {
        self.vectors = self.vectors();
        let mut stops: HashMap<u32, Vec<Target>> = HashMap::new();
        let mut scripted: HashMap<u32, Vec<Target>> = HashMap::new();
        let put = |to: &mut HashMap<u32, Vec<Target>>, at: u32, target: Target| {
            let targets = to.entry(at).or_default();
            if !targets.contains(&target) {
                targets.push(target);
            }
        };
        let mut set = |at: u32, target: Target| put(&mut stops, at, target);
        for (number, at) in CALLS.into_iter().zip(self.vectors).filter(|call| call.1 != 0) {
            set(at, Target::Call(number));
        }
        if self.dirty {
            let own = self.vectors[0] as usize;
            if self.machine.ram().get(own..own + 3) == Some(&OWN_HANDLER) {
                OWN_WAYS_OUT.into_iter().for_each(|way| set(own as u32 + way, Target::Loaded));
            }
        }
        self.returns.iter().for_each(|&at| set(at, Target::Loaded));
        self.readings.iter().for_each(|reading| set(reading.back, Target::Read));
        let mut stop = |place: &Place, target: Target| {
            for at in self.parts.all(place) {
                if self.parts.is_script(at) { put(&mut scripted, at, target) } else { set(at, target) }
            }
        };
        for (which, slot) in self.slots.iter().enumerate().filter(|slot| slot.1.on || slot.1.leaving) {
            for (own, place) in slot.change.places().iter().enumerate() {
                stop(place, Target::Change(which, own));
            }
        }
        for (which, (place, _)) in self.watched.iter().enumerate() {
            stop(place, Target::Watch(which));
        }
        for (which, place) in self.probes.iter().enumerate() {
            stop(place, Target::Probe(which));
        }
        if let Some(script) = self.parts.pieces().map(|pieces| pieces.told()) {
            script.loaded.iter().for_each(|place| stop(place, Target::Pieces));
            if !scripted.is_empty() {
                self.parts.all(&script.fetch).for_each(|at| put(&mut stops, at, Target::Fetch));
            }
        }
        let mut at: Vec<u32> = stops.keys().copied().collect();
        at.sort_unstable();
        self.stops = stops;
        self.scripted = scripted;
        self.machine.set_stops(&at)
    }

    pub fn renew(&mut self) -> Result<(), String> {
        self.write_numbers();
        self.set_stops()
    }

    fn write_numbers(&mut self) {
        for (which, slot) in self.slots.iter_mut().enumerate().filter(|slot| slot.1.on) {
            slot.write(&self.parts, &mut pen!(self, Some(which)));
        }
    }

    pub fn find_parts(&mut self) -> Result<(), String> {
        self.dirty = false;
        let before = self.parts.loaded().to_vec();
        let found = self.parts.find(self.machine.ram());
        if found {
            self.new_map()?;
        }
        self.find_pieces()?;
        if found {
            let is_new = |new: &&Loaded| match new.by_dos {
                true => !before.contains(new),
                false => !before.iter().any(|old| (old.part, old.base) == (new.part, new.base)),
            };
            let new: Vec<String> = self.parts.loaded().iter().filter(is_new).map(|new| self.parts.name(new).to_string()).collect();
            self.loaded(&new);
        }
        self.renew()
    }

    fn loaded(&mut self, new: &[String]) {
        for slot in &mut self.slots {
            let numbers = slot.change.numbers();
            let there: Vec<u32> = numbers.iter().flat_map(|number| self.parts.all(&number.place)).collect();
            slot.written.retain(|written| there.contains(&written.at));
            slot.laid.retain(|laid| !new.contains(&laid.place.part) && laid.is_there(&self.parts));
        }
        for which in self.those_on() {
            for part in new {
                let (change, mut world) = hand!(self, which);
                change.loaded(&mut world, part);
            }
        }
    }

    pub fn find_pieces(&mut self) -> Result<(), String> {
        let lying = |parts: &Parts| parts.pieces().map(|pieces| pieces.lying().to_vec()).unwrap_or_default();
        let before = lying(&self.parts);
        if self.parts.find_pieces(self.machine.ram()) {
            self.new_map()?;
            let is_new = lying(&self.parts).iter().any(|new| !before.contains(new));
            let file = self.parts.pieces().map(|pieces| pieces.told().file.clone()).filter(|_| is_new);
            self.loaded(file.as_slice());
        }
        self.renew()
    }

    fn file_read(&mut self, back: u32) -> Result<(), String> {
        let ended = self.readings.iter().position(|reading| reading.back == back).map(|at| self.readings.remove(at));
        let ram = self.machine.ram();
        let read = ended.map(|reading| reading.to as usize..(reading.to + reading.bytes) as usize).unwrap_or_default();
        if self.parts.comes(ram, read.clone()) {
            self.find_parts()
        } else if self.parts.is_read(ram, read) {
            self.find_pieces()
        } else {
            self.set_stops()
        }
    }

    pub fn script_here(&self) -> Option<Place> {
        let regs = self.machine.registers();
        let script = self.parts.pieces()?.told();
        self.parts.all(&script.fetch).find(|&at| at == regs[LINEAR])?;
        self.parts.place_of(script.position.linear(&regs) as u32)
    }

    fn call_made(&mut self, number: u8, regs: &Regs) -> Result<(), String> {
        let (function, low) = ((regs[EAX] >> 8) as u8, regs[EAX] as u8);
        if self.dirty && number == DOS && function != LOAD_PROGRAM {
            self.find_parts()?;
        }
        let stack = regs[SS] as usize * 16 + (regs[ESP] as usize & 0xFFFF);
        let world = world!(self);
        let (back, caller) = (world.word(stack), world.word(stack + 2));
        let empty = world.keys_waiting() == 0;
        let extended = !empty && world.first_key() & 0xFF == 0;
        let inside = world.base(world.up).is_some_and(|up| (up as u32..VIDEO_MEMORY).contains(&(caller as u32 * 16)));
        let looked = match (number, function) {
            (DOS, 0x06) if regs[EDX] as u8 == 0xFF => {
                let second = std::mem::replace(&mut self.second_byte, extended);
                empty && !second
            }
            (DOS, 0x0B) => empty,
            (BIOS_KEYS, 0x01 | 0x11) => empty && inside,
            (MOUSE, 0) => low == 3 || low == 5,
            _ => false,
        };
        if looked {
            self.world().looked();
        }
        self.waits = match (number, function) {
            (BIOS_KEYS, 0x00 | 0x10) if inside => empty,
            (DOS, 0x01 | 0x07 | 0x08 | 0x0A) => empty,
            _ => self.waits && empty && !inside,
        };
        if number == DOS && function == READ_FILE && (self.parts.pieces().is_some() || self.parts.waits()) {
            let back = linear(caller, back) as u32;
            self.readings.retain(|other| other.back != back);
            self.readings.push(Reading { back, to: linear(regs[DS] as u16, regs[EDX] as u16) as u32, bytes: regs[ECX] & 0xFFFF });
            self.set_stops()?;
        }
        if number == DOS && function == LOAD_PROGRAM {
            self.dirty = true;
            let at = linear(caller, back) as u32;
            self.returns.retain(|&other| other != at);
            self.returns.push(at);
            if self.returns.len() > MOST_RETURNS {
                self.returns.remove(0);
            }
            self.set_stops()?;
        }
        Ok(())
    }

    fn targets(&self, regs: &Regs) -> impl Iterator<Item = Target> + '_ {
        let targets = self.stops.get(&regs[LINEAR]);
        let scripted = targets.filter(|targets| targets.contains(&Target::Fetch)).and_then(|_| {
            let position = self.parts.pieces()?.told().position.linear(regs) as u32;
            self.scripted.get(&position)
        });
        targets.into_iter().chain(scripted).flatten().copied()
    }

    fn probed(&self, regs: &Regs) -> Option<Place> {
        self.targets(regs).find_map(|target| match target {
            Target::Probe(which) => self.probes.get(which).cloned(),
            _ => None,
        })
    }

    fn act(&mut self) -> Result<(), String> {
        let mut regs = self.machine.registers();
        let (at, first) = (regs[LINEAR], regs);
        let targets: Vec<Target> = self.targets(&regs).filter(|target| *target != Target::Fetch).collect();
        let mut gone = false;
        for target in targets {
            match target {
                Target::Call(number) => self.call_made(number, &regs)?,
                Target::Loaded => {
                    if at == self.vectors[0] + OWN_WAYS_OUT[0] {
                        self.returns.pop();
                    }
                    self.returns.retain(|&other| other != at);
                    self.find_parts()?;
                }
                Target::Watch(which) => {
                    if let Some(watched) = self.watched.get_mut(which) {
                        watched.1 += 1;
                    }
                }
                Target::Change(which, own) => {
                    let slot = &self.slots[which];
                    if (slot.on || slot.leaving) && !self.is_quiet(which) && (regs[CS], regs[EIP]) == (first[CS], first[EIP]) {
                        let (change, mut world) = hand!(self, which);
                        change.at(own, &mut world, &mut regs);
                        gone |= self.let_go(which);
                    }
                }
                Target::Pieces => self.find_pieces()?,
                Target::Read => self.file_read(at)?,
                Target::Probe(_) | Target::Fetch => {}
            }
        }
        if regs != first && !self.machine.set_registers(&regs) {
            return Err("the core refused the new registers".to_string());
        }
        if gone { self.set_stops() } else { Ok(()) }
    }

    fn follow(&mut self, mut stopped: bool) -> Result<Step, String> {
        while stopped {
            if let Some(place) = self.probed(&self.machine.registers()) {
                self.phase = Step::Before(place);
                return Ok(self.phase.clone());
            }
            self.act()?;
            stopped = self.goes_on(None)?;
        }
        self.machine.finish();
        if let Some(hearing) = &mut self.hearing {
            hearing.sign(Sign::Frame(self.machine.frames()));
        }
        self.phase = Step::Frame;
        Ok(Step::Frame)
    }

    fn goes_on(&mut self, input: Option<&Input>) -> Result<bool, String> {
        self.note();
        if let (Some(hearing), Some(_)) = (&mut self.hearing, input) {
            hearing.ticks = self.machine.ms() as i64 - self.machine.registers()[TICKS] as i64;
        }
        let stopped = match input {
            Some(input) => self.machine.begin(input),
            None => self.machine.go_on(),
        };
        if let Some(hearing) = &mut self.hearing {
            hearing.follow(self.machine.heard()?, &self.parts);
            self.machine.forget_heard();
            hearing.flush_if_full()?;
        }
        Ok(stopped)
    }

    fn note(&mut self) {
        let slots = &self.slots;
        if self.hearing.as_mut().is_some_and(|hearing| hearing.note(|which| slots[which].name.clone())) {
            self.machine.new_step();
        }
    }

    fn new_map(&mut self) -> Result<(), String> {
        self.note();
        let Some(hearing) = &mut self.hearing else { return Ok(()) };
        hearing.new_map(&self.parts)?;
        self.machine.new_step();
        self.machine.listen(Some(hearing.wanted(&self.parts)))
    }

    pub fn can_listen(&self) -> Result<(), String> {
        if self.machine.can_listen() { Ok(()) } else { Err(NO_RECORDER.to_string()) }
    }

    pub fn listen(&mut self, what: &What, to: Hearer) -> Result<usize, String> {
        self.can_listen()?;
        self.note();
        if self.hearing.is_none() {
            let regs = self.machine.registers();
            let mut hearing = Box::new(Hearing::new(self.machine.ms() as i64 - regs[TICKS] as i64));
            hearing.find_pending(&regs, self.machine.ram(), &self.parts);
            self.hearing = Some(hearing);
        }
        let now = At { ms: self.machine.ms(), frame: self.machine.frames(), step: self.looks, ..At::default() };
        let hearing = self.hearing.as_mut().ok_or(NO_RECORDER)?;
        let id = hearing.add(what, to, now, &self.parts)?;
        self.machine.new_step();
        self.machine.listen(Some(hearing.wanted(&self.parts)))?;
        Ok(id)
    }

    pub fn unlisten(&mut self, id: usize) -> Result<(), String> {
        self.note();
        let Some(hearing) = &mut self.hearing else { return Ok(()) };
        let done = hearing.remove(id);
        if hearing.is_idle() {
            self.hearing = None;
            self.machine.listen(None)?;
        } else {
            self.machine.listen(Some(hearing.wanted(&self.parts)))?;
        }
        done
    }

    pub fn guard(&mut self, what: Option<&What>) -> Result<(), String> {
        if let Some(guard) = self.guard.take() {
            self.unlisten(guard.id)?;
        }
        let Some(what) = what else { return Ok(()) };
        let kept: Rc<RefCell<(At, Vec<Event>)>> = Rc::default();
        let to = kept.clone();
        let id = self.listen(what, Box::new(move |heard| {
            let (at, events) = &mut *to.borrow_mut();
            heard.walk(at, |at, raw| events.push(at.event(raw)));
            Ok(())
        }))?;
        self.guard = Some(Guard { id, kept });
        Ok(())
    }

    pub fn guarded(&mut self) -> Result<Vec<Event>, String> {
        self.note();
        if let Some(hearing) = &mut self.hearing {
            hearing.flush()?;
        }
        Ok(self.guard.as_ref().map(|guard| std::mem::take(&mut guard.kept.borrow_mut().1)).unwrap_or_default())
    }

    pub fn who(&self, event: &Event) -> Option<&Doer> {
        self.hearing.as_ref()?.who().doers.get(event.by as usize)
    }

    pub fn script_of(&self, event: &Event) -> Option<&Place> {
        self.hearing.as_ref()?.who().scripts.get((event.script as usize).checked_sub(1)?)
    }

    fn look_around(&mut self) -> Result<(), String> {
        if self.parts.others_run(self.machine.ram()) || self.dirty || self.vectors() != self.vectors {
            self.find_parts()?;
        }
        Ok(())
    }

    pub fn begin(&mut self) -> Result<Step, String> {
        if self.phase != Step::Frame {
            return Err("the last frame is not at its end: go on first".to_string());
        }
        self.look_around()?;
        if !self.late.is_empty() {
            let late = self.late.clone();
            self.turn(&late)?;
        }
        let now = self.now();
        self.quiet.take_if(|quiet| now >= quiet.until);
        for which in self.those_on().into_iter().filter(|&which| !self.is_quiet(which)).collect::<Vec<_>>() {
            let (change, mut world) = hand!(self, which);
            change.tick(&mut world);
        }
        if !self.ahead {
            let mut onlookers = std::mem::take(&mut self.onlookers);
            for one in &mut onlookers {
                one.open(&self.machine);
                one.change.tick(&mut World { file: &one.file, ..world!(self) });
            }
            self.onlookers = onlookers;
        }
        for ask in self.asks.extract_if(.., |ask| matches!(ask, Ask::Cycles(_))) {
            if let Ask::Cycles(cycles) = ask {
                self.machine.set_cycles(cycles);
            }
        }
        self.standing = !self.ahead && self.slots.iter().any(|slot| slot.on && slot.change.stands());
        if self.standing {
            self.stood += FRAME_MS;
            return Ok(Step::Frame);
        }
        self.write_numbers();
        let now = self.now();
        self.presses.retain(|press| now < press.until);
        let mut input = Input { keys: self.held, joysticks: self.joysticks, mouse: self.mouse };
        self.presses.iter().for_each(|press| input.keys[press.key] = 1);
        self.mouse = Mouse { x: self.mouse.x, y: self.mouse.y, sensitivity: self.mouse.sensitivity, ..Mouse::default() };
        let stopped = self.goes_on(Some(&input))?;
        self.follow(stopped)
    }

    pub fn go_on(&mut self) -> Result<Step, String> {
        match self.phase.clone() {
            Step::Frame => Err("no frame is under way: begin one".to_string()),
            Step::Before(place) => {
                self.act()?;
                self.phase = Step::After(place);
                Ok(self.phase.clone())
            }
            Step::After(_) => {
                let stopped = self.goes_on(None)?;
                self.follow(stopped)
            }
        }
    }

    pub fn mid_frame(&self) -> bool {
        self.phase != Step::Frame
    }

    pub fn next(&mut self) -> Result<Step, String> {
        if self.mid_frame() { self.go_on() } else { self.begin() }
    }

    pub fn advance(&mut self) -> Result<(), String> {
        while self.next()? != Step::Frame {}
        Ok(())
    }

    pub fn run_for(&mut self, ms: u64) -> Result<(), String> {
        self.play(&mut Script::default(), None, Some(ms)).map(drop)
    }

    pub fn run_to(&mut self, place: &Place, limit_ms: u64) -> Result<bool, String> {
        Ok(self.play(&mut Script::default(), Some(place), Some(limit_ms))? == Halt::Place)
    }

    pub fn run_up(&mut self, limit_ms: u64) -> Result<(), String> {
        let end = self.clock() + limit_ms;
        while !self.is_up() {
            if self.clock() >= end {
                return Err(format!("{} did not start in {} s; {}", self.up, limit_ms / 1000, self.parts.report(self.machine.ram())));
            }
            self.advance()?;
            if !self.is_up() && self.parts.is_there(self.machine.ram(), &self.up) {
                self.find_parts()?;
            }
        }
        Ok(())
    }

    pub fn play(&mut self, script: &mut Script, to: Option<&Place>, limit_ms: Option<u64>) -> Result<Halt, String> {
        self.play_to(script, to.map_or(&[], std::slice::from_ref), limit_ms)
    }

    pub fn play_to(&mut self, script: &mut Script, to: &[Place], limit_ms: Option<u64>) -> Result<Halt, String> {
        let probed = self.probes == to || to.iter().all(|place| self.probes.contains(place));
        let before = (!probed).then(|| self.probes.clone());
        if !probed {
            self.probes.extend(to.iter().filter(|place| !self.probes.contains(place)).cloned().collect::<Vec<_>>());
            self.set_stops()?;
        }
        let end = limit_ms.map(|ms| self.clock() + ms);
        let halt = loop {
            if !self.mid_frame() {
                if end.is_some_and(|end| self.clock() >= end) {
                    break Halt::Time;
                }
                if let Some(mark) = script.step(self)? {
                    break Halt::Mark(mark);
                }
                if end.is_none() && script.done(self) {
                    break Halt::End;
                }
            }
            match self.next()? {
                Step::Before(place) if to.contains(&place) => break Halt::Place,
                _ => {}
            }
        };
        if let Some(before) = before {
            self.probes = before;
            self.set_stops()?;
        }
        Ok(halt)
    }

    pub fn registers(&self) -> Regs {
        self.machine.registers()
    }

    pub fn set_registers(&mut self, to: &Regs) -> Result<(), String> {
        if self.mid_frame() && self.machine.set_registers(to) { Ok(()) } else { Err("registers can only be written at a stop".to_string()) }
    }

    pub fn here(&self) -> Option<Place> {
        self.parts.place_of(self.machine.registers()[LINEAR])
    }

    pub fn key(&mut self, name: &str, down: bool, repeat: bool) -> bool {
        self.waits = false;
        let number = key_number(name);
        let known = number.and_then(key_name).map_or_else(|| name.to_ascii_lowercase(), str::to_string);
        let mut taken = false;
        for which in self.those_on() {
            if !down || !taken {
                let (change, mut world) = hand!(self, which);
                taken |= change.key(&mut world, &known, down, repeat);
            }
        }
        if let Some(number) = number {
            if !down || taken {
                self.held[number] = 0;
            } else if !repeat {
                self.held[number] = 1;
            }
        }
        taken
    }

    pub fn held(&self) -> Vec<&'static str> {
        self.held.iter().enumerate().filter(|key| *key.1 != 0).filter_map(|(number, _)| key_name(number)).collect()
    }

    pub fn blur(&mut self) {
        self.slots.iter_mut().for_each(|slot| slot.change.blur());
        self.held = NO_KEYS;
    }

    pub fn press(&mut self, name: &str, ms: u64) -> bool {
        self.waits = false;
        self.world().press(name, ms)
    }

    pub fn type_key(&mut self, key: u16) -> bool {
        self.waits = false;
        self.world().type_key(key)
    }

    pub fn stick(&mut self, name: &str, value: i32) {
        for which in self.those_on() {
            let (change, mut world) = hand!(self, which);
            change.stick(&mut world, name, value);
        }
    }

    pub fn choices(&self) -> Vec<(String, Vec<String>, usize)> {
        let all = self.slots.iter().map(|slot| (slot.name.clone(), slot.change.choices()));
        all.filter(|(_, (choices, _))| !choices.is_empty()).map(|(name, (choices, which))| (name, choices, which)).collect()
    }

    pub fn choose(&mut self, name: &str, which: usize) -> Result<(), String> {
        let index = self.slot(name)?;
        let (change, mut world) = hand!(self, index);
        change.choose(&mut world, which);
        Ok(())
    }

    pub fn joystick(&mut self, which: usize, to: Joystick) {
        self.joysticks[which & 1] = to;
    }

    pub fn mouse(&mut self, x: i32, y: i32, move_x: i32, move_y: i32) {
        if let Some([right, bottom]) = self.slots.iter().filter(|s| s.on).find_map(|s| s.change.mouse_max()) {
            let position = |dot: i32, field: i32, limit: u16| {
                let end = i32::from(limit);
                (dot.clamp(0, end) * field + end - 1) / end
            };
            let next = (position(x, MOUSE_FIELD.0, right), position(y, MOUSE_FIELD.1, bottom));
            let delta = (next.0 - self.mouse.x, next.1 - self.mouse.y);
            (self.mouse.x, self.mouse.y) = next;
            self.mouse.sensitivity = 1.0;
            if (move_x, move_y) == (0, 0) {
                self.moved(delta.0.signum(), delta.1.signum());
            } else {
                self.moved(move_x, move_y);
            }
            return;
        }
        let (width, height) = self.layout().game;
        self.mouse.x = x * MOUSE_FIELD.0 / width.max(1) as i32;
        self.mouse.y = y * MOUSE_FIELD.1 / height.max(1) as i32;
        self.mouse.sensitivity = 1.0;
        self.moved(move_x, move_y);
    }

    pub fn moved(&mut self, x: i32, y: i32) {
        let mut taken = false;
        for which in self.those_on() {
            let (change, mut world) = hand!(self, which);
            taken |= change.mouse(&mut world, x, y);
        }
        if !taken {
            self.mouse.move_x += x;
            self.mouse.move_y += y;
        }
    }

    pub fn pointer(&mut self, x: i32, y: i32) {
        for which in self.those_on() {
            let (change, mut world) = hand!(self, which);
            change.pointer(&mut world, x, y);
        }
    }

    pub fn wants_mouse(&mut self) -> bool {
        self.those_on().into_iter().any(|which| {
            let (change, world) = hand!(self, which);
            change.wants_mouse(&world)
        })
    }

    pub fn click(&mut self, x: i32, y: i32, button: usize, down: bool) -> bool {
        let mut taken = false;
        for which in self.those_on() {
            if !down || !taken {
                let (change, mut world) = hand!(self, which);
                taken |= change.click(&mut world, x, y, button, down);
            }
        }
        if button > 2 {
            return taken;
        }
        let (width, height) = self.layout().game;
        let over = (0..width as i32).contains(&x) && (0..height as i32).contains(&y);
        let edge = match (button, down) {
            (0, true) => &mut self.mouse.left_pressed,
            (0, false) => &mut self.mouse.left_released,
            (1, true) => &mut self.mouse.right_pressed,
            (1, false) => &mut self.mouse.right_released,
            (_, true) => &mut self.mouse.middle_pressed,
            (_, false) => &mut self.mouse.middle_released,
        };
        if !down || over && !taken {
            *edge = 1;
        }
        taken
    }

    fn folded(&mut self) -> (usize, usize) {
        let mode = self.machine.memory(RAM)[SCREEN_MODE] & 0x7F;
        let (width, height, dots) = self.machine.picture();
        if width == 0 || height == 0 {
            return (1, 1);
        }
        if self.fold.of != (width, height, mode) {
            let by = match mode {
                0x04 | 0x05 | 0x09 | 0x0D | 0x13 => (2, 2),
                0x06 | 0x0A | 0x0E => (1, 2),
                0x08 => (4, 2),
                _ => (1, 1),
            };
            self.fold = Fold { of: (width, height, mode), by };
        }
        let Fold { by: (across, down), .. } = self.fold;
        let wide = width % across == 0 && (across == 1 || dots.chunks_exact(across).all(|same| same.iter().all(|dot| *dot == same[0])));
        let high = height % down == 0 && (down == 1 || dots.chunks_exact(width * down).all(|same| same[..width] == same[width * (down - 1)..]));
        self.fold.by = (if wide { across } else { 1 }, if high { down } else { 1 });
        self.fold.by
    }

    fn own_picture(&self) -> Option<&Picture> {
        self.slots.iter().filter(|slot| slot.on).find_map(|slot| slot.change.picture())
    }

    fn finer_picture(&self) -> Option<&Picture> {
        self.slots.iter().filter(|slot| slot.on).find(|slot| slot.change.picture().is_some())?.change.finer()
    }

    pub fn finer(&self) -> usize {
        self.finer_picture().zip(self.own_picture()).map_or(1, |(finer, own)| (finer.width / own.width.max(1)).max(1))
    }

    pub fn live(&self) -> Option<Arc<dyn Live>> {
        let on = || self.slots.iter().filter(|slot| slot.on);
        let (whose, live) = on().enumerate().find_map(|(at, slot)| Some((at, slot.change.live()?)))?;
        let other = on().enumerate().any(|(at, slot)| at != whose && slot.change.picture().is_some() || slot.change.room() != Room::default());
        Some(live).filter(|_| !other)
    }

    pub fn dots(&mut self) -> Picture {
        if let Some(own) = self.own_picture() {
            return own.clone();
        }
        let (across, down) = self.folded();
        let (width, height, dots) = self.machine.picture();
        let pixels = match (across, down) {
            (1, 1) => dots.to_vec(),
            _ => dots.chunks_exact(width.max(1)).step_by(down).flat_map(|row| row.iter().step_by(across).copied()).collect(),
        };
        Picture { width: width / across, height: height / down, pixels }
    }

    pub fn layout(&mut self) -> Layout {
        let own = self.own_picture().map(|own| (own.width, own.height));
        let game = own.unwrap_or_else(|| {
            let (across, down) = self.folded();
            let (width, height, _) = self.machine.picture();
            (width / across, height / down)
        });
        let room = self.slots.iter().filter(|slot| slot.on).fold(Room::default(), |sum, slot| sum.plus(slot.change.room()));
        Layout { scale: (1, 1), game, left: room.left, right: room.right, top: room.top, bottom: room.bottom, taken: Room::default() }
    }

    pub fn size(&mut self) -> (usize, usize) {
        self.layout().dots()
    }

    fn blank(&mut self, scale: (usize, usize), with: u32, to: &mut Picture) -> Layout {
        let scale = (scale.0.max(1), scale.1.max(1));
        let layout = Layout { scale, ..self.layout() };
        let (across, down) = layout.dots();
        (to.width, to.height) = (across * scale.0, down * scale.1);
        to.pixels.clear();
        to.pixels.resize(to.width * to.height, with);
        layout
    }

    fn paint(&mut self, mut layout: Layout, dots: &[u32], to: &mut Picture) {
        for slot in self.slots.iter().filter(|slot| slot.on) {
            let mut canvas = Canvas { pixels: &mut to.pixels, width: to.width, height: to.height, layout, dots };
            slot.change.paint(&world!(self), &mut canvas);
            layout.taken = layout.taken.plus(slot.change.room());
        }
    }

    pub fn painted(&mut self, scale: (usize, usize), to: &mut Picture) -> bool {
        let layout = self.blank(scale, NOTHING, to);
        let Picture { width, pixels: dots, .. } = self.dots();
        if width > 0 {
            self.paint(layout, &dots, to);
        }
        to.pixels.iter().any(|dot| *dot != NOTHING)
    }

    pub fn picture(&mut self, scale: (usize, usize), to: &mut Picture) {
        let layout = self.blank(scale, 0, to);
        let (scale, Picture { width, pixels: dots, .. }) = (layout.scale, self.dots());
        if width == 0 {
            return;
        }
        if let Some(finer) = self.finer_picture() {
            let (wide, high) = (width * scale.0, dots.len() / width * scale.1);
            for y in 0..high {
                let row = &finer.pixels[y * finer.height / high * finer.width..][..finer.width];
                let line = &mut to.pixels[(layout.top * scale.1 + y) * to.width + layout.left * scale.0..][..wide];
                if finer.width == wide {
                    line.copy_from_slice(row);
                    continue;
                }
                line.iter_mut().enumerate().for_each(|(x, dot)| *dot = row[x * finer.width / wide]);
            }
        }
        for (y, row) in dots.chunks_exact(width).enumerate().filter(|_| self.finer_picture().is_none()) {
            let from = (layout.top + y) * scale.1 * to.width + layout.left * scale.0;
            let line = from..from + width * scale.0;
            to.pixels[line.clone()].chunks_exact_mut(scale.0).zip(row).for_each(|(wide, dot)| wide.fill(*dot));
            (1..scale.1).for_each(|below| to.pixels.copy_within(line.clone(), from + below * to.width));
        }
        self.paint(layout, &dots, to);
    }

    pub fn sound(&self) -> &[i16] {
        if self.standing {
            return &SILENCE;
        }
        self.slots.iter().filter(|slot| slot.on).find_map(|slot| slot.change.sound()).unwrap_or_else(|| self.machine.sound())
    }

    pub fn save(&self) -> Result<Moment, String> {
        let mut to = Put::default();
        to.number(self.parts.loaded().len() as u64);
        for loaded in self.parts.loaded() {
            to.text(self.parts.name(loaded));
            to.number(loaded.base);
            to.number(loaded.end);
            to.number(loaded.by_dos);
        }
        for flag in [self.dirty, self.waits, self.second_byte, self.standing] {
            to.number(flag);
        }
        to.number(self.looks);
        to.number(self.stood);
        to.list(self.returns.iter().map(|&at| at as u64));
        to.bytes(&self.held);
        to.list(self.presses.iter().flat_map(|press| [press.key as u64, press.until]));
        let Mouse { x, y, move_x, move_y, left_pressed, middle_pressed, right_pressed, left_released, middle_released, right_released, sensitivity } = self.mouse;
        let sensitivity = sensitivity.to_bits() as i32;
        let numbers = [x, y, move_x, move_y, left_pressed, middle_pressed, right_pressed, left_released, middle_released, right_released, sensitivity];
        to.list(numbers.map(|number| number as u32 as u64));
        for Joystick { up, down, left, right, button1, button2 } in self.joysticks {
            to.list([up, down, left, right, button1, button2].map(|number| number as u32 as u64));
        }
        let (kind, place) = match &self.phase {
            Step::Frame => (0u64, None),
            Step::Before(place) => (1, Some(place)),
            Step::After(place) => (2, Some(place)),
        };
        to.number(kind);
        to.text(&place.map(Place::to_string).unwrap_or_default());
        to.number(self.slots.len() as u64);
        for slot in &self.slots {
            to.text(&slot.name);
            to.number(slot.on);
            to.bytes(&kept(&*slot.change));
            to.number(slot.written.len() as u64);
            for Written { at, old, new } in &slot.written {
                to.number(*at);
                to.bytes(old);
                to.bytes(new);
            }
        }
        if let Some(pieces) = self.parts.pieces() {
            to.list(pieces.lying().iter().flat_map(|lying| [lying.at as u64, lying.piece as u64]));
            to.list(self.readings.iter().flat_map(|reading| [reading.back, reading.to, reading.bytes].map(u64::from)));
        }
        for slot in &self.slots {
            to.list([slot.leaving, slot.change.inside()].map(u64::from));
            to.number(slot.laid.len() as u64);
            for Laid { place, at, was } in &slot.laid {
                to.text(&place.to_string());
                to.number(*at as u64);
                to.bytes(was);
            }
        }
        to.number(self.taken.len() as u64);
        for Taken { whose, at, was } in &self.taken {
            to.option(whose.map(|whose| whose as u64));
            to.number(*at as u64);
            to.bytes(was);
        }
        if !self.onlookers.is_empty() {
            to.number(self.onlookers.len() as u64);
            for one in &self.onlookers {
                to.text(one.change.name());
                to.bytes(&kept(&*one.change));
            }
        }
        Ok(Moment { origin: self.origin.clone(), session: to.into_bytes(), machine: self.machine.save()? })
    }

    pub fn load(&mut self, moment: &Moment) -> Result<(), String> {
        self.load_what_fits(moment)?.into_iter().next().map_or(Ok(()), Err)
    }

    pub fn load_what_fits(&mut self, moment: &Moment) -> Result<Vec<String>, String> {
        self.quiet = None;
        self.late.clear();
        self.unmet.clear();
        self.open(moment, &[])
    }

    fn open(&mut self, moment: &Moment, lookers: &[usize]) -> Result<Vec<String>, String> {
        if let Some(how) = self.origin.differs(&moment.origin) {
            return Err(format!("the moment was saved {how}"));
        }
        self.note();
        self.machine.load(&moment.machine)?;
        if let Some(hearing) = &mut self.hearing {
            hearing.sign(Sign::Loaded);
        }
        let mut from = Take::new(&moment.session);
        let loaded = (0..from.number()?).map(|_| Ok((from.text()?, from.small()?, from.small()?, from.flag()?))).collect::<Result<_, String>>()?;
        self.parts.set_loaded(loaded);
        for flag in [&mut self.dirty, &mut self.waits, &mut self.second_byte, &mut self.standing] {
            *flag = from.flag()?;
        }
        self.looks = from.number()?;
        self.stood = from.number()?;
        self.returns = from.list()?.into_iter().map(|at| at as u32).collect();
        self.held = from.bytes()?.try_into().map_err(|_| "the keys of the moment do not fit")?;
        let presses = from.list()?;
        self.presses = presses.chunks_exact(2).map(|press| Press { key: press[0] as usize % KEY_COUNT, until: press[1] }).collect();
        let numbers = |from: &mut Take| Ok::<Vec<i32>, String>(from.list()?.into_iter().map(|number| number as u32 as i32).collect());
        let odd = "the mouse or a joystick of the moment does not fit";
        let [x, y, move_x, move_y, left_pressed, middle_pressed, right_pressed, left_released, middle_released, right_released, sensitivity] =
            numbers(&mut from)?.try_into().map_err(|_| odd)?;
        let sensitivity = f32::from_bits(sensitivity as u32);
        self.mouse = Mouse { x, y, move_x, move_y, left_pressed, middle_pressed, right_pressed, left_released, middle_released, right_released, sensitivity };
        for joystick in &mut self.joysticks {
            let [up, down, left, right, button1, button2] = numbers(&mut from)?.try_into().map_err(|_| odd)?;
            *joystick = Joystick { up, down, left, right, button1, button2 };
        }
        let (kind, place) = (from.number()?, from.text()?);
        self.phase = match kind {
            0 => Step::Frame,
            1 => Step::Before(place.parse()?),
            _ => Step::After(place.parse()?),
        };
        self.asks.clear();
        self.taken.clear();
        for (which, slot) in self.slots.iter_mut().enumerate() {
            slot.written.clear();
            slot.laid.clear();
            (slot.on, slot.leaving) = (slot.first.0, false);
            if lookers.contains(&which) {
                continue;
            }
            slot.change.restore(&mut Take::new(&slot.first.1)).map_err(|why| format!("{} cannot go back to its first state: {why}", slot.name))?;
        }
        let (mut left, mut whose): (Vec<Written>, Vec<Option<usize>>) = Default::default();
        let mut unread: Vec<(usize, String)> = Vec::new();
        for _ in 0..from.number()? {
            let (name, on, state) = (from.text()?, from.flag()?, from.bytes()?);
            let written: Vec<Written> = (0..from.number()?)
                .map(|_| Ok(Written { at: from.small()?, old: from.bytes()?.to_vec(), new: from.bytes()?.to_vec() }))
                .collect::<Result<_, String>>()?;
            whose.push(self.slots.iter().position(|slot| slot.name == name));
            match self.slots.iter_mut().enumerate().find(|slot| slot.1.name == name) {
                Some((which, slot)) => {
                    if let Some(why) = (!lookers.contains(&which)).then(|| slot.change.restore(&mut Take::new(state)).err()).flatten() {
                        slot.change.restore(&mut Take::new(&slot.first.1))?;
                        unread.push((which, format!("{name} cannot read its saved state: {why}")));
                    }
                    (slot.on, slot.written) = (on, written);
                }
                None => left.extend(written),
            }
        }
        self.readings.clear();
        self.dirty |= self.parts.waits();
        if self.parts.pieces().is_some() && from.is_empty() {
            self.parts.find_pieces(self.machine.ram());
        } else if self.parts.pieces().is_some() {
            self.parts.set_lying(from.list()?.chunks_exact(2).map(|two| Lying { at: two[0] as u32, piece: two[1] as usize }).collect());
            self.readings = from.list()?.chunks_exact(3).map(|three| Reading { back: three[0] as u32, to: three[1] as u32, bytes: three[2] as u32 }).collect();
        }
        left.into_iter().for_each(|written| written.undo(&self.parts, &mut pen!(self, None)));
        let inside = if from.is_empty() { Vec::new() } else { self.load_own(&mut from, &whose)? };
        self.look_back(&mut from)?;
        if let Some((_, why)) = unread.iter().find(|one| inside.contains(&one.0)) {
            return Err(why.clone());
        }
        if let Some(hearing) = &mut self.hearing {
            [Sign::Ms(self.machine.ms()), Sign::Frame(self.machine.frames()), Sign::Step(self.looks)].into_iter().for_each(|sign| hearing.sign(sign));
            hearing.find_pending(&self.machine.registers(), self.machine.ram(), &self.parts);
        }
        self.new_map()?;
        self.set_stops()?;
        for (which, _) in &unread {
            let (name, on) = (self.slots[*which].name.clone(), self.slots[*which].on);
            self.slots[*which].on = !on;
            self.switch(&name, on)?;
        }
        Ok(unread.into_iter().map(|one| one.1).collect())
    }

    fn look_back(&mut self, from: &mut Take) -> Result<(), String> {
        for one in &mut self.onlookers {
            one.change.restore(&mut Take::new(&one.first))?;
        }
        if from.is_empty() {
            return Ok(());
        }
        for _ in 0..from.number()? {
            let (name, state) = (from.text()?, from.bytes()?);
            let Some(one) = self.onlookers.iter_mut().find(|one| one.change.name() == name) else { continue };
            if one.change.restore(&mut Take::new(state)).is_err() {
                one.change.restore(&mut Take::new(&one.first))?;
            }
        }
        Ok(())
    }

    fn load_own(&mut self, from: &mut Take, whose: &[Option<usize>]) -> Result<Vec<usize>, String> {
        let odd = "what the changes of the moment hold does not fit";
        let (mut stay, mut at_work) = (Vec::new(), Vec::new());
        for (saved, here) in whose.iter().enumerate() {
            let [leaving, inside] = from.list()?.try_into().map_err(|_| odd)?;
            at_work.extend(here.filter(|_| inside != 0));
            let laid = (0..from.number()?)
                .map(|_| Ok(Laid { place: from.text()?.parse()?, at: from.small()?, was: from.bytes()?.to_vec() }))
                .collect::<Result<Vec<_>, String>>()?;
            match here {
                Some(here) => (self.slots[*here].leaving, self.slots[*here].laid) = (leaving != 0, laid),
                None if inside != 0 => stay.push(saved),
                None => laid.iter().rev().for_each(|laid| laid.take_back(&self.parts, &mut pen!(self, None))),
            }
        }
        for _ in 0..from.number()? {
            let (owner, at, was) = (from.option()?.map(|owner| owner as usize), from.small()?, from.bytes()?.to_vec());
            if was.len() < 16 {
                return Err(odd.to_string());
            }
            if !owner.is_some_and(|owner| stay.contains(&owner)) {
                self.taken.push(Taken { whose: owner.map(|owner| whose.get(owner).copied().flatten().unwrap_or(usize::MAX)), at, was });
            }
        }
        self.give_back(|whose| whose == Some(usize::MAX));
        Ok(at_work)
    }
}
