mod art;
mod grains;
pub mod judge;
mod kept;
mod letters;
mod looks;
mod lying;
mod mark;
mod parts;
mod real;
mod reel;
pub mod seek;
pub mod sheets;
pub mod show;
mod smooth;
mod stroke;

use crate::screen::{Kind, Screen};
use crate::words::{Area, Ground, Word, DOTS, HIGH, SCREEN, WIDE};
use art::{quick, Arts, Found, Pointer, EMPTY, OPPOSITE, POINTED, SOLID};
use letters::{mix, Letters, FULL, NOTHING};
use looks::{Lean, Looks, Node, What, ART, FLAT, SMOOTH};
use session::Picture;
use smooth::{spread, Smooth};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;
use stroke::Stroke;
use toml::Table;

pub const NAME: &str = "Sharp picture";

const DATA: &str = "voice/sharp.toml";
const FOLDER: &str = "art";
const ZOOMS: [usize; 3] = [2, 4, 8];
const USUAL_ZOOM: usize = 4;
const ROWS: usize = HIGH as usize;
const ROW: usize = WIDE as usize;
const FAR: usize = 2;
const AROUND: i32 = 3;
const LINEAR: usize = 0x11_0000;
const STORE: usize = LINEAR + 0x8_0000;
const VISIBLE: usize = SCREEN as usize * 16;
const PARAGRAPH: usize = 16;
const PLANES: usize = 4;
const GRABS: usize = 96;
const OF_ONE_SIZE: usize = 16;
const DEEPEST: u8 = 12;
const MOST_NODES: usize = 400_000;
const REPAINT: u8 = 1;
const SOFTER: u8 = 2;
const MANY: usize = 64;
const DARKER: f32 = 0.6;
const NEARLY: u8 = 24;
const ROOM: u8 = 4;
const BRIGHT: u32 = 10_000;
const LEAST_POINTED: (usize, usize) = (3, 4);
const SELDOM: usize = 6;
const BESIDE: [(i32, i32); 8] = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)];
const NEXT_BUT_ONE: [(i32, i32); 12] = [(-2, 0), (2, 0), (0, -2), (0, 2), (-2, -1), (2, -1), (-2, 1), (2, 1), (-1, -2), (1, -2), (-1, 2), (1, 2)];

#[derive(Clone, Default)]
pub struct Tally {
    pub letters: BTreeMap<String, u64>,
    pub shapes: BTreeMap<String, u64>,
    pub redone: HashMap<u64, (String, u64)>,
    pub plain: HashMap<u64, (String, u64)>,
    pub returned: u64,
}

pub struct Seen<'a> {
    pub dots: &'a [u8],
    pub colours: &'a [u8],
    pub screen: Screen,
    pub page: usize,
}

#[derive(Clone, Copy)]
struct Paper {
    on: u16,
    first: usize,
    base: Option<usize>,
    wide: i32,
    high: i32,
    screen: Screen,
}

#[derive(Clone)]
struct Grab {
    area: Area,
    sum: u64,
    px: Vec<u8>,
    looks: Vec<u32>,
}

struct Shown {
    look: Vec<u32>,
    value: Vec<u8>,
    state: Vec<u16>,
    flags: Vec<u8>,
    moved: Vec<u8>,
    near: Vec<u8>,
    colours: Vec<u8>,
    table: Vec<u32>,
    touched: Vec<bool>,
    rows: Vec<bool>,
    pointer: Option<(Pointer, i32, i32)>,
    under: Vec<u8>,
    fresh: bool,
}

pub struct Sharp {
    zoom: usize,
    screen: Screen,
    visible: usize,
    looks: Vec<u32>,
    guard: Vec<u8>,
    nodes: Looks,
    arts: Arts,
    letters: Letters,
    grabs: VecDeque<Grab>,
    lately: VecDeque<(usize, u8, u32)>,
    colours: Vec<u8>,
    bright: Vec<u8>,
    taken: Vec<Option<(u8, u32)>>,
    shown: Shown,
    smooth: Smooth,
    picture: Picture,
    known: Option<seek::Known>,
    search: Option<seek::Search>,
    watch: u32,
    again: u32,
    broken: bool,
    pub tally: Option<Tally>,
}

impl Shown {
    fn new() -> Shown {
        Shown {
            look: vec![SMOOTH; DOTS],
            value: vec![0; DOTS],
            state: vec![0; DOTS],
            flags: vec![0; DOTS],
            moved: vec![0; DOTS],
            near: vec![0; DOTS],
            colours: vec![0; 768],
            table: vec![0; 256],
            touched: vec![true; ROWS],
            rows: vec![true; ROWS],
            pointer: None,
            under: Vec::new(),
            fresh: true,
        }
    }

    fn repaint(&mut self, at: usize) {
        self.flags[at] |= REPAINT;
        self.rows[at / ROW] = true;
    }
}

impl Paper {
    fn of(screen: Screen, on: u16) -> Paper {
        let (wide, high) = screen.size(on);
        let base = screen.base(on).filter(|_| screen.kind != Kind::Bytes);
        let first = base.map_or(on as usize * PARAGRAPH, |base| LINEAR + base * screen.dots_a_byte());
        Paper { on, first, base, wide, high, screen }
    }

    fn each(&self, area: &Area, mut see: impl FnMut(usize, usize)) {
        for row in 0.max(-area.y)..area.h.min(self.high - area.y) {
            for column in 0.max(-area.x)..area.w.min(self.wide - area.x) {
                see(((area.y + row) * self.wide + area.x + column) as usize, (row * area.w + column) as usize);
            }
        }
    }

    fn beside(&self, at: usize, dx: i32, dy: i32) -> Option<usize> {
        let (x, y) = (at as i32 % self.wide + dx, at as i32 / self.wide + dy);
        ((0..self.wide).contains(&x) && (0..self.high).contains(&y)).then_some((y * self.wide + x) as usize)
    }

    fn around(&self, at: usize, far: i32) -> impl Iterator<Item = usize> {
        let (paper, wide) = (*self, 2 * far + 1);
        (0..wide * wide).filter_map(move |n| paper.beside(at, n % wide - far, n / wide - far))
    }

    fn within(&self, area: &Area, at: usize) -> Option<usize> {
        let (x, y) = (at as i32 % self.wide - area.x, at as i32 / self.wide - area.y);
        ((0..area.w).contains(&x) && (0..area.h).contains(&y)).then_some((y * area.w + x) as usize)
    }

    fn get(&self, ground: &mut dyn Ground, at: usize) -> u8 {
        match self.base {
            None => ground.get(self.on, at),
            Some(base) if self.screen.kind == Kind::Planes => {
                let first = (base + at / 8 & 0xFFFF) * PLANES;
                (0..PLANES).map(|plane| (ground.peek(first + plane) >> (7 - at % 8) & 1) << plane).sum()
            }
            Some(_) => self.all(&Area { on: self.on, x: at as i32 % self.wide, y: at as i32 / self.wide, w: 1, h: 1 }, ground)[0],
        }
    }

    fn all(&self, area: &Area, ground: &mut dyn Ground) -> Vec<u8> {
        if self.base.is_some() {
            return self.screen.grab(area, ground);
        }
        let mut px = vec![0; (area.w * area.h) as usize];
        self.each(area, |at, n| px[n] = ground.get(self.on, at));
        px
    }
}

pub fn inked(colours: &[u8], inks: &[u8; 16]) -> Vec<u8> {
    let mut all = vec![0; 768];
    all.chunks_exact_mut(3).zip(inks).for_each(|(to, &ink)| to.copy_from_slice(&colours[ink as usize * 3..][..3]));
    all
}

fn beside(at: usize, dx: i32, dy: i32) -> Option<usize> {
    let (x, y) = (at as i32 % WIDE + dx, at as i32 / WIDE + dy);
    ((0..WIDE).contains(&x) && (0..HIGH).contains(&y)).then_some((y * WIDE + x) as usize)
}

fn leaning(n: usize, w: i32, h: i32, drawn: impl Fn(usize) -> Option<u8>) -> Option<Lean> {
    let (x, y) = (n as i32 % w, n as i32 / w);
    BESIDE.iter().chain(&NEXT_BUT_ONE).find_map(|&(dx, dy)| {
        let inside = (0..w).contains(&(x + dx)) && (0..h).contains(&(y + dy));
        let value = if inside { drawn(((y + dy) * w + x + dx) as usize)? } else { return None };
        Some(Lean { dx: dx as i8, dy: dy as i8, value })
    })
}

fn most_common(values: impl Iterator<Item = u8>) -> Option<u8> {
    let mut many = [0usize; 256];
    values.for_each(|value| many[value as usize] += 1);
    (0..=255u8).filter(|&value| many[value as usize] > 0).max_by_key(|&value| many[value as usize])
}

fn pointed(dot: Option<u8>, under: u8) -> u8 {
    match dot {
        None => under,
        Some(OPPOSITE) => under ^ POINTED,
        Some(value) => value,
    }
}

fn surface(paper: &Paper, at: usize, (dx, dy): (i32, i32), ground: &mut dyn Ground) -> Option<u8> {
    let (one, two) = (paper.beside(at, dx, dy)?, paper.beside(at, 2 * dx, 2 * dy)?);
    let value = paper.get(ground, one);
    (value == paper.get(ground, two)).then_some(value)
}

fn parts_of(look: u32) -> (u16, usize) {
    ((look >> 16 & 0x7FFF) as u16, (look & 0xFFFF) as usize)
}

impl Sharp {
    pub fn new(folder: &Path) -> Result<Sharp, String> {
        let told: Table = String::from_utf8(game::read(&folder.join(DATA))?).map_err(|e| format!("{DATA}: {e}"))?.parse().map_err(|e| format!("{DATA}: {e}"))?;
        let zoom = told.get("scale").map_or(Ok(USUAL_ZOOM), |scale| scale.as_integer().map(|scale| scale as usize).filter(|scale| ZOOMS.contains(scale)).ok_or(format!("{DATA}: scale has to be one of {ZOOMS:?}")))?;
        let art = folder.join(FOLDER);
        let arts = match told.get("art").and_then(|art| art.as_table()) {
            Some(files) => {
                let name = |which: &str| files.get(which).and_then(|name| name.as_str()).ok_or_else(|| format!("{DATA}: {which} is missing"));
                Arts::new(&art, name("list")?, name("pack")?, zoom)?
            }
            None => Arts::bare(zoom),
        };
        Ok(Sharp {
            zoom,
            screen: Screen::of(0x13, 0),
            visible: VISIBLE,
            looks: vec![SMOOTH; STORE],
            guard: vec![0; STORE],
            nodes: Looks::default(),
            arts,
            letters: Letters::new(&art, &told, zoom)?,
            grabs: VecDeque::new(),
            lately: VecDeque::new(),
            colours: vec![0; 768],
            bright: vec![0; 768],
            taken: Vec::new(),
            shown: Shown::new(),
            smooth: Smooth::new(zoom),
            picture: Picture::default(),
            known: None,
            search: None,
            watch: 0,
            again: 0,
            broken: false,
            tally: None,
        })
    }

    pub fn clear(&mut self) {
        self.looks.fill(SMOOTH);
        self.nodes = Looks::default();
        self.grabs.clear();
        self.lately.clear();
        self.shown.fresh = true;
        (self.watch, self.broken, self.search) = (0, false, None);
    }

    pub fn is_blank(&self) -> bool {
        self.grabs.is_empty() && self.looks.iter().all(|look| *look == SMOOTH)
    }

    fn put(&mut self, at: usize, value: u8, look: u32) {
        if at < STORE {
            self.guard[at] = value;
            self.looks[at] = look;
            if let Some(row) = at.checked_sub(self.visible).map(|at| at / ROW).filter(|row| *row < ROWS) {
                self.shown.touched[row] = true;
            }
        }
    }

    fn there(&self, at: usize, value: u8) -> u32 {
        if at < STORE && self.guard[at] == value { self.looks[at] } else { SMOOTH }
    }

    fn settled(&mut self, paper: &Paper, at: usize, value: u8, ink: Option<u8>, after: &mut dyn FnMut(usize) -> u8) -> (u32, u8) {
        let look = self.there(paper.first + at, value);
        let is_over = ink.is_some() && self.nodes.floor(look) != ink;
        self.held(paper, at, (look, value), is_over, after)
    }

    fn held(&mut self, paper: &Paper, at: usize, (look, value): (u32, u8), is_over: bool, after: &mut dyn FnMut(usize) -> u8) -> (u32, u8) {
        let Some(&node) = self.nodes.get(look) else { return (look, value) };
        let (under, base) = self.held(paper, at, (node.under, node.base), is_over, after);
        let mut holds = |dx: i32, dy: i32, value: u8| paper.beside(at, dx, dy).is_some_and(|at| after(at) == value);
        let lean = match node.lean {
            Some(lean) if !holds(lean.dx as i32, lean.dy as i32, lean.value) => {
                let other = BESIDE.iter().find(|&&(dx, dy)| is_over && holds(dx, dy, lean.value));
                let Some(&(dx, dy)) = other else { return (under, base) };
                Some(Lean { dx: dx as i8, dy: dy as i8, ..lean })
            }
            lean => lean,
        };
        let new = Node { under, base, lean, ..node };
        if new == node { (look, value) } else { (self.nodes.id(new), value) }
    }

    fn bare(&mut self, (look, value): (u32, u8), cover: u32, color: u8) -> (u32, u8) {
        let is_wiped = self.nodes.deep(look) + ROOM >= DEEPEST || self.nodes.floor(look) == Some(color);
        self.cleared((look, value), if is_wiped { FULL } else { cover })
    }

    fn cleared(&mut self, (look, value): (u32, u8), cover: u32) -> (u32, u8) {
        let Some(&node) = self.nodes.get(look) else { return (look, value) };
        if matches!((node.what, node.lean), (What::Art(_), None)) {
            return (look, value);
        }
        let (under, base) = self.cleared((node.under, node.base), cover);
        let is_covered = |old: u32| cover == FULL || self.letters.covers.get(cover).iter().zip(self.letters.covers.get(old)).all(|(new, old)| new.saturating_add(NEARLY) >= *old);
        match (node.what, node.lean) {
            (What::Ink(old), None) if is_covered(old) => (under, base),
            (_, None) => (self.nodes.id(Node { under, base, ..node }), value),
            _ => (self.nodes.id(Node { under, base, ..node }), base),
        }
    }

    fn behind(&mut self, paper: &Paper, at: usize, (look, old): (u32, u8), color: u8, is_drawn: impl Fn(usize) -> bool, ground: &mut dyn Ground) -> (u32, u8) {
        let floor = self.nodes.floor(look).unwrap_or(old);
        if floor == color || !self.nodes.soft(look) {
            return (look, old);
        }
        let is_gone = paper.around(at, 1).all(|at| is_drawn(at) || paper.get(ground, at) != floor);
        let is_erased = is_gone && most_common(paper.around(at, AROUND).filter(|&at| !is_drawn(at)).map(|at| paper.get(ground, at))) == Some(color);
        if is_erased { self.nodes.over((look, old), color) } else { (look, old) }
    }

    fn settle(&mut self, paper: &Paper, at: usize, color: u8, is_drawn: impl Fn(usize) -> bool, ground: &mut dyn Ground) {
        let place = paper.first + at;
        if self.looks.get(place).is_none_or(|look| self.nodes.get(*look).is_none()) {
            return;
        }
        let value = paper.get(ground, at);
        let mut after = |at: usize| if is_drawn(at) { color } else { paper.get(ground, at) };
        let (look, _) = self.settled(paper, at, value, Some(color), &mut after);
        if self.there(place, value) != look {
            self.put(place, value, look);
        }
    }

    fn joined(&mut self, cover: u32, color: u8, (look, old): (u32, u8), lean: Option<Lean>) -> (u32, (u32, u8), Option<Lean>) {
        let Some(&Node { what: What::Ink(other), value, under, base, lean: held }) = self.nodes.get(look) else { return (cover, (look, old), lean) };
        if value != color {
            return (cover, (look, old), lean);
        }
        let covers = &mut self.letters.covers;
        let both: Vec<u8> = covers.get(cover).iter().zip(covers.get(other)).map(|(one, other)| one.saturating_add(*other)).collect();
        let cover = if other == cover { cover } else { covers.id(&both) };
        if held.is_none() { (cover, (under, base), None) } else { (cover, (look, old), lean) }
    }

    fn split(&mut self, (look, value): (u32, u8), is_own: bool, parts: &[Option<(u32, u8)>; 2]) -> (u32, u8) {
        let mut under = (look, value);
        match self.nodes.get(look).copied() {
            Some(node) if node.lean.is_some() => {
                let (under, base) = self.split((node.under, node.base), is_own, parts);
                return (self.nodes.id(Node { under, base, ..node }), value);
            }
            Some(node) if is_own || !matches!(node.what, What::Ink(_)) => return under,
            None if !is_own => return under,
            _ => {}
        }
        for &(cover, surface) in parts.iter().flatten() {
            if !is_own || surface != value {
                under = (self.above(What::Ink(cover), surface, under, None), surface);
            }
        }
        under
    }

    fn is_shaded(&self, place: usize) -> bool {
        self.looks.get(place).and_then(|&look| self.nodes.get(look)).is_some_and(|node| matches!(node.what, What::Art(look) if self.arts.is_shade(parts_of(look).0)))
    }

    fn goes_with(&self, under: What, over: What) -> bool {
        let (What::Art(under), What::Art(over)) = (under, over) else { return false };
        let ((one, dot), (two, other)) = (parts_of(under), parts_of(over));
        dot == other && (self.arts.shaded(one, two) || self.arts.shaded(two, one))
    }

    fn above(&mut self, what: What, value: u8, (under, base): (u32, u8), lean: Option<Lean>) -> u32 {
        let (mut under, mut base) = (under, base);
        if let Some(node) = self.nodes.get(under) {
            if node.what == what && node.lean == lean || self.goes_with(node.what, what) {
                (under, base) = (node.under, node.base);
            } else if self.nodes.deep(under) >= DEEPEST {
                (under, base) = (SMOOTH, self.nodes.floor(under).unwrap_or(base));
            }
        }
        self.nodes.id(Node { what, value, under, base, lean })
    }

    pub fn said(&mut self, word: &Word, ground: &mut dyn Ground) {
        if let Some(search) = &mut self.search {
            search.note(word, ground);
        }
        self.say(word, ground);
    }

    fn say(&mut self, word: &Word, ground: &mut dyn Ground) {
        self.screen = ground.screen();
        if self.screen.is_text() {
            return;
        }
        match word {
            Word::Fill { to, color } => {
                let paper = self.paper(to.on);
                let is_grain = to.w * to.h == 1 && paper.beside(0, to.x, to.y).is_some_and(|at| self.grain(&paper, at, *color, ground));
                if is_grain {
                } else if self.arts.has_marks() && to.w * to.h <= mark::SMALL {
                    let places: Vec<(i32, i32)> = (0..to.w * to.h).map(|n| (to.x + n % to.w, to.y + n / to.w)).collect();
                    self.piece(&paper, &places, *color, ground);
                } else {
                    paper.each(to, |at, _| self.put(paper.first + at, *color, FLAT));
                }
            }
            Word::Image { to, px, key } => self.image(to, px, *key, ground),
            Word::Mask { to, bits, color, back, code } => self.mask(to, bits, *color, *back, *code, ground),
            Word::Line { on, ends, color, dots } => self.line(*on, *ends, *color, dots, ground),
            Word::Copy { from, fx, fy, to, key } => self.copy(*from, (*fx, *fy), to, *key, ground),
            Word::Recolour { to, map } => self.recolour(to, map, ground),
            Word::Palette { first, rgb } if self.screen.kind == Kind::Bytes => {
                let from = *first as usize * 3;
                for (n, value) in rgb.iter().enumerate() {
                    self.colours[(from + n) % 768] = value & 63;
                }
                self.look_at_colours();
            }
            _ => {}
        }
        if self.nodes.len() > MOST_NODES && self.search.is_none() {
            self.sweep();
        }
    }

    fn paper(&self, on: u16) -> Paper {
        Paper::of(self.screen, on)
    }

    pub fn grabbed(&mut self, area: &Area, px: &[u8]) {
        if let Some(search) = &mut self.search {
            search.note_grab(area, px, self.screen);
        }
        self.grab(area, px);
    }

    fn grab(&mut self, area: &Area, px: &[u8]) {
        let mut looks = vec![SMOOTH; px.len()];
        let paper = self.paper(area.on);
        paper.each(area, |at, n| looks[n] = self.there(paper.first + at, px[n]));
        if looks.iter().all(|look| *look == SMOOTH) {
            return;
        }
        let sum = quick(area.w as usize, area.h as usize, px);
        self.grabs.retain(|grab| (grab.area, grab.sum) != (*area, sum));
        self.grabs.push_back(Grab { area: *area, sum, px: px.to_vec(), looks });
        let equal = |grab: &Grab| (grab.area.w, grab.area.h) == (area.w, area.h);
        if self.grabs.iter().filter(|grab| equal(grab)).count() > OF_ONE_SIZE {
            let oldest = self.grabs.iter().position(equal);
            oldest.and_then(|which| self.grabs.remove(which));
        }
        if self.grabs.len() > GRABS {
            self.grabs.pop_front();
        }
    }

    fn look_at_colours(&mut self) {
        let light = |all: &[u8]| all.iter().map(|&part| part as u32).sum::<u32>();
        let now = light(&self.colours);
        if now >= BRIGHT || now as f32 >= light(&self.bright) as f32 * DARKER {
            self.bright.copy_from_slice(&self.colours);
        }
    }

    fn image(&mut self, to: &Area, px: &[u8], key: Option<u8>, ground: &mut dyn Ground) {
        let (w, h) = (to.w as usize, to.h as usize);
        let sum = quick(w, h, px);
        let paper = self.paper(to.on);
        let same = |grab: &Grab| {
            let size = (grab.area.w, grab.area.h) == (to.w, to.h);
            size && grab.sum == sum && grab.px == px || grab.area == *to && key.is_some() && grab.px.iter().zip(px).all(|(old, new)| old == new || Some(*new) == key)
        };
        if let Some(which) = self.grabs.iter().rposition(same) {
            let grab = std::mem::take(&mut self.grabs[which].looks);
            paper.each(to, |at, n| {
                if Some(px[n]) != key {
                    self.put(paper.first + at, px[n], grab[n]);
                }
            });
            self.grabs[which].looks = grab;
            self.tally.iter_mut().for_each(|tally| tally.returned += 1);
            return;
        }
        let found = self.arts.find((w, h), px, key, sum, &self.bright).or_else(|| self.arts.part((to.x, to.y), (w, h), px, sum));
        if found.is_none() && self.part_of_grabbed(to, px, key) {
            self.tally.iter_mut().for_each(|tally| tally.returned += 1);
            return;
        }
        if let Some(tally) = &mut self.tally {
            let told = found.map_or_else(|| format!("{w}x{h}"), |found| self.arts.name(found.using).to_string());
            let list = if found.is_some() { &mut tally.redone } else { &mut tally.plain };
            list.entry(sum).or_insert((told, 0)).1 += 1;
        }
        match found {
            None => paper.each(to, |at, n| {
                if Some(px[n]) != key {
                    self.put(paper.first + at, px[n], SMOOTH);
                }
            }),
            Some(found) => self.redone(&paper, to, px, key, found, ground),
        }
    }

    fn part_of_grabbed(&mut self, to: &Area, px: &[u8], key: Option<u8>) -> bool {
        let within = |grab: &Grab| {
            let (old, across) = (&grab.area, grab.area.w as usize);
            let inside = old.on == to.on && old.x <= to.x && old.y <= to.y && old.x + old.w >= to.x + to.w && old.y + old.h >= to.y + to.h;
            let first = (to.y - old.y) as usize * across + (to.x - old.x) as usize;
            let mut rows = px.chunks_exact(to.w as usize).enumerate();
            let equal = inside && rows.all(|(y, row)| row.iter().zip(&grab.px[first + y * across..]).all(|(new, old)| old == new || Some(*new) == key));
            equal.then_some((first, across))
        };
        let Some((which, (first, across))) = self.grabs.iter().enumerate().rev().find_map(|(n, grab)| Some((n, within(grab)?))) else {
            return false;
        };
        let looks = std::mem::take(&mut self.grabs[which].looks);
        let wide = to.w as usize;
        let paper = self.paper(to.on);
        paper.each(to, |at, n| {
            if Some(px[n]) != key {
                self.put(paper.first + at, px[n], looks[first + n / wide * across + n % wide]);
            }
        });
        self.grabs[which].looks = looks;
        true
    }

    fn redone(&mut self, paper: &Paper, to: &Area, px: &[u8], key: Option<u8>, found: Found, ground: &mut dyn Ground) {
        let (w, h) = self.arts.size(found.using);
        let shade = self.arts.is_shade(found.using);
        let sheet = self.arts.own(found.using);
        paper.each(to, |at, n| {
            let drawn = Some(px[n]) != key;
            let (x, y) = (n % to.w as usize, n / to.w as usize);
            let dot = found.dot(w, h, x, y).filter(|&dot| sheet.as_ref().is_none_or(|(all, which)| all[*which].dots[dot] == px[n]));
            let state = dot.map_or(EMPTY, |dot| self.arts.state(found.using, dot));
            let look = ART | (found.using as u32) << 16 | dot.unwrap_or(0) as u32;
            let place = paper.first + at;
            if drawn && state == SOLID && !shade {
                return self.put(place, px[n], look);
            }
            if key.is_none() {
                return self.put(place, px[n], SMOOTH);
            }
            if dot.is_none() || !drawn && state == EMPTY && !self.is_shaded(place) {
                return;
            }
            let value = paper.get(ground, at);
            let mut after = |at: usize| paper.within(to, at).map(|n| px[n]).filter(|value| Some(*value) != key).unwrap_or_else(|| paper.get(ground, at));
            let under = self.settled(paper, at, value, None, &mut after);
            if drawn {
                let look = self.above(What::Art(look), px[n], under, None);
                return self.put(place, px[n], look);
            }
            let lean = match self.nodes.get(under.0) {
                Some(node) if self.goes_with(node.what, What::Art(look)) => Some(node.lean),
                _ if state == EMPTY => None,
                _ => leaning(n, to.w, to.h, |n| Some(px[n]).filter(|value| Some(*value) != key)).map(Some),
            };
            if let Some(lean) = lean {
                let look = self.above(What::Art(look), lean.map_or(value, |lean| lean.value), under, lean);
                self.put(place, value, look);
            }
        });
    }

    fn mask(&mut self, to: &Area, bits: &[u8], color: u8, back: Option<u8>, code: Option<i32>, ground: &mut dyn Ground) {
        let (size, paper) = ((to.w as usize, to.h as usize), self.paper(to.on));
        if back.is_none() && code.is_none() {
            if let Some(found) = self.arts.shade(size, bits, color) {
                let px: Vec<u8> = bits.iter().map(|&bit| if bit != 0 { color } else { !color }).collect();
                return self.redone(&paper, to, &px, Some(!color), found, ground);
            }
        }
        let shape = self.letters.shape((to.w, to.h), bits, code, || self.arts.letter(size, bits));
        if let Some(tally) = &mut self.tally {
            if bits.iter().any(|&bit| bit != 0) {
                let list = if shape.lettered { &mut tally.letters } else { &mut tally.shapes };
                *list.entry(format!("{}x{} {}", to.w, to.h, code.map_or("no number".to_string(), |code| code.to_string()))).or_default() += 1;
            }
        }
        let covers = shape.covers;
        paper.each(to, |at, n| {
            let (drawn, cover) = (bits[n] != 0, covers[n]);
            let place = paper.first + at;
            if !drawn && cover == NOTHING {
                match back {
                    Some(back) => self.put(place, back, FLAT),
                    None => self.settle(&paper, at, color, |at| paper.within(to, at).is_some_and(|n| bits[n] != 0), ground),
                }
                return;
            }
            if drawn && cover == FULL {
                return self.put(place, color, FLAT);
            }
            let value = paper.get(ground, at);
            let under = match back {
                Some(back) => (FLAT, back),
                None => {
                    let mut after = |at: usize| if paper.within(to, at).is_some_and(|n| bits[n] != 0) { color } else { paper.get(ground, at) };
                    let old = self.settled(&paper, at, value, Some(color), &mut after);
                    if drawn { self.bare(old, cover, color) } else { old }
                }
            };
            let lean = if drawn { None } else { leaning(n, to.w, to.h, |n| (bits[n] != 0).then_some(color)) };
            if !drawn && lean.is_none() {
                return;
            }
            let own = if drawn { color } else { back.unwrap_or(value) };
            let under = self.behind(&paper, at, under, own, |at| paper.within(to, at).is_some_and(|n| bits[n] != 0), ground);
            let look = self.above(What::Ink(cover), color, under, lean);
            self.put(place, own, look);
        });
    }

    fn line(&mut self, on: u16, ends: [i32; 4], color: u8, dots: &[(i32, i32)], ground: &mut dyn Ground) {
        let set: std::collections::HashSet<(i32, i32)> = dots.iter().copied().collect();
        let paper = self.paper(on);
        if ends[0] == ends[2] || ends[1] == ends[3] {
            if self.arts.has_marks() && dots.len() <= mark::SMALL as usize {
                return self.piece(&paper, dots, color, ground);
            }
            for &(x, y) in &set {
                if let Some(at) = paper.beside(0, x, y) {
                    self.put(paper.first + at, color, FLAT);
                }
            }
            return;
        }
        let stroke = Stroke::new(ends, self.zoom);
        let mut near: Vec<(i32, i32, Option<Lean>)> = set.iter().map(|&(x, y)| (x, y, None)).collect();
        let mut met = set.clone();
        for &(dx, dy) in &BESIDE {
            for &(x, y) in dots {
                if met.insert((x + dx, y + dy)) {
                    near.push((x + dx, y + dy, Some(Lean { dx: -dx as i8, dy: -dy as i8, value: color })));
                }
            }
        }
        let is_drawn = |at: usize| set.contains(&(at as i32 % paper.wide, at as i32 / paper.wide));
        for (x, y, lean) in near {
            let Some(at) = paper.beside(0, x, y) else { continue };
            let id = self.letters.covers.id(&stroke.cover(x, y));
            if id == NOTHING && lean.is_some() {
                self.settle(&paper, at, color, is_drawn, ground);
                continue;
            }
            let value = paper.get(ground, at);
            let mut after = |at: usize| if is_drawn(at) { color } else { paper.get(ground, at) };
            let old = self.settled(&paper, at, value, Some(color), &mut after);
            let is_own = lean.is_none();
            let own = if is_own { color } else { value };
            let surfaces = stroke.sides.map(|side| surface(&paper, at, side, ground));
            if is_own && surfaces == [Some(color); 2] {
                self.put(paper.first + at, color, FLAT);
                continue;
            }
            let (id, mut under, lean) = self.joined(id, color, old, lean);
            if is_own {
                under = self.bare(under, id, color);
            }
            let ground_look = self.nodes.lowest(under.0);
            let is_plain = ground_look == FLAT || ground_look == SMOOTH && under.0 != old.0;
            under = self.behind(&paper, at, under, own, is_drawn, ground);
            let parts = [0, 1].map(|side| {
                let (dx, dy) = stroke.sides[side];
                let surface = surfaces[side].filter(|value| is_own || side == stroke.side_of(x, y) && *value == own)?;
                let there = paper.beside(at, dx, dy).map_or(SMOOTH, |at| self.there(paper.first + at, surface));
                let is_known = is_plain || there != SMOOTH && !self.nodes.is_art(there);
                is_known.then(|| (self.letters.covers.id(&stroke.beside(x, y, side)), surface))
            });
            if !is_own || old != (FLAT, color) {
                under = self.split(under, is_own, &parts);
            }
            let look = self.above(What::Ink(id), color, under, lean);
            self.put(paper.first + at, own, look);
        }
    }

    fn copy(&mut self, from: u16, (fx, fy): (i32, i32), to: &Area, key: Option<u8>, ground: &mut dyn Ground) {
        let source = Area { on: from, x: fx, y: fy, w: to.w, h: to.h };
        let (old, new) = (self.paper(from), self.paper(to.on));
        let there = old.all(&source, ground);
        let mut taken = std::mem::take(&mut self.taken);
        taken.clear();
        taken.resize((to.w * to.h) as usize, None);
        old.each(&source, |at, n| {
            if Some(there[n]) != key {
                taken[n] = Some((there[n], self.there(old.first + at, there[n])));
            }
        });
        new.each(to, |at, n| {
            if let Some((value, look)) = taken[n] {
                self.put(new.first + at, value, look);
            }
        });
        self.taken = taken;
    }

    fn recolour(&mut self, to: &Area, map: &[u8], ground: &mut dyn Ground) {
        let mut done: HashMap<u32, u32> = HashMap::new();
        let paper = self.paper(to.on);
        let there = paper.all(to, ground);
        paper.each(to, |at, n| {
            let look = self.there(paper.first + at, there[n]);
            let look = self.moved(look, map, &mut done);
            self.put(paper.first + at, map[there[n] as usize], look);
        });
    }

    fn moved(&mut self, look: u32, map: &[u8], done: &mut HashMap<u32, u32>) -> u32 {
        if look == SMOOTH || look == FLAT {
            return look;
        }
        if let Some(&new) = done.get(&look) {
            return new;
        }
        let art = |arts: &mut Arts, look: u32| ART | (arts.moved(parts_of(look).0, map) as u32) << 16 | look & 0xFFFF;
        let new = match self.nodes.get(look).copied() {
            None => art(&mut self.arts, look),
            Some(node) => {
                let under = self.moved(node.under, map, done);
                let what = if let What::Art(look) = node.what { What::Art(art(&mut self.arts, look)) } else { node.what };
                let lean = node.lean.map(|lean| Lean { value: map[lean.value as usize], ..lean });
                self.nodes.id(Node { what, value: map[node.value as usize], under, base: map[node.base as usize], lean })
            }
        };
        done.insert(look, new);
        new
    }

    fn sweep(&mut self) {
        let old = std::mem::take(&mut self.nodes);
        let mut done = HashMap::new();
        let grabs = self.grabs.iter_mut().flat_map(|grab| grab.looks.iter_mut());
        let lately = self.lately.iter_mut().map(|one| &mut one.2);
        for look in self.looks.iter_mut().chain(grabs).chain(lately) {
            *look = self.nodes.adopt(&old, *look, &mut done);
        }
        self.shown.look.fill(u32::MAX >> 1);
        self.shown.touched.fill(true);
    }

    pub fn picture(&mut self, seen: &Seen) -> Option<&Picture> {
        self.screen = seen.screen;
        let visible = self.page_of(seen)?;
        if std::mem::replace(&mut self.visible, visible) != visible {
            self.shown.touched.fill(true);
        }
        let wide = ROW * self.zoom;
        if self.picture.pixels.len() != wide * ROWS * self.zoom {
            self.picture = Picture { width: wide, height: ROWS * self.zoom, pixels: vec![0; wide * ROWS * self.zoom] };
            self.shown.fresh = true;
        }
        let other = self.recoloured(seen.colours);
        let mut dots = std::mem::take(&mut self.shown.under);
        dots.clear();
        dots.extend_from_slice(seen.dots);
        let pointer = self.pointer(&dots).or_else(|| self.lost_pointer(&dots));
        self.each_of(&pointer, |sharp, _, at, dot| {
            if dot.is_some() {
                dots[at] = sharp.guard[visible + at];
            }
        });
        self.watch_over(&dots);
        self.notice(&dots);
        if let Some(other) = other {
            self.reach(&other);
        }
        self.refine();
        for one in [self.shown.pointer, pointer] {
            self.each_of(&one, |sharp, _, at, _| sharp.shown.repaint(at));
        }
        self.shown.pointer = pointer;
        match self.zoom {
            2 => self.paint_all::<2>(&dots),
            4 => self.paint_all::<4>(&dots),
            _ => self.paint_all::<8>(&dots),
        }
        self.shown.under = dots;
        self.shown.fresh = false;
        Some(&self.picture)
    }

    fn page_of(&self, seen: &Seen) -> Option<usize> {
        let paper = Paper::of(seen.screen, seen.screen.start);
        if seen.screen.is_text() || (paper.wide, paper.high) != (WIDE, HIGH) {
            return None;
        }
        let visible = if paper.base.is_some() { LINEAR + seen.page * seen.screen.dots_a_byte() } else { VISIBLE };
        (visible + DOTS <= STORE).then_some(visible)
    }

    pub fn take(&mut self) -> Picture {
        std::mem::take(&mut self.picture)
    }

    pub fn give_back(&mut self, picture: Picture) {
        self.picture = picture;
    }

    fn recoloured(&mut self, colours: &[u8]) -> Option<[bool; 256]> {
        let fresh = self.shown.fresh;
        if !fresh && self.shown.colours == colours {
            return None;
        }
        let mut other = [fresh; 256];
        other.iter_mut().zip(self.shown.colours.chunks_exact(3).zip(colours.chunks_exact(3))).for_each(|(other, (old, new))| *other |= old != new);
        self.colours.copy_from_slice(colours);
        self.look_at_colours();
        if self.arts.follow(colours) {
            other = [true; 256];
        }
        self.shown.colours.copy_from_slice(colours);
        let full = |part: u8| ((part & 63) << 2 | (part & 63) >> 4) as u32;
        self.shown.table = colours.chunks_exact(3).map(|c| 0xFF00_0000 | full(c[0]) << 16 | full(c[1]) << 8 | full(c[2])).collect();
        Some(other)
    }

    fn reach(&mut self, other: &[bool; 256]) {
        if other.iter().filter(|one| **one).count() > MANY {
            return (0..DOTS).for_each(|at| self.shown.repaint(at));
        }
        self.shown.moved.iter_mut().zip(self.smooth.base()).for_each(|(moved, &base)| *moved = *moved & 1 | (other[base as usize] as u8) << 1);
        self.spread_moved(0..ROWS);
        for at in 0..DOTS {
            if self.is_reached(at, other) {
                self.shown.repaint(at);
            }
        }
    }

    fn is_reached(&self, at: usize, other: &[bool; 256]) -> bool {
        let (mut look, mut value) = (self.shown.look[at], self.shown.value[at]);
        while let Some(node) = self.nodes.get(look) {
            let own = if let What::Art(look) = node.what { self.arts.uses(parts_of(look).0, other) } else { other[node.value as usize] };
            if own {
                return true;
            }
            (look, value) = (node.under, node.base);
        }
        match look {
            SMOOTH => self.shown.near[at] & 2 != 0,
            FLAT => other[value as usize],
            _ => self.arts.uses(parts_of(look).0, other),
        }
    }

    fn spread_moved(&mut self, rows: std::ops::Range<usize>) {
        let shown = &mut self.shown;
        for _ in 0..self.smooth.steps() {
            spread(&shown.moved, &mut shown.near, rows.clone());
            std::mem::swap(&mut shown.moved, &mut shown.near);
        }
        std::mem::swap(&mut shown.moved, &mut shown.near);
    }

    fn refine(&mut self) {
        let Some(first) = self.shown.rows.iter().position(|row| *row) else { return };
        let last = self.shown.rows.iter().rposition(|row| *row).unwrap_or(first);
        self.spread_moved(first..last + 1);
        let mut any = false;
        let wanted = self.smooth.want();
        wanted.fill(0);
        for at in first * ROW..(last + 1) * ROW {
            let flags = self.shown.flags[at];
            if (self.shown.near[at] & 1 != 0 || flags & SOFTER != 0) && self.nodes.soft(self.shown.look[at]) {
                wanted[at] = 1;
                self.shown.flags[at] = flags | REPAINT;
                any = true;
            }
        }
        if any {
            self.smooth.make(first..last + 1);
        }
        self.shown.moved.fill(0);
    }

    fn pointer(&self, dots: &[u8]) -> Option<(Pointer, i32, i32)> {
        if !self.arts.points() {
            return None;
        }
        let guard = &self.guard[self.visible..self.visible + DOTS];
        let (mut left, mut top, mut right, mut bottom) = (ROW, ROWS, 0, 0);
        for (y, (own, said)) in dots.chunks_exact(ROW).zip(guard.chunks_exact(ROW)).enumerate() {
            if own != said {
                let odd = |x: &usize| own[*x] != said[*x];
                (left, right) = (left.min((0..ROW).find(odd).unwrap_or(ROW)), right.max((0..ROW).rfind(odd).map_or(0, |x| x + 1)));
                (top, bottom) = (top.min(y), y + 1);
            }
        }
        if right <= left {
            return None;
        }
        self.arts.pointer([left, top, right, bottom], |pointer, x, y| {
            let is_cut_open = self.arts.dots(pointer).contains(&Some(OPPOSITE));
            let (mut own, mut seen) = (0, 0);
            let fits = self.arts.dots(pointer).iter().enumerate().all(|(n, dot)| {
                let Some(at) = beside(0, x + n as i32 % pointer.w, y + n as i32 / pointer.w) else { return true };
                let is_there = dots[at] == pointed(*dot, guard[at]);
                (own, seen) = (own + dot.is_some() as usize, seen + (dot.is_some() && is_there) as usize);
                is_there || is_cut_open && dots[at] == guard[at]
            });
            fits && seen * LEAST_POINTED.1 >= own * LEAST_POINTED.0
        })
    }

    fn each_of(&mut self, pointer: &Option<(Pointer, i32, i32)>, mut see: impl FnMut(&mut Sharp, usize, usize, Option<u8>)) {
        let Some((pointer, x, y)) = pointer else { return };
        for n in 0..(pointer.w * pointer.h) as usize {
            if let Some(at) = beside(0, x + n as i32 % pointer.w, y + n as i32 / pointer.w) {
                let dot = self.arts.dots(pointer)[n];
                see(self, n, at, dot);
            }
        }
    }

    fn paint_all<const Z: usize>(&mut self, dots: &[u8]) {
        let mut pixels = std::mem::take(&mut self.picture.pixels);
        let wide = ROW * Z;
        let first = |at: usize| (at / ROW * wide + at % ROW) * Z;
        for y in 0..ROWS {
            if !self.shown.rows[y] {
                continue;
            }
            for at in y * ROW..(y + 1) * ROW {
                if self.shown.flags[at] & REPAINT == 0 {
                    continue;
                }
                let look = self.shown.look[at];
                self.ready(look);
                self.paint::<Z>(&mut pixels[first(at)..], wide, at, look, self.shown.value[at], dots);
            }
        }
        if let Some((pointer, ..)) = self.shown.pointer {
            let mut beneath = Vec::new();
            self.each_of(&self.shown.pointer.clone(), |sharp, _, at, dot| {
                if dot == Some(OPPOSITE) {
                    beneath.push(sharp.beneath_ink(sharp.visible + at));
                }
            });
            let often = |value: &u8| beneath.iter().filter(|one| *one == value).count() * SELDOM >= beneath.len();
            let darkest = beneath.iter().copied().filter(often).min_by_key(|value| self.shown.table[(value ^ POINTED) as usize].to_le_bytes()[..3].iter().map(|&part| part as u32).sum::<u32>());
            let rim = darkest.or_else(|| most_common(beneath.iter().copied())).map(|value| [value ^ POINTED, POINTED].map(|value| self.shown.table[value as usize]));
            self.each_of(&self.shown.pointer.clone(), |sharp, n, at, _| sharp.arts.point::<Z>(&pointer, n, &mut pixels[first(at)..], wide, rim));
        }
        self.picture.pixels = pixels;
    }

    fn ready(&mut self, look: u32) {
        let mut look = look;
        loop {
            let art = match self.nodes.get(look) {
                None => {
                    if look & ART != 0 {
                        self.arts.ready(parts_of(look).0);
                    }
                    return;
                }
                Some(Node { what, under, .. }) => {
                    look = *under;
                    if let What::Art(art) = what { Some(*art) } else { None }
                }
            };
            if let Some(art) = art {
                self.arts.ready(parts_of(art).0);
            }
        }
    }

    fn notice(&mut self, dots: &[u8]) {
        let fresh = self.shown.fresh;
        for y in 0..ROWS {
            let row = y * ROW..(y + 1) * ROW;
            if self.shown.rows[y] {
                self.shown.flags[row.clone()].fill(0);
            }
            self.shown.touched[y] |= fresh || dots[row.clone()] != self.shown.value[row];
        }
        self.shown.rows.fill(false);
        for y in 0..ROWS {
            if !self.shown.touched[y.saturating_sub(FAR)..(y + FAR + 1).min(ROWS)].contains(&true) {
                continue;
            }
            self.shown.rows[y.saturating_sub(FAR)..(y + FAR + 1).min(ROWS)].fill(true);
            for at in y * ROW..(y + 1) * ROW {
                let value = dots[at];
                let look = self.there(self.visible + at, value);
                let (state, base) = match self.nodes.get(look) {
                    None => (0, value),
                    Some(_) => (self.nodes.state(look, |lean| beside(at, lean.dx as i32, lean.dy as i32).is_some_and(|at| dots[at] == lean.value)), self.nodes.floor(look).unwrap_or(value)),
                };
                let shown = &mut self.shown;
                if fresh || self.smooth.base()[at] != base {
                    self.smooth.set(at, base);
                    shown.moved[at] = 1;
                }
                if fresh || shown.look[at] != look || shown.value[at] != value || shown.state[at] != state {
                    if self.nodes.soft(look) && !self.nodes.soft(shown.look[at]) {
                        shown.flags[at] |= SOFTER;
                    }
                    (shown.look[at], shown.value[at], shown.state[at]) = (look, value, state);
                    shown.flags[at] |= REPAINT;
                }
            }
        }
        self.shown.touched.fill(false);
    }

    fn paint<const Z: usize>(&self, out: &mut [u32], wide: usize, at: usize, look: u32, value: u8, dots: &[u8]) {
        let table = &self.shown.table;
        if look == SMOOTH {
            let block = self.smooth.block(at);
            for row in 0..Z {
                out[row * wide..][..Z].iter_mut().zip(&block[row * Z..][..Z]).for_each(|(to, &index)| *to = table[index as usize]);
            }
            return;
        }
        if look == FLAT {
            return (0..Z).for_each(|row| out[row * wide..][..Z].fill(table[value as usize]));
        }
        let Some(node) = self.nodes.get(look) else {
            return self.arts.paint::<Z>(out, wide, parts_of(look), value, |_, new| new);
        };
        self.paint::<Z>(out, wide, at, node.under, node.base, dots);
        if node.lean.is_some_and(|lean| beside(at, lean.dx as i32, lean.dy as i32).map_or(true, |at| dots[at] != lean.value)) {
            return;
        }
        match node.what {
            What::Ink(cover) => {
                let (cover, ink) = (self.letters.covers.get(cover), table[node.value as usize]);
                for row in 0..Z {
                    out[row * wide..][..Z].iter_mut().zip(&cover[row * Z..][..Z]).for_each(|(to, &much)| *to = mix(*to, ink, much as u32));
                }
            }
            What::Art(look) if self.arts.is_shade(parts_of(look).0) => {
                let ink = table[node.value as usize];
                self.arts.paint::<Z>(out, wide, parts_of(look), node.value, |old, new| mix(old, ink, new >> 24));
            }
            What::Art(look) => self.arts.paint::<Z>(out, wide, parts_of(look), node.value, |old, new| mix(old, new, new >> 24)),
        }
    }

    pub fn sharp_dots(&self) -> impl Iterator<Item = (usize, u8)> + '_ {
        (0..DOTS).filter(|&at| self.shown.look[at] != SMOOTH && !self.is_pointed(at)).map(|at| (at, self.guard[self.visible + at]))
    }

    pub fn shown_arts(&self) -> String {
        let mut many: BTreeMap<&str, usize> = BTreeMap::new();
        for look in self.shown.look.iter().filter(|look| **look & ART != 0) {
            *many.entry(self.arts.name(parts_of(*look).0)).or_default() += 1;
        }
        many.iter().map(|(name, many)| format!("{name} x{many}")).collect::<Vec<_>>().join(" ")
    }

    fn beneath_ink(&self, place: usize) -> u8 {
        let value = self.guard[place];
        let look = self.there(place, value);
        if self.nodes.is_art(look) { value } else { self.nodes.floor(look).unwrap_or(value) }
    }

    fn is_pointed(&self, at: usize) -> bool {
        let Some((pointer, x, y)) = self.shown.pointer else { return false };
        let (x, y) = (at as i32 % WIDE - x, at as i32 / WIDE - y);
        (0..pointer.w).contains(&x) && (0..pointer.h).contains(&y) && self.arts.dots(&pointer)[(y * pointer.w + x) as usize].is_some()
    }

    pub fn kinds(&self) -> [usize; 4] {
        let mut kinds = [0; 4];
        for &look in &self.shown.look {
            let which = match look {
                SMOOTH => 0,
                FLAT => 1,
                _ if look & ART != 0 => 2,
                _ => 3,
            };
            kinds[which] += 1;
        }
        kinds
    }

    pub fn sizes(&self) -> (usize, usize, usize) {
        (self.nodes.len(), self.grabs.len(), self.arts.many())
    }
}
