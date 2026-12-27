use crate::screen::{Kind, Screen};

pub const WIDE: i32 = 320;
pub const HIGH: i32 = 200;
pub const DOTS: usize = 64_000;
pub const SCREEN: u16 = 0xA000;
const OPERATORS: [u8; 9] = [0, 1, 2, 8, 9, 10, 16, 17, 18];
const COLOURING: [u8; 5] = [0x20, 0x40, 0x60, 0x80, 0xE0];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Area {
    pub on: u16,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pick {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub code: i32,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Word {
    Fill { to: Area, color: u8 },
    Image { to: Area, px: Vec<u8>, key: Option<u8> },
    Mask { to: Area, bits: Vec<u8>, color: u8, back: Option<u8>, code: Option<i32> },
    Line { on: u16, ends: [i32; 4], color: u8, dots: Vec<(i32, i32)> },
    Copy { from: u16, fx: i32, fy: i32, to: Area, key: Option<u8> },
    Recolour { to: Area, map: Vec<u8> },
    Palette { first: u8, rgb: Vec<u8> },
    Inks { first: u8, to: Vec<u8> },
    InkPage { sixteens: Option<bool>, page: Option<u8> },
    Areas(Vec<Pick>),
    Voice { voice: u8, low: Option<u8>, high: Option<u8>, on: Option<bool> },
    Level { voice: u8, second: bool, value: u8 },
    Instrument { voice: u8, parts: [[Option<u8>; 5]; 2], connect: Option<u8> },
    ChipMode { waves: Option<u8>, notes: Option<u8>, rhythm: Option<u8> },
    Tone { divisor: Option<u16>, on: Option<bool> },
    Sample(u8),
    Card(u16),
    CardHeard { port: u16, on: bool },
}

pub trait Ground {
    fn get(&mut self, on: u16, at: usize) -> u8;
    fn put(&mut self, on: u16, at: usize, color: u8);

    fn screen(&mut self) -> Screen {
        Screen::of(0x13, 0)
    }

    fn peek(&mut self, _at: usize) -> u8 {
        0
    }

    fn poke(&mut self, _at: usize, _value: u8) {}

    fn drew(&mut self, _dots: u64) {}
}

impl Area {
    pub fn each(&self, mut see: impl FnMut(usize, usize)) {
        for row in 0.max(-self.y)..self.h.min(HIGH - self.y) {
            for column in 0.max(-self.x)..self.w.min(WIDE - self.x) {
                see(((self.y + row) * WIDE + self.x + column) as usize, (row * self.w + column) as usize);
            }
        }
    }

    pub fn grab(&self, ground: &mut dyn Ground) -> Vec<u8> {
        let screen = ground.screen();
        if screen.kind != Kind::Bytes {
            return screen.grab(self, ground);
        }
        let mut px = vec![0; (self.w * self.h) as usize];
        self.each(|at, n| px[n] = ground.get(self.on, at));
        px
    }
}

impl Word {
    pub fn name(&self) -> &'static str {
        match self {
            Word::Fill { .. } => "fill",
            Word::Image { .. } => "image",
            Word::Mask { .. } => "mask",
            Word::Line { .. } => "line",
            Word::Copy { .. } => "copy",
            Word::Recolour { .. } => "recolour",
            Word::Palette { .. } => "palette",
            Word::Inks { .. } => "inks",
            Word::InkPage { .. } => "inkPage",
            Word::Areas(_) => "areas",
            Word::Voice { .. } => "voice",
            Word::Level { .. } => "level",
            Word::Instrument { .. } => "instrument",
            Word::ChipMode { .. } => "chipMode",
            Word::Tone { .. } => "tone",
            Word::Sample(_) => "sample",
            Word::Card(_) => "card",
            Word::CardHeard { .. } => "cardHeard",
        }
    }

    pub fn draw(&self, ground: &mut dyn Ground) {
        let screen = ground.screen();
        if screen.kind != Kind::Bytes {
            return screen.draw(self, ground);
        }
        match self {
            Word::Fill { to, color } => to.each(|at, _| ground.put(to.on, at, *color)),
            Word::Image { to, px, key } => to.each(|at, n| {
                if Some(px[n]) != *key {
                    ground.put(to.on, at, px[n]);
                }
            }),
            Word::Mask { to, bits, color, back, .. } => to.each(|at, n| match (bits[n] != 0, back) {
                (true, _) => ground.put(to.on, at, *color),
                (false, Some(back)) => ground.put(to.on, at, *back),
                _ => {}
            }),
            Word::Line { on, color, dots, .. } => {
                for &(x, y) in dots {
                    if (0..WIDE).contains(&x) && (0..HIGH).contains(&y) {
                        ground.put(*on, (y * WIDE + x) as usize, *color);
                    }
                }
            }
            Word::Copy { from, fx, fy, to, key } => {
                let source = Area { on: *from, x: *fx, y: *fy, w: to.w, h: to.h };
                let mut taken = vec![None; (to.w * to.h) as usize];
                source.each(|at, n| taken[n] = Some(ground.get(*from, at)).filter(|color| Some(*color) != *key));
                to.each(|at, n| {
                    if let Some(color) = taken[n] {
                        ground.put(to.on, at, color);
                    }
                });
            }
            Word::Recolour { to, map } => to.each(|at, _| {
                let old = ground.get(to.on, at);
                ground.put(to.on, at, map[old as usize]);
            }),
            _ => {}
        }
    }

    pub fn chip(&self, registers: &[u8; 256]) -> Vec<(u8, u8)> {
        let mut writes = Vec::new();
        match self {
            Word::Voice { voice, low, high, on } => {
                writes.extend(low.map(|low| (0xA0 + voice, low)));
                let kept = (*on).map(|_| registers[0xB0 + *voice as usize] & 0xDF);
                writes.extend(high.or(kept).map(|high| (0xB0 + voice, high | if *on == Some(true) { 0x20 } else { 0 })));
            }
            Word::Level { voice, second, value } => writes.push((0x40 + OPERATORS[*voice as usize] + if *second { 3 } else { 0 }, *value)),
            Word::Instrument { voice, parts, connect } => {
                for (part, step) in parts.iter().zip([0, 3]) {
                    for (value, first) in part.iter().zip(COLOURING) {
                        writes.extend(value.map(|value| (first + OPERATORS[*voice as usize] + step, value)));
                    }
                }
                writes.extend(connect.map(|value| (0xC0 + voice, value)));
            }
            Word::ChipMode { waves, notes, rhythm } => {
                writes.extend([(1, *waves), (8, *notes), (0xBD, *rhythm)].into_iter().filter_map(|(register, value)| Some((register, value?))));
            }
            _ => {}
        }
        writes
    }
}
