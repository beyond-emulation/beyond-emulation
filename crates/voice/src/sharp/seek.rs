use super::art::{seed, step, Arts, Pointer, EMPTY, OPPOSITE, POINTED, SOLID};
use super::looks::{Node, What, ART, FLAT, SMOOTH};
use super::lying::{lying, Lying};
use super::sheets::{Figure, Ground as Bare, Labels, Orders, Sheets, Ways, REACH};
use super::{most_common, parts_of, pointed, Grab, Paper, Sharp, BESIDE, FAR, HIGH, ROW, ROWS, WIDE};
use crate::screen::{Kind, Screen};
use crate::stage::in_planes;
use crate::words::{Area, Ground, Word, DOTS, SCREEN};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::thread::JoinHandle;
use std::time::Instant;

const DEEPEST: usize = 3;
const ALL_AROUND: usize = 2;
const MOST_FITTING: usize = 12;
const LEAST_SEEN: usize = 4;
const MOST_ODD: usize = 24;
const STRAIGHT: usize = 8;
const LINE: usize = 6;
const LEAST_TURNED: usize = 3;
const LEAST_BUSY: usize = 24;
const SLACK: usize = 6;
const BESIDE_A_LINE: usize = 3;
const MOST_LINES: usize = 8;
const THICKEST: usize = 3;
const MOST_COVERED: (usize, usize) = (7, 8);
const WATCHED: u32 = 120;
const AGAIN: u32 = 4;
const ACROSS: u8 = 1;
const DOWN: u8 = 2;
const LEAST_INK: usize = 6;
const PAGES: usize = 0x1_0000;
const PARAGRAPH: usize = 16;
const PART: usize = 8;
const MARKS: usize = 96;
const LEAST_ALIKE: usize = 4;
const MOST_COPIES: usize = 3;
const WIDER: i32 = 4;

type Size = (usize, usize);

pub struct There<'a> {
    pub ram: &'a [u8],
    pub picture: &'a [u8],
    pub screen: Screen,
    pub page: usize,
    pub colours: &'a [u8],
    pub is_first: bool,
}

#[derive(Clone)]
struct Turned {
    first: (usize, usize),
    size: Size,
    map: Vec<u8>,
}

#[derive(Clone, Default)]
struct Meaning {
    ground: Vec<u8>,
    figures: Vec<(usize, u8)>,
    turned: Option<Turned>,
    odd: Vec<usize>,
}

#[derive(Clone)]
struct Spot {
    x: usize,
    y: usize,
    size: Size,
    meaning: Meaning,
    covered: Vec<usize>,
}

struct Letter {
    x: usize,
    y: usize,
    size: Size,
    bits: Vec<u8>,
    color: u8,
    back: u8,
}

struct Page {
    on: u16,
    dots: Vec<u8>,
    pointer: Vec<bool>,
    lines: Vec<u8>,
    spots: Vec<Spot>,
    boxed: Vec<bool>,
    letters: Vec<Letter>,
    flat: Vec<bool>,
    lying: Lying,
}

#[derive(Default)]
pub struct Known {
    sheets: Sheets,
    orders: Vec<(Size, Orders, HashMap<u64, Vec<Vec<u8>>>)>,
}

#[derive(Clone, Default)]
pub struct Told {
    pub spots: usize,
    pub figures: usize,
    pub letters: usize,
    pub parts: usize,
    pub grounds: usize,
    pub known_figures: usize,
    pub late: usize,
    pub times: [f64; 3],
}

struct Seeker<'a> {
    arts: &'a Arts,
    known: &'a Known,
    more: Vec<Bare>,
}

struct Order {
    arts: Arts,
    known: Option<Known>,
    ways: Ways,
    is_read: bool,
    ram: Vec<u8>,
    picture: Vec<u8>,
    screen: Screen,
    page: usize,
}

struct Sought {
    known: Known,
    pages: Vec<Page>,
    ram: Vec<u8>,
    picture: Vec<u8>,
    screen: Screen,
    told: Told,
}

enum Late {
    Word(Word, Noted),
    Grab(Area, Vec<u8>, Screen),
}

pub struct Search {
    work: JoinHandle<Sought>,
    is_first: bool,
    before: (Vec<u32>, Vec<u8>, VecDeque<Grab>),
    late: Vec<Late>,
}

struct Noted {
    screen: Screen,
    dots: HashMap<(u16, usize), u8>,
    bytes: HashMap<usize, u8>,
}

struct Noting<'a> {
    ground: &'a mut dyn Ground,
    noted: Noted,
}

impl Ground for Noted {
    fn get(&mut self, on: u16, at: usize) -> u8 {
        self.dots.get(&(on, at)).copied().unwrap_or_default()
    }

    fn put(&mut self, _on: u16, _at: usize, _color: u8) {}

    fn screen(&mut self) -> Screen {
        self.screen
    }

    fn peek(&mut self, at: usize) -> u8 {
        self.bytes.get(&at).copied().unwrap_or_default()
    }
}

impl Ground for Noting<'_> {
    fn get(&mut self, on: u16, at: usize) -> u8 {
        let value = self.ground.get(on, at);
        self.noted.dots.insert((on, at), value);
        value
    }

    fn put(&mut self, _on: u16, _at: usize, _color: u8) {}

    fn screen(&mut self) -> Screen {
        self.noted.screen
    }

    fn peek(&mut self, at: usize) -> u8 {
        let value = self.ground.peek(at);
        self.noted.bytes.insert(at, value);
        value
    }
}

fn areas_of(word: &Word) -> Vec<Area> {
    let wider = |area: &Area| Area { x: area.x - WIDER, y: area.y - WIDER, w: area.w + 2 * WIDER, h: area.h + 2 * WIDER, ..*area };
    match word {
        Word::Image { to, .. } | Word::Mask { to, .. } | Word::Recolour { to, .. } => vec![wider(to)],
        Word::Copy { from, fx, fy, to, .. } => vec![Area { on: *from, x: *fx, y: *fy, w: to.w, h: to.h }],
        Word::Line { on, dots, .. } => dots.iter().map(|&(x, y)| wider(&Area { on: *on, x, y, w: 1, h: 1 })).collect(),
        _ => Vec::new(),
    }
}

impl Search {
    pub fn note(&mut self, word: &Word, ground: &mut dyn Ground) {
        let screen = ground.screen();
        let mut noting = Noting { ground, noted: Noted { screen, dots: HashMap::new(), bytes: HashMap::new() } };
        if !screen.is_text() {
            for area in areas_of(word) {
                Paper::of(screen, area.on).all(&area, &mut noting);
            }
        }
        self.late.push(Late::Word(word.clone(), noting.noted));
    }

    pub fn note_grab(&mut self, area: &Area, px: &[u8], screen: Screen) {
        self.late.push(Late::Grab(*area, px.to_vec(), screen));
    }
}

struct Scratch {
    screen: Screen,
    store: Vec<u8>,
    ram: Vec<u8>,
}

impl Ground for Scratch {
    fn get(&mut self, on: u16, at: usize) -> u8 {
        if on == SCREEN { self.store[in_planes(at)] } else { self.ram.get(on as usize * PARAGRAPH + at).copied().unwrap_or_default() }
    }

    fn put(&mut self, on: u16, at: usize, color: u8) {
        if on == SCREEN {
            self.store[in_planes(at)] = color;
        } else if let Some(there) = self.ram.get_mut(on as usize * PARAGRAPH + at) {
            *there = color;
        }
    }

    fn screen(&mut self) -> Screen {
        self.screen
    }

    fn peek(&mut self, at: usize) -> u8 {
        self.store[at]
    }

    fn poke(&mut self, at: usize, value: u8) {
        self.store[at] = value;
    }
}

fn dots_in((x, y): (usize, usize), (w, h): Size) -> impl Iterator<Item = usize> {
    (y..y + h).flat_map(move |y| y * ROW + x..y * ROW + x + w)
}

fn said(sharp: &mut Sharp, word: Word, scratch: &mut Scratch) {
    sharp.say(&word, scratch);
    word.draw(scratch);
}

impl Known {
    fn new(arts: &Arts) -> Known {
        let mut all: BTreeMap<Size, HashMap<u64, Vec<Vec<u8>>>> = BTreeMap::new();
        for one in arts.listed().filter(|one| !one.is_shade && one.size.0 <= ROW && one.size.1 <= ROWS) {
            if let Some(numbers) = one.numbers.iter().copied().collect::<Option<Vec<u8>>>() {
                all.entry(one.size).or_default().entry(one.print).or_default().push(numbers);
            }
        }
        let orders = all.into_iter().map(|(size, prints)| (size, Orders::of(&prints.values().flatten().cloned().collect::<Vec<_>>()), prints)).collect();
        Known { sheets: Sheets::default(), orders }
    }
}

impl Seeker<'_> {
    fn direct(&self, dots: &[u8], runs: &[u16]) -> Vec<(usize, usize, Size)> {
        let (mut hits, mut labels) = (Vec::new(), Labels::default());
        for (size, orders, prints) in &self.known.orders {
            let (w, h) = *size;
            for y in 0..=ROWS - h {
                'place: for x in 0..=ROW - w {
                    let first = y * ROW + x;
                    if (0..h).all(|row| runs[first + row * ROW] as usize >= w && dots[first + row * ROW] == dots[first]) {
                        continue;
                    }
                    labels.clear();
                    let (mut node, mut sum) = (0, seed(w, h));
                    for row in 0..h {
                        for &value in &dots[first + row * ROW..][..w] {
                            let (label, is_new) = labels.label(value);
                            if is_new {
                                let Some(next) = orders.go(node, value) else { continue 'place };
                                node = next;
                            }
                            sum = step(sum, label);
                        }
                    }
                    if prints.get(&sum).is_some_and(|all| all.iter().any(|numbers| numbers[..] == *labels.order())) {
                        hits.push((x, y, *size));
                    }
                }
            }
        }
        hits
    }

    fn fits(&self, figure: &Figure, px: &[u8], open: &[bool]) -> Option<(usize, u8)> {
        let mut seen = 0;
        for &(n, value) in &figure.dots {
            if open[n as usize] {
                if px[n as usize] != value {
                    return None;
                }
                seen += 1;
            }
        }
        let mut color = None;
        for n in figure.rim.iter().map(|&n| n as usize).filter(|&n| open[n]) {
            if *color.get_or_insert(px[n]) != px[n] {
                return None;
            }
        }
        (seen >= LEAST_SEEN).then_some((seen, color.unwrap_or_default()))
    }

    fn grounds(&self, size: Size) -> impl Iterator<Item = &Bare> {
        self.known.sheets.grounds.iter().chain(&self.more).filter(move |one| one.size == size)
    }

    fn exactly(&self, view: &View, open: &[bool], deep: usize) -> Option<Meaning> {
        if deep == 0 {
            let ground = self.grounds(view.size).find(|one| (0..one.px.len()).all(|n| !open[n] || one.px[n] == view.px[n]))?;
            return Some(Meaning { ground: ground.px.clone(), ..Meaning::default() });
        }
        let figures = &self.known.sheets.figures;
        let mut fitting: Vec<(usize, usize, u8)> = figures.iter().enumerate().filter(|one| one.1.size == view.size).filter_map(|(which, one)| self.fits(one, &view.px, open).map(|(seen, color)| (seen, which, color))).collect();
        let is_top = deep > 1 && open == view.open;
        fitting.sort_by_key(|one| (if is_top { one.0 as i32 } else { -(one.0 as i32) }, one.1));
        fitting.into_iter().take(MOST_FITTING).find_map(|(_, which, color)| {
            let mut meaning = self.exactly(view, &figures[which].around(open), deep - 1)?;
            meaning.figures.push((which, color));
            Some(meaning)
        })
    }

    fn lined(&self, view: &View, open: &[bool], odd: &[usize], deep: usize) -> Option<Meaning> {
        let mut best: Option<Meaning> = None;
        if deep == 0 {
            for one in self.grounds(view.size) {
                let most = best.as_ref().map_or(open.len() * 2 / 5, |best| best.odd.len() - 1);
                let mut all = odd.to_vec();
                all.extend((0..open.len()).filter(|&n| open[n] && one.px[n] != view.px[n]).take(most + 1));
                if !all.is_empty() && all.len() <= most && view.is_line(&all) {
                    best = Some(Meaning { ground: one.px.clone(), odd: view.along(&all), ..Meaning::default() });
                }
            }
            return best;
        }
        let figures = &self.known.sheets.figures;
        let mut fitting: Vec<(usize, usize, u8, Vec<usize>)> = Vec::new();
        for (which, one) in figures.iter().enumerate().filter(|one| one.1.size == view.size) {
            let most = (one.dots.len() / SLACK).min(MOST_ODD);
            let mut wrong: Vec<usize> = one.dots.iter().filter(|(n, value)| open[*n as usize] && view.px[*n as usize] != *value).map(|one| one.0 as usize).take(most + 1).collect();
            if wrong.len() > most {
                continue;
            }
            let rim: Vec<usize> = one.rim.iter().map(|&n| n as usize).filter(|&n| open[n]).collect();
            let color = most_common(rim.iter().map(|&n| view.px[n])).unwrap_or_default();
            wrong.extend(rim.into_iter().filter(|&n| view.px[n] != color));
            let seen = one.dots.iter().filter(|one| open[one.0 as usize]).count();
            if wrong.len() <= MOST_ODD && seen >= LEAST_SEEN + wrong.len() {
                fitting.push((seen, which, color, wrong));
            }
        }
        fitting.sort_by_key(|one| (Reverse(one.0 as i32 - (SLACK * one.3.len()) as i32), one.1));
        for (_, which, color, wrong) in fitting.into_iter().take(MOST_FITTING) {
            let all = [odd, &wrong].concat();
            if let Some(mut meaning) = self.lined(view, &figures[which].around(open), &all, deep - 1) {
                if best.as_ref().is_none_or(|best| meaning.odd.len() < best.odd.len()) {
                    meaning.figures.push((which, color));
                    best = Some(meaning);
                }
            }
        }
        best
    }

    fn turned(&self, view: &View) -> Option<Meaning> {
        let (w, h) = view.size;
        self.grounds(view.size).filter(|one| busy_dots(one.size, &one.px) >= LEAST_BUSY).find_map(|one| {
            let odd = |n: &usize| view.open[*n] && view.px[*n] != one.px[*n];
            let ((left, top), (wide, high)) = frame((0..w * h).filter(odd), w)?;
            let mut map: Vec<Option<u8>> = vec![None; 256];
            for n in (0..w * h).filter(|&n| view.open[n] && (left..left + wide).contains(&(n % w)) && (top..top + high).contains(&(n / w))) {
                if *map[one.px[n] as usize].get_or_insert(view.px[n]) != view.px[n] {
                    return None;
                }
            }
            let met: HashSet<u8> = map.iter().flatten().copied().collect();
            let many = map.iter().flatten().count();
            if many < LEAST_TURNED || met.len() != many || wide * high * 2 < w * h {
                return None;
            }
            let most = 1usize << (8 - map.iter().enumerate().filter_map(|(from, to)| Some(from as u8 | (*to)?)).fold(0, |all, one| all | one).leading_zeros());
            let upside = map.iter().enumerate().all(|(from, to)| to.is_none_or(|to| from + to as usize == most - 1));
            let map = (0..256).map(|from| map[from].unwrap_or(if upside && from < most { (most - 1 - from) as u8 } else { from as u8 })).collect();
            Some(Meaning { ground: one.px.clone(), turned: Some(Turned { first: (left, top), size: (wide, high), map }), ..Meaning::default() })
        })
    }

    fn explain(&self, view: &View, company: usize) -> Option<Meaning> {
        let exactly = |deep: usize| self.exactly(view, &view.open, deep);
        let lined = |deep: usize| self.lined(view, &view.open, &[], deep);
        let near = exactly(0).or_else(|| exactly(1)).or_else(|| self.turned(view)).or_else(|| lined(0));
        if company < ALL_AROUND { near } else { near.or_else(|| (2..=DEEPEST).find_map(exactly)).or_else(|| lined(1)).or_else(|| lined(2)) }
    }

    fn spots(&mut self, page: &mut Page, runs: &[u16]) {
        let hits = self.direct(&page.dots, runs);
        let there: HashSet<(usize, usize, Size)> = hits.iter().copied().collect();
        let is_loose = |&(x, y, size): &(usize, usize, Size)| [(1, 0), (0, 1), (2, 0), (0, 2)].iter().any(|&(dx, dy)| there.contains(&(x + dx, y + dy, size)) || there.contains(&(x.wrapping_sub(dx), y.wrapping_sub(dy), size)));
        let mut classes: HashMap<(Size, usize, usize), usize> = HashMap::new();
        let class = |&(x, y, (w, h)): &(usize, usize, Size)| ((w, h), x % w, y % h);
        hits.iter().for_each(|hit| *classes.entry(class(hit)).or_default() += 1);
        let mut firm: Vec<(usize, usize, Size)> = hits.iter().copied().filter(|hit| !is_loose(hit)).collect();
        firm.sort_by_key(|hit| (Reverse(hit.2.0 * hit.2.1), Reverse(classes[&class(hit)]), hit.1, hit.0));
        for &(x, y, size) in &hits {
            let px = page.view(x, y, size).px;
            if !self.grounds(size).any(|one| one.px == px) {
                self.more.push(Bare { size, px });
            }
        }
        let mut sizes: Vec<Size> = firm.iter().map(|hit| hit.2).collect();
        sizes.dedup();
        for size in sizes {
            let mut next: VecDeque<(usize, usize)> = VecDeque::new();
            for &(x, y, _) in firm.iter().filter(|hit| hit.2 == size) {
                let ground = page.view(x, y, size).px;
                if page.is_free(x, y, size) && busy_dots(size, &ground) >= LEAST_BUSY {
                    page.add(Spot { x, y, size, meaning: Meaning { ground, ..Meaning::default() }, covered: Vec::new() });
                    next.push_back((x, y));
                }
            }
            self.spread(page, size, next);
        }
    }

    fn spread(&self, page: &mut Page, size: Size, mut next: VecDeque<(usize, usize)>) {
        let around = |x: usize, y: usize| {
            [(-1, 0), (1, 0), (0, -1), (0, 1)].into_iter().filter_map(move |(dx, dy)| {
                let (x, y) = (x as i32 + dx * size.0 as i32, y as i32 + dy * size.1 as i32);
                (x >= 0 && y >= 0 && x + size.0 as i32 <= WIDE && y + size.1 as i32 <= HIGH).then_some((x as usize, y as usize))
            })
        };
        let mut found: HashSet<(usize, usize)> = page.spots.iter().filter(|spot| spot.size == size).map(|spot| (spot.x, spot.y)).collect();
        let mut tried: HashMap<(usize, usize), usize> = HashMap::new();
        while let Some((x, y)) = next.pop_front() {
            for (x, y) in around(x, y) {
                let company = around(x, y).filter(|place| found.contains(place)).count().min(ALL_AROUND);
                if tried.insert((x, y), company).is_some_and(|before| before >= company) || !page.is_free(x, y, size) {
                    continue;
                }
                if let Some(meaning) = self.explain(&page.view(x, y, size), company) {
                    page.add(Spot { x, y, size, meaning, covered: Vec::new() });
                    found.insert((x, y));
                    next.push_back((x, y));
                }
            }
        }
    }

    fn whole(&self, spot: &Spot) -> Vec<u8> {
        let (Meaning { ground, figures, turned, .. }, w) = (&spot.meaning, spot.size.0);
        let mut px = ground.clone();
        for &(which, color) in figures {
            let figure = &self.known.sheets.figures[which];
            figure.rim.iter().for_each(|&n| px[n as usize] = color);
            figure.dots.iter().for_each(|&(n, value)| px[n as usize] = value);
        }
        if let Some(Turned { first: (left, top), size: (wide, high), map }) = turned {
            (*top..top + high).for_each(|y| px[y * w + left..][..*wide].iter_mut().for_each(|value| *value = map[*value as usize]));
        }
        px
    }

    fn beside(&self, page: &mut Page, other: &[Spot]) {
        let mut parts: Vec<(&Spot, Vec<usize>)> = Vec::new();
        for spot in other.iter().filter(|spot| spot.meaning.odd.is_empty()) {
            if page.spots.iter().any(|one| one.meets(spot, 0) && one.size.0 * one.size.1 >= spot.size.0 * spot.size.1) {
                continue;
            }
            let (view, px) = (page.view(spot.x, spot.y, spot.size), self.whole(spot));
            let off: Vec<usize> = (0..px.len()).filter(|&n| view.open[n] && view.px[n] != px[n]).map(|n| spot.place(n)).collect();
            if off.is_empty() {
                page.replace(spot.clone());
            } else if let Some(meaning) = self.explain(&view, ALL_AROUND) {
                page.replace(Spot { meaning, covered: Vec::new(), ..*spot });
            } else {
                parts.push((spot, off));
            }
        }
        while let Some(first) = parts.pop() {
            let mut group = vec![first];
            let mut next = 0;
            while next < group.len() {
                let (near, far) = std::mem::take(&mut parts).into_iter().partition(|one| one.0.meets(group[next].0, 1));
                group.extend::<Vec<_>>(near);
                parts = far;
                next += 1;
            }
            let Some(((left, top), (wide, high))) = frame(group.iter().flat_map(|one| one.1.iter().copied()), ROW) else { continue };
            if group.len() < 2 || !page.is_window((left, top), (wide, high), other) {
                continue;
            }
            for (spot, _) in group {
                let (w, h) = spot.size;
                let (from, to) = ((left.max(spot.x), top.max(spot.y)), ((left + wide).min(spot.x + w), (top + high).min(spot.y + h)));
                let touches = from.0 == spot.x || from.1 == spot.y || to.0 == spot.x + w || to.1 == spot.y + h;
                let covered: Vec<usize> = dots_in(from, (to.0 - from.0, to.1 - from.1)).collect();
                let left: HashSet<u8> = dots_in((spot.x, spot.y), spot.size).filter(|at| !covered.contains(at)).map(|at| page.dots[at]).collect();
                if touches && left.len() > 1 && covered.len() * MOST_COVERED.1 <= w * h * MOST_COVERED.0 {
                    page.replace(Spot { covered, ..spot.clone() });
                }
            }
        }
    }

    fn letters(&self, dots: &[u8], taken: &mut [bool]) -> Vec<Letter> {
        let mut all = Vec::new();
        for (w, h) in self.arts.letter_sizes() {
            let mut rows: HashMap<(usize, usize, u8, u8), Vec<Letter>> = HashMap::new();
            for y in 0..=ROWS - h {
                'place: for x in 0..=ROW - w {
                    let first = dots[y * ROW + x];
                    let (mut other, mut sum) = (None, seed(w, h));
                    for at in dots_in((x, y), (w, h)) {
                        let value = dots[at];
                        if taken[at] || value != first && *other.get_or_insert(value) != value {
                            continue 'place;
                        }
                        sum = step(sum, (value != first) as u16);
                    }
                    let (Some(other), Some(which)) = (other, self.arts.letter_of(w, h, sum)) else { continue };
                    let px: Vec<u8> = dots_in((x, y), (w, h)).map(|at| dots[at]).collect();
                    let (color, back) = if self.arts.is_inked(which, |n| px[n] == first) { (first, other) } else { (other, first) };
                    let bits = px.iter().map(|&value| (value == color) as u8).collect();
                    rows.entry((y, x % w, color, back)).or_default().push(Letter { x, y, size: (w, h), bits, color, back });
                }
            }
            let mut runs: Vec<Vec<Letter>> = Vec::new();
            for (_, letters) in rows {
                let mut run: Vec<Letter> = Vec::new();
                for letter in letters {
                    if run.last().is_some_and(|last| letter.x - last.x > 2 * w) {
                        runs.push(std::mem::take(&mut run));
                    }
                    run.push(letter);
                }
                runs.push(run);
            }
            let ink = |run: &[Letter]| run.iter().flat_map(|letter| &letter.bits).filter(|&&bit| bit != 0).count();
            runs.sort_by_key(|run| (Reverse(run.len()), Reverse(ink(run)), run[0].y, run[0].x));
            for run in runs {
                let is_free = run.iter().all(|letter| dots_in((letter.x, letter.y), letter.size).all(|at| !taken[at]));
                let alone = |letter: &Letter| {
                    let (x, y) = (letter.x as i32, letter.y as i32);
                    (y - 1..=y + h as i32).all(|row| (x - 1..=x + w as i32).all(|column| {
                        let inside = (x..x + w as i32).contains(&column) && (y..y + h as i32).contains(&row);
                        inside || !(0..WIDE).contains(&column) || !(0..HIGH).contains(&row) || dots[(row * WIDE + column) as usize] == letter.back
                    }))
                };
                if is_free && ink(&run) >= LEAST_INK && (run.len() > 1 || alone(&run[0])) {
                    run.iter().for_each(|letter| dots_in((letter.x, letter.y), letter.size).for_each(|at| taken[at] = true));
                    all.extend(run);
                }
            }
        }
        all
    }

    fn page(&mut self, on: u16, dots: Vec<u8>, pointer: Vec<bool>) -> Page {
        let mut runs = vec![1u16; DOTS];
        for at in (0..DOTS).rev().filter(|at| at % ROW != ROW - 1) {
            if dots[at] == dots[at + 1] {
                runs[at] = runs[at + 1] + 1;
            }
        }
        let lines = straight(&dots, LINE);
        let mut page = Page { on, dots, pointer, lines, spots: Vec::new(), boxed: vec![false; DOTS], letters: Vec::new(), flat: Vec::new(), lying: Lying::default() };
        self.spots(&mut page, &runs);
        page
    }

    fn rest(&self, page: &mut Page) {
        if !self.arts.sheets().is_empty() {
            page.lying = lying(self.arts, &page.dots, &page.pointer);
            page.flat = plain_places(&page.dots, &page.lying.taken, &page.pointer);
            return;
        }
        let mut taken = page.boxed.clone();
        page.spots.iter().flat_map(|spot| &spot.covered).for_each(|&at| taken[at] = false);
        page.letters = self.letters(&page.dots, &mut taken);
        page.flat = plain_places(&page.dots, &taken, &page.pointer);
    }
}

struct View {
    size: Size,
    px: Vec<u8>,
    open: Vec<bool>,
    lines: Vec<u8>,
}

impl View {
    fn is_line(&self, odd: &[usize]) -> bool {
        let colours: HashSet<u8> = odd.iter().map(|&n| self.px[n]).collect();
        let w = self.size.0;
        if colours.len() == 1 && odd.iter().all(|&n| self.lines[n] != 0) {
            let rows: HashSet<usize> = odd.iter().filter(|&&n| self.lines[n] & ACROSS != 0).map(|n| n / w).collect();
            let columns: HashSet<usize> = odd.iter().filter(|&&n| self.lines[n] == DOWN).map(|n| n % w).collect();
            if rows.len() + columns.len() <= MOST_LINES {
                return true;
            }
        }
        colours.len() <= 2 && odd.len() <= MOST_ODD && odd.iter().all(|&one| odd.iter().filter(|&&other| self.touch(one, other)).count() <= BESIDE_A_LINE)
    }

    fn touch(&self, one: usize, other: usize) -> bool {
        let w = self.size.0;
        one != other && (one % w).abs_diff(other % w) <= 1 && (one / w).abs_diff(other / w) <= 1
    }

    fn along(&self, odd: &[usize]) -> Vec<usize> {
        let (w, h) = self.size;
        if odd.is_empty() || odd.iter().any(|&n| self.lines[n] == 0 || self.px[n] != self.px[odd[0]]) {
            let between = |n: usize| {
                let by: Vec<usize> = odd.iter().copied().filter(|&one| self.touch(one, n)).collect();
                by.iter().any(|&one| by.iter().any(|&other| one != other && !self.touch(one, other)))
            };
            return (0..w * h).filter(|n| odd.contains(n) || odd.iter().any(|&one| self.px[one] == self.px[*n]) && between(*n)).collect();
        }
        let ring = self.ring(odd);
        let many = |same: &dyn Fn(usize) -> bool| odd.iter().filter(|&&n| same(n)).count();
        let on_line = |n: usize| many(&|other| other / w == n / w) * 2 > w || many(&|other| other % w == n % w) * 2 > h;
        (0..w * h).filter(|&n| self.px[n] == self.px[odd[0]] && self.lines[n] != 0 && on_line(n) || ring[n] || odd.contains(&n)).collect()
    }

    fn ring(&self, odd: &[usize]) -> Vec<bool> {
        let (w, h) = self.size;
        let mut ring = vec![false; w * h];
        let Some(((mut left, mut top), (wide, high))) = frame(odd.iter().copied(), w) else { return ring };
        let (mut right, mut bottom) = (left + wide - 1, top + high - 1);
        let is_own = |x: usize, y: usize| self.px[y * w + x] == self.px[odd[0]];
        while left > 0 && is_own(left - 1, top) && is_own(left - 1, bottom) {
            left -= 1;
        }
        while right + 1 < w && is_own(right + 1, top) && is_own(right + 1, bottom) {
            right += 1;
        }
        while top > 0 && is_own(left, top - 1) && is_own(right, top - 1) {
            top -= 1;
        }
        while bottom + 1 < h && is_own(left, bottom + 1) && is_own(right, bottom + 1) {
            bottom += 1;
        }
        for _ in 0..THICKEST {
            if left >= right || top >= bottom || !(left..=right).all(|x| is_own(x, top) && is_own(x, bottom)) || !(top..=bottom).all(|y| is_own(left, y) && is_own(right, y)) {
                break;
            }
            (left..=right).for_each(|x| (ring[top * w + x], ring[bottom * w + x]) = (true, true));
            (top..=bottom).for_each(|y| (ring[y * w + left], ring[y * w + right]) = (true, true));
            (left, right, top, bottom) = (left + 1, right - 1, top + 1, bottom - 1);
        }
        ring
    }
}

impl Spot {
    fn meets(&self, other: &Spot, far: usize) -> bool {
        self.x < other.x + other.size.0 + far && other.x < self.x + self.size.0 + far && self.y < other.y + other.size.1 + far && other.y < self.y + self.size.1 + far
    }

    fn place(&self, n: usize) -> usize {
        (self.y + n / self.size.0) * ROW + self.x + n % self.size.0
    }
}

impl Page {
    fn view(&self, x: usize, y: usize, size: Size) -> View {
        let all = |of: &[u8]| dots_in((x, y), size).map(|at| of[at]).collect::<Vec<u8>>();
        View { size, px: all(&self.dots), open: dots_in((x, y), size).map(|at| !self.pointer[at]).collect(), lines: all(&self.lines) }
    }

    fn is_free(&self, x: usize, y: usize, size: Size) -> bool {
        dots_in((x, y), size).all(|at| !self.boxed[at])
    }

    fn is_window(&self, (left, top): (usize, usize), (wide, high): Size, other: &[Spot]) -> bool {
        let (right, bottom) = (left + wide, top + high);
        let sides = [
            ((left, top), (wide, 1), top.checked_sub(1).map(|y| (left, y))),
            ((left, bottom - 1), (wide, 1), (bottom < ROWS).then_some((left, bottom))),
            ((left, top), (1, high), left.checked_sub(1).map(|x| (x, top))),
            ((right - 1, top), (1, high), (right < ROW).then_some((right, top))),
        ];
        let mut colours: HashSet<u8> = HashSet::new();
        let mut closed = 0;
        for (from, size, beyond) in sides {
            let own: HashSet<u8> = dots_in(from, size).filter(|&at| !self.pointer[at]).map(|at| self.dots[at]).collect();
            if own.len() == 1 {
                closed += 1;
                colours.extend(own);
            } else if beyond.is_some_and(|(x, y)| other.iter().any(|spot| spot.x < x + size.0 && x < spot.x + spot.size.0 && spot.y < y + size.1 && y < spot.y + spot.size.1)) {
                return false;
            }
        }
        closed > 1 && colours.len() == 1
    }

    fn replace(&mut self, spot: Spot) {
        let (gone, left): (Vec<Spot>, Vec<Spot>) = std::mem::take(&mut self.spots).into_iter().partition(|one| one.meets(&spot, 0));
        gone.iter().for_each(|one| dots_in((one.x, one.y), one.size).for_each(|at| self.boxed[at] = false));
        self.spots = left;
        self.add(spot);
    }

    fn add(&mut self, spot: Spot) {
        dots_in((spot.x, spot.y), spot.size).for_each(|at| self.boxed[at] = true);
        self.spots.push(spot);
    }
}

fn frame(these: impl Iterator<Item = usize>, w: usize) -> Option<((usize, usize), Size)> {
    let ends = these.fold(None, |ends: Option<[usize; 4]>, n| {
        let (x, y) = (n % w, n / w);
        let [left, top, right, bottom] = ends.unwrap_or([x, y, x, y]);
        Some([left.min(x), top.min(y), right.max(x), bottom.max(y)])
    })?;
    Some(((ends[0], ends[1]), (ends[2] - ends[0] + 1, ends[3] - ends[1] + 1)))
}

fn long_runs(dots: &[u8], (w, h): Size, least: usize) -> Vec<u8> {
    let mut long = vec![0u8; w * h];
    let mut mark = |first: usize, pace: usize, many: usize, way: u8| {
        let mut from = 0;
        for n in 1..=many {
            if n == many || dots[first + n * pace] != dots[first + from * pace] {
                if n - from >= least {
                    (from..n).for_each(|n| long[first + n * pace] |= way);
                }
                from = n;
            }
        }
    };
    (0..h).for_each(|y| mark(y * w, 1, w, ACROSS));
    (0..w).for_each(|x| mark(x, w, h, DOWN));
    long
}

fn busy_dots(size: Size, px: &[u8]) -> usize {
    long_runs(px, size, LINE).into_iter().filter(|long| *long == 0).count()
}

fn straight(dots: &[u8], least: usize) -> Vec<u8> {
    long_runs(dots, (ROW, ROWS), least)
}

fn plain_places(dots: &[u8], taken: &[bool], pointer: &[bool]) -> Vec<bool> {
    let long = straight(dots, STRAIGHT);
    let busy: Vec<bool> = (0..DOTS).map(|at| !taken[at] && !pointer[at] && long[at] == 0).collect();
    let mut near = busy.clone();
    for at in (0..DOTS).filter(|&at| busy[at]) {
        let (x, y) = (at % ROW, at / ROW);
        for row in y.saturating_sub(FAR)..(y + FAR + 1).min(ROWS) {
            near[row * ROW + x.saturating_sub(FAR)..row * ROW + (x + FAR + 1).min(ROW)].fill(true);
        }
    }
    (0..DOTS).map(|at| !taken[at] && !pointer[at] && !near[at]).collect()
}

fn copies(ram: &[u8], dots: &[u8]) -> Vec<usize> {
    let part = |of: &[u8], at: usize| of[at..at + PART].iter().rev().fold(0u64, |sum, &one| sum << 8 | one as u64);
    let is_busy = |at: &usize| dots[*at..*at + PART].windows(2).filter(|two| two[0] != two[1]).count() >= PART / 2;
    let busy: Vec<usize> = (0..DOTS - PART).filter(is_busy).collect();
    let (mut marks, mut quick) = (HashMap::new(), vec![false; PAGES]);
    for &at in busy.iter().step_by(busy.len() / MARKS + 1) {
        marks.entry(part(dots, at)).or_insert_with(Vec::new).push(at);
        quick[part(dots, at) as usize % PAGES] = true;
    }
    let mut votes: BTreeMap<usize, usize> = BTreeMap::new();
    for at in 0..ram.len().min(SCREEN as usize * PARAGRAPH).saturating_sub(PART) {
        if quick[ram[at] as usize | (ram[at + 1] as usize) << 8] {
            let first = marks.get(&part(ram, at)).into_iter().flatten().filter_map(|&place| at.checked_sub(place));
            first.filter(|first| first % PARAGRAPH == 0).for_each(|first| *votes.entry(first).or_default() += 1);
        }
    }
    let least = marks.values().map(Vec::len).sum::<usize>() / LEAST_ALIKE + 1;
    let mut found: Vec<(usize, usize)> = votes.into_iter().filter(|&(first, many)| many >= least && first + DOTS <= SCREEN as usize * PARAGRAPH).collect();
    found.sort_by_key(|&(first, many)| (Reverse(many), first));
    found.into_iter().take(MOST_COPIES).map(|(first, _)| first).collect()
}

fn pointer_on(arts: &Arts, dots: &[u8]) -> Option<(Pointer, i32, i32)> {
    let mut best: Option<(usize, Pointer, i32, i32)> = None;
    for pointer in arts.all_pointers() {
        let own: Vec<(i32, i32, u8)> = arts.dots(&pointer).iter().enumerate().filter_map(|(n, dot)| Some((n as i32 % pointer.w, n as i32 / pointer.w, dot.filter(|dot| *dot != OPPOSITE)?))).collect();
        for y in 1 - pointer.h..HIGH {
            for x in 1 - pointer.w..WIDE {
                let mut seen = 0;
                let fits = own.iter().all(|&(dx, dy, value)| {
                    let (x, y) = (x + dx, y + dy);
                    let inside = (0..WIDE).contains(&x) && (0..HIGH).contains(&y);
                    seen += inside as usize;
                    !inside || dots[(y * WIDE + x) as usize] == value
                });
                if fits && seen * 2 >= own.len() && best.as_ref().is_none_or(|best| seen > best.0) {
                    best = Some((seen, pointer, x, y));
                }
            }
        }
    }
    best.map(|(_, pointer, x, y)| (pointer, x, y))
}

impl Order {
    fn seek(self) -> Sought {
        let Order { arts, known, ways, is_read, ram, picture, screen, page: shown } = self;
        let clock = Instant::now();
        let ms = |clock: &Instant| clock.elapsed().as_secs_f64() * 1000.0;
        let mut known = known.unwrap_or_else(|| Known::new(&arts));
        if !is_read {
            known.sheets.read(&ram, &ways, &arts);
        }
        let mut told = Told { times: [ms(&clock), 0.0, 0.0], grounds: known.sheets.grounds.len(), known_figures: known.sheets.figures.len(), ..Told::default() };
        let room = (ROW * ROWS / screen.dots_a_byte()).next_power_of_two();
        let bases: Vec<usize> = if screen.kind == Kind::Planes { (0..PAGES / room).map(|n| n * room).collect() } else { vec![shown] };
        let mut wanted = Vec::new();
        for base in bases {
            let mut dots = screen.page_dots(&picture, base);
            if dots.iter().all(|dot| *dot == dots[0]) {
                continue;
            }
            let mut pointer = vec![false; DOTS];
            if let Some((one, x, y)) = (base == shown).then(|| pointer_on(&arts, &dots)).flatten() {
                for (n, dot) in arts.dots(&one).iter().enumerate() {
                    if let Some(at) = super::beside(0, x + n as i32 % one.w, y + n as i32 / one.w) {
                        pointer[at] = dot.is_some_and(|dot| dot != OPPOSITE);
                        dots[at] ^= if *dot == Some(OPPOSITE) { POINTED } else { 0 };
                    }
                }
            }
            wanted.push((screen.start + (base / PARAGRAPH) as u16, dots, pointer));
        }
        if let (Kind::Bytes, Some((_, dots, _))) = (screen.kind, wanted.first()) {
            let there: Vec<usize> = copies(&ram, dots);
            wanted.extend(there.into_iter().map(|first| ((first / PARAGRAPH) as u16, ram[first..first + DOTS].to_vec(), vec![false; DOTS])));
        }
        let (own_arts, seen) = (&arts, &known);
        let mut pages: Vec<Page> = std::thread::scope(|scope| {
            let all: Vec<_> = wanted.into_iter().map(|(on, dots, pointer)| scope.spawn(move || Seeker { arts: own_arts, known: seen, more: Vec::new() }.page(on, dots, pointer))).collect();
            all.into_iter().filter_map(|one| one.join().ok()).collect()
        });
        let own: Vec<Vec<Spot>> = pages.iter().map(|page| page.spots.clone()).collect();
        std::thread::scope(|scope| {
            for (n, page) in pages.iter_mut().enumerate() {
                let own = &own;
                scope.spawn(move || {
                    let seeker = Seeker { arts: own_arts, known: seen, more: Vec::new() };
                    own.iter().enumerate().filter(|one| one.0 != n).for_each(|(_, spots)| seeker.beside(page, spots));
                    for size in page.spots.iter().map(|spot| spot.size).collect::<BTreeSet<Size>>() {
                        let known = page.spots.iter().filter(|spot| spot.size == size).map(|spot| (spot.x, spot.y)).collect();
                        seeker.spread(page, size, known);
                    }
                    seeker.rest(page);
                });
            }
        });
        told.times[1] = ms(&clock) - told.times[0];
        Sought { known, pages, ram, picture, screen, told }
    }
}

impl Sharp {
    pub(super) fn lost_pointer(&self, dots: &[u8]) -> Option<(Pointer, i32, i32)> {
        let is_off = self.watch > 0 && self.arts.points() && self.guard[self.visible..][..DOTS] != *dots;
        if is_off { pointer_on(&self.arts, dots) } else { None }
    }

    pub(super) fn watch_over(&mut self, dots: &[u8]) {
        if self.watch > 0 {
            self.watch -= (self.shown.value != dots) as u32;
            self.broken |= self.forget(self.visible, dots, &[]);
        }
    }

    fn forget(&mut self, first: usize, dots: &[u8], pointer: &[bool]) -> bool {
        let is_pointed = |at: usize| pointer.get(at).is_some_and(|one| *one);
        let off: Vec<usize> = (0..DOTS).filter(|&at| self.guard[first + at] != dots[at] && !is_pointed(at)).collect();
        let is_off = !off.is_empty() && !self.is_rest_of_pointer(&off, dots);
        let half = (0..DOTS).filter(|&at| self.nodes.soft(self.looks[first + at]));
        let gone: HashSet<(u16, usize)> = half.chain(off.iter().copied().filter(|_| is_off)).flat_map(|at| self.arts_in(self.looks[first + at], at)).collect();
        for at in 0..DOTS {
            if !gone.is_empty() && self.arts_in(self.looks[first + at], at).any(|one| gone.contains(&one)) {
                self.put(first + at, if is_pointed(at) { self.guard[first + at] } else { dots[at] }, SMOOTH);
            }
        }
        if is_off {
            self.forget_ink(first, dots, off, &is_pointed);
        }
        is_off || !gone.is_empty()
    }

    fn forget_ink(&mut self, first: usize, dots: &[u8], mut next: Vec<usize>, is_pointed: &dyn Fn(usize) -> bool) {
        let ink = |sharp: &Sharp, at: usize| match sharp.nodes.get(sharp.looks[first + at]) {
            Some(Node { what: What::Ink(_), value, .. }) => Some(*value),
            _ => None,
        };
        let mut gone = vec![false; DOTS];
        while let Some(at) = next.pop() {
            for (dx, dy) in BESIDE {
                let Some(near) = super::beside(at, dx, dy) else { continue };
                let own = ink(self, at);
                let is_same = self.looks[first + near] == FLAT && own.is_some() && own == Some(self.guard[first + near]);
                if (is_same || ink(self, near).is_some()) && !gone[near] {
                    gone[near] = true;
                    next.push(near);
                }
            }
        }
        for at in (0..DOTS).filter(|&at| gone[at]) {
            self.put(first + at, if is_pointed(at) { self.guard[first + at] } else { dots[at] }, SMOOTH);
        }
    }

    fn is_rest_of_pointer(&self, off: &[usize], dots: &[u8]) -> bool {
        let Some(((left, top), (wide, high))) = frame(off.iter().copied(), ROW) else { return false };
        let rest = self.arts.pointer([left, top, left + wide, top + high], |pointer, x, y| {
            let own = self.arts.dots(pointer);
            off.iter().all(|&at| {
                let dot = own[((at / ROW) as i32 - y) as usize * pointer.w as usize + ((at % ROW) as i32 - x) as usize];
                dot.is_some() && pointed(dot, self.guard[self.visible + at]) == dots[at]
            })
        });
        rest.is_some()
    }

    fn arts_in(&self, look: u32, at: usize) -> impl Iterator<Item = (u16, usize)> + '_ {
        let first = move |look: u32| {
            let (using, dot) = parts_of(look);
            let wide = self.arts.size(using).0;
            Some((using, (at + DOTS).wrapping_sub(dot / wide * ROW + dot % wide))).filter(|_| !self.arts.is_sheet(using))
        };
        let mut next = Some(look);
        std::iter::from_fn(move || {
            let look = next?;
            let node = self.nodes.get(look);
            next = node.map(|node| node.under);
            Some(match node.map(|node| node.what) {
                Some(What::Art(look)) => first(look),
                None if look & ART != 0 => first(look),
                _ => None,
            })
        })
        .flatten()
    }

    pub fn is_broken(&self) -> bool {
        self.broken && self.again > 0
    }

    pub fn is_looking(&self) -> bool {
        self.search.is_some()
    }

    pub fn look_over(&mut self, there: &There, ways: &Ways) -> bool {
        let screen = there.screen;
        let paper = Paper::of(screen, screen.start);
        self.broken = false;
        if screen.is_text() || (paper.wide, paper.high) != (WIDE, HIGH) || self.arts.many() == 0 {
            return false;
        }
        self.screen = screen;
        self.colours.copy_from_slice(there.colours);
        self.look_at_colours();
        self.again = if there.is_first { AGAIN } else { self.again.saturating_sub(1) };
        self.watch = WATCHED;
        if there.is_first {
            let first = Paper::of(screen, screen.start + (there.page / PARAGRAPH) as u16).first;
            for (at, dot) in screen.page_dots(there.picture, there.page).into_iter().enumerate() {
                if self.there(first + at, dot) == SMOOTH {
                    self.put(first + at, dot, SMOOTH);
                }
            }
        }
        let is_read = !there.is_first && self.known.is_some();
        let ram = if is_read && screen.kind != Kind::Bytes { Vec::new() } else { there.ram[..there.ram.len().min(REACH)].to_vec() };
        let order = Order { arts: self.arts.still(), known: self.known.take(), ways: ways.clone(), is_read, ram, picture: there.picture.to_vec(), screen, page: there.page };
        let before = (self.looks.clone(), self.guard.clone(), self.grabs.clone());
        self.search = Some(Search { work: std::thread::spawn(move || order.seek()), is_first: there.is_first, before, late: Vec::new() });
        true
    }

    pub fn take_over(&mut self, waits: bool) -> Option<Told> {
        let search = self.search.take_if(|search| waits || search.work.is_finished())?;
        let Ok(Sought { known, pages, ram, picture, screen, mut told }) = search.work.join() else { return Some(Told::default()) };
        let clock = Instant::now();
        let now = self.screen;
        (self.looks, self.guard, self.grabs) = search.before;
        let mut scratch = Scratch { screen, store: picture, ram };
        for page in &pages {
            self.lay(page, &known, &mut scratch, &mut told, !search.is_first);
        }
        told.late = search.late.len();
        for late in search.late {
            match late {
                Late::Word(word, mut ground) => self.say(&word, &mut ground),
                Late::Grab(area, px, screen) => {
                    self.screen = screen;
                    self.grab(&area, &px);
                }
            }
        }
        self.screen = now;
        self.shown.touched.fill(true);
        (self.broken, self.watch, self.known) = (false, WATCHED, Some(known));
        told.times[2] = clock.elapsed().as_secs_f64() * 1000.0;
        Some(told)
    }

    fn lay(&mut self, page: &Page, known: &Known, scratch: &mut Scratch, told: &mut Told, is_again: bool) {
        let on = page.on;
        let first = Paper::of(scratch.screen, on).first;
        if is_again {
            self.forget(first, &page.dots, &page.pointer);
        }
        let now = |sharp: &Sharp, at: usize| if page.pointer[at] { sharp.looks[first + at] } else { sharp.there(first + at, page.dots[at]) };
        let is_soft = |sharp: &Sharp, x: usize, y: usize, size: Size| dots_in((x, y), size).any(|at| sharp.nodes.soft(now(sharp, at)));
        for at in (0..DOTS).filter(|&at| !page.pointer[at]) {
            if now(self, at) == SMOOTH {
                self.put(first + at, page.dots[at], SMOOTH);
            }
        }
        let written: Vec<bool> = page.lying.letters.iter().map(|letter| letter.places().any(|(at, bit)| bit && self.nodes.soft(now(self, at)))).collect();
        for laid in &page.lying.sheets {
            let Some(using) = self.arts.whole_sheet(laid.piece) else { continue };
            for &(at, dot, value) in &laid.dots {
                if now(self, at) != SMOOTH {
                    continue;
                }
                let look = ART | (using as u32) << 16 | dot as u32;
                let look = match self.arts.state(using, dot) {
                    SOLID => look,
                    EMPTY => SMOOTH,
                    _ => self.above(What::Art(look), value, (SMOOTH, value), None),
                };
                self.put(first + at, value, look);
                scratch.put(on, at, value);
            }
            told.parts += 1;
        }
        let mut based = vec![false; DOTS];
        for (letter, _) in page.lying.letters.iter().zip(written).filter(|one| one.1) {
            for (at, bit) in letter.places() {
                let is_bare = !std::mem::replace(&mut based[at], true) && now(self, at) == SMOOTH;
                if let Some(back) = letter.back.filter(|back| is_bare && (bit || page.dots[at] == *back)) {
                    self.put(first + at, back, FLAT);
                    scratch.put(on, at, back);
                }
            }
            let to = Area { on, x: letter.x as i32, y: letter.y as i32, w: letter.size.0 as i32, h: letter.size.1 as i32 };
            said(self, Word::Mask { to, bits: letter.bits.clone(), color: letter.color, back: None, code: None }, scratch);
            told.letters += 1;
        }
        let mut say = |sharp: &mut Sharp, word: Word| said(sharp, word, scratch);
        for spot in &page.spots {
            if !is_soft(self, spot.x, spot.y, spot.size) {
                continue;
            }
            let to = Area { on, x: spot.x as i32, y: spot.y as i32, w: spot.size.0 as i32, h: spot.size.1 as i32 };
            say(self, Word::Image { to, px: spot.meaning.ground.clone(), key: None });
            for &(which, color) in &spot.meaning.figures {
                let figure = &known.sheets.figures[which];
                say(self, Word::Mask { to, bits: figure.shade.iter().map(|&bit| bit as u8).collect(), color, back: None, code: None });
                say(self, Word::Image { to, px: figure.px.clone(), key: Some(figure.key) });
            }
            if let Some(Turned { first: (left, top), size: (wide, high), map }) = &spot.meaning.turned {
                let to = Area { on, x: to.x + *left as i32, y: to.y + *top as i32, w: *wide as i32, h: *high as i32 };
                say(self, Word::Recolour { to, map: map.clone() });
            }
            let odd = &spot.meaning.odd;
            for at in odd.iter().map(|&n| spot.place(n)) {
                let same = |other: usize| odd.iter().any(|&n| spot.place(n) == other) && page.dots[at] == page.dots[other];
                let is_alone = [1, ROW].iter().all(|pace| !same(at + pace) && !same(at.wrapping_sub(*pace)));
                self.put(first + at, page.dots[at], if page.lines[at] != 0 || is_alone { FLAT } else { SMOOTH });
            }
            spot.covered.iter().for_each(|&at| self.put(first + at, page.dots[at], SMOOTH));
            told.spots += 1;
            told.figures += spot.meaning.figures.len();
        }
        for letter in &page.letters {
            if is_soft(self, letter.x, letter.y, letter.size) {
                let to = Area { on, x: letter.x as i32, y: letter.y as i32, w: letter.size.0 as i32, h: letter.size.1 as i32 };
                say(self, Word::Mask { to, bits: letter.bits.clone(), color: letter.color, back: Some(letter.back), code: None });
                told.letters += 1;
            }
        }
        for at in 0..DOTS {
            if page.flat[at] && now(self, at) == SMOOTH {
                self.put(first + at, page.dots[at], FLAT);
            }
        }
        let taken = &page.boxed;
        for at in (0..DOTS).filter(|&at| page.pointer[at] && !taken[at]) {
            if now(self, at) != SMOOTH {
                continue;
            }
            let row = at / ROW * ROW;
            let bare = |at: &usize| !page.pointer[*at] && !taken[*at];
            if let Some(near) = (row..at).rev().find(bare).or_else(|| (at..row + ROW).find(bare)) {
                self.put(first + at, page.dots[near], if page.flat[near] { FLAT } else { SMOOTH });
            }
        }
    }
}
