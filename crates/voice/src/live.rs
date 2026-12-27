pub mod check;
pub mod clear;
mod heard;
mod masks;
mod pace;
mod show;

use crate::mind::{Given, Host, Mind, Need};
use crate::request::{empty, into_mind, low, masks, out_of_mind, stack_of, Request, To};
use crate::shadow::{word, OLD_CLOCK, STEPS};
use crate::screen::{Inks, Screen, LAST_ROW, MODE};
use crate::stage::{clock_marks, in_planes, ordinary, Chips, Mark, COLOURS, CONTROL, DONE, INK};
use crate::sharp::sheets::Ways;
use crate::sound::Write;
use crate::stated::{statements, Back, Statement};
use crate::times::{self, Cost};
use crate::voice::{at_of, go_to, put_chips, put_need, put_pairs, put_regs, put_word, stack_of_32, take_chips, take_need, take_pairs, take_regs, CARRY, LOOP, ODD, OPEN, STOP, STUBS, SURFACE, TRAP, ZERO};
use crate::words::{Area, Ground, Word, DOTS, SCREEN};
use game::{Game, Offered};
use clear::{Clear, Switch};
use heard::{ports, registers, Heard};
use pace::Pace;
use session::{Change, Parts, Picture, Place, Put, Regs, Take, World, CS, DS, ECX, EDX, EIP, ESI, ESP, FLAGS, LINEAR, SS};
use show::Show;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Instant;

pub const NAME: &str = "Voice";
const USUAL_SPEED: u64 = 3000;
const TICKS: usize = 18;
const NEXT_REFRESH: u32 = 16;
const REFRESH: u32 = 21;
const WAIT_FRAME: [u8; 12] = [0xEC, 0xA8, 0x08, 0x75, 0xFB, 0xEC, 0xA8, 0x08, 0x74, 0xFB, 0xEB, 0xE6];
const KEYBOARD: u32 = 28;
const READ_KEY: [u8; 4] = [0xE4, 0x60, 0xEB, 0xE2];
const OUTS: u32 = 32;
const SEND: [u8; 9] = [0xAD, 0x8B, 0xD0, 0xAC, 0xEE, 0xE2, 0xF9, 0xEB, 0xD9];
const LIST: usize = 48;
const BUFFER: usize = 64;
const PIECE: usize = 4096;
const ROOM: usize = BUFFER + PIECE;
const VIEW: u32 = 0x3DA;
const USUAL_CLOCK: u8 = 0x36;
const BACKWARD: u32 = 0x400;
const PAGE_START: usize = crate::screen::PAGE;
const INKS: u32 = 41;
const FIRST_INKS: [u8; 6] = [0xBA, 0xDA, 0x03, 0xEC, 0xEB, 0xF1];
const INK_PORT: u16 = 0x3C0;
const SHOWN_AGAIN: u8 = 0x20;
const ROOM_OF_LIST: usize = 5;
const MOST_TAKEN_OFF: u32 = 64;
const SWITCHED_OFF: &str = "switched off while it waited";
pub const SOUNDS: [&str; 6] = ["m.voice", "m.level", "m.instrument", "m.chipMode", "m.tone", "m.sample"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Toward,
    Under,
    Farewell,
}

struct Running {
    which: usize,
    mind: Mind,
    need: Need,
    request: Request,
    entry: Regs,
    sent: Regs,
    back: (u32, u32),
    after: u32,
    expect: (u32, u32),
    awaits: u32,
    phase: Phase,
    owe: f64,
    outs: Vec<(u16, u8)>,
    inks: Vec<(u16, u8)>,
    undo: Option<Vec<(u32, u8)>>,
    before: (Vec<u8>, Chips),
}

#[derive(Clone, Default)]
pub struct Count {
    pub calls: u64,
    pub done: u64,
    pub back: BTreeMap<String, u64>,
    pub faults: BTreeMap<String, u64>,
    pub dots: u64,
    pub taken: u64,
    pub colours: u64,
    pub registers: u64,
    pub stops: u64,
    pub stale: u64,
    pub busy: Vec<(u64, u64, u64)>,
}

pub struct Live {
    statements: Rc<Vec<Statement>>,
    mouse_max: Option<[u16; 2]>,
    times: Vec<Cost>,
    show: Show,
    chips: Chips,
    divisor: Option<u16>,
    heard: Heard,
    pace: Rc<Pace>,
    running: Vec<Box<Running>>,
    room: Option<usize>,
    stop: Option<Place>,
    passes: Option<(u32, (u32, u32))>,
    farewell: bool,
    timeless: bool,
    sounds: Option<bool>,
    speed: u64,
    offset: i64,
    old_chip: Option<[u8; 256]>,
    pub count: Count,
}

struct Desk<'a, 'b> {
    world: &'a mut World<'b>,
    show: &'a mut Show,
    chips: &'a mut Chips,
    undo: Option<&'a mut Vec<(u32, u8)>>,
    marks: Vec<Mark>,
    dots: u64,
    taken: u64,
}

impl Ground for Desk<'_, '_> {
    fn get(&mut self, on: u16, at: usize) -> u8 {
        if on != SCREEN {
            return self.world.byte(on as usize * 16 + at);
        }
        let there = self.world.picture_memory()[in_planes(at)];
        if self.show.surface[at] != there {
            self.show.put(at, there);
            self.taken += 1;
        }
        there
    }

    fn put(&mut self, on: u16, at: usize, color: u8) {
        self.dots += 1;
        if on != SCREEN {
            return self.set(on as usize * 16 + at, color);
        }
        self.show.put(at, color);
        let at = in_planes(at);
        if let Some(undo) = &mut self.undo {
            undo.push((at as u32 | SURFACE, self.world.picture_memory()[at]));
        }
        self.world.put_picture(at, &[color]);
    }

    fn screen(&mut self) -> Screen {
        screen_of(self.world)
    }

    fn peek(&mut self, at: usize) -> u8 {
        let there = self.world.picture_memory()[at];
        self.taken += self.show.met(at, there) as u64;
        there
    }

    fn poke(&mut self, at: usize, value: u8) {
        if let Some(undo) = &mut self.undo {
            undo.push((at as u32 | SURFACE, self.world.picture_memory()[at]));
        }
        self.show.poke(at, value);
        self.world.put_picture(at, &[value]);
    }

    fn drew(&mut self, dots: u64) {
        self.dots += dots;
    }
}

fn screen_of(world: &World) -> Screen {
    Screen::of(world.byte(MODE), world.byte(LAST_ROW))
}

fn ink_ports(marks: &[Mark], is_text: bool) -> Vec<(u16, u8)> {
    let mut list: Vec<(u16, u8)> = Vec::new();
    for &(register, value) in marks.iter().filter(|mark| mark.0 & 0xFF00 == INK) {
        let value = if register as u8 == crate::screen::SIXTEENS { value << 7 | if is_text { 8 } else { 1 } } else { value };
        list.extend([(INK_PORT, register as u8), (INK_PORT, value)]);
    }
    if !list.is_empty() {
        list.push((INK_PORT, SHOWN_AGAIN));
    }
    list
}

impl Desk<'_, '_> {
    fn set(&mut self, at: usize, value: u8) {
        if let Some(undo) = &mut self.undo {
            undo.push((at as u32, self.world.byte(at)));
        }
        self.world.set_byte(at, value);
    }
}

impl Host for Desk<'_, '_> {
    fn read(&mut self, segment: u16, offset: u16) -> Result<u8, String> {
        Ok(self.world.byte(ordinary(segment, offset)?))
    }

    fn write(&mut self, segment: u16, offset: u16, value: u8) -> Result<(), String> {
        self.set(ordinary(segment, offset)?, value);
        Ok(())
    }

    fn grab(&mut self, area: Area) -> Result<Vec<u8>, String> {
        let px = area.grab(self);
        if let Some(clear) = &self.show.clear {
            clear.grabbed(&area, &px);
        }
        Ok(px)
    }

    fn colours(&mut self, first: usize, count: usize) -> Result<Vec<u8>, String> {
        Ok(self.show.colours[(first * 3).min(COLOURS)..((first + count) * 3).min(COLOURS)].to_vec())
    }

    fn screen(&mut self) -> Screen {
        Ground::screen(self)
    }

    fn say(&mut self, word: Word) -> Result<(), String> {
        if let Some(clear) = self.show.clear.clone() {
            clear.said(&word, self);
        }
        if let Word::Palette { first, rgb } = &word {
            for (n, colour) in rgb.chunks_exact(3).enumerate() {
                let (which, colour) = (first.wrapping_add(n as u8), [colour[0] & 63, colour[1] & 63, colour[2] & 63]);
                self.show.colour(which, colour);
                self.world.set_colour(which, colour);
            }
        }
        word.draw(self);
        let marks = self.chips.marks(&word);
        self.marks.extend(marks);
        Ok(())
    }
}

fn harmless(need: &Need) -> bool {
    matches!(need, Need::More | Need::Key | Need::KeyCode | Need::Clicks(_) | Need::Mouse | Need::PlaceMouse(..) | Need::Pointer { .. } | Need::Wait(_) | Need::WaitFrame)
}

fn put_state(to: &mut Put, need: &Need) {
    let (kind, value) = match need {
        Need::Wait(ms) => (1, ms.to_bits()),
        Need::WaitFrame => (2, 0),
        Need::TickDone => (3, 0),
        Need::Clock(divisor) => (4, *divisor as u64),
        _ => (0, 0),
    };
    to.list([kind, value]);
    if kind == 0 {
        put_need(to, need);
    }
}

fn take_state(from: &mut Take) -> Result<Need, String> {
    let [kind, value] = from.list()?.try_into().map_err(|_| ODD)?;
    Ok(match kind {
        0 => take_need(from)?,
        1 => Need::Wait(f64::from_bits(value)),
        2 => Need::WaitFrame,
        3 => Need::TickDone,
        4 => Need::Clock(value.try_into().map_err(|_| ODD)?),
        _ => return Err(ODD.to_string()),
    })
}

impl Live {
    pub fn of(game: &Game, statements: Rc<Vec<Statement>>, speed: u64) -> Result<Live, String> {
        let mouse_max = game.data("voice/mouse.toml")?.map(|mut data| {
            let limits: [u16; 2] = data.remove("max").ok_or("missing mouse max")?
                .try_into().map_err(|e| format!("voice/mouse.toml: {e}"))?;
            if limits.contains(&0) {
                return Err("mouse limits must be positive".to_string());
            }
            Ok(limits)
        }).transpose()?;
        Ok(Live {
            mouse_max,
            times: times::of(game, &statements)?,
            sounds: None,
            show: Show::new(Clear::of(&game.path(""), Ways::of(statements.iter().map(|statement| &statement.text[..])))),
            statements,
            chips: Chips::default(),
            divisor: None,
            heard: Heard::new(speed, 0),
            pace: Rc::default(),
            running: Vec::new(),
            room: None,
            stop: None,
            passes: None,
            farewell: false,
            timeless: false,
            speed,
            offset: 0,
            old_chip: None,
            count: Count::default(),
        })
    }

    fn draws(world: &World, screen: Screen) -> bool {
        screen.is_picture(world.byte(MODE))
    }

    pub fn clear(&self) -> Option<Rc<Clear>> {
        self.show.clear.clone()
    }

    pub fn depth(&self) -> usize {
        self.running.len()
    }

    pub fn busiest(&self) -> Vec<String> {
        let mut all: Vec<(usize, &(u64, u64, u64))> = self.count.busy.iter().enumerate().filter(|one| one.1.2 > 0).collect();
        all.sort_by_key(|one| std::cmp::Reverse(one.1.1));
        all.iter().take(12).map(|(which, (sum, most, many))| format!("{} {many} times, {:.0} ms in all, {:.2} ms at most", self.told_of(*which), *sum as f64 / 1e6, *most as f64 / 1e6)).collect()
    }

    pub fn shown(&self) -> (Vec<u8>, &[u8], [u8; 16]) {
        (self.show.dots(), &self.show.colours, self.show.inks)
    }

    pub fn is_there(&self) -> bool {
        self.room.is_some()
    }

    pub fn said(&self) -> &[Write] {
        &self.heard.said
    }

    pub fn is_fresh(&self, at: usize, frames: u32) -> bool {
        self.show.is_fresh(at, frames)
    }

    fn moment(&self, world: &World) -> (u64, u64) {
        let time = world.time().unwrap_or(0);
        (((time / self.speed) as i64 + self.offset).max(0) as u64, time % self.speed)
    }

    fn told_of(&self, which: usize) -> String {
        let statement = &self.statements[which];
        format!("{} {}", statement.place, statement.name)
    }

    fn look(&mut self, world: &World) {
        self.show.screen = screen_of(world);
        self.show.turn(world.word(PAGE_START) as usize);
        self.show.dots_from(world.picture_memory());
        self.take_inks(world);
        if let Some(colours) = world.colours() {
            self.show.colours_from(&colours);
        }
    }

    fn take_inks(&mut self, world: &World) {
        let Some(inks) = world.inks() else { return };
        if self.chips.inks.table() != inks {
            self.chips.inks = Inks::of(inks);
        }
        self.show.ink(inks);
    }

    fn is_heard(&self) -> bool {
        self.sounds == Some(true)
    }

    fn learn_sound(&mut self, parts: &Parts) {
        if self.sounds.is_none() {
            let is_known = |name: &str| parts.pieces().is_some() || parts.known().iter().any(|part| part.name == name);
            self.sounds = Some(self.statements.iter().any(|statement| is_known(&statement.place.part) && SOUNDS.iter().any(|word| statement.text.contains(word))));
        }
    }

    fn listen(&mut self, world: &World) {
        let Some(now) = world.chip().filter(|_| self.is_heard()) else { return };
        let was = self.old_chip.replace(now).unwrap_or(now);
        let changed: Vec<u8> = registers().filter(|&one| was[one as usize] != now[one as usize]).collect();
        if !changed.is_empty() {
            self.count.registers += changed.len() as u64;
            changed.iter().for_each(|&one| self.chips.registers[one as usize] = now[one as usize]);
            let at = self.moment(world);
            self.heard.hear_registers(&self.chips, &changed, at, self.speed);
        }
    }

    fn enter(&mut self, which: usize, world: &mut World, regs: &Regs) -> Box<Running> {
        let statement = &self.statements[which];
        let (segment, sp) = stack_of_32(regs);
        let mut mind = Mind::new(statement.program.clone());
        into_mind(regs, &mut mind);
        mind.base = statement.segment(world.parts).unwrap_or(0);
        self.count.calls += 1;
        Box::new(Running {
            which,
            mind,
            need: Need::More,
            request: Request::default(),
            entry: *regs,
            sent: *regs,
            back: statement.way_back(regs, world.ram),
            after: (sp + statement.taken_off() as u32) & 0xFFFF,
            expect: (segment, sp),
            awaits: 0,
            phase: Phase::Toward,
            owe: 0.0,
            outs: Vec::new(),
            inks: Vec::new(),
            undo: Some(Vec::new()),
            before: (self.show.colours.clone(), self.chips.clone()),
        })
    }

    fn think(&mut self, top: &mut Running, world: &mut World) {
        let mut desk = Desk { world, show: &mut self.show, chips: &mut self.chips, undo: top.undo.as_mut(), marks: Vec::new(), dots: 0, taken: 0 };
        let clock = Instant::now();
        top.need = top.mind.run(&mut desk, STEPS);
        let took = clock.elapsed().as_nanos() as u64;
        let Desk { marks, dots, taken, .. } = desk;
        self.count.taken += taken;
        self.count.dots += dots;
        self.count.busy.resize(self.statements.len(), (0, 0, 0));
        let busy = &mut self.count.busy[top.which];
        *busy = (busy.0 + took, busy.1.max(took), busy.2 + 1);
        let Cost { once, each, idle, .. } = self.times[top.which];
        top.owe += each * dots as f64;
        let idle = idle[top.undo.as_ref().is_none_or(|undo| !undo.is_empty()) as usize];
        match &top.need {
            Need::Done => top.owe += idle,
            Need::WaitFrame => top.owe += once - idle,
            Need::Wait(ms) => top.owe += ms * self.speed as f64,
            Need::TickDone => top.outs = vec![(DONE, DONE as u8)],
            Need::Clock(divisor) => top.outs = [(CONTROL, USUAL_CLOCK)].into_iter().chain(clock_marks(*divisor)).collect(),
            _ => {}
        }
        if marks.is_empty() || matches!(top.need, Need::Unseen(_) | Need::Fault(_)) {
            return;
        }
        let halves: Vec<u8> = marks.iter().filter(|mark| mark.0 == crate::stage::SPEAKER).map(|mark| mark.1).collect();
        if let [.., low, high] = halves[..] {
            self.divisor = Some(u16::from_le_bytes([low, high]));
        }
        self.farewell |= world.leaving();
        top.inks = ink_ports(&marks, screen_of(world).is_text());
        if !top.inks.is_empty() {
            self.show.ink(self.chips.inks.table());
        }
        let at = self.moment(world);
        self.heard.hear(&marks, at, self.speed);
    }

    fn go(&mut self, mut top: Box<Running>, world: &mut World, regs: &mut Regs) {
        loop {
            if top.need == Need::More {
                self.think(&mut top, world);
            }
            if let Need::Unseen(why) | Need::Fault(why) = &top.need {
                let why = why.clone();
                return self.hand_back(top, &why, world, regs);
            }
            let owe = top.owe as u32;
            if owe > 0 {
                top.owe -= owe as f64;
                if owe > world.left().unwrap_or(0) {
                    let mut to = top.entry;
                    to[ECX] = owe;
                    return self.wait_for(top, regs, to, LOOP);
                }
                world.pass(owe);
            }
            if !top.inks.is_empty() {
                let list = std::mem::take(&mut top.inks);
                top.undo = None;
                return self.send(top, &list, if list.len() > ROOM_OF_LIST { BUFFER } else { LIST }, INKS, world, regs);
            }
            if !top.outs.is_empty() {
                let list = std::mem::take(&mut top.outs);
                return self.send(top, &list, LIST, OUTS, world, regs);
            }
            match &top.need {
                Need::Done => return self.leave(&top, world, regs),
                Need::WaitFrame => {
                    top.mind.give(Given::Nothing);
                    top.need = Need::More;
                    let mut to = top.entry;
                    to[EDX] = VIEW;
                    let stub = if self.times[top.which].next_refresh { NEXT_REFRESH } else { REFRESH };
                    return self.wait_for(top, regs, to, stub);
                }
                Need::Wait(_) | Need::TickDone | Need::Clock(_) => {
                    if !matches!(top.need, Need::Wait(_)) {
                        top.undo = None;
                    }
                    top.mind.give(Given::Nothing);
                    top.need = Need::More;
                }
                _ => return self.ask(top, world, regs),
            }
        }
    }

    fn send(&mut self, top: Box<Running>, list: &[(u16, u8)], at: usize, stub: u32, world: &mut World, regs: &mut Regs) {
        let Some(room) = self.room else { return };
        let bytes: Vec<u8> = list.iter().flat_map(|&(port, value)| [port as u8, (port >> 8) as u8, value]).collect();
        world.put(room + at, &bytes);
        let mut to = top.entry;
        (to[DS], to[ESI], to[ECX]) = ((room >> 4) as u32, at as u32, list.len() as u32);
        to[FLAGS] &= !(OPEN | BACKWARD);
        self.wait_for(top, regs, to, stub)
    }

    fn wait_for(&mut self, mut top: Box<Running>, regs: &mut Regs, mut to: Regs, stub: u32) {
        let room = self.room.unwrap_or(0) as u32;
        let moved = top.mind.registers[4];
        if (moved as u32) < to[ESP] & 0xFFFF {
            low(&mut to, ESP, moved);
        }
        to[FLAGS] &= !TRAP;
        go_to(&mut to, (room >> 4, stub));
        top.expect = stack_of_32(&to);
        top.awaits = room + STOP;
        *regs = to;
        self.running.push(top);
    }

    fn ask(&mut self, mut top: Box<Running>, world: &mut World, regs: &mut Regs) {
        let room = self.room.unwrap_or(0);
        if !harmless(&top.need) {
            top.undo = None;
        }
        let mut most = PIECE;
        if let Need::Write { bytes, .. } = &top.need {
            let done = top.request.done.min(bytes.len());
            most = most.min(bytes.len() - done);
            world.put(room + BUFFER, &bytes[done..done + most]);
        }
        if let Need::Pointer { dots, .. } = &top.need {
            world.put(room + BUFFER, &masks(dots));
        }
        if let Need::Read { count, .. } = &top.need {
            most = most.min((*count as usize).saturating_sub(top.request.file.len()));
        }
        let mut to = top.entry;
        let buffer = ((room + BUFFER) >> 4) as u16;
        let target = top.request.next(&top.need, &top.mind, &mut to, (buffer, 0), most);
        let (segment, own) = stack_of_32(&top.entry);
        let moved = top.mind.registers[4] as u32;
        let sp = if moved < own { moved } else { own };
        let ours = (room as u32 >> 4, STOP);
        let pushed = to[FLAGS] & !TRAP;
        let push = |ram: &mut [u8], to: &mut Regs, values: &[u32]| {
            let lowest = sp.wrapping_sub(2 * values.len() as u32) & 0xFFFF;
            for (n, value) in values.iter().enumerate() {
                put_word(ram, (segment * 16 + lowest) as usize + 2 * n, *value);
            }
            to[ESP] = to[ESP] & 0xFFFF_0000 | lowest;
        };
        top.awaits = room as u32 + STOP;
        let target = match target {
            Some(To::Service(number)) => Some((word(world.ram, number as u32 * 4 + 2), word(world.ram, number as u32 * 4))),
            Some(To::OldClock) => Some((0xF000, OLD_CLOCK - 0xF_0000)),
            Some(To::Near(offset)) => {
                push(world.ram, &mut to, &[top.entry[EIP] & 0xFFFF]);
                go_to(&mut to, (top.entry[CS], offset as u32));
                top.awaits = at_of(&top.entry);
                None
            }
            Some(To::Far(segment, offset)) => {
                push(world.ram, &mut to, &[ours.1, ours.0]);
                go_to(&mut to, (segment as u32, offset as u32));
                None
            }
            _ => {
                let to = top.entry;
                top.phase = Phase::Under;
                return self.wait_for(top, regs, to, KEYBOARD);
            }
        };
        if let Some(target) = target {
            push(world.ram, &mut to, &[ours.1, ours.0, pushed]);
            to[FLAGS] &= !(OPEN | TRAP);
            go_to(&mut to, target);
        }
        to[FLAGS] &= !TRAP;
        top.expect = (segment, sp);
        top.sent = to;
        top.phase = Phase::Under;
        *regs = to;
        self.running.push(top);
    }

    fn go_on(&mut self, world: &mut World, regs: &mut Regs) {
        let Some(mut top) = self.running.pop() else { return };
        if top.phase == Phase::Farewell {
            return self.restart(&top, regs);
        }
        let mut goes_back = world.leaving() && self.running.is_empty();
        if top.phase == Phase::Under {
            top.phase = Phase::Toward;
            let ram = &world.ram[..];
            let read = |at: usize, many: usize| ram[at..at + many].to_vec();
            if let Some(given) = top.request.answered(&top.need, &mut top.mind, &top.sent, regs, &read) {
                goes_back &= empty(&given);
                if matches!(top.need, Need::Page(_)) {
                    self.show.turn(world.word(PAGE_START) as usize);
                }
                if matches!(top.need, Need::Mode(_)) {
                    self.look(world);
                    self.show.on = !self.show.screen.is_text();
                }
                if harmless(&top.need) && !empty(&given) && matches!(top.need, Need::Key) {
                    top.undo = None;
                }
                top.mind.give(given);
                top.need = Need::More;
            } else {
                goes_back = false;
            }
        }
        if goes_back && top.undo.is_some() {
            return self.hand_back(top, SWITCHED_OFF, world, regs);
        }
        self.go(top, world, regs)
    }

    fn hand_back(&mut self, mut top: Box<Running>, why: &str, world: &mut World, regs: &mut Regs) {
        let who = self.told_of(top.which);
        let is_fault = matches!(top.need, Need::Fault(_));
        let Some(undo) = top.undo.take() else {
            *self.count.faults.entry(format!("{who} cannot go back: {why}")).or_default() += 1;
            return self.leave(&top, world, regs);
        };
        *if is_fault { &mut self.count.faults } else { &mut self.count.back }.entry(format!("{who}: {why}")).or_default() += 1;
        for (at, old) in undo.into_iter().rev() {
            if at & SURFACE != 0 { world.put_picture((at ^ SURFACE) as usize, &[old]) } else { world.set_byte(at as usize, old) }
        }
        self.show.dots_from(world.picture_memory());
        self.show.changed();
        if self.show.colours != top.before.0 {
            for (which, colour) in top.before.0.chunks_exact(3).enumerate() {
                world.set_colour(which as u8, [colour[0], colour[1], colour[2]]);
                self.show.colour(which as u8, [colour[0], colour[1], colour[2]]);
            }
        }
        self.chips = top.before.1.clone();
        self.restart(&top, regs);
    }

    fn restart(&mut self, top: &Running, regs: &mut Regs) {
        let entry = at_of(&top.entry);
        self.passes = (at_of(regs) != entry).then_some((entry, stack_of_32(&top.entry)));
        *regs = top.entry;
    }

    fn leave(&mut self, top: &Running, world: &mut World, regs: &mut Regs) {
        let mut to = top.entry;
        out_of_mind(&top.mind, &mut to);
        let (segment, sp) = stack_of_32(&top.entry);
        let stack = segment * 16 + sp;
        to[FLAGS] = match self.statements[top.which].back {
            Back::Interrupt => to[FLAGS] & 0xFFFF_0000 | word(world.ram, stack + 4),
            _ => top.entry[FLAGS] & !(CARRY | ZERO) | to[FLAGS] & (CARRY | ZERO),
        };
        low(&mut to, ESP, top.after as u16);
        go_to(&mut to, top.back);
        self.count.done += 1;
        *regs = to;
    }

    fn awaited(&self, here: u32, regs: &Regs) -> bool {
        let (segment, sp) = stack_of(regs);
        self.running.last().is_some_and(|top| top.awaits == here && top.expect.0 == segment as u32 && (top.expect.1..=top.expect.1 + MOST_TAKEN_OFF).contains(&(sp as u32)))
    }

    fn learn(&mut self, world: &World, ticks: u64) {
        if let Some(time) = world.time().filter(|_| ticks > USUAL_SPEED * 8) {
            self.speed = (time / ticks).max(1);
        }
    }

    fn say_farewell(&mut self, which: usize, world: &mut World, regs: &mut Regs) {
        self.farewell = false;
        let list = ports(&self.chips, self.divisor);
        let mut top = self.enter(which, world, regs);
        self.count.calls -= 1;
        top.phase = Phase::Farewell;
        self.send(top, &list, BUFFER, OUTS, world, regs);
    }

    fn drop_stale(&mut self, regs: &Regs) {
        let (segment, sp) = stack_of_32(regs);
        while self.running.last().is_some_and(|top| top.entry[SS] == segment && top.entry[ESP] & 0xFFFF <= sp) {
            self.running.pop();
            self.count.stale += 1;
        }
    }
}

impl Running {
    fn keep(&self, to: &mut Put) {
        to.number(self.which as u64);
        self.mind.keep(to);
        put_state(to, &self.need);
        to.list([self.request.half as u64, self.request.done as u64, self.owe.to_bits()]);
        to.bytes(&self.request.file);
        put_regs(to, &self.entry);
        put_regs(to, &self.sent);
        let phase = [Phase::Toward, Phase::Under, Phase::Farewell].iter().position(|&one| one == self.phase).unwrap_or(0) as u32;
        to.list([self.back.0, self.back.1, self.after, self.expect.0, self.expect.1, self.awaits, phase].map(u64::from));
        to.list(self.outs.iter().chain(&self.inks).map(|&(port, value)| (port as u64) << 8 | value as u64));
        to.number(self.undo.is_some());
        put_pairs(to, self.undo.as_deref().unwrap_or_default());
        to.bytes(&self.before.0);
        put_chips(to, &self.before.1);
    }

    fn restore(statements: &[Statement], from: &mut Take) -> Result<Running, String> {
        let which: usize = from.small()?;
        let mind = Mind::restore(statements.get(which).ok_or(ODD)?.program.clone(), from)?;
        let need = take_state(from)?;
        let [half, done, owe] = from.list()?.try_into().map_err(|_| ODD)?;
        let request = Request { half: half != 0, done: done as usize, file: from.bytes()?.to_vec() };
        let (entry, sent) = (take_regs(from)?, take_regs(from)?);
        let [back_segment, back, after, segment, sp, awaits, phase] = from.list()?.try_into().map_err(|_| ODD)?;
        let outs = from.list()?.into_iter().map(|one| ((one >> 8) as u16, one as u8)).collect();
        let revocable = from.flag()?;
        let undo = take_pairs(from)?;
        Ok(Running {
            which,
            mind,
            need,
            request,
            entry,
            sent,
            back: (back_segment as u32, back as u32),
            after: after as u32,
            expect: (segment as u32, sp as u32),
            awaits: awaits as u32,
            phase: *[Phase::Toward, Phase::Under, Phase::Farewell].get(phase as usize).ok_or(ODD)?,
            owe: f64::from_bits(owe),
            outs,
            inks: Vec::new(),
            undo: revocable.then_some(undo),
            before: (from.bytes()?.to_vec(), take_chips(from)?),
        })
    }
}

impl Change for Live {
    fn name(&self) -> &str {
        NAME
    }

    fn mouse_max(&self) -> Option<[u16; 2]> {
        self.mouse_max
    }

    fn places(&self) -> Vec<Place> {
        match &self.stop {
            Some(stop) => self.statements.iter().map(|statement| statement.place.clone()).chain([stop.clone()]).collect(),
            None => Vec::new(),
        }
    }

    fn at(&mut self, which: usize, world: &mut World, regs: &mut Regs) {
        self.count.stops += 1;
        self.learn(world, regs[TICKS] as u64);
        let here = regs[LINEAR];
        if self.awaited(here, regs) {
            self.go_on(world, regs);
        } else if self.passes.take() == Some((here, stack_of_32(regs))) || which >= self.statements.len() {
            return;
        } else {
            self.drop_stale(regs);
            if world.leaving() {
                let in_use = self.running.iter().any(|top| matches!(top.need, Need::Read { .. } | Need::Write { .. }));
                if self.farewell && !in_use {
                    self.say_farewell(which, world, regs);
                }
                return;
            }
            let top = self.enter(which, world, regs);
            self.go(top, world, regs);
        }
        while self.awaited(at_of(regs), regs) {
            self.go_on(world, regs);
        }
    }

    fn tick(&mut self, world: &mut World) {
        if self.room.is_none() {
            return;
        }
        self.show.frame += 1;
        let time = world.time().unwrap_or(0);
        self.offset = world.now as i64 - (time / self.speed) as i64;
        self.learn_sound(world.parts);
        if self.is_heard() {
            self.heard.begin(world.now);
            self.heard.pace(world.now, self.pace.rate());
        }
        let screen = screen_of(world);
        self.show.on = Live::draws(world, screen);
        let is_known = self.show.on || screen.is_text();
        let was = std::mem::replace(&mut self.show.known, is_known) && self.show.screen == screen;
        self.show.screen = screen;
        if is_known {
            self.show.turn(world.word(PAGE_START) as usize);
            self.take_inks(world);
            let dots = self.show.dots_from(world.picture_memory());
            let colours = world.colours().map_or(0, |colours| self.show.colours_from(&colours));
            if was {
                self.count.taken += dots;
                self.count.colours += colours;
            }
        }
        if self.show.clear.as_ref().is_some_and(|clear| clear.heed(world)) {
            self.show.changed();
        }
        self.listen(world);
    }

    fn picture(&self) -> Option<&Picture> {
        self.show.picture()
    }

    fn finer(&self) -> Option<&Picture> {
        self.show.finer()
    }

    fn sound(&self) -> Option<&[i16]> {
        self.room.filter(|_| self.is_heard()).map(|_| self.heard.sound())
    }

    fn switched(&mut self, world: &mut World, on: bool) {
        self.learn_sound(world.parts);
        if let Some(clear) = &self.show.clear {
            clear.turn(world, on);
            self.show.changed();
        }
        let has_sound = self.is_heard() && self.room.is_some() && (self.chips != Chips::default() || self.divisor.is_some());
        let unsaid = std::mem::replace(&mut self.farewell, !on && has_sound);
        if on {
            self.look(world);
            self.show.on = Live::draws(world, screen_of(world));
            let time = world.time().unwrap_or(0);
            self.offset = world.now as i64 - (time / self.speed) as i64;
            self.listen(world);
            self.old_chip = world.chip();
            if !unsaid {
                self.chips.registers = self.old_chip.unwrap_or(self.chips.registers);
            }
            self.heard = Heard::new(self.speed, world.now);
            if self.is_heard() {
                let at = self.moment(world);
                self.heard.take(&self.chips, self.divisor, at, self.speed);
            }
        }
    }

    fn loaded(&mut self, world: &mut World, part: &str) {
        self.timeless = world.time().is_none();
        if self.timeless {
            return;
        }
        self.running.retain(|top| {
            let place = &self.statements[top.which].place;
            place.part != part || world.parts.all(place).any(|at| at == at_of(&top.entry))
        });
        if self.room.is_none() {
            self.room = world.own_room(ROOM);
            if let Some(room) = self.room {
                if let Some(clear) = &self.show.clear {
                    clear.start();
                }
                self.heard = Heard::new(self.speed, world.now);
                world.put(room, &STUBS);
                world.put(room + NEXT_REFRESH as usize, &WAIT_FRAME);
                world.put(room + KEYBOARD as usize, &READ_KEY);
                world.put(room + OUTS as usize, &SEND);
                world.put(room + INKS as usize, &FIRST_INKS);
                self.look(world);
            }
        }
        let base = |world: &World, part: &str| world.base(part).map(|base| (part.to_string(), base as u32));
        let near = base(world, world.up).or_else(|| world.parts.loaded().first().and_then(|first| base(world, world.parts.name(first))));
        self.stop = self.room.zip(near).map(|(room, (part, base))| Place::new(&part, (room as u32 + STOP).wrapping_sub(base)));
    }

    fn inside(&self) -> bool {
        !self.running.is_empty() || self.farewell
    }

    fn left(&mut self) {
        (self.room, self.stop, self.passes) = (None, None, None);
        self.show.on = false;
    }

    fn told(&self) -> String {
        if self.timeless {
            return "this core tells no time: start the game afresh with the recording core".to_string();
        }
        let list = |all: &BTreeMap<String, u64>| all.iter().map(|(what, many)| format!("{what} x{many}")).collect::<Vec<_>>().join(", ");
        let Count { calls, done, back, faults, dots, taken, colours, registers, stale, .. } = &self.count;
        let handed: u64 = back.values().sum();
        let mut text = format!("{} statements, {calls} calls, {done} carried out, {handed} handed back, {dots} dots said, {taken} dots and {colours} colours taken over from the old screen, {registers} values from the old sound chip", self.statements.len());
        for (what, many) in [("handed back", list(back)), ("faults", list(faults))] {
            if !many.is_empty() {
                text += &format!("; {what}: {many}");
            }
        }
        if *stale > 0 {
            text += &format!("; {stale} calls never came to their end");
        }
        text
    }

    fn keep(&self, to: &mut Put) {
        to.option(self.room.map(|room| room as u64));
        to.text(&self.stop.as_ref().map(Place::to_string).unwrap_or_default());
        to.bytes(&self.show.surface);
        to.bytes(&self.show.colours);
        put_chips(to, &self.chips);
        to.option(self.divisor.map(u64::from));
        to.list([self.show.on as u64, self.farewell as u64, self.timeless as u64, self.speed, self.offset as u64]);
        to.list(self.passes.iter().flat_map(|&(at, (segment, sp))| [at, segment, sp]).map(u64::from));
        to.number(self.show.clear.is_some());
        if let Some(clear) = &self.show.clear {
            clear.keep(to);
        }
        self.heard.keep(to);
        to.bytes(self.old_chip.as_ref().map_or(&[], |chip| &chip[..]));
        to.number(self.running.len() as u64);
        self.running.iter().for_each(|top| top.keep(to));
    }

    fn restore(&mut self, from: &mut Take) -> Result<(), String> {
        self.room = from.option()?.map(|room| room as usize);
        let stop = from.text()?;
        self.stop = if stop.is_empty() { None } else { Some(stop.parse()?) };
        self.show.anew();
        self.show.surface = from.bytes()?.to_vec();
        self.show.colours = from.bytes()?.to_vec();
        if (self.show.surface.len(), self.show.colours.len()) != (DOTS, COLOURS) {
            return Err(ODD.to_string());
        }
        self.chips = take_chips(from)?;
        self.divisor = from.option()?.map(|divisor| divisor as u16);
        let [on, farewell, timeless, speed, offset] = from.list()?.try_into().map_err(|_| ODD)?;
        (self.show.on, self.farewell, self.timeless, self.speed, self.offset) = (on != 0, farewell != 0, timeless != 0, speed, offset as i64);
        self.passes = from.list()?.chunks_exact(3).next().map(|one| (one[0] as u32, (one[1] as u32, one[2] as u32)));
        match (&self.show.clear, from.flag()?) {
            (Some(clear), true) => {
                clear.restore(from)?;
                if self.room.is_some() {
                    clear.start();
                }
            }
            (None, true) => return Err(ODD.to_string()),
            _ => {}
        }
        self.heard = Heard::restore(from)?;
        self.old_chip = from.bytes()?.try_into().ok();
        self.running = (0..from.number()?).map(|_| Ok(Box::new(Running::restore(&self.statements, from)?))).collect::<Result<_, String>>()?;
        Ok(())
    }
}

pub fn changes(game: &Game) -> Result<Offered, String> {
    Ok(with_masks(game)?.0)
}

pub fn with_masks(game: &Game) -> Result<(Offered, masks::Observers), String> {
    let all = statements(game)?;
    if all.is_empty() {
        return Ok((Vec::new(), BTreeMap::new()));
    }
    let speed = game.starts.get("").and_then(|how| how.cycles).map_or(USUAL_SPEED, u64::from);
    let live = Live::of(game, Rc::new(all), speed)?;
    let masks = masks::observers(&live);
    let clear = live.clear().map(|clear| Box::new(Switch(clear)) as Box<dyn Change>);
    let paces = live.pace.switches().into_iter().map(|one| Box::new(one) as Box<dyn Change>);
    let changes = [Box::new(live) as Box<dyn Change>].into_iter().chain(clear).chain(paces).map(|change| (change, false)).collect();
    Ok((changes, masks))
}
