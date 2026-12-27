use crate::mind::Host;
use crate::screen::Screen;
use crate::words::{Area, Word};
use std::collections::{BTreeMap, HashSet};

const ENOUGH: usize = 4;
const TRIES: u32 = 60;
const LOOKS: u32 = 600;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Fault {
    Dot,
    Colour,
    Place,
    Palette,
    Byte,
    Sound,
    Missing,
    Register,
}

pub const FAULTS: [Fault; 8] = [Fault::Dot, Fault::Colour, Fault::Place, Fault::Palette, Fault::Byte, Fault::Sound, Fault::Missing, Fault::Register];

#[derive(Clone, Debug)]
pub struct Plant {
    pub fault: Fault,
    pub skip: u32,
    pub events: u32,
    pub done: bool,
}

pub struct Planter<'a> {
    pub host: &'a mut dyn Host,
    pub plant: &'a mut Plant,
}

#[derive(Default, Debug)]
pub struct Tried {
    pub planted: u32,
    pub looked: u32,
    pub no_trace: u32,
    pub events: u32,
    pub caught: Vec<(usize, usize, Plant, String)>,
}

#[derive(Default)]
pub struct Planner {
    pub play: usize,
    pub passed: HashSet<(usize, Fault)>,
    pub tried: BTreeMap<(usize, Fault), Tried>,
    turns: BTreeMap<usize, usize>,
}

impl Fault {
    pub fn told(self) -> &'static str {
        match self {
            Fault::Dot => "one dot of another colour",
            Fault::Colour => "another colour",
            Fault::Place => "one dot beside its place",
            Fault::Palette => "a part of a palette colour",
            Fault::Byte => "one byte of memory",
            Fault::Sound => "a value for the sound chip",
            Fault::Missing => "a sound or colour that comes a call late",
            Fault::Register => "a register handed back wrong",
        }
    }
}

impl Plant {
    pub fn new(fault: Fault, skip: u32) -> Plant {
        Plant { fault, skip, events: 0, done: false }
    }

    fn now(&mut self) -> bool {
        self.events += 1;
        let hit = !self.done && self.events == self.skip + 1;
        self.done |= hit;
        hit
    }
}

fn seen_area(to: &Area, screen: Screen) -> Option<Area> {
    let (wide, high) = screen.size(to.on);
    let (x, y) = (to.x.max(0), to.y.max(0));
    let (right, bottom) = ((to.x + to.w).min(wide), (to.y + to.h).min(high));
    (x < right && y < bottom).then_some(Area { on: to.on, x, y, w: right - x, h: bottom - y })
}

fn area_of(word: &Word, screen: Screen) -> Option<Area> {
    match word {
        Word::Fill { to, .. } | Word::Image { to, .. } | Word::Mask { to, .. } | Word::Copy { to, .. } | Word::Recolour { to, .. } => seen_area(to, screen),
        Word::Line { on, dots, .. } => dots.get(dots.len() / 2).and_then(|&(x, y)| seen_area(&Area { on: *on, x, y, w: 1, h: 1 }, screen)),
        _ => None,
    }
}

fn beside(to: &mut Area, screen: Screen) {
    to.x += if to.x + to.w < screen.size(to.on).0 { 1 } else { -1 };
}

fn moved(word: &mut Word, screen: Screen) {
    match word {
        Word::Fill { to, .. } | Word::Image { to, .. } | Word::Mask { to, .. } | Word::Copy { to, .. } | Word::Recolour { to, .. } => beside(to, screen),
        Word::Line { dots, .. } => dots.iter_mut().for_each(|dot| dot.0 += 1),
        _ => {}
    }
}

fn recoloured(word: &mut Word) {
    match word {
        Word::Fill { color, .. } | Word::Mask { color, .. } | Word::Line { color, .. } => *color ^= 1,
        Word::Image { px, key, .. } => {
            for value in px.iter_mut().filter(|value| Some(**value) != *key) {
                *value ^= if Some(*value ^ 1) == *key { 2 } else { 1 };
            }
        }
        Word::Recolour { map, .. } => map.iter_mut().for_each(|value| *value ^= 1),
        _ => {}
    }
}

fn is_sound(word: &Word) -> bool {
    matches!(word, Word::Voice { .. } | Word::Level { .. } | Word::Instrument { .. } | Word::ChipMode { .. } | Word::Tone { .. } | Word::Sample(_))
}

fn untuned(word: &mut Word) {
    match word {
        Word::Voice { low: Some(half), .. } | Word::Voice { high: Some(half), .. } => *half ^= 1,
        Word::Voice { on: Some(on), .. } | Word::Tone { on: Some(on), divisor: None } => *on = !*on,
        Word::Level { value, .. } | Word::Sample(value) => *value ^= 1,
        Word::Tone { divisor: Some(divisor), .. } => *divisor ^= 1,
        Word::Instrument { parts, connect, .. } => match parts.iter_mut().flatten().flatten().next().or(connect.as_mut()) {
            Some(value) => *value ^= 1,
            None => {}
        },
        Word::ChipMode { waves, notes, rhythm } => {
            if let Some(value) = [waves, notes, rhythm].into_iter().flatten().next() {
                *value ^= 1;
            }
        }
        _ => {}
    }
}

impl Host for Planter<'_> {
    fn read(&mut self, segment: u16, offset: u16) -> Result<u8, String> {
        self.host.read(segment, offset)
    }

    fn write(&mut self, segment: u16, offset: u16, value: u8) -> Result<(), String> {
        let wrong = self.plant.fault == Fault::Byte && self.plant.now();
        self.host.write(segment, offset, value ^ wrong as u8)
    }

    fn grab(&mut self, area: Area) -> Result<Vec<u8>, String> {
        self.host.grab(area)
    }

    fn screen(&mut self) -> Screen {
        self.host.screen()
    }

    fn colours(&mut self, first: usize, count: usize) -> Result<Vec<u8>, String> {
        self.host.colours(first, count)
    }

    fn say(&mut self, mut word: Word) -> Result<(), String> {
        let screen = self.host.screen();
        let area = area_of(&word, screen);
        let copies = matches!(word, Word::Copy { .. });
        let fault = self.plant.fault;
        match fault {
            Fault::Dot if area.is_some() && self.plant.now() => {
                let Some(area) = area else { return Ok(()) };
                self.host.say(word)?;
                let to = Area { x: area.x + area.w / 2, y: area.y + area.h / 2, w: 1, h: 1, ..area };
                let there = self.host.grab(to)?;
                return self.host.say(Word::Fill { to, color: there[0] ^ 1 });
            }
            Fault::Colour if area.is_some() && self.plant.now() => {
                if copies {
                    self.host.say(word)?;
                    let Some(to) = area else { return Ok(()) };
                    return self.host.say(Word::Recolour { to, map: (0..=255).map(|value: u8| value ^ 1).collect() });
                }
                recoloured(&mut word);
            }
            Fault::Place if area.is_some() && self.plant.now() => moved(&mut word, screen),
            Fault::Palette => {
                let parts = match &mut word {
                    Word::Palette { rgb, .. } => &mut rgb[..],
                    Word::Inks { to, .. } => &mut to[..],
                    Word::InkPage { page: Some(page), .. } => std::slice::from_mut(page),
                    _ => &mut [],
                };
                if !parts.is_empty() && self.plant.now() {
                    parts[parts.len() / 2] ^= 1;
                }
            }
            Fault::Sound if is_sound(&word) && self.plant.now() => untuned(&mut word),
            Fault::Missing if (is_sound(&word) || matches!(word, Word::Palette { .. } | Word::Inks { .. } | Word::InkPage { .. })) && self.plant.now() => return Ok(()),
            _ => {}
        }
        self.host.say(word)
    }
}

impl Planner {
    pub fn next(&mut self, which: usize) -> Option<Plant> {
        let turn = self.turns.entry(which).or_default();
        for _ in 0..FAULTS.len() {
            let fault = FAULTS[*turn % FAULTS.len()];
            *turn += 1;
            if self.passed.contains(&(which, fault)) {
                continue;
            }
            let tried = self.tried.entry((which, fault)).or_default();
            if tried.caught.len() >= ENOUGH || tried.planted >= TRIES || tried.looked >= LOOKS {
                continue;
            }
            let middle = tried.events / 2;
            let skip = [0, tried.events.saturating_sub(1), middle, middle / 2, middle + middle / 2][(tried.planted + tried.looked) as usize % 5];
            return Some(Plant::new(fault, skip));
        }
        None
    }

    pub fn judged(&mut self, which: usize, call: usize, plant: Plant, faults: Option<String>) {
        let tried = self.tried.entry((which, plant.fault)).or_default();
        tried.events = plant.events;
        if !plant.done {
            tried.looked += 1;
            return;
        }
        tried.planted += 1;
        match faults {
            Some(text) => tried.caught.push((self.play, call, plant, text)),
            None => tried.no_trace += 1,
        }
    }
}
