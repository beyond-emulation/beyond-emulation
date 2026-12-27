use crate::mind::{Given, Host, Mind, Need, FLAG_HALVES};
use crate::plant::{Fault, Plant, Planter};
use crate::request::{code, into_mind, low, masks, named, out_of_mind, stack_of, Request, To, ORDER, REGISTERS};
use crate::screen::{Inks, Screen, LAST_ROW, MODE};
use crate::shadow::{told_at, word, Asked, Broken, Port, Told, DEAD, OLD_CLOCK, STEPS};
use crate::stage::{clock_marks, in_planes, ordinary, Chips, Mark, COLOURS, CONTROL, DONE, VISIBLE, WORLD};
use crate::stated::{Back, Statement};
use crate::words::{Area, Ground, Word, SCREEN};
use session::{Change, Place, Put, Regs, Take, World, CS, EAX, ECX, EIP, ESP, FLAGS, LINEAR, SS};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::rc::Rc;

pub const NAME: &str = "voice";
pub const RUBBISH: [u8; 2] = [0xB7, 0x6D];
const DURING: &str = "during a statement";
pub(crate) const OUT: u32 = 0;
pub(crate) const STOP: u32 = 2;
const RETURN: u32 = 4;
const HOP: u32 = 5;
pub(crate) const LOOP: u32 = 7;
pub(crate) const STUBS: [u8; 12] = [0xE6, 0x00, 0xEB, 0xFE, 0xCF, 0xEB, 0xFB, 0x67, 0xE2, 0xFD, 0xEB, 0xF6];
const WORTH: u64 = 200;
const SPARE: u64 = 8;
const BUFFER: usize = 16;
const PIECE: usize = 4096;
const ROOM: usize = BUFFER + PIECE;
const WAITS: u32 = 100_000;
const PIECES: u64 = 1 << 20;
pub(crate) const CARRY: u32 = 1;
pub(crate) const ZERO: u32 = 0x40;
pub(crate) const TRAP: u32 = 0x100;
pub(crate) const OPEN: u32 = 0x200;
const BEFORE: usize = 4;
const OTHER_FLAGS: u32 = 0x894;
pub(crate) const SURFACE: u32 = 1 << 31;
const PORT_NS: u64 = 1020;
const TRAIL: usize = 14;
const MOST_OVER: u64 = 64;
const ORIGINS: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Toward,
    Under,
    Handed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Job {
    time: u64,
    port: u8,
    value: u8,
}

pub struct Hand {
    pub surface: Vec<u8>,
    pub colours: Vec<u8>,
    pub chips: Chips,
    pub dots: u64,
    marks: Vec<Mark>,
    filled: HashMap<u32, usize>,
    strays: Vec<(u32, usize)>,
}

#[derive(Clone, Default)]
struct Own {
    undo: Vec<(u32, u8)>,
    before: Option<(Vec<u8>, Chips)>,
    revocable: bool,
    low: (usize, usize),
    deep: Vec<(u32, u8)>,
}

struct Straight<'a> {
    ram: &'a mut [u8],
    hand: &'a mut Hand,
    own: &'a mut Own,
}

struct Running {
    which: usize,
    mind: Mind,
    need: Need,
    request: Request,
    entry: Regs,
    back: (u32, u32),
    after: u32,
    expect: (u32, u32),
    awaits: u32,
    phase: Phase,
    sent: Regs,
    jobs: Vec<Job>,
    own: Own,
    under: Vec<u8>,
    call: usize,
    ask: usize,
    same: u32,
    made: usize,
    broken: usize,
    breaking: bool,
    looked: u64,
    lasts: BTreeMap<u8, Given>,
    order: Vec<(u16, u32)>,
    used: BTreeMap<u16, u32>,
    said: u32,
    due_from: usize,
}

#[derive(Default)]
pub struct Stray {
    pub many: u64,
    pub first: u64,
    pub by: BTreeMap<String, u64>,
}

#[derive(Default)]
pub struct Check {
    pub calls: Rc<Vec<Told>>,
    pub ends: Rc<Vec<u64>>,
    pub next: usize,
    pub rubbish: bool,
    pub due: Vec<Port>,
    pub parted: Option<String>,
    pub faults: BTreeMap<String, (u64, String)>,
    pub late: BTreeMap<String, u64>,
    pub handed: BTreeMap<String, u64>,
    pub done: u64,
    pub stops: u64,
    pub origins: Vec<String>,
    pub strays: BTreeMap<String, Stray>,
    pub sent: VecDeque<u64>,
    pub plant: Option<(usize, Plant)>,
    left_by: [Option<usize>; FLAG_HALVES + 2],
    trail: VecDeque<(u64, u64, u64, usize, &'static str)>,
    off: bool,
}

pub struct Voice {
    statements: Rc<Vec<Statement>>,
    pub hand: Hand,
    pub check: Check,
    running: Vec<Box<Running>>,
    room: Option<usize>,
    stop: Option<Place>,
    cost: u64,
    speed: u64,
}

impl Straight<'_> {
    fn set(&mut self, at: usize, value: u8) {
        if at >= WORLD {
            return;
        }
        let old = std::mem::replace(&mut self.ram[at], value);
        if old == RUBBISH[at & 1] && !self.hand.filled.is_empty() {
            self.hand.filled.remove(&(at as u32));
        }
        if self.own.revocable {
            self.own.undo.push((at as u32, old));
        }
        if (self.own.low.0..self.own.low.1).contains(&at) {
            self.own.deep.push((at as u32, value));
        }
    }
}

impl Straight<'_> {
    fn look(&mut self, at: usize) -> u8 {
        let value = self.ram[at];
        if value == RUBBISH[at & 1] {
            if let Some(&who) = self.hand.filled.get(&(at as u32)) {
                self.hand.strays.push((at as u32, who));
            }
        }
        value
    }
}

impl Ground for Straight<'_> {
    fn get(&mut self, on: u16, at: usize) -> u8 {
        if on == SCREEN { self.hand.surface[in_planes(at)] } else { self.look(on as usize * 16 + at) }
    }

    fn put(&mut self, on: u16, at: usize, color: u8) {
        self.hand.dots += 1;
        if on != SCREEN {
            return self.set(on as usize * 16 + at, color);
        }
        let at = in_planes(at);
        let old = std::mem::replace(&mut self.hand.surface[at], color);
        if self.own.revocable {
            self.own.undo.push((at as u32 | SURFACE, old));
        }
    }

    fn screen(&mut self) -> Screen {
        Screen::of(self.ram[MODE], self.ram[LAST_ROW])
    }

    fn peek(&mut self, at: usize) -> u8 {
        self.hand.surface[at]
    }

    fn poke(&mut self, at: usize, value: u8) {
        let old = std::mem::replace(&mut self.hand.surface[at], value);
        if self.own.revocable {
            self.own.undo.push((at as u32 | SURFACE, old));
        }
    }

    fn drew(&mut self, dots: u64) {
        self.hand.dots += dots;
    }
}

impl Host for Straight<'_> {
    fn read(&mut self, segment: u16, offset: u16) -> Result<u8, String> {
        let at = ordinary(segment, offset)?;
        Ok(self.look(at))
    }

    fn write(&mut self, segment: u16, offset: u16, value: u8) -> Result<(), String> {
        let at = ordinary(segment, offset)?;
        self.set(at, value);
        Ok(())
    }

    fn grab(&mut self, area: Area) -> Result<Vec<u8>, String> {
        Ok(area.grab(self))
    }

    fn colours(&mut self, first: usize, count: usize) -> Result<Vec<u8>, String> {
        Ok(self.hand.colours[(first * 3).min(COLOURS)..((first + count) * 3).min(COLOURS)].to_vec())
    }

    fn screen(&mut self) -> Screen {
        Ground::screen(self)
    }

    fn say(&mut self, word: Word) -> Result<(), String> {
        let quiet = matches!(word, Word::Fill { .. } | Word::Image { .. } | Word::Mask { .. } | Word::Line { .. } | Word::Copy { .. } | Word::Recolour { .. } | Word::Areas(_));
        if !quiet && self.own.revocable && self.own.before.is_none() {
            self.own.before = Some((self.hand.colours.clone(), self.hand.chips.clone()));
        }
        if let Word::Palette { first, rgb } = &word {
            for (n, value) in rgb.iter().enumerate() {
                self.hand.colours[(*first as usize * 3 + n) % COLOURS] = *value & 63;
            }
        }
        word.draw(self);
        if !quiet {
            let marks = self.hand.chips.marks(&word);
            self.hand.marks.extend(marks);
        }
        Ok(())
    }
}

impl Check {
    pub fn fault(&mut self, kind: &str, text: impl FnOnce() -> String) {
        self.faults.entry(kind.to_string()).or_insert_with(|| (0, text())).0 += 1;
    }

    fn late(&mut self, what: &str, by: i64) {
        if by != 0 {
            *self.late.entry(format!("{what} {by:+}")).or_default() += 1;
            if !self.off && self.origins.len() < ORIGINS {
                let now = self.trail.back().map_or(0, |one| one.0) as i64;
                let steps: Vec<String> = self.trail.iter().map(|&(at, left, goal, call, did)| format!("{} {did} ({call}) left {left} to {}", at as i64 - now, if goal == u64::MAX { "the end".to_string() } else { (goal as i64 - now).to_string() })).collect();
                let told = |n: usize| self.calls.get(n).map_or(String::new(), |one| format!("{} {:?} at {:04X}:{:04X}", one.which, one.spare, one.stack.0, one.stack.1));
                self.origins.push(format!("{what} {by:+} at {now}: {} # {} # {} # {}", steps.join(" | "), told(self.next.saturating_sub(2)), told(self.next.saturating_sub(1)), told(self.next)));
            }
        }
        self.off = by != 0;
    }

    fn step(&mut self, now: u64, left: u64, goal: u64, call: usize, did: &'static str) {
        if self.trail.len() == TRAIL {
            self.trail.pop_front();
        }
        self.trail.push_back((now, left, goal, call, did));
    }
}

pub(crate) fn put_word(ram: &mut [u8], at: usize, value: u32) {
    ram[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
}

fn push(ram: &mut [u8], regs: &mut Regs, value: u32) {
    regs[ESP] = regs[ESP] & 0xFFFF_0000 | regs[ESP].wrapping_sub(2) & 0xFFFF;
    put_word(ram, (regs[SS] * 16 + (regs[ESP] & 0xFFFF)) as usize, value);
}

pub(crate) fn at_of(regs: &Regs) -> u32 {
    regs[CS] * 16 + (regs[EIP] & 0xFFFF)
}

pub(crate) fn go_to(regs: &mut Regs, (segment, offset): (u32, u32)) {
    (regs[CS], regs[EIP]) = (segment, offset);
}

impl Voice {
    pub fn new(statements: Rc<Vec<Statement>>, speed: u64) -> Voice {
        Voice {
            statements,
            hand: Hand { surface: vec![0; VISIBLE], colours: vec![0; COLOURS], chips: Chips::default(), dots: 0, marks: Vec::new(), filled: HashMap::new(), strays: Vec::new() },
            check: Check::default(),
            running: Vec::new(),
            room: None,
            stop: None,
            cost: 1 + speed * PORT_NS * 3 / 4_000_000,
            speed,
        }
    }

    pub fn stop(&self) -> Option<&Place> {
        self.stop.as_ref()
    }

    pub fn wrote(&self, by: u32) -> bool {
        self.room.is_some_and(|room| room as u32 + OUT == by)
    }

    pub fn doing(&self) -> &'static str {
        match self.running.last().map(|top| top.phase) {
            None => "outside a statement",
            Some(Phase::Under) => "asked for by a statement",
            Some(Phase::Handed) => "in a call handed back",
            Some(Phase::Toward) => DURING,
        }
    }

    pub fn asks_the_mouse(&self) -> bool {
        self.running.last().is_some_and(|top| top.phase == Phase::Under && top.need.is_for_the_mouse())
    }

    pub fn running(&self) -> String {
        let one = |top: &Box<Running>| format!("{} (call {}, {:?})", self.told_of(top.which), top.call, top.phase);
        if self.running.is_empty() { self.doing().to_string() } else { self.running.iter().map(one).collect::<Vec<_>>().join(" > ") }
    }

    pub fn last_steps(&self, from: u64) -> String {
        let steps: Vec<String> = self.check.trail.iter().rev().take(BEFORE).map(|&(at, left, goal, _, did)| format!("{:+} {did} left {left} to {:+}", at as i64 - from as i64, goal as i64 - from as i64)).collect();
        steps.into_iter().rev().collect::<Vec<_>>().join(" | ")
    }

    pub fn answer_due(&self) -> Option<u64> {
        let top = self.running.last().filter(|top| top.phase == Phase::Under)?;
        match self.check.calls[top.call].asks.get(top.ask)? {
            Asked::Real { made, .. } => made.get(top.made).map(|one| one.until),
            Asked::Same(_) => None,
        }
    }

    pub fn unsettled(&self) -> Vec<(usize, usize)> {
        self.running.iter().map(|top| top.own.low).collect()
    }

    fn part(&mut self, why: String) {
        if self.check.parted.is_none() {
            self.check.parted = Some(format!("{why}{}", self.around()));
        }
    }

    fn around(&self) -> String {
        let calls = &self.check.calls;
        let zero = calls.get(self.check.next).map_or(0, |one| one.begins);
        let from = |time: u64| if time == u64::MAX { "the end".to_string() } else { (time as i64 - zero as i64).to_string() };
        let mut text = self.check.trail.iter().map(|&(at, left, goal, call, did)| format!("\n      {} {did} ({call}) left {left} to {}", from(at), from(goal))).collect::<String>();
        for top in &self.running {
            let told = &calls[top.call];
            text += &format!("\n      running {} (call {}, {:?}) from {} to {}, needs {}, request {} of {}, interrupt {} of {}", self.told_of(top.which), top.call, top.phase, from(told.begins), from(told.ends), named(&top.need), top.ask, told.asks.len(), top.broken, told.broken.len());
            for (n, asked) in told.asks.iter().enumerate().skip(top.ask.saturating_sub(BEFORE / 2)).take(BEFORE) {
                text += &match asked {
                    Asked::Real { need, made, given } => format!("\n        request {n} of kind {need} at {}: {given:?}", made.iter().map(|one| format!("{} to {}", from(one.at), from(one.until))).collect::<Vec<_>>().join(", ")),
                    Asked::Same(many) => format!("\n        request {n} the same {many} times"),
                };
            }
            for one in told.broken.iter().skip(top.broken.saturating_sub(BEFORE / 2)).take(BEFORE) {
                text += &format!("\n        interrupt {} to {} at {:04X}:{:04X}", from(one.from), from(one.until), one.stack.0, one.stack.1);
            }
        }
        for (n, told) in calls.iter().enumerate().skip(self.check.next.saturating_sub(BEFORE)).take(BEFORE * 2) {
            let stack = told.stack.0 * 16 + told.stack.1;
            let left: Vec<String> = told.left.iter().map(|&(which, value)| format!("{}={value:X}", REGISTERS[which as usize])).collect();
            let loose: Vec<String> = told.loose.iter().filter(|one| one.0 >= stack || one.0 + DEAD < stack).take(12).map(|one| format!("{:05X}", one.0)).collect();
            text += &format!("\n      call {n} {} from {} to {} at {:04X}:{:04X}, left {}, scratch {}", self.told_of(told.which), from(told.begins), from(told.ends), told.stack.0, told.stack.1, left.join(" "), loose.join(" "));
        }
        text
    }

    fn ours(&self, stub: u32) -> (u32, u32) {
        (self.room.unwrap_or(0) as u32 >> 4, stub)
    }

    fn told_of(&self, which: usize) -> String {
        let statement = &self.statements[which];
        format!("{} {}", statement.place, statement.name)
    }

    fn enter(&mut self, which: usize, world: &mut World, regs: &Regs) -> Option<Box<Running>> {
        let now = world.time().unwrap_or(0);
        let statement = &self.statements[which];
        let (segment, sp) = (regs[SS], regs[ESP] & 0xFFFF);
        let calls = self.check.calls.clone();
        let call = self.check.next;
        let Some(told) = calls.get(call) else {
            self.part(format!("at {} ms: {} is called, the recorded run has no call left", world.now, self.told_of(which)));
            return None;
        };
        if (told.which, told.stack) != (which, (segment, sp)) {
            let theirs = self.told_of(told.which);
            self.part(format!("at {} ms, call {call}: {} is called with the stack at {segment:04X}:{sp:04X}, in the recorded run {theirs} at {:04X}:{:04X}, {} cycles from here", world.now, self.told_of(which), told.stack.0, told.stack.1, told.begins as i64 - now as i64));
            return None;
        }
        self.check.step(now, world.left().unwrap_or(0) as u64, told.begins, call, "a call");
        self.check.late("the stretch at an entry", world.left().unwrap_or(0) as i64 - told.spare.0 as i64);
        self.check.late("begins", now as i64 - told.begins as i64);
        self.check.next += 1;
        let after = (sp + statement.taken_off() as u32) & 0xFFFF;
        let dead = (segment * 16 + after) as usize;
        let low = dead.saturating_sub(DEAD as usize);
        let mut mind = Mind::new(statement.program.clone());
        into_mind(regs, &mut mind);
        mind.base = statement.segment(world.parts).unwrap_or(0);
        let mut top = Box::new(Running {
            which,
            mind,
            need: Need::More,
            request: Request::default(),
            entry: *regs,
            back: statement.way_back(regs, world.ram),
            after,
            expect: (segment, sp),
            awaits: 0,
            phase: Phase::Toward,
            sent: *regs,
            jobs: Vec::new(),
            own: Own { revocable: true, low: (low, dead), ..Own::default() },
            under: world.ram[low..dead].to_vec(),
            call,
            ask: 0,
            same: 0,
            made: 0,
            broken: 0,
            breaking: false,
            looked: 0,
            lasts: BTreeMap::new(),
            order: Vec::new(),
            used: BTreeMap::new(),
            said: 0,
            due_from: self.check.due.len(),
        });
        for (at, heard) in told.writes.iter().enumerate() {
            match heard.mark {
                Some(mark) => top.order.push((mark.0, at as u32)),
                None if heard.port == CONTROL && heard.value >> 6 == 0 => top.jobs.push(Job { time: heard.time, port: CONTROL as u8, value: heard.value }),
                None => self.check.due.push(*heard),
            }
        }
        top.order.sort_unstable();
        Some(top)
    }

    fn matched(&mut self, top: &mut Running, told: &Told, (port, value): Mark) -> Option<Port> {
        let used = top.used.entry(port).or_default();
        let first = top.order.partition_point(|one| one.0 < port);
        let Some(&(_, at)) = top.order.get(first + *used as usize).filter(|one| one.0 == port) else {
            if told.ends == u64::MAX {
                return None;
            }
            let who = self.told_of(top.which);
            self.check.fault("a write said that the recorded call has not", || format!("{who} says {port:04X}={value:02X}"));
            return None;
        };
        *used += 1;
        top.said += 1;
        let heard = told.writes[at as usize];
        if heard.mark != Some((port, value)) {
            let who = self.told_of(top.which);
            self.check.fault("a write said with another value", || format!("{who} says {port:04X}={value:02X}, recorded {:02X?}", heard.mark));
        }
        Some(Port { value, mark: Some((port, value)), ..heard })
    }

    fn job(&mut self, top: &mut Running, told: &Told, mark: Mark) {
        if let Some(Port { time, .. }) = self.matched(top, told, mark) {
            top.jobs.push(Job { time, port: mark.0 as u8, value: mark.1 });
            top.jobs.sort_by_key(|job| job.time);
        }
    }

    fn think(&mut self, top: &mut Running, told: &Told, world: &mut World) -> Result<(), String> {
        let mut waits = 0;
        loop {
            let mut straight = Straight { ram: world.ram, hand: &mut self.hand, own: &mut top.own };
            top.need = match &mut self.check.plant {
                Some((call, plant)) if *call == top.call => top.mind.run(&mut Planter { host: &mut straight, plant }, STEPS),
                _ => top.mind.run(&mut straight, STEPS),
            };
            for mark in std::mem::take(&mut self.hand.marks) {
                let heard = self.matched(top, told, mark);
                self.check.due.extend(heard);
            }
            let given = match &top.need {
                Need::Done | Need::Unseen(_) => return Ok(()),
                Need::More => return Err("it does not come to an end".to_string()),
                Need::Fault(why) => return Err(why.clone()),
                Need::Wait(_) | Need::WaitFrame => {
                    waits += 1;
                    if waits > WAITS {
                        return Err("it waits without end".to_string());
                    }
                    Given::Nothing
                }
                Need::TickDone => {
                    self.job(top, told, (DONE, DONE as u8));
                    Given::Nothing
                }
                Need::Clock(divisor) => {
                    clock_marks(*divisor).into_iter().for_each(|mark| self.job(top, told, mark));
                    Given::Nothing
                }
                need => match told.asks.get(top.ask) {
                    Some(Asked::Same(many)) => {
                        let given = top.lasts.get(&code(need)).cloned().ok_or_else(|| format!("it asks for {} without a first answer", named(need)))?;
                        top.same += 1;
                        if top.same == *many {
                            (top.ask, top.same) = (top.ask + 1, 0);
                        }
                        given
                    }
                    Some(Asked::Real { need: theirs, .. }) if *theirs == code(need) => return Ok(()),
                    None if told.ends == u64::MAX => return Ok(()),
                    _ => return Err(format!("it asks for {}, the recorded call does not", named(need))),
                },
            };
            top.mind.give(given);
        }
    }

    fn go(&mut self, mut top: Box<Running>, world: &mut World, regs: &mut Regs) {
        let now = world.time().unwrap_or(0);
        let calls = self.check.calls.clone();
        let told = &calls[top.call];
        if top.need == Need::More {
            if let Err(why) = self.think(&mut top, told, world) {
                return self.part(format!("at {} ms, call {}: {}: {why}", world.now, top.call, self.told_of(top.which)));
            }
            if let Need::Unseen(why) = &top.need {
                let why = why.clone();
                return self.hand_back(top, told, &why, world);
            }
            let (moved, own) = (top.mind.registers[4] as u32, top.entry[ESP] & 0xFFFF);
            if matches!(top.need, Need::Call { .. }) && moved < own {
                let from = (top.entry[SS] * 16 + moved) as usize;
                top.request.file = world.ram[from..from + (own - moved) as usize].to_vec();
            }
        }
        let goal = match (&top.need, told.asks.get(top.ask)) {
            (Need::Done, _) => told.ends,
            (_, Some(Asked::Real { made, .. })) => made.get(top.made).map_or(now, |made| made.at),
            _ => u64::MAX,
        };
        let left = world.left().unwrap_or(0) as u64;
        let last = now + left;
        let job = top.jobs.first().map(|job| job.time.saturating_sub(self.cost));
        let broken = told.broken.get(top.broken).copied().filter(|one| one.from <= goal && job.is_none_or(|start| one.from <= start));
        if let Some(Broken { from: at, stack, .. }) = broken {
            if at > last + 2 + self.reach() || at > last + 2 && self.edge(last) < at {
                return self.wait(top, world, regs, at - now, left, None);
            }
            top.broken += 1;
            top.breaking = true;
            if at >= last + 2 {
                self.check.step(now, left, at, top.call, "an interrupt awaited");
                return self.stay(top, world, regs, at - now - 2, Some(stack));
            }
            self.check.step(now, left, at, top.call, "an interrupt let in");
            self.check.late("an interrupt", (now + 1).saturating_sub(at) as i64);
            world.pass(at.saturating_sub(now + 1) as u32);
            return self.let_in(top, world, regs, stack);
        }
        if let Some(start) = job.filter(|&start| start <= goal) {
            if start > last {
                return self.wait(top, world, regs, start - now, left, None);
            }
            self.check.step(now, left, start, top.call, "a port write");
            self.check.sent.push_back(start + self.cost);
            self.check.late("a port", now.saturating_sub(start) as i64);
            world.pass(start.saturating_sub(now) as u32);
            let job = top.jobs.remove(0);
            world.ram[self.room.unwrap_or(0) + 1] = job.port;
            let mut to = top.entry;
            to[EAX] = to[EAX] & !0xFF | job.value as u32;
            let stack = stack_of_32(&to);
            return self.wait_for(top, regs, to, stack, OUT, false);
        }
        let open = self.open_at_the_goal(&top, told);
        if let Some(stack) = open.filter(|_| goal > now && goal <= last + 2) {
            if goal == last + 1 {
                world.pass(left as u32);
                return self.let_in(top, world, regs, stack);
            }
            if now < last && top.looked != last {
                top.looked = last;
                return self.let_in(top, world, regs, stack);
            }
        }
        if goal > last {
            let through_a_vector = !matches!(top.need, Need::Done | Need::Call { .. } | Need::SystemTick);
            return self.wait(top, world, regs, goal - now, left, open.filter(|_| !through_a_vector));
        }
        self.check.step(now, left, goal, top.call, if top.need == Need::Done { "an exit" } else { "a request" });
        if top.need == Need::Done && now <= goal {
            self.check.late("the stretch at an exit", (last - goal) as i64 - told.spare.1 as i64);
        }
        self.check.late(if top.need == Need::Done { "ends" } else { "a request" }, now.saturating_sub(goal) as i64);
        world.pass(goal.saturating_sub(now) as u32);
        if top.need == Need::Done { self.leave(top, told, world, regs) } else { self.ask(top, told, world, regs) }
    }

    fn open_at_the_goal(&self, top: &Running, told: &Told) -> Option<(u32, u32)> {
        let made = match told.asks.get(top.ask) {
            Some(Asked::Real { made, .. }) => made.get(top.made),
            _ => None,
        };
        let (flags, stack) = match (&top.need, made) {
            (Need::Done, _) => (told.flags, (top.entry[SS], top.after)),
            (Need::Call { .. } | Need::SystemTick, Some(made)) => (made.regs[FLAGS], stack_of_32(&top.entry)),
            (_, Some(made)) => (made.pushed as u32, stack_of_32(&top.entry)),
            _ => return None,
        };
        (flags & OPEN != 0).then_some(stack)
    }

    fn let_in(&mut self, top: Box<Running>, world: &mut World, regs: &mut Regs, stack: (u32, u32)) {
        let mut to = top.entry;
        (to[SS], to[ESP]) = stack;
        let (segment, stop) = self.ours(STOP);
        for value in [to[FLAGS] & !TRAP | OPEN, segment, stop] {
            push(world.ram, &mut to, value);
        }
        self.wait_for(top, regs, to, stack, RETURN, false)
    }

    fn wait_for(&mut self, mut top: Box<Running>, regs: &mut Regs, mut to: Regs, stack: (u32, u32), stub: u32, open: bool) {
        to[FLAGS] = to[FLAGS] & !(OPEN | TRAP) | if open { OPEN } else { 0 };
        go_to(&mut to, self.ours(stub));
        top.expect = stack;
        top.awaits = self.room.unwrap_or(0) as u32 + STOP;
        *regs = to;
        self.running.push(top);
    }

    fn edge(&self, last: u64) -> u64 {
        let ends = &self.check.ends;
        ends.get(ends.partition_point(|&end| end <= last)).copied().unwrap_or(u64::MAX)
    }

    fn reach(&self) -> u64 {
        self.cost + 2
    }

    fn wait(&mut self, top: Box<Running>, world: &mut World, regs: &mut Regs, cycles: u64, left: u64, open: Option<(u32, u32)>) {
        let now = world.time().unwrap_or(0);
        self.check.step(now, left, now + cycles, top.call, "a wait");
        let (last, edge) = (now + left, self.edge(now + left));
        let many = cycles.min(PIECES).min(edge - now);
        if many < WORTH.max(left + 2) {
            let ends_here = |over: &u64| now + cycles >= edge && (*over <= self.reach() || (last + 1) % self.speed == 0 && *over <= MOST_OVER);
            let over = edge.checked_sub(last + 2).filter(ends_here).unwrap_or(0);
            return self.stay(top, world, regs, left + over, open.filter(|_| cycles == left + over + 2));
        }
        let mut to = top.entry;
        to[ECX] = (many - many / 32 - SPARE) as u32;
        let stack = stack_of_32(&to);
        self.wait_for(top, regs, to, stack, LOOP, false);
    }

    fn stay(&mut self, top: Box<Running>, world: &mut World, regs: &mut Regs, cycles: u64, open: Option<(u32, u32)>) {
        world.pass(cycles as u32);
        let mut to = top.entry;
        let stack = open.unwrap_or_else(|| stack_of_32(&to));
        (to[SS], to[ESP]) = stack;
        self.wait_for(top, regs, to, stack, HOP, open.is_some());
    }

    fn ask(&mut self, mut top: Box<Running>, told: &Told, world: &mut World, regs: &mut Regs) {
        let Some(Asked::Real { made, .. }) = told.asks.get(top.ask) else { return };
        let Some(theirs) = made.get(top.made).or(made.last()) else {
            return self.part(format!("{}: a request without its times", self.told_of(top.which)));
        };
        top.own.revocable = false;
        top.own.undo = Vec::new();
        let room = self.room.unwrap_or(0);
        let buffer = ((room + BUFFER) >> 4) as u16;
        let mut most = (theirs.regs[ECX] & 0xFFFF) as usize;
        if let Need::Write { bytes, .. } = &top.need {
            let done = top.request.done;
            most = most.min(PIECE).min(bytes.len() - done.min(bytes.len()));
            world.ram[room + BUFFER..room + BUFFER + most].copy_from_slice(&bytes[done..done + most]);
        }
        if let Need::Pointer { dots, .. } = &top.need {
            let shape = masks(dots);
            world.ram[room + BUFFER..room + BUFFER + shape.len()].copy_from_slice(&shape);
        }
        if let Need::Read { count, .. } = &top.need {
            most = most.min(PIECE).min(*count as usize - top.request.file.len().min(*count as usize));
        }
        if matches!(top.need, Need::Mode(_)) {
            world.put_picture(0, &self.hand.surface);
        }
        let mut to = top.entry;
        let target = top.request.next(&top.need, &top.mind, &mut to, (buffer, 0), most);
        (to[SS], to[ESP]) = (theirs.regs[SS], theirs.regs[ESP]);
        to[FLAGS] = theirs.regs[FLAGS] & !(CARRY | ZERO) | to[FLAGS] & (CARRY | ZERO);
        let stack = (to[SS] * 16 + (to[ESP] & 0xFFFF)) as usize;
        let (segment, stop) = self.ours(STOP);
        top.awaits = room as u32 + STOP;
        let service = |ram: &mut [u8], to: &mut Regs, target: (u32, u32)| {
            put_word(ram, stack, stop);
            put_word(ram, stack + 2, segment);
            put_word(ram, stack + 4, theirs.pushed as u32);
            go_to(to, target);
            6
        };
        let bytes = match target {
            Some(To::Service(number)) => {
                let vector = number as u32 * 4;
                let target = (word(world.ram, vector + 2), word(world.ram, vector));
                service(world.ram, &mut to, target)
            }
            Some(To::OldClock) => service(world.ram, &mut to, (0xF000, OLD_CLOCK - 0xF_0000)),
            Some(To::Near(offset)) => {
                self.hand_arguments(&top, world, stack + 2);
                put_word(world.ram, stack, top.entry[EIP] & 0xFFFF);
                go_to(&mut to, (top.entry[CS], offset as u32));
                top.awaits = at_of(&top.entry);
                2
            }
            Some(To::Far(segment_to, offset)) => {
                self.hand_arguments(&top, world, stack + 4);
                put_word(world.ram, stack, stop);
                put_word(world.ram, stack + 2, segment);
                go_to(&mut to, (segment_to as u32, offset as u32));
                4
            }
            _ => return self.part(format!("{}: {} cannot be asked yet", self.told_of(top.which), named(&top.need))),
        };
        top.expect = (to[SS], (to[ESP] + bytes) & 0xFFFF);
        top.sent = to;
        top.phase = Phase::Under;
        *regs = to;
        self.running.push(top);
    }

    fn hand_arguments(&self, top: &Running, world: &mut World, to: usize) {
        world.ram[to..to + top.request.file.len()].copy_from_slice(&top.request.file);
    }

    fn go_on(&mut self, world: &mut World, regs: &mut Regs) {
        let Some(mut top) = self.running.pop() else { return };
        let calls = self.check.calls.clone();
        let told = &calls[top.call];
        let now = world.time().unwrap_or(0);
        if std::mem::take(&mut top.breaking) {
            let ended = told.broken.get(top.broken - 1).map_or(now, |one| one.until);
            self.check.step(now, world.left().unwrap_or(0) as u64, ended, top.call, "an interrupt done");
            self.check.late("the end of an interrupt", now as i64 - ended as i64);
        }
        match top.phase {
            Phase::Toward => {}
            Phase::Handed => return self.take_back(top, told, world, regs),
            Phase::Under => {
                top.phase = Phase::Toward;
                let ram = &world.ram[..];
                let read = |at: usize, many: usize| ram[at..at + many].to_vec();
                let given = top.request.answered(&top.need, &mut top.mind, &top.sent, regs, &read);
                let Some(Asked::Real { made, given: theirs, .. }) = told.asks.get(top.ask) else { return };
                if let Some(made) = made.get(top.made) {
                    self.check.step(now, world.left().unwrap_or(0) as u64, made.until, top.call, "an answer");
                    self.check.late("an answer", now as i64 - made.until as i64);
                }
                let Some(given) = given else {
                    top.made += 1;
                    return self.go(top, world, regs);
                };
                if given != *theirs {
                    return self.part(format!("at {} ms, call {}: {} asks for {} and gets {given:?}, in the recorded run {theirs:?}", world.now, top.call, self.told_of(top.which), named(&top.need)));
                }
                if matches!(top.need, Need::Mode(_)) {
                    self.look(world);
                    world.put_picture(0, &vec![0; VISIBLE]);
                }
                top.lasts.insert(code(&top.need), given.clone());
                (top.ask, top.made, top.need) = (top.ask + 1, 0, Need::More);
                top.mind.give(given);
            }
        }
        self.go(top, world, regs)
    }

    fn look(&mut self, world: &World) {
        self.hand.surface.copy_from_slice(&world.picture_memory()[..VISIBLE]);
        if let Some(colours) = world.colours() {
            self.hand.colours = colours.into_iter().flatten().collect();
        }
    }

    fn hand_back(&mut self, mut top: Box<Running>, told: &Told, why: &str, world: &mut World) {
        if !top.own.revocable {
            return self.part(format!("at {} ms, call {}: {} hands back after a request: {why}", world.now, top.call, self.told_of(top.which)));
        }
        if let Back::To(_) = self.statements[top.which].back {
            return self.part(format!("at {} ms, call {}: {} is a piece of a routine and cannot be handed back: {why}", world.now, top.call, self.told_of(top.which)));
        }
        if told.unseen.is_none() {
            let who = self.told_of(top.which);
            self.check.fault("a call handed back that the recorded run did not hand back", || format!("{who}: {why}"));
        }
        for (at, old) in top.own.undo.drain(..).rev() {
            if at & SURFACE != 0 { self.hand.surface[(at ^ SURFACE) as usize] = old } else { world.ram[at as usize] = old }
        }
        if let Some((colours, chips)) = top.own.before.take() {
            (self.hand.colours, self.hand.chips) = (colours, chips);
        }
        self.check.due.truncate(top.due_from);
        world.put_picture(0, &self.hand.surface);
        for (which, colour) in self.hand.colours.chunks_exact(3).enumerate() {
            world.set_colour(which as u8, [colour[0], colour[1], colour[2]]);
        }
        let slot = (top.entry[SS] * 16 + (top.entry[ESP] & 0xFFFF)) as usize;
        if self.statements[top.which].back == Back::Near {
            put_word(world.ram, slot, top.entry[EIP] & 0xFFFF);
            top.awaits = at_of(&top.entry);
        } else {
            let (segment, stop) = self.ours(STOP);
            put_word(world.ram, slot, stop);
            put_word(world.ram, slot + 2, segment);
            top.awaits = self.room.unwrap_or(0) as u32 + STOP;
        }
        top.expect = (top.entry[SS], top.after);
        top.phase = Phase::Handed;
        *self.check.handed.entry(format!("{}: {why}", self.told_of(top.which))).or_default() += 1;
        self.running.push(top);
    }

    fn take_back(&mut self, top: Box<Running>, told: &Told, world: &mut World, regs: &mut Regs) {
        self.check.late("the end of a call handed back", world.time().unwrap_or(0) as i64 - told.ends as i64);
        self.look(world);
        world.put_picture(0, &vec![0; VISIBLE]);
        let slot = (top.entry[SS] * 16 + (top.entry[ESP] & 0xFFFF)) as usize;
        put_word(world.ram, slot, top.back.1);
        if self.statements[top.which].back != Back::Near {
            put_word(world.ram, slot + 2, top.back.0);
        }
        go_to(regs, top.back);
    }

    fn name_strays(&mut self, top: &Running, world: &World) {
        let mut found: Vec<(String, usize)> = std::mem::take(&mut self.hand.strays).into_iter().map(|(at, who)| (format!("the byte {}", told_at(world.parts, at)), who)).collect();
        let keeps_all = self.statements[top.which].back == Back::Interrupt;
        for half in (0..FLAG_HALVES + 2).filter(|half| !keeps_all && top.mind.found.get() >> half & 1 != 0) {
            let Some(who) = self.check.left_by[half] else { continue };
            if half < FLAG_HALVES {
                if (top.entry[ORDER[half / 2]] >> (8 * (half & 1))) as u8 == RUBBISH[half & 1] {
                    found.push((format!("{} of {}", ["the low half", "the high half"][half & 1], REGISTERS[half / 2]), who));
                }
            } else {
                found.push((format!("the flag {}, perhaps", REGISTERS[ORDER.len() + half - FLAG_HALVES]), who));
            }
        }
        for (what, who) in found {
            let (text, who) = (format!("{} reads {what}", self.told_of(top.which)), self.told_of(who));
            let stray = self.check.strays.entry(text).or_insert_with(|| Stray { first: world.now, ..Stray::default() });
            stray.many += 1;
            *stray.by.entry(who).or_default() += 1;
        }
    }

    fn leave(&mut self, mut top: Box<Running>, told: &Told, world: &mut World, regs: &mut Regs) {
        if let Some((_, plant)) = self.check.plant.as_mut().filter(|one| one.0 == top.call && one.1.fault == Fault::Register) {
            let ones: Vec<usize> = top.mind.set_ones().into_iter().filter(|&which| told.left.iter().all(|one| one.0 as usize != which)).collect();
            if let Some(&which) = ones.get(plant.skip as usize) {
                top.mind.registers[which] ^= 1;
                (plant.done, plant.events) = (true, which as u32);
            }
        }
        if top.said as usize != top.order.len() {
            let who = self.told_of(top.which);
            self.check.fault("writes of the recorded call left unsaid", || format!("{who}: {} of {} said", top.said, top.order.len()));
        }
        if told.unseen.is_some() {
            let who = self.told_of(top.which);
            self.check.fault("a call carried out that the recorded run handed back", || who);
        }
        let rubbish = self.check.rubbish;
        if rubbish {
            self.name_strays(&top, world);
        }
        let interrupt = self.statements[top.which].back == Back::Interrupt;
        let mut to = top.entry;
        out_of_mind(&top.mind, &mut to);
        to[FLAGS] = if interrupt { told.flags } else { told.flags & !(CARRY | ZERO) | to[FLAGS] & (CARRY | ZERO) };
        for &(which, value) in &told.left {
            match which as usize {
                which if which < ORDER.len() && rubbish => {
                    let mut kept = top.mind.registers[which].to_le_bytes();
                    for (half, theirs) in value.to_le_bytes().into_iter().enumerate().filter(|one| kept[one.0] != one.1).collect::<Vec<_>>() {
                        kept[half] = if theirs == RUBBISH[half] { !theirs } else { RUBBISH[half] };
                        self.check.left_by[2 * which + half] = Some(top.which);
                    }
                    low(&mut to, ORDER[which], u16::from_le_bytes(kept));
                }
                which if which < ORDER.len() => low(&mut to, ORDER[which], value),
                which => {
                    self.check.left_by[FLAG_HALVES + which - ORDER.len()] = Some(top.which);
                    let bit = [CARRY, ZERO][which - ORDER.len()];
                    to[FLAGS] = to[FLAGS] & !bit | if (value != 0) != rubbish { bit } else { 0 };
                }
            }
        }
        if rubbish && !interrupt {
            to[FLAGS] ^= OTHER_FLAGS;
        }
        to[ESP] = to[ESP] & 0xFFFF_0000 | top.after;
        go_to(&mut to, top.back);
        let firm: Vec<(u32, u8)> = told.firm.iter().map(|&at| (at, world.ram[at as usize])).collect();
        world.ram[top.own.low.0..top.own.low.1].copy_from_slice(&top.under);
        for (at, value) in firm.into_iter().chain(top.own.deep) {
            world.ram[at as usize] = value;
        }
        for &(at, value) in &told.loose {
            world.ram[at as usize] = if rubbish { RUBBISH[at as usize & 1] } else { value };
            if rubbish {
                self.hand.filled.insert(at, top.which);
            }
        }
        self.check.done += 1;
        *regs = to;
    }
}

pub(crate) fn stack_of_32(regs: &Regs) -> (u32, u32) {
    let (segment, offset) = stack_of(regs);
    (segment as u32, offset as u32)
}

fn put_mark(to: &mut Put, port: &Port) {
    let (known, mark) = port.mark.map_or((0, (0, 0)), |mark| (1, mark));
    to.list([port.time, port.ms, port.cycle as u64, port.port as u64, port.value as u64, known, mark.0 as u64, mark.1 as u64]);
}

fn take_mark(from: &mut Take) -> Result<Port, String> {
    let [time, ms, cycle, port, value, known, at, said] = from.list()?.try_into().map_err(|_| ODD)?;
    Ok(Port { time, ms, cycle: cycle as u32, port: port as u16, value: value as u8, mark: (known != 0).then_some((at as u16, said as u8)) })
}

const BYTES: u8 = 0x13;
const REGISTERS_OF_CHIP: usize = 256;

pub(crate) const ODD: &str = "the state of the voice does not fit";

pub(crate) fn put_regs(to: &mut Put, regs: &Regs) {
    to.list(regs.iter().map(|&one| one as u64));
}

pub(crate) fn take_regs(from: &mut Take) -> Result<Regs, String> {
    let all: Vec<u32> = from.list()?.into_iter().map(|one| one as u32).collect();
    all.try_into().map_err(|_| ODD.to_string())
}

pub(crate) fn put_pairs(to: &mut Put, pairs: &[(u32, u8)]) {
    to.list(pairs.iter().map(|&(at, value)| (at as u64) << 8 | value as u64));
}

pub(crate) fn take_pairs(from: &mut Take) -> Result<Vec<(u32, u8)>, String> {
    Ok(from.list()?.into_iter().map(|one| ((one >> 8) as u32, one as u8)).collect())
}

pub(crate) fn put_need(to: &mut Put, need: &Need) {
    let known = match need {
        Need::Done => 20,
        Need::More => 21,
        Need::Mode(mode) if *mode != BYTES => 22,
        other => code(other),
    };
    to.number(known);
    match need {
        Need::Clicks(button) => to.number(*button),
        Need::PlaceMouse(x, y) => to.list([*x as u32 as u64, *y as u32 as u64]),
        Need::Call { segment, offset, far } => to.list([*segment as u64, *offset as u64, *far as u64]),
        Need::Write { handle, bytes } => {
            to.number(*handle);
            to.bytes(bytes);
        }
        Need::Read { handle, count } => to.list([*handle as u64, *count as u64]),
        Need::Mode(mode) if *mode != BYTES => to.number(*mode),
        Need::Page(page) => to.number(*page),
        Need::Cursor { page, x, y } => to.list([*page, *x, *y].map(u64::from)),
        Need::Pointer { x, y, dots } => {
            to.list([*x as u16 as u64, *y as u16 as u64]);
            to.bytes(dots);
        }
        Need::CursorRows(first, last) => to.list([*first, *last].map(u64::from)),
        _ => {}
    }
}

pub(crate) fn take_need(from: &mut Take) -> Result<Need, String> {
    Ok(match from.number()? {
        20 => Need::Done,
        21 => Need::More,
        1 => Need::Key,
        2 => Need::KeyCode,
        3 => Need::Clicks(from.small()?),
        4 => Need::Mouse,
        5 => {
            let [x, y] = from.list()?.try_into().map_err(|_| ODD)?;
            Need::PlaceMouse(x as u32 as i32, y as u32 as i32)
        }
        6 => {
            let [segment, offset, far] = from.list()?.try_into().map_err(|_| ODD)?;
            Need::Call { segment: segment as u16, offset: offset as u16, far: far != 0 }
        }
        7 => Need::Mode(BYTES),
        22 => Need::Mode(from.small()?),
        12 => Need::Page(from.small()?),
        13 => {
            let [page, x, y] = from.list()?.try_into().map_err(|_| ODD)?;
            Need::Cursor { page: page as u8, x: x as u8, y: y as u8 }
        }
        14 => {
            let [first, last] = from.list()?.try_into().map_err(|_| ODD)?;
            Need::CursorRows(first as u8, last as u8)
        }
        15 => {
            let [x, y] = from.list()?.try_into().map_err(|_| ODD)?;
            Need::Pointer { x: x as u16 as i16, y: y as u16 as i16, dots: from.bytes()?.to_vec() }
        }
        8 => Need::Dos,
        9 => Need::Write { handle: from.small()?, bytes: from.bytes()?.to_vec() },
        10 => {
            let [handle, count] = from.list()?.try_into().map_err(|_| ODD)?;
            Need::Read { handle: handle as u16, count: count as u16 }
        }
        11 => Need::SystemTick,
        _ => return Err(ODD.to_string()),
    })
}

fn put_given(to: &mut Put, given: &Given) {
    match given {
        Given::Nothing => to.number(0u8),
        Given::Key(None) => to.number(1u8),
        Given::Key(Some((ascii, scan))) => {
            to.number(2u8);
            to.list([*ascii as u64, *scan as u64]);
        }
        Given::Number(number) => {
            to.number(3u8);
            to.number(number.to_bits());
        }
        Given::Clicks { count, x, y, buttons } => {
            to.number(4u8);
            to.list([*count, *x, *y, *buttons].map(u64::from));
        }
        Given::Mouse { x, y, buttons } => {
            to.number(5u8);
            to.list([*x, *y, *buttons].map(u64::from));
        }
        Given::Bytes(bytes) => {
            to.number(6u8);
            to.bytes(bytes);
        }
    }
}

fn take_given(from: &mut Take) -> Result<Given, String> {
    Ok(match from.number()? {
        0 => Given::Nothing,
        1 => Given::Key(None),
        2 => {
            let [ascii, scan] = from.list()?.try_into().map_err(|_| ODD)?;
            Given::Key(Some((ascii as u8, scan as u8)))
        }
        3 => Given::Number(f64::from_bits(from.number()?)),
        4 => {
            let [count, x, y, buttons] = from.list()?.try_into().map_err(|_| ODD)?;
            Given::Clicks { count: count as u16, x: x as u16, y: y as u16, buttons: buttons as u16 }
        }
        5 => {
            let [x, y, buttons] = from.list()?.try_into().map_err(|_| ODD)?;
            Given::Mouse { x: x as u16, y: y as u16, buttons: buttons as u16 }
        }
        6 => Given::Bytes(from.bytes()?.to_vec()),
        _ => return Err(ODD.to_string()),
    })
}

pub(crate) fn put_chips(to: &mut Put, chips: &Chips) {
    if chips.inks == Inks::default() {
        to.bytes(&chips.registers);
    } else {
        let inks = [chips.inks.sixteens as u8, chips.inks.page];
        to.bytes(&[&chips.registers[..], &chips.inks.own, &inks].concat());
    }
    to.number(chips.gates);
}

pub(crate) fn take_chips(from: &mut Take) -> Result<Chips, String> {
    let bytes = from.bytes()?;
    let (registers, more) = bytes.split_at(REGISTERS_OF_CHIP.min(bytes.len()));
    let inks = match more {
        [] => Inks::default(),
        [own @ .., sixteens, page] => Inks { own: own.try_into().map_err(|_| ODD)?, sixteens: *sixteens != 0, page: *page },
        _ => return Err(ODD.to_string()),
    };
    Ok(Chips { registers: registers.try_into().map_err(|_| ODD)?, gates: from.small()?, inks })
}

impl Running {
    fn keep(&self, to: &mut Put) {
        to.number(self.which as u64);
        self.mind.keep(to);
        put_need(to, &self.need);
        to.list([self.request.half as u64, self.request.done as u64]);
        to.bytes(&self.request.file);
        put_regs(to, &self.entry);
        put_regs(to, &self.sent);
        let phase = [Phase::Toward, Phase::Under, Phase::Handed].iter().position(|&one| one == self.phase).unwrap_or(0) as u64;
        to.list([self.back.0, self.back.1, self.after, self.expect.0, self.expect.1, self.awaits].map(u64::from));
        to.list([phase, self.call as u64, self.ask as u64, self.same as u64, self.made as u64, self.broken as u64, self.breaking as u64, self.said as u64, self.due_from as u64, self.looked]);
        to.list(self.jobs.iter().flat_map(|job| [job.time, job.port as u64, job.value as u64]));
        put_pairs(to, &self.own.undo);
        put_pairs(to, &self.own.deep);
        to.list([self.own.revocable as u64, self.own.low.0 as u64, self.own.low.1 as u64, self.own.before.is_some() as u64]);
        if let Some((colours, chips)) = &self.own.before {
            to.bytes(colours);
            put_chips(to, chips);
        }
        to.bytes(&self.under);
        to.number(self.lasts.len() as u64);
        for (which, given) in &self.lasts {
            to.number(*which);
            put_given(to, given);
        }
        to.list(self.order.iter().flat_map(|one| [one.0 as u64, one.1 as u64]));
        to.list(self.used.iter().flat_map(|one| [*one.0 as u64, *one.1 as u64]));
    }

    fn restore(statements: &[Statement], from: &mut Take) -> Result<Running, String> {
        let which: usize = from.small()?;
        let mind = Mind::restore(statements.get(which).ok_or(ODD)?.program.clone(), from)?;
        let need = take_need(from)?;
        let [half, done] = from.list()?.try_into().map_err(|_| ODD)?;
        let request = Request { half: half != 0, done: done as usize, file: from.bytes()?.to_vec() };
        let (entry, sent) = (take_regs(from)?, take_regs(from)?);
        let [back_segment, back, after, segment, sp, awaits] = from.list()?.try_into().map_err(|_| ODD)?;
        let [phase, call, ask, same, made, broken, breaking, said, due_from, looked] = from.list()?.try_into().map_err(|_| ODD)?;
        let jobs = from.list()?.chunks_exact(3).map(|job| Job { time: job[0], port: job[1] as u8, value: job[2] as u8 }).collect();
        let (undo, deep) = (take_pairs(from)?, take_pairs(from)?);
        let [revocable, low, dead, before] = from.list()?.try_into().map_err(|_| ODD)?;
        let before = if before != 0 { Some((from.bytes()?.to_vec(), take_chips(from)?)) } else { None };
        let under = from.bytes()?.to_vec();
        let lasts = (0..from.number()?).map(|_| Ok((from.small()?, take_given(from)?))).collect::<Result<_, String>>()?;
        let order = from.list()?.chunks_exact(2).map(|one| (one[0] as u16, one[1] as u32)).collect();
        let used = from.list()?.chunks_exact(2).map(|one| (one[0] as u16, one[1] as u32)).collect();
        Ok(Running {
            which,
            mind,
            need,
            request,
            entry,
            back: (back_segment as u32, back as u32),
            after: after as u32,
            expect: (segment as u32, sp as u32),
            awaits: awaits as u32,
            phase: *[Phase::Toward, Phase::Under, Phase::Handed].get(phase as usize).ok_or(ODD)?,
            sent,
            jobs,
            own: Own { undo, before, revocable: revocable != 0, low: (low as usize, dead as usize), deep },
            under,
            call: call as usize,
            ask: ask as usize,
            same: same as u32,
            made: made as usize,
            broken: broken as usize,
            breaking: breaking != 0,
            looked,
            lasts,
            order,
            used,
            said: said as u32,
            due_from: due_from as usize,
        })
    }
}

impl Change for Voice {
    fn name(&self) -> &str {
        NAME
    }

    fn places(&self) -> Vec<Place> {
        match &self.stop {
            Some(stop) => self.statements.iter().map(|statement| statement.place.clone()).chain([stop.clone()]).collect(),
            None => Vec::new(),
        }
    }

    fn at(&mut self, which: usize, world: &mut World, regs: &mut Regs) {
        if self.check.parted.is_some() {
            return;
        }
        self.check.stops += 1;
        let mut here = regs[LINEAR];
        let awaited = |running: &[Box<Running>], here: u32, regs: &Regs| running.last().is_some_and(|top| (top.awaits, top.expect) == (here, stack_of_32(regs)));
        if awaited(&self.running, here, regs) {
            self.go_on(world, regs);
        } else if which >= self.statements.len() {
            let stack = stack_of(regs);
            return self.part(format!("at {} ms: a way back to us that nothing waits for, the stack at {:04X}:{:04X}", world.now, stack.0, stack.1));
        } else if self.running.last().is_some_and(|top| top.phase == Phase::Handed && top.which == which && stack_of_32(&top.entry) == stack_of_32(regs)) {
            return;
        } else {
            let Some(top) = self.enter(which, world, regs) else { return };
            self.go(top, world, regs);
        }
        loop {
            here = at_of(regs);
            if !awaited(&self.running, here, regs) || self.check.parted.is_some() {
                return;
            }
            self.go_on(world, regs);
        }
    }

    fn loaded(&mut self, world: &mut World, _part: &str) {
        if self.room.is_none() {
            self.room = world.own_room(ROOM);
            if let Some(room) = self.room {
                world.put(room, &STUBS);
            }
        }
        let base = |world: &World, part: &str| world.base(part).map(|base| (part.to_string(), base as u32));
        let near = base(world, world.up).or_else(|| world.parts.loaded().first().and_then(|first| base(world, world.parts.name(first))));
        self.stop = self.room.zip(near).map(|(room, (part, base))| Place::new(&part, (room as u32 + STOP).wrapping_sub(base)));
    }

    fn inside(&self) -> bool {
        !self.running.is_empty()
    }

    fn left(&mut self) {
        (self.room, self.stop) = (None, None);
    }

    fn told(&self) -> String {
        format!("{} statements, {} calls carried out", self.statements.len(), self.check.done)
    }

    fn keep(&self, to: &mut Put) {
        to.option(self.room.map(|room| room as u64));
        to.text(&self.stop.as_ref().map(Place::to_string).unwrap_or_default());
        to.bytes(&self.hand.surface);
        to.bytes(&self.hand.colours);
        put_chips(to, &self.hand.chips);
        to.number(self.check.next as u64);
        to.number(self.check.due.len() as u64);
        self.check.due.iter().for_each(|due| put_mark(to, due));
        to.number(self.running.len() as u64);
        self.running.iter().for_each(|top| top.keep(to));
    }

    fn restore(&mut self, from: &mut Take) -> Result<(), String> {
        self.room = from.option()?.map(|room| room as usize);
        let stop = from.text()?;
        self.stop = if stop.is_empty() { None } else { Some(stop.parse()?) };
        self.hand.surface = from.bytes()?.to_vec();
        self.hand.colours = from.bytes()?.to_vec();
        if (self.hand.surface.len(), self.hand.colours.len()) != (VISIBLE, COLOURS) {
            return Err(ODD.to_string());
        }
        self.hand.chips = take_chips(from)?;
        self.check.next = from.small()?;
        self.check.due = (0..from.number()?).map(|_| take_mark(from)).collect::<Result<_, _>>()?;
        self.running = (0..from.number()?).map(|_| Ok(Box::new(Running::restore(&self.statements, from)?))).collect::<Result<_, String>>()?;
        Ok(())
    }
}
