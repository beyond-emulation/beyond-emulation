use crate::mind::Host;
use crate::screen::{Inks, Screen, INK_PAGE, LAST_ROW, MODE, SIXTEENS};
use crate::sound::{length, DIRECT, RESET, SAMPLE, TO_CARD};
use crate::words::{Area, Ground, Word, DOTS, SCREEN};
use session::Session;
use std::collections::HashMap;

pub const WORLD: usize = 0xA_0000;
pub const ALL: usize = 0x11_0000;
pub const PLANES: usize = DOTS * 4;
pub const VISIBLE: usize = 0x4_0000;
pub const CHIP: u16 = 0x1000;
pub const COLOUR: u16 = 0x2000;
const TUBE: u16 = 0x3000;
pub const INK: u16 = 0x5000;
pub const COLOURS: usize = 768;
pub const SPEAKER: u16 = 0x42;
pub const CLOCK: u16 = 0x40;
pub const CONTROL: u16 = 0x43;
pub const GATE: u16 = 0x61;
pub const DONE: u16 = 0x20;
pub const BOTH_GATES: u8 = 3;
const USUAL: u8 = 0x36;
const CONVERTERS: [u16; 3] = [SAMPLE, 0x3BC, 0x278];
const READY: u16 = 6;
const ORDERS: u16 = 12;
const HEARD: [u8; 2] = [0xD3, 0xD1];
const INK_PORT: u16 = 0x3C0;
const INK_LOOKS: [u32; 2] = [0x3BA, 0x3DA];
const PLANE_PORTS: [u16; 4] = [0x3C4, 0x3C5, 0x3CE, 0x3CF];
const NOT_ON_THE_CARD: [u16; 18] = [0x3B8, 0x3B9, 0x3BA, 0x3BF, 0x3CA, 0x3CB, 0x3CC, 0x3CD, 0x3D0, 0x3D1, 0x3D2, 0x3D3, 0x3D6, 0x3D7, 0x3D8, 0x3D9, 0x3DA, 0x3DF];
const TIMING: std::ops::RangeInclusive<u8> = 0..=9;
const CHIP_TIMERS: std::ops::RangeInclusive<u8> = 2..=4;

pub type Mark = (u16, u8);

pub fn in_planes(at: usize) -> usize {
    (at & !3) << 2 | at & 3
}

pub fn dot_at(at: usize) -> usize {
    (at >> 2 & !3) + (at & 3)
}

pub fn colours(session: &Session) -> Vec<u8> {
    session.machine.colours().unwrap_or_default().into_iter().flatten().collect()
}

#[derive(Clone, PartialEq, Debug)]
pub struct Latches {
    chip: u8,
    colour: u16,
    part: [u8; 3],
    tube: u8,
    tubes: [Option<u8>; 256],
    order: (u8, usize),
    converter: Option<(u16, u8)>,
    ink: Option<u8>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Chips {
    pub registers: [u8; 256],
    pub gates: u8,
    pub inks: Inks,
}

pub struct Cells {
    stamp: Vec<u32>,
    value: Vec<u8>,
    now: u32,
    pub touched: Vec<u32>,
}

pub struct Stage {
    pub hidden: HashMap<u32, u8>,
    pub memory: Cells,
    pub picture: Cells,
    pub colours: Vec<u8>,
    pub chips: Chips,
    pub words: Vec<Word>,
    pub marks: Vec<Mark>,
    pub dots: u64,
}

pub struct View<'a> {
    pub stage: &'a mut Stage,
    pub memory: &'a [u8],
    pub picture: &'a [u8],
}

impl Default for Latches {
    fn default() -> Latches {
        Latches { chip: 0, colour: 0, part: [0; 3], tube: 0, tubes: [None; 256], order: (0, 0), converter: None, ink: None }
    }
}

impl Latches {
    pub fn colour(&mut self, (port, value): Mark) -> Option<(usize, [u8; 3])> {
        let part = (port as usize).checked_sub(COLOUR as usize).filter(|&part| part < COLOURS)?;
        self.part[part % 3] = value;
        (part % 3 == 2).then_some((part - 2, self.part))
    }

    pub fn looked(&mut self, port: u32) {
        if INK_LOOKS.contains(&port) {
            self.ink = None;
        }
    }

    pub fn decode(&mut self, port: u16, value: u8) -> Option<Mark> {
        match port {
            INK_PORT => match self.ink.take() {
                Some(register) => Inks::mark(register, value).map(|value| (INK | register as u16, value)),
                None => {
                    self.ink = Some(value & 31);
                    None
                }
            },
            _ if PLANE_PORTS.contains(&port) || NOT_ON_THE_CARD.contains(&port) => None,
            0x388 | 0x38A | 0x220 | 0x222 | 0x228 => {
                self.chip = value;
                None
            }
            0x389 | 0x38B | 0x221 | 0x223 | 0x229 => (!CHIP_TIMERS.contains(&self.chip)).then_some((CHIP | self.chip as u16, value)),
            0x3C7 => None,
            0x3C8 => {
                self.colour = value as u16 * 3;
                None
            }
            0x3C9 => {
                let mark = (COLOUR + self.colour, value & 63);
                self.colour = (self.colour + 1) % COLOURS as u16;
                Some(mark)
            }
            0x3D4 => {
                self.tube = value;
                None
            }
            0x3D5 => (self.tubes[self.tube as usize].replace(value) != Some(value) && !TIMING.contains(&self.tube)).then_some((TUBE | self.tube as u16, value)),
            CONTROL => (value & 0x3F != USUAL).then_some((port, value)),
            GATE => Some((port, value & BOTH_GATES)),
            RESET => {
                self.order = (0, 0);
                Some((port, value))
            }
            TO_CARD if self.order.1 == 0 => {
                self.order = (value, length(value));
                (value != DIRECT).then_some((port, value))
            }
            TO_CARD => {
                self.order.1 -= 1;
                Some((if self.order.0 == DIRECT { SAMPLE } else { port }, value))
            }
            _ if CONVERTERS.contains(&port) => {
                if self.converter.is_some_and(|(first, last)| first != port && last == value) {
                    return None;
                }
                self.converter = Some((port, value));
                Some((SAMPLE, value))
            }
            other => Some((other, value)),
        }
    }
}

impl Default for Chips {
    fn default() -> Chips {
        Chips { registers: [0; 256], gates: 0, inks: Inks::default() }
    }
}

impl Chips {
    pub fn hear(&mut self, (port, value): Mark) {
        match port {
            GATE => self.gates = value & BOTH_GATES,
            _ if port & 0xFF00 == CHIP => self.registers[port as usize & 0xFF] = value,
            _ if port & 0xFF00 == INK => self.inks.hear(port as u8, value),
            _ => {}
        }
    }

    pub fn marks(&mut self, word: &Word) -> Vec<Mark> {
        let mut marks: Vec<Mark> = word.chip(&self.registers).into_iter().map(|(register, value)| (CHIP | register as u16, value)).collect();
        match word {
            Word::Palette { first, rgb } => marks.extend(rgb.iter().enumerate().map(|(n, value)| (COLOUR + ((*first as usize * 3 + n) % COLOURS) as u16, *value & 63))),
            Word::Inks { first, to } => marks.extend(to.iter().zip(*first..16).map(|(value, register)| (INK | register as u16, *value & 63))),
            Word::InkPage { sixteens, page } => {
                marks.extend(sixteens.map(|on| (INK | SIXTEENS as u16, on as u8)));
                marks.extend(page.map(|page| (INK | INK_PAGE as u16, page & 15)));
            }
            Word::Tone { divisor, on } => {
                marks.extend(divisor.iter().flat_map(|divisor| divisor.to_le_bytes()).map(|half| (SPEAKER, half)));
                marks.extend(on.map(|on| (GATE, if on { BOTH_GATES } else { 0 })));
            }
            Word::Sample(value) => marks.push((SAMPLE, *value)),
            Word::Card(port) => marks.extend([(port + READY, 1), (port + READY, 0)]),
            Word::CardHeard { port, on } => marks.push((port + ORDERS, HEARD[*on as usize])),
            _ => {}
        }
        marks.iter().for_each(|&mark| self.hear(mark));
        marks
    }
}

pub fn clock_marks(divisor: u16) -> Vec<Mark> {
    divisor.to_le_bytes().map(|half| (CLOCK, half)).to_vec()
}

impl Cells {
    pub fn new(size: usize) -> Cells {
        Cells { stamp: vec![0; size], value: vec![0; size], now: 2, touched: Vec::new() }
    }

    pub fn clear(&mut self) {
        self.now += 2;
        self.touched.clear();
    }

    fn like(&mut self, other: &Cells) {
        self.clear();
        self.touched.extend(&other.touched);
        for &at in &other.touched {
            let at = at as usize;
            self.stamp[at] = self.now | other.stamp[at] & 1;
            self.value[at] = other.value[at];
        }
    }

    pub fn has(&self, at: usize) -> bool {
        self.stamp[at] & !1 == self.now
    }

    pub fn get(&self, at: usize) -> Option<u8> {
        self.has(at).then(|| self.value[at])
    }

    pub fn claimed(&self, at: usize) -> bool {
        self.stamp[at] == self.now | 1
    }

    pub fn claim(&mut self, at: usize, value: u8) {
        if !self.has(at) {
            self.touched.push(at as u32);
        }
        self.stamp[at] = self.now | 1;
        self.value[at] = value;
    }

    pub fn hide(&mut self, at: usize, old: u8) {
        if !self.has(at) {
            self.touched.push(at as u32);
            self.stamp[at] = self.now;
            self.value[at] = old;
        }
    }

    pub fn adopt(&mut self, at: usize, new: u8) -> Option<u8> {
        let old = self.has(at).then(|| std::mem::replace(&mut self.value[at], new))?;
        (!self.claimed(at)).then_some(old)
    }
}

impl Stage {
    pub fn new() -> Stage {
        Stage { hidden: HashMap::new(), memory: Cells::new(WORLD), picture: Cells::new(VISIBLE), colours: vec![0; COLOURS], chips: Chips::default(), words: Vec::new(), marks: Vec::new(), dots: 0 }
    }

    pub fn is_hidden(&self, at: u32, value: u8) -> bool {
        !self.memory.claimed(at as usize) && self.hidden.get(&at) == Some(&value)
    }

    pub fn like(&mut self, other: &Stage) {
        self.hidden.clone_from(&other.hidden);
        self.memory.like(&other.memory);
        self.picture.like(&other.picture);
        self.colours.copy_from_slice(&other.colours);
        self.chips.clone_from(&other.chips);
        self.words.clone_from(&other.words);
        self.marks.clone_from(&other.marks);
        self.dots = other.dots;
    }

    pub fn take(&mut self, colours: &[u8], chips: &Chips) {
        self.hidden.clear();
        self.memory.clear();
        self.picture.clear();
        self.colours.copy_from_slice(colours);
        self.chips = chips.clone();
        self.words.clear();
        self.marks.clear();
        self.dots = 0;
    }
}

pub fn ordinary(segment: u16, offset: u16) -> Result<usize, String> {
    let at = segment as usize * 16 + offset as usize;
    if (WORLD..WORLD + 0x2_0000).contains(&at) { Err(format!("picture memory {segment:04X}:{offset:04X}")) } else { Ok(at) }
}

impl View<'_> {
    fn byte(&self, at: usize) -> u8 {
        if at < WORLD { self.stage.memory.get(at).unwrap_or(self.memory[at]) } else { self.memory[at] }
    }
}

impl Ground for View<'_> {
    fn get(&mut self, on: u16, at: usize) -> u8 {
        if on == SCREEN {
            let at = in_planes(at);
            self.stage.picture.get(at).unwrap_or(self.picture[at])
        } else {
            self.byte(on as usize * 16 + at)
        }
    }

    fn put(&mut self, on: u16, at: usize, color: u8) {
        self.stage.dots += 1;
        if on == SCREEN {
            self.stage.picture.claim(in_planes(at), color);
        } else if (on as usize * 16 + at) < WORLD {
            self.stage.memory.claim(on as usize * 16 + at, color);
        }
    }

    fn screen(&mut self) -> Screen {
        Screen::of(self.byte(MODE), self.byte(LAST_ROW))
    }

    fn peek(&mut self, at: usize) -> u8 {
        self.stage.picture.get(at).unwrap_or(self.picture[at])
    }

    fn poke(&mut self, at: usize, value: u8) {
        self.stage.picture.claim(at, value);
    }

    fn drew(&mut self, dots: u64) {
        self.stage.dots += dots;
    }
}

impl Host for View<'_> {
    fn read(&mut self, segment: u16, offset: u16) -> Result<u8, String> {
        Ok(self.byte(ordinary(segment, offset)?))
    }

    fn write(&mut self, segment: u16, offset: u16, value: u8) -> Result<(), String> {
        let at = ordinary(segment, offset)?;
        if at < WORLD {
            self.stage.memory.claim(at, value);
        }
        Ok(())
    }

    fn grab(&mut self, area: Area) -> Result<Vec<u8>, String> {
        Ok(area.grab(self))
    }

    fn colours(&mut self, first: usize, count: usize) -> Result<Vec<u8>, String> {
        Ok(self.stage.colours[(first * 3).min(COLOURS)..((first + count) * 3).min(COLOURS)].to_vec())
    }

    fn screen(&mut self) -> Screen {
        Ground::screen(self)
    }

    fn say(&mut self, word: Word) -> Result<(), String> {
        if let Word::Palette { first, rgb } = &word {
            for (n, value) in rgb.iter().enumerate() {
                self.stage.colours[(*first as usize * 3 + n) % COLOURS] = *value & 63;
            }
        }
        word.draw(self);
        let marks = self.stage.chips.marks(&word);
        self.stage.marks.extend(marks);
        self.stage.words.push(word);
        Ok(())
    }
}
