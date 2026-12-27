use crate::stage::{dot_at, in_planes};
use crate::words::{Area, Ground, Word, HIGH, WIDE};

pub const MODE: usize = 0x449;
pub const PAGE: usize = 0x44E;
pub const LAST_ROW: usize = 0x484;
pub const COLOUR_TEXT: usize = 0xB_8000;
pub const GRAPHICS: u8 = 0x13;
const PICTURE: u16 = 0xA000;
const COLOUR: u16 = 0xB800;
const PLAIN: u16 = 0xB000;
const PLANE_SEGMENTS: u16 = 0x1000;
const LOW_SEGMENTS: u16 = 0x800;
const HALF: usize = 0x2000;
const LOW_ROW: usize = 80;
const REACH: usize = 0xFFFF;
const PLANES: usize = 4;
const USUAL_ROWS: i32 = 25;
const USUAL: [u8; 16] = [0, 1, 2, 3, 4, 5, 0x14, 7, 0x38, 0x39, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F];
pub const SIXTEENS: u8 = 0x10;
pub const INK_PAGE: u8 = 0x14;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Bytes,
    Planes,
    Pairs,
    Bits,
    Cells,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Screen {
    pub kind: Kind,
    pub wide: i32,
    pub high: i32,
    pub start: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Inks {
    pub own: [u8; 16],
    pub sixteens: bool,
    pub page: u8,
}

impl Default for Inks {
    fn default() -> Inks {
        Inks { own: USUAL, sixteens: false, page: 0 }
    }
}

impl Inks {
    pub fn of(table: [u8; 16]) -> Inks {
        let page = table[0] >> 4;
        if page != 0 && table.iter().all(|value| value >> 4 == page) {
            Inks { own: table.map(|value| value & 15), sixteens: true, page }
        } else {
            Inks { own: table.map(|value| value & 63), sixteens: false, page: page & 12 }
        }
    }

    pub fn table(&self) -> [u8; 16] {
        self.own.map(|value| if self.sixteens { value & 15 | self.page << 4 } else { value & 63 | (self.page & 12) << 4 })
    }

    pub fn hear(&mut self, register: u8, value: u8) {
        match register {
            0..=15 => self.own[register as usize] = value,
            SIXTEENS => self.sixteens = value != 0,
            INK_PAGE => self.page = value & 15,
            _ => {}
        }
    }

    pub fn mark(register: u8, value: u8) -> Option<u8> {
        match register {
            0..=15 => Some(value & 63),
            SIXTEENS => Some(value >> 7),
            INK_PAGE => Some(value & 15),
            _ => None,
        }
    }
}

impl Screen {
    pub fn of(mode: u8, last_row: u8) -> Screen {
        let rows = if last_row == 0 { USUAL_ROWS } else { last_row as i32 + 1 };
        let (kind, wide, high, start) = match mode & 0x7F {
            0x0D => (Kind::Planes, 320, 200, PICTURE),
            0x0E => (Kind::Planes, 640, 200, PICTURE),
            0x0F | 0x10 => (Kind::Planes, 640, 350, PICTURE),
            0x11 | 0x12 => (Kind::Planes, 640, 480, PICTURE),
            4 | 5 => (Kind::Pairs, 320, 200, COLOUR),
            6 => (Kind::Bits, 640, 200, COLOUR),
            0 | 1 => (Kind::Cells, 80, rows, COLOUR),
            2 | 3 => (Kind::Cells, 160, rows, COLOUR),
            7 => (Kind::Cells, 160, rows, PLAIN),
            _ => (Kind::Bytes, WIDE, HIGH, PICTURE),
        };
        Screen { kind, wide, high, start }
    }

    pub fn is_text(&self) -> bool {
        self.kind == Kind::Cells
    }

    pub fn is_picture(&self, mode: u8) -> bool {
        !self.is_text() && (self.kind != Kind::Bytes || mode & 0x7F == GRAPHICS)
    }

    pub fn same_inks(&self, one: &[u8; 16], other: &[u8; 16]) -> bool {
        let used = match self.kind {
            Kind::Pairs => 4,
            Kind::Bits => 2,
            _ => 16,
        };
        one[..used] == other[..used]
    }

    pub fn dots_a_byte(&self) -> usize {
        match self.kind {
            Kind::Planes | Kind::Bits => 8,
            Kind::Pairs => 4,
            _ => 1,
        }
    }

    pub fn base(&self, on: u16) -> Option<usize> {
        let segments = match self.kind {
            Kind::Bytes => 1,
            Kind::Planes => PLANE_SEGMENTS,
            _ => LOW_SEGMENTS,
        };
        on.checked_sub(self.start).filter(|&from| from < segments).map(|from| from as usize * 16)
    }

    pub fn size(&self, on: u16) -> (i32, i32) {
        if self.base(on).is_some() { (self.wide, self.high) } else { (WIDE, HIGH) }
    }

    pub fn stored(&self, at: usize) -> usize {
        if self.kind == Kind::Bits { at * PLANES } else { (at & !1) << 2 | at & 1 }
    }

    fn seen_as(&self, stored: usize) -> usize {
        if self.kind == Kind::Bits { stored / PLANES } else { (stored >> 2 & !1) + (stored & 1) }
    }

    pub fn low_byte(&self, base: usize, x: usize, y: usize) -> usize {
        let at = match self.kind {
            Kind::Bytes => return in_planes(base + y * self.wide as usize + x & REACH),
            Kind::Pairs => (y & 1) * HALF + (y >> 1) * LOW_ROW + x / 4,
            Kind::Bits => (y & 1) * HALF + (y >> 1) * LOW_ROW + x / 8,
            _ => y * self.wide as usize + x,
        };
        self.stored(base + at & REACH)
    }

    fn plane_byte(&self, base: usize, x: usize, y: usize) -> usize {
        (base + y * (self.wide as usize / 8) + x / 8 & REACH) * PLANES
    }

    fn take(&self, ground: &mut dyn Ground, base: usize, (x, y): (usize, usize), row: &mut [u8]) {
        match self.kind {
            Kind::Planes => {
                let mut bytes = [0; PLANES];
                for (n, dot) in row.iter_mut().enumerate() {
                    let across = x + n;
                    if n == 0 || across & 7 == 0 {
                        let first = self.plane_byte(base, across, y);
                        bytes = [0, 1, 2, 3].map(|plane| ground.peek(first + plane));
                    }
                    let down = 7 - (across & 7);
                    *dot = (0..PLANES).map(|plane| (bytes[plane] >> down & 1) << plane).sum();
                }
            }
            Kind::Pairs => row.iter_mut().enumerate().for_each(|(n, dot)| *dot = ground.peek(self.low_byte(base, x + n, y)) >> (6 - 2 * (x + n & 3)) & 3),
            Kind::Bits => row.iter_mut().enumerate().for_each(|(n, dot)| *dot = ground.peek(self.low_byte(base, x + n, y)) >> (7 - (x + n & 7)) & 1),
            _ => row.iter_mut().enumerate().for_each(|(n, dot)| *dot = ground.peek(self.low_byte(base, x + n, y))),
        }
    }

    fn lay(&self, ground: &mut dyn Ground, base: usize, (x, y): (usize, usize), row: &[Option<u8>]) {
        ground.drew(row.iter().flatten().count() as u64);
        let deep = match self.kind {
            Kind::Pairs => 2,
            Kind::Planes | Kind::Bits => 1,
            _ => 8,
        };
        let each = 8 / deep;
        let mut n = 0;
        while n < row.len() {
            let first = (x + n) % each;
            let many = (each - first).min(row.len() - n);
            let (mut set, mut bytes) = (0u8, [0u8; PLANES]);
            for (step, color) in row[n..n + many].iter().enumerate().filter_map(|(step, dot)| Some((first + step, (*dot)?))) {
                let down = 8 - deep * (step + 1);
                if self.kind == Kind::Planes {
                    set |= 1 << down;
                    bytes.iter_mut().enumerate().for_each(|(plane, byte)| *byte |= (color >> plane & 1) << down);
                } else {
                    let whole = (0xFFu16 >> (8 - deep)) as u8;
                    set |= whole << down;
                    bytes[0] |= (color & whole) << down;
                }
            }
            if set != 0 {
                let (at, planes) = if self.kind == Kind::Planes { (self.plane_byte(base, x + n, y), PLANES) } else { (self.low_byte(base, x + n, y), 1) };
                for (plane, byte) in bytes.into_iter().enumerate().take(planes) {
                    let under = if set == 0xFF { 0 } else { ground.peek(at + plane) & !set };
                    ground.poke(at + plane, under | byte);
                }
            }
            n += many;
        }
    }

    fn read_row(&self, ground: &mut dyn Ground, on: u16, spot: (usize, usize), row: &mut [u8]) {
        match self.base(on) {
            Some(base) => self.take(ground, base, spot, row),
            None => row.iter_mut().enumerate().for_each(|(n, dot)| *dot = ground.get(on, spot.1 * WIDE as usize + spot.0 + n)),
        }
    }

    fn write_row(&self, ground: &mut dyn Ground, on: u16, spot: (usize, usize), row: &[Option<u8>]) {
        match self.base(on) {
            Some(base) => self.lay(ground, base, spot, row),
            None => row.iter().enumerate().for_each(|(n, dot)| dot.iter().for_each(|&color| ground.put(on, spot.1 * WIDE as usize + spot.0 + n, color))),
        }
    }

    fn rows(&self, area: &Area, mut see: impl FnMut((usize, usize), usize, usize)) {
        let (wide, high) = self.size(area.on);
        let (left, right) = (0.max(-area.x), area.w.min(wide - area.x));
        if left < right {
            for row in 0.max(-area.y)..area.h.min(high - area.y) {
                see(((area.x + left) as usize, (area.y + row) as usize), (row * area.w + left) as usize, (right - left) as usize);
            }
        }
    }

    pub fn grab(&self, area: &Area, ground: &mut dyn Ground) -> Vec<u8> {
        let mut px = vec![0; (area.w * area.h) as usize];
        self.rows(area, |spot, first, many| self.read_row(ground, area.on, spot, &mut px[first..first + many]));
        px
    }

    fn write(&self, ground: &mut dyn Ground, to: &Area, color: impl Fn(usize) -> Option<u8>) {
        let mut row = Vec::new();
        self.rows(to, |spot, first, many| {
            row.clear();
            row.extend((first..first + many).map(&color));
            self.write_row(ground, to.on, spot, &row);
        });
    }

    pub fn draw(&self, word: &Word, ground: &mut dyn Ground) {
        match word {
            Word::Fill { to, color } => self.write(ground, to, |_| Some(*color)),
            Word::Image { to, px, key } => self.write(ground, to, |n| Some(px[n]).filter(|color| Some(*color) != *key)),
            Word::Mask { to, bits, color, back, .. } => self.write(ground, to, |n| if bits[n] != 0 { Some(*color) } else { *back }),
            Word::Line { on, color, dots, .. } => {
                let (wide, high) = self.size(*on);
                for &(x, y) in dots.iter().filter(|(x, y)| (0..wide).contains(x) && (0..high).contains(y)) {
                    self.write_row(ground, *on, (x as usize, y as usize), &[Some(*color)]);
                }
            }
            Word::Copy { from, fx, fy, to, key } => {
                let source = Area { on: *from, x: *fx, y: *fy, w: to.w, h: to.h };
                let there = self.grab(&source, ground);
                let mut taken = vec![None; there.len()];
                self.rows(&source, |_, first, many| (first..first + many).for_each(|n| taken[n] = Some(there[n]).filter(|color| Some(*color) != *key)));
                self.write(ground, to, |n| taken[n]);
            }
            Word::Recolour { to, map } => {
                let there = self.grab(to, ground);
                self.write(ground, to, |n| Some(map[there[n] as usize]));
            }
            _ => {}
        }
    }

    pub fn page_dots(&self, there: &[u8], page: usize) -> Vec<u8> {
        let mut sheet = Sheet(there);
        let area = Area { on: self.start, x: 0, y: 0, w: self.wide, h: self.high };
        let mut dots = vec![0; (self.wide * self.high) as usize];
        self.rows(&area, |spot, first, many| self.take(&mut sheet, page, spot, &mut dots[first..first + many]));
        dots
    }

    pub fn kept_at(&self, page: usize, x: usize, y: usize) -> std::ops::Range<usize> {
        if self.kind == Kind::Planes {
            let first = self.plane_byte(page, x, y);
            first..first + PLANES
        } else {
            let at = self.low_byte(page, x, y);
            at..at + 1
        }
    }

    pub fn place_of(&self, at: usize) -> (usize, usize) {
        let wide = self.wide as usize;
        let low = self.seen_as(at);
        let on_page = |at: usize, row: usize| at % (row * self.high as usize).next_power_of_two();
        match self.kind {
            Kind::Bytes => (dot_at(at) % wide, dot_at(at) / wide),
            Kind::Planes => {
                let at = on_page(at / PLANES, wide / 8);
                (at % (wide / 8) * 8, at / (wide / 8))
            }
            Kind::Cells => (on_page(low, wide) % wide / 2, on_page(low, wide) / wide),
            _ => (low % HALF % LOW_ROW * wide / LOW_ROW, low % HALF / LOW_ROW * 2 + low / HALF % 2),
        }
    }

    pub fn told_dot(&self, at: usize) -> String {
        let (x, y) = self.place_of(at);
        match self.kind {
            Kind::Bytes => format!("({x},{y})"),
            Kind::Planes => format!("{:04X}.{} ({x},{y})", at / PLANES, at % PLANES),
            _ => format!("{:04X} ({x},{y})", self.seen_as(at)),
        }
    }
}

struct Sheet<'a>(&'a [u8]);

impl Ground for Sheet<'_> {
    fn get(&mut self, _on: u16, _at: usize) -> u8 {
        0
    }

    fn put(&mut self, _on: u16, _at: usize, _color: u8) {}

    fn peek(&mut self, at: usize) -> u8 {
        self.0[at]
    }
}
