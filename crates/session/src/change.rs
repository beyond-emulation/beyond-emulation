use crate::heard::Noted;
use crate::kept::{Put, Take};
use crate::parts::Parts;
use crate::place::Place;
use crate::record::Area;
use machine::{key_number, typed_key, Palette, Reach, Regs};
use std::any::Any;
use std::sync::Arc;

const BIOS_DATA: usize = 0x400;
const HEAD: usize = 0x41A;
const TAIL: usize = 0x41C;
const BUFFER: [(usize, usize); 2] = [(0x480, 0x1E), (0x482, 0x3E)];
const UPPER_CHAIN: usize = 0x9FFF;
const UPPER_END: usize = 0x10000;
const MORE_FOLLOW: u8 = b'M';
const THE_LAST: u8 = b'Z';
const FREE: u16 = 0;
const OF_DOS: u16 = 8;
pub const NOTHING: u32 = 0x0100_0000;

pub trait Change: Any {
    fn name(&self) -> &str;
    fn keep(&self, to: &mut Put);
    fn restore(&mut self, from: &mut Take) -> Result<(), String>;

    fn places(&self) -> Vec<Place> {
        Vec::new()
    }

    fn at(&mut self, _which: usize, _world: &mut World, _regs: &mut Regs) {}

    fn numbers(&self) -> Vec<Number> {
        Vec::new()
    }

    fn tick(&mut self, _world: &mut World) {}

    fn key(&mut self, _world: &mut World, _name: &str, _down: bool, _repeat: bool) -> bool {
        false
    }

    fn blur(&mut self) {}

    fn click(&mut self, _world: &mut World, _x: i32, _y: i32, _button: usize, _down: bool) -> bool {
        false
    }

    fn pointer(&mut self, _world: &mut World, _x: i32, _y: i32) {}

    fn stick(&mut self, _world: &mut World, _name: &str, _value: i32) {}

    fn mouse(&mut self, _world: &mut World, _x: i32, _y: i32) -> bool {
        false
    }

    fn mouse_max(&self) -> Option<[u16; 2]> {
        None
    }

    fn wants_mouse(&self, _world: &World) -> bool {
        false
    }

    fn choices(&self) -> (Vec<String>, usize) {
        (Vec::new(), 0)
    }

    fn choose(&mut self, _world: &mut World, _which: usize) {}

    fn stands(&self) -> bool {
        false
    }

    fn room(&self) -> Room {
        Room::default()
    }

    fn paint(&self, _world: &World, _canvas: &mut Canvas) {}

    fn picture(&self) -> Option<&Picture> {
        None
    }

    fn finer(&self) -> Option<&Picture> {
        None
    }

    fn live(&self) -> Option<Arc<dyn Live>> {
        None
    }

    fn sound(&self) -> Option<&[i16]> {
        None
    }

    fn switched(&mut self, _world: &mut World, _on: bool) {}

    fn loaded(&mut self, _world: &mut World, _part: &str) {}

    fn inside(&self) -> bool {
        false
    }

    fn left(&mut self) {}

    fn told(&self) -> String {
        String::new()
    }

    fn is_onlooker(&self) -> bool {
        false
    }

    fn reads(&self) -> Option<&str> {
        None
    }
}

pub trait Live: Send + Sync {
    fn ready(&self) -> bool;
    fn show(&self, window: isize, place: [i32; 4], over: Option<&Arc<Picture>>) -> bool;
    fn hide(&self);
    fn seen(&self) -> Option<Picture>;
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Number {
    pub place: Place,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Ask {
    Save(String),
    Load(String),
    Speed(f32),
    Cycles(u32),
    Quit,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Press {
    pub key: usize,
    pub until: u64,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Room {
    pub left: usize,
    pub right: usize,
    pub top: usize,
    pub bottom: usize,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Layout {
    pub scale: (usize, usize),
    pub game: (usize, usize),
    pub left: usize,
    pub right: usize,
    pub top: usize,
    pub bottom: usize,
    pub taken: Room,
}

#[derive(Clone, Default, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

pub struct Canvas<'a> {
    pub pixels: &'a mut [u32],
    pub width: usize,
    pub height: usize,
    pub layout: Layout,
    pub dots: &'a [u32],
}

pub(crate) struct Taken {
    pub whose: Option<usize>,
    pub at: usize,
    pub was: Vec<u8>,
}

pub(crate) struct Laid {
    pub place: Place,
    pub at: usize,
    pub was: Vec<u8>,
}

pub(crate) struct Own<'a> {
    pub whose: usize,
    pub on: bool,
    pub taken: &'a mut Vec<Taken>,
    pub laid: &'a mut Vec<Laid>,
}

pub struct World<'a> {
    pub ram: &'a mut [u8],
    pub parts: &'a Parts,
    pub up: &'a str,
    pub disk: &'a str,
    pub file: &'a [u8],
    pub now: u64,
    pub clock: u64,
    pub cycles: Option<u32>,
    pub pulse: (u32, u32),
    pub asks: &'a mut Vec<Ask>,
    pub presses: &'a mut Vec<Press>,
    pub(crate) own: Option<Own<'a>>,
    pub(crate) dots: &'a mut [u8],
    pub(crate) reach: Option<Reach>,
    pub(crate) palette: Option<Palette>,
    pub(crate) looks: &'a mut u64,
    pub(crate) log: Option<&'a mut Vec<Noted>>,
}

pub(crate) struct Pen<'a> {
    pub ram: &'a mut [u8],
    pub whose: Option<usize>,
    pub log: Option<&'a mut Vec<Noted>>,
}

fn word(ram: &[u8], at: usize) -> usize {
    ram.get(at..at + 2).map_or(0, |two| u16::from_le_bytes([two[0], two[1]]) as usize)
}

impl Pen<'_> {
    pub fn put(&mut self, at: usize, bytes: &[u8]) {
        let Some(there) = self.ram.get_mut(at..at + bytes.len()) else { return };
        there.copy_from_slice(bytes);
        if let Some(log) = &mut self.log {
            log.push(Noted::Wrote { whose: self.whose, area: Area::Memory, at: at as u32, bytes: bytes.to_vec() });
        }
    }
}

impl Taken {
    fn wanted(&self) -> usize {
        self.was.len() / 16 - 1
    }

    fn is_there(&self, ram: &[u8]) -> bool {
        let kind = ram.get(self.at).copied().unwrap_or_default();
        (kind == MORE_FOLLOW || kind == THE_LAST) && word(ram, self.at + 1) == OF_DOS as usize && word(ram, self.at + 3) == self.wanted()
    }

    pub fn before(&self, ram: &[u8]) -> Option<usize> {
        let (mut block, ours) = (UPPER_CHAIN, self.at / 16);
        while block < ours && ram.get(block * 16) == Some(&MORE_FOLLOW) {
            let next = block + word(ram, block * 16 + 3) + 1;
            if next == ours {
                return Some(block * 16);
            }
            block = next;
        }
        None
    }

    pub fn clear(&self, pen: &mut Pen) {
        if self.is_there(pen.ram) {
            pen.put(self.at + 16, &self.was[16..]);
        }
    }

    pub fn give_back(&self, pen: &mut Pen) {
        if !self.is_there(pen.ram) {
            return;
        }
        match self.before(pen.ram).filter(|before| word(pen.ram, before + 1) == FREE as usize) {
            Some(before) => {
                let size = word(pen.ram, before + 3) + self.wanted() + 1;
                let kind = pen.ram[self.at];
                pen.put(before, &[kind]);
                pen.put(before + 3, &(size as u16).to_le_bytes());
                pen.put(self.at, &self.was[..16]);
            }
            None => {
                pen.put(self.at + 1, &FREE.to_le_bytes());
                pen.put(self.at + 5, &self.was[5..16]);
            }
        }
    }
}

impl Laid {
    pub fn is_there(&self, parts: &Parts) -> bool {
        parts.all(&self.place).any(|at| at as usize == self.at)
    }

    pub fn take_back(&self, parts: &Parts, pen: &mut Pen) {
        if self.is_there(parts) && parts.is_intact(pen.ram, self.at as u32, self.was.len()) {
            pen.put(self.at, &self.was);
        }
    }
}

pub fn linear(segment: u16, offset: u16) -> usize {
    ((segment as usize) << 4) + offset as usize
}

impl World<'_> {
    pub fn find(&self, place: &Place) -> Option<usize> {
        self.parts.linear(place).map(|at| at as usize)
    }

    pub fn base(&self, part: &str) -> Option<usize> {
        self.parts.base(part).map(|at| at as usize)
    }

    pub fn segment(&self, part: &str) -> Option<u16> {
        self.base(part).map(|at| (at / 16) as u16)
    }

    pub fn is_up(&self) -> bool {
        self.base(self.up).is_some()
    }

    pub fn leaving(&self) -> bool {
        self.own.as_ref().is_some_and(|own| !own.on)
    }

    pub fn lay(&mut self, place: &Place, bytes: &[u8]) -> Option<usize> {
        let at = self.find(place)?;
        let was = self.ram.get(at..at + bytes.len())?.to_vec();
        let own = self.own.as_mut().filter(|own| own.on)?;
        if !own.laid.iter().any(|laid| (laid.at, laid.was.len()) == (at, was.len())) {
            own.laid.push(Laid { place: place.clone(), at, was });
        }
        self.put(at, bytes);
        Some(at)
    }

    pub fn own_room(&mut self, bytes: usize) -> Option<usize> {
        let wanted = bytes.div_ceil(16);
        let own = self.own.as_mut().filter(|own| own.on)?;
        let whose = Some(own.whose);
        if let Some(again) = own.taken.iter_mut().find(|taken| taken.whose.is_none() && taken.wanted() == wanted && taken.is_there(self.ram)) {
            again.whose = whose;
            return Some(again.at + 16);
        }
        let mut block = UPPER_CHAIN;
        while block < UPPER_END {
            let at = block * 16;
            let (kind, owner, size) = (self.byte(at), self.word(at + 1), self.word(at + 3) as usize);
            if kind != MORE_FOLLOW && kind != THE_LAST {
                return None;
            }
            if owner == FREE && size > wanted {
                let ours = block + size - wanted;
                let was = self.ram.get(ours * 16..(ours + wanted + 1) * 16)?.to_vec();
                self.own.as_mut()?.taken.push(Taken { whose, at: ours * 16, was });
                self.set_byte(at, MORE_FOLLOW);
                self.set_word(at + 3, (size - wanted - 1) as u16);
                self.put(ours * 16, &[0; 16]);
                self.set_byte(ours * 16, kind);
                self.set_word(ours * 16 + 1, OF_DOS);
                self.set_word(ours * 16 + 3, wanted as u16);
                return Some((ours + 1) * 16);
            }
            if kind == THE_LAST {
                return None;
            }
            block += size + 1;
        }
        None
    }

    fn read<const N: usize>(&self, at: usize) -> [u8; N] {
        self.ram.get(at..at + N).map_or([0; N], |bytes| bytes.try_into().unwrap())
    }

    pub fn put(&mut self, at: usize, bytes: &[u8]) {
        let whose = self.own.as_ref().map(|own| own.whose);
        Pen { ram: self.ram, whose, log: self.log.as_deref_mut() }.put(at, bytes);
    }

    pub fn wrote(&mut self, at: usize, bytes: usize) {
        let whose = self.own.as_ref().map(|own| own.whose);
        if let (Some(log), Some(there)) = (&mut self.log, self.ram.get(at..at + bytes)) {
            log.push(Noted::Wrote { whose, area: Area::Memory, at: at as u32, bytes: there.to_vec() });
        }
    }

    pub fn looked(&mut self) {
        *self.looks += 1;
        if let Some(log) = &mut self.log {
            log.push(Noted::Looked(*self.looks));
        }
    }

    pub fn time(&self) -> Option<u64> {
        self.reach.map(Reach::time)
    }

    pub fn pass(&mut self, cycles: u32) -> bool {
        self.reach.map(|reach| reach.pass(cycles)).is_some()
    }

    pub fn left(&self) -> Option<u32> {
        self.reach.and_then(Reach::left)
    }

    pub fn chip(&self) -> Option<[u8; 256]> {
        self.reach.and_then(Reach::chip)
    }

    pub fn inks(&self) -> Option<[u8; 16]> {
        self.reach.and_then(Reach::inks)
    }

    pub fn colours(&self) -> Option<Vec<[u8; 3]>> {
        self.reach.map(Reach::colours).or_else(|| self.palette.map(Palette::colours))
    }

    pub fn set_colour(&mut self, which: u8, colour: [u8; 3]) -> bool {
        self.reach.map(|reach| reach.set_colour(which, colour)).is_some()
    }

    pub fn picture_memory(&self) -> &[u8] {
        self.dots
    }

    pub fn put_picture(&mut self, at: usize, bytes: &[u8]) {
        let whose = self.own.as_ref().map(|own| own.whose);
        let Some(there) = self.dots.get_mut(at..at + bytes.len()) else { return };
        there.copy_from_slice(bytes);
        if let Some(log) = &mut self.log {
            log.push(Noted::Wrote { whose, area: Area::Picture, at: at as u32, bytes: bytes.to_vec() });
        }
    }

    pub fn byte(&self, at: usize) -> u8 {
        u8::from_le_bytes(self.read(at))
    }

    pub fn word(&self, at: usize) -> u16 {
        u16::from_le_bytes(self.read(at))
    }

    pub fn long(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.read(at))
    }

    pub fn set_byte(&mut self, at: usize, value: u8) {
        self.put(at, &[value]);
    }

    pub fn set_word(&mut self, at: usize, value: u16) {
        self.put(at, &value.to_le_bytes());
    }

    pub fn set_long(&mut self, at: usize, value: u32) {
        self.put(at, &value.to_le_bytes());
    }

    fn buffer(&self) -> (usize, usize) {
        let [from, to] = BUFFER.map(|(at, usual)| match self.word(at) as usize {
            0 => usual,
            told => told,
        });
        if from < to { (from, to) } else { (BUFFER[0].1, BUFFER[1].1) }
    }

    pub fn keys_waiting(&self) -> usize {
        let (from, to) = self.buffer();
        let (head, tail) = (self.word(HEAD) as usize, self.word(TAIL) as usize);
        (tail + (to - from)).saturating_sub(head) % (to - from) / 2
    }

    pub fn first_key(&self) -> u16 {
        self.word(BIOS_DATA + self.word(HEAD) as usize)
    }

    pub fn type_key(&mut self, key: u16) -> bool {
        let (from, to) = self.buffer();
        let tail = self.word(TAIL);
        let next = if tail as usize + 2 >= to { from as u16 } else { tail + 2 };
        let room = next != self.word(HEAD);
        if room {
            self.set_word(BIOS_DATA + tail as usize, key);
            self.set_word(TAIL, next);
        }
        room
    }

    pub fn type_name(&mut self, name: &str) -> bool {
        typed_key(name).is_some_and(|key| self.type_key(key))
    }

    pub fn press(&mut self, name: &str, ms: u64) -> bool {
        let key = key_number(name);
        self.presses.extend(key.map(|key| Press { key, until: self.now + ms }));
        key.is_some()
    }
}

impl Room {
    pub fn plus(self, other: Room) -> Room {
        Room { left: self.left + other.left, right: self.right + other.right, top: self.top + other.top, bottom: self.bottom + other.bottom }
    }
}

impl Layout {
    pub fn dots(&self) -> (usize, usize) {
        (self.left + self.game.0 + self.right, self.top + self.game.1 + self.bottom)
    }
}
