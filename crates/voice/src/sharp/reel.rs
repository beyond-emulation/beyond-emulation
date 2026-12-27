use super::LINEAR;
use crate::screen::{Kind, Screen};
use crate::words::{Area, Ground, Word, DOTS, SCREEN};

const AROUND: i32 = 2;
const LOW: usize = LINEAR + DOTS;
const PLANES: usize = 4;
const WINDOW: usize = 0x1_0000;
const KINDS: [Kind; 5] = [Kind::Bytes, Kind::Planes, Kind::Pairs, Kind::Bits, Kind::Cells];

pub enum Item {
    Word(Word),
    Grab(Area, Vec<u8>),
    Frame { now: u64, plain: Vec<u8>, colours: Vec<u8>, screen: Screen, page: usize },
}

#[derive(Default)]
pub struct Reel {
    bytes: Vec<u8>,
    ground: Memory,
    plain: Vec<u8>,
    colours: Vec<u8>,
    page: usize,
    at: usize,
}

pub struct Memory {
    all: Vec<u8>,
    screen: Screen,
}

impl Default for Memory {
    fn default() -> Memory {
        Memory { all: vec![0; LOW + WINDOW * PLANES], screen: Screen::of(0x13, 0) }
    }
}

impl Memory {
    pub fn low(&self) -> &[u8] {
        &self.all[..SCREEN as usize * 16]
    }
}

impl Ground for Memory {
    fn get(&mut self, on: u16, at: usize) -> u8 {
        self.all[on as usize * 16 + at]
    }

    fn put(&mut self, on: u16, at: usize, color: u8) {
        self.all[on as usize * 16 + at] = color;
    }

    fn screen(&mut self) -> Screen {
        self.screen
    }

    fn peek(&mut self, at: usize) -> u8 {
        self.all[LOW + at]
    }

    fn poke(&mut self, at: usize, value: u8) {
        self.all[LOW + at] = value;
    }
}

fn wide(area: &Area) -> Area {
    Area { on: area.on, x: area.x - AROUND, y: area.y - AROUND, w: area.w + AROUND * 2, h: area.h + AROUND * 2 }
}

impl Reel {
    fn number(&mut self, value: u32) {
        self.bytes.extend(value.to_le_bytes());
    }

    fn list(&mut self, all: &[u8]) {
        self.number(all.len() as u32);
        self.bytes.extend(all);
    }

    fn area(&mut self, area: &Area) {
        [area.on as i32, area.x, area.y, area.w, area.h].iter().for_each(|&one| self.number(one as u32));
    }

    fn seen(&mut self, screen: Screen) {
        if screen != self.ground.screen {
            self.ground.screen = screen;
            self.bytes.extend([b'S', KINDS.iter().position(|kind| *kind == screen.kind).unwrap_or(0) as u8]);
            [screen.wide, screen.high, screen.start as i32].iter().for_each(|&one| self.number(one as u32));
        }
    }

    fn differences(&mut self, areas: &[Area], ground: &mut dyn Ground) {
        let screen = self.ground.screen;
        let mut all = Vec::new();
        let mut look = |place: usize, value: u8| {
            if self.ground.all[place] != value {
                self.ground.all[place] = value;
                all.push((place as u32, value));
            }
        };
        for area in areas {
            let Some(base) = screen.base(area.on).filter(|_| screen.kind != Kind::Bytes) else {
                area.each(|at, _| look(area.on as usize * 16 + at, ground.get(area.on, at)));
                continue;
            };
            let each = screen.dots_a_byte();
            for y in area.y.max(0)..(area.y + area.h).min(screen.high) {
                for x in (area.x.max(0) as usize / each..=((area.x + area.w).min(screen.wide) - 1).max(0) as usize / each).map(|byte| byte * each) {
                    let (first, many) = match screen.kind {
                        Kind::Planes => ((base + y as usize * (screen.wide as usize / each) + x / each) % WINDOW * PLANES, PLANES),
                        _ => (screen.low_byte(base, x, y as usize), 1),
                    };
                    (first..first + many).for_each(|at| look(LOW + at, ground.peek(at)));
                }
            }
        }
        if !all.is_empty() {
            self.bytes.push(b'D');
            self.number(all.len() as u32);
            for (at, value) in all {
                self.number(at);
                self.bytes.push(value);
            }
        }
    }

    pub fn word(&mut self, word: &Word, ground: &mut dyn Ground) {
        let screen = ground.screen();
        if screen.is_text() {
            return;
        }
        let areas = match word {
            Word::Fill { to, .. } | Word::Image { to, .. } | Word::Mask { to, .. } | Word::Recolour { to, .. } => vec![wide(to)],
            Word::Line { on, .. } => vec![Area { on: *on, x: 0, y: 0, w: screen.size(*on).0, h: screen.size(*on).1 }],
            Word::Copy { from, fx, fy, to, .. } => vec![wide(&Area { on: *from, x: *fx, y: *fy, ..*to }), wide(to)],
            Word::Palette { .. } => Vec::new(),
            _ => return,
        };
        self.seen(screen);
        self.differences(&areas, ground);
        match word {
            Word::Fill { to, color } => {
                self.bytes.extend([b'f', *color]);
                self.area(to);
            }
            Word::Image { to, px, key } => {
                self.bytes.extend([b'i', key.is_some() as u8, key.unwrap_or(0)]);
                self.area(to);
                self.list(px);
            }
            Word::Mask { to, bits, color, back, code } => {
                self.bytes.extend([b'm', *color, back.is_some() as u8, back.unwrap_or(0), code.is_some() as u8]);
                self.number(code.unwrap_or(0) as u32);
                self.area(to);
                self.list(bits);
            }
            Word::Line { on, ends, color, dots } => {
                self.bytes.extend([b'l', *color]);
                self.number(*on as u32);
                ends.iter().for_each(|&end| self.number(end as u32));
                self.number(dots.len() as u32);
                dots.iter().for_each(|&(x, y)| {
                    self.number(x as u32);
                    self.number(y as u32);
                });
            }
            Word::Copy { from, fx, fy, to, key } => {
                self.bytes.extend([b'c', key.is_some() as u8, key.unwrap_or(0)]);
                [*from as i32, *fx, *fy].iter().for_each(|&one| self.number(one as u32));
                self.area(to);
            }
            Word::Recolour { to, map } => {
                self.bytes.push(b'r');
                self.area(to);
                self.list(map);
            }
            Word::Palette { first, rgb } => {
                self.bytes.extend([b'p', *first]);
                self.list(rgb);
            }
            _ => {}
        }
        word.draw(&mut self.ground);
    }

    pub fn grab(&mut self, area: &Area, px: &[u8]) {
        self.bytes.push(b'g');
        self.area(area);
        self.list(px);
    }

    pub fn frame(&mut self, now: u64, plain: &[u8], colours: &[u8], screen: Screen, page: usize) {
        self.seen(screen);
        if page != self.page {
            self.page = page;
            self.bytes.push(b'P');
            self.number(page as u32);
        }
        self.plain.resize(DOTS, 0);
        self.bytes.push(b'F');
        self.number(now as u32);
        let all: Vec<(u32, u8)> = plain.iter().zip(&self.plain).zip(0..).filter(|one| one.0 .0 != one.0 .1).map(|one| (one.1, *one.0 .0)).collect();
        self.number(all.len() as u32);
        for (at, value) in all {
            self.bytes.extend((at as u16).to_le_bytes());
            self.bytes.push(value);
        }
        self.plain.copy_from_slice(plain);
        let other = self.colours != colours;
        self.list(if other { colours } else { &[] });
        self.colours = colours.to_vec();
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn open(bytes: Vec<u8>) -> Reel {
        Reel { bytes, plain: vec![0; DOTS], ..Reel::default() }
    }

    fn byte(&mut self) -> u8 {
        self.at += 1;
        self.bytes[self.at - 1]
    }

    fn take(&mut self) -> u32 {
        self.at += 4;
        u32::from_le_bytes(self.bytes[self.at - 4..self.at].try_into().unwrap_or_default())
    }

    fn all(&mut self) -> Vec<u8> {
        let many = self.take() as usize;
        self.at += many;
        self.bytes[self.at - many..self.at].to_vec()
    }

    fn place(&mut self) -> Area {
        let [on, x, y, w, h] = [0; 5].map(|_| self.take() as i32);
        Area { on: on as u16, x, y, w, h }
    }

    pub fn next(&mut self) -> Option<(Item, &mut Memory)> {
        loop {
            if self.at >= self.bytes.len() {
                return None;
            }
            let word = match self.byte() {
                b'D' => {
                    for _ in 0..self.take() {
                        let at = self.take() as usize;
                        self.ground.all[at] = self.byte();
                    }
                    continue;
                }
                b'S' => {
                    let kind = KINDS[self.byte() as usize];
                    let [wide, high, start] = [0; 3].map(|_| self.take());
                    self.ground.screen = Screen { kind, wide: wide as i32, high: high as i32, start: start as u16 };
                    continue;
                }
                b'P' => {
                    self.page = self.take() as usize;
                    continue;
                }
                b'F' => {
                    let now = self.take() as u64;
                    for _ in 0..self.take() {
                        let at = self.byte() as usize | (self.byte() as usize) << 8;
                        self.plain[at] = self.byte();
                    }
                    let colours = self.all();
                    if !colours.is_empty() {
                        self.colours = colours;
                    }
                    let item = Item::Frame { now, plain: self.plain.clone(), colours: self.colours.clone(), screen: self.ground.screen, page: self.page };
                    return Some((item, &mut self.ground));
                }
                b'g' => {
                    let area = self.place();
                    let px = self.all();
                    return Some((Item::Grab(area, px), &mut self.ground));
                }
                b'f' => {
                    let color = self.byte();
                    Word::Fill { to: self.place(), color }
                }
                b'i' => {
                    let (has, key) = (self.byte() != 0, self.byte());
                    Word::Image { to: self.place(), px: self.all(), key: has.then_some(key) }
                }
                b'm' => {
                    let (color, has, back, numbered) = (self.byte(), self.byte() != 0, self.byte(), self.byte() != 0);
                    let code = self.take() as i32;
                    Word::Mask { to: self.place(), bits: self.all(), color, back: has.then_some(back), code: numbered.then_some(code) }
                }
                b'l' => {
                    let (color, on) = (self.byte(), self.take() as u16);
                    let ends = [0; 4].map(|_| self.take() as i32);
                    let dots = (0..self.take()).map(|_| (self.take() as i32, self.take() as i32)).collect();
                    Word::Line { on, ends, color, dots }
                }
                b'c' => {
                    let (has, key) = (self.byte() != 0, self.byte());
                    let [from, fx, fy] = [0; 3].map(|_| self.take() as i32);
                    Word::Copy { from: from as u16, fx, fy, to: self.place(), key: has.then_some(key) }
                }
                b'r' => Word::Recolour { to: self.place(), map: self.all() },
                b'p' => {
                    let first = self.byte();
                    Word::Palette { first, rgb: self.all() }
                }
                _ => return None,
            };
            return Some((Item::Word(word), &mut self.ground));
        }
    }
}
