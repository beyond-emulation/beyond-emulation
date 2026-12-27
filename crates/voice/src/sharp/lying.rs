use super::art::{seed, step, Arts};
use super::parts::Whole;
use super::{beside, BESIDE, ROW, ROWS};
use crate::words::DOTS;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

const RUN: usize = 8;
const PACE: usize = 4;
const LEAST_TURNS: usize = 3;
const MOST_ALIKE: usize = 12;
const LEAST_MARKS: usize = 4;
const LARGE: usize = DOTS / 4;
const MOST_TRIED: usize = 200;
const LEAST_DOTS: usize = 40;
const LEAST_PIECE: usize = 24;
const LONG: usize = 8;
const FEW: usize = 5;
const NEAR: i32 = 10;
const LEAST_SHADED: usize = 3;
const SHADES: [(i32, i32); 4] = [(1, 1), (-1, 1), (0, 1), (1, 0)];
const TALLEST: usize = 13;
const WIDEST: usize = 60;
const LEAST_JOINED: usize = 5;
const MOST_JOINED: usize = 12;
const IN_A_ROW: usize = 24;
const LEAST_IN_A_ROW: usize = 2;
const QUICK: usize = 0x1_0000;

type Size = (usize, usize);

#[derive(Clone, Copy)]
pub struct Under {
    pub which: usize,
    pub dot: usize,
    pub value: u8,
}

pub struct Laid {
    pub piece: usize,
    pub dots: Vec<(usize, usize, u8)>,
}

#[derive(Clone)]
pub struct Written {
    pub x: usize,
    pub y: usize,
    pub size: Size,
    pub bits: Vec<u8>,
    pub color: u8,
    pub back: Option<u8>,
}

#[derive(Default)]
pub struct Lying {
    pub sheets: Vec<Laid>,
    pub letters: Vec<Written>,
    pub taken: Vec<bool>,
}

struct Sight<'a> {
    dots: &'a [u8],
    pointer: &'a [bool],
    shown: Vec<bool>,
    ground: Vec<Option<Under>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Odd,
    InLine,
    Near,
}

struct Figure {
    color: u8,
    dots: Vec<usize>,
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

struct Place {
    which: usize,
    left: i32,
    top: i32,
    marks: Vec<usize>,
}

fn key(run: &[u8]) -> u64 {
    run.iter().rev().fold(0, |sum, &one| sum << 8 | one as u64)
}

fn places(all: &[Whole], dots: &[u8], pointer: &[bool]) -> Vec<Place> {
    let mut marks: HashMap<u64, Vec<usize>> = HashMap::new();
    for y in 0..ROWS {
        for at in (y * ROW..=(y + 1) * ROW - RUN).step_by(PACE) {
            let run = &dots[at..at + RUN];
            let is_busy = run.windows(2).filter(|two| two[0] != two[1]).count() >= LEAST_TURNS;
            if is_busy && !pointer[at..at + RUN].contains(&true) {
                marks.entry(key(run)).or_default().push(at);
            }
        }
    }
    marks.retain(|_, places| places.len() <= MOST_ALIKE);
    let mut quick = vec![false; QUICK];
    marks.keys().for_each(|&key| quick[key as usize % QUICK] = true);
    let mut votes: HashMap<(usize, i32, i32), Vec<usize>> = HashMap::new();
    for (which, one) in all.iter().enumerate() {
        for (y, line) in one.dots.chunks_exact(one.size.0).enumerate() {
            for (x, run) in line.windows(RUN).enumerate() {
                if quick[run[0] as usize | (run[1] as usize) << 8] {
                    for &at in marks.get(&key(run)).into_iter().flatten() {
                        let place = (which, (at % ROW) as i32 - x as i32, (at / ROW) as i32 - y as i32);
                        votes.entry(place).or_default().push(at);
                    }
                }
            }
        }
    }
    let mut found: Vec<Place> = votes.into_iter().filter(|one| one.1.len() >= LEAST_MARKS).map(|((which, left, top), marks)| Place { which, left, top, marks }).collect();
    found.sort_by_key(|one| (Reverse(one.marks.len()), one.which, one.top, one.left));
    found.truncate(MOST_TRIED);
    found
}

fn runs(dots: &[u8], many: usize, at: impl Fn(usize) -> usize, mut see: impl FnMut(&mut dyn Iterator<Item = usize>)) {
    let mut first = 0;
    for n in 1..=many {
        if n == many || dots[at(n)] != dots[at(first)] {
            if n - first >= LONG {
                see(&mut (first..n).map(&at));
            }
            first = n;
        }
    }
}

impl Sight<'_> {
    fn dot(&self, all: &[Whole], place: &Place, at: usize) -> Option<usize> {
        let (wide, high) = all[place.which].size;
        let (x, y) = ((at % ROW) as i32 - place.left, (at / ROW) as i32 - place.top);
        ((0..wide as i32).contains(&x) && (0..high as i32).contains(&y)).then_some(y as usize * wide + x as usize)
    }

    fn equal(&self, all: &[Whole], place: &Place) -> Vec<bool> {
        let whole = &all[place.which];
        let raw: Vec<bool> = (0..DOTS).map(|at| !self.shown[at] && self.dot(all, place, at).is_some_and(|dot| self.pointer[at] || whole.dots[dot] == self.dots[at])).collect();
        let mut own = raw.clone();
        let mut strike = |line: &mut dyn Iterator<Item = usize>| {
            let line: Vec<usize> = line.collect();
            if line.iter().any(|&at| !raw[at] && !self.shown[at] && !self.pointer[at]) {
                line.iter().for_each(|&at| own[at] = false);
            }
        };
        (0..ROWS).for_each(|y| runs(self.dots, ROW, |n| y * ROW + n, &mut strike));
        (0..ROW).for_each(|x| runs(self.dots, ROWS, |n| n * ROW + x, &mut strike));
        own
    }

    fn grown(&self, all: &[Whole], place: &Place, fresh: &[usize], good: &[bool]) -> Vec<usize> {
        let whole = &all[place.which];
        let near = |at: usize| BESIDE.iter().filter_map(move |&(dx, dy)| beside(at, dx, dy));
        let value = |at: usize| self.dot(all, place, at).map(|dot| whole.dots[dot]);
        let mut met = vec![false; DOTS];
        for &mark in fresh {
            let mut own: Vec<usize> = (mark..mark + RUN).filter(|&at| good[at] && !std::mem::replace(&mut met[at], true)).collect();
            let mut next = 0;
            while next < own.len() {
                let at = own[next];
                next += 1;
                if near(at).any(|near| value(near) != value(at)) {
                    own.extend(near(at).filter(|&near| good[near] && !std::mem::replace(&mut met[near], true)));
                }
            }
            if own.len() < LEAST_PIECE {
                own.iter().for_each(|&at| met[at] = false);
            }
        }
        let within = enclosed(&met);
        (0..DOTS).filter(|&at| good[at] && (met[at] || within[at])).collect()
    }

    fn lay(&mut self, all: &[Whole], place: &Place) -> Option<Laid> {
        let fresh: Vec<usize> = place.marks.iter().copied().filter(|&at| !self.shown[at..at + RUN].contains(&true)).collect();
        if fresh.len() < LEAST_MARKS {
            return None;
        }
        let equal = self.equal(all, place);
        let company = |at: usize| BESIDE.iter().filter(|&&(dx, dy)| beside(at, dx, dy).is_none_or(|at| equal[at] || self.shown[at])).count();
        let good: Vec<bool> = (0..DOTS).map(|at| equal[at] && company(at) >= FEW).collect();
        let own: Vec<usize> = if good.iter().filter(|one| **one).count() >= LARGE {
            (0..DOTS).filter(|&at| good[at]).collect()
        } else {
            self.grown(all, place, &fresh, &good)
        };
        if own.len() < LEAST_DOTS {
            return None;
        }
        let mut is_own = vec![false; DOTS];
        own.iter().for_each(|&at| is_own[at] = true);
        let within = enclosed(&is_own);
        let is_same = |at: usize| self.dot(all, place, at).is_some_and(|dot| all[place.which].dots[dot] == self.dots[at]);
        let own: Vec<usize> = (0..DOTS).filter(|&at| is_own[at] || within[at] && self.shown[at] && !self.pointer[at] && is_same(at)).collect();
        let (whole, across) = (&all[place.which], |at: &usize| at % ROW);
        let (left, right) = (own.iter().map(across).min()?, own.iter().map(across).max()?);
        let rows = own[0] / ROW..own[own.len() - 1] / ROW + 1;
        own.iter().for_each(|&at| self.shown[at] = true);
        for at in rows.flat_map(|y| y * ROW + left..=y * ROW + right) {
            if !self.shown[at] || own.binary_search(&at).is_ok() {
                if let Some(dot) = self.dot(all, place, at) {
                    self.ground[at] = Some(Under { which: place.which, dot, value: whole.dots[dot] });
                }
            }
        }
        Some(Laid { piece: whole.piece, dots: own.iter().filter_map(|&at| self.dot(all, place, at).map(|dot| (at, dot, whole.dots[dot]))).collect() })
    }

    fn is_odd(&self, at: usize) -> bool {
        !self.pointer[at] && self.ground[at].is_some_and(|under| under.value != self.dots[at])
    }

    fn letter(&self, arts: &Arts, (x, y): (usize, usize), (w, h): Size, is_inked: impl Fn(usize) -> bool) -> Option<Vec<u8>> {
        let window = || (y..y + h).flat_map(move |y| y * ROW + x..y * ROW + x + w);
        let first = is_inked(y * ROW + x);
        let sum = window().fold(seed(w, h), |sum, at| step(sum, (is_inked(at) != first) as u16));
        let which = arts.letter_of(w, h, sum)?;
        let bits: Vec<u8> = window().map(|at| is_inked(at) as u8).collect();
        arts.is_inked(which, |n| bits[n] != 0).then_some(bits)
    }

    fn figures(&self) -> Vec<Figure> {
        let (mut met, mut all) = (vec![false; DOTS], Vec::new());
        for first in 0..DOTS {
            if met[first] || self.shown[first] || self.pointer[first] {
                continue;
            }
            let (color, mut dots, mut next) = (self.dots[first], vec![first], 0);
            met[first] = true;
            while next < dots.len() {
                let near = BESIDE.iter().filter_map(|&(dx, dy)| beside(dots[next], dx, dy));
                let own: Vec<usize> = near.filter(|&at| self.dots[at] == color && !self.shown[at] && !self.pointer[at] && !std::mem::replace(&mut met[at], true)).collect();
                dots.extend(own);
                next += 1;
            }
            let (left, right) = dots.iter().fold((ROW, 0), |(left, right), at| (left.min(at % ROW), right.max(at % ROW)));
            let (top, bottom) = dots.iter().fold((ROWS, 0), |(top, bottom), at| (top.min(at / ROW), bottom.max(at / ROW)));
            if bottom - top < TALLEST && right - left < WIDEST {
                all.push(Figure { color, dots, left, top, right, bottom });
            }
        }
        all
    }

    fn ground_of(&self, bits: &[u8], (x, y): (usize, usize), (w, _): Size, color: u8) -> Option<u8> {
        let mut others: HashMap<u8, usize> = HashMap::new();
        let (mut equal, mut many) = (0, 0);
        for (n, _) in bits.iter().enumerate().filter(|one| *one.1 == 0) {
            let at = (y + n / w) * ROW + x + n % w;
            if self.pointer[at] || self.dots[at] == color {
                continue;
            }
            *others.entry(self.dots[at]).or_default() += 1;
            (equal, many) = (equal + (self.ground[at].is_some_and(|under| under.value == self.dots[at])) as usize, many + 1);
        }
        let is_known = bits.iter().enumerate().all(|(n, _)| self.ground[(y + n / w) * ROW + x + n % w].is_some());
        if is_known && equal * 2 >= many {
            return None;
        }
        others.into_iter().max_by_key(|one| (one.1, Reverse(one.0))).map(|one| one.0).or(Some(color))
    }

    fn written(&self, arts: &Arts, figures: &[Figure]) -> Vec<Written> {
        let (sizes, mut met, mut all) = (arts.letter_sizes(), HashSet::new(), Vec::new());
        let mut read = |(x, y): (usize, usize), (w, h): Size, color: u8| {
            if x + w > ROW || y + h > ROWS || !met.insert((x, y, w, h, color)) {
                return false;
            }
            let own = self.letter(arts, (x, y), (w, h), |at| self.dots[at] == color && !self.shown[at] && !self.pointer[at]);
            let Some(bits) = own.or_else(|| self.letter(arts, (x, y), (w, h), |at| self.dots[at] == color)) else { return false };
            let back = self.ground_of(&bits, (x, y), (w, h), color);
            let one = Written { x, y, size: (w, h), bits, color, back };
            let is_drawn = one.ink().filter(|&at| self.ground[at].is_none() || self.is_odd(at)).count() * 2 >= one.many();
            if is_drawn {
                all.push(one);
            }
            is_drawn
        };
        for one in figures {
            let mut is_found = false;
            for &(w, h) in &sizes {
                for y in (one.bottom + 1).saturating_sub(h)..=one.top {
                    for x in (one.right + 1).saturating_sub(w)..=one.left {
                        is_found |= read((x, y), (w, h), one.color);
                    }
                }
            }
            if is_found || one.right - one.left < LEAST_JOINED {
                continue;
            }
            for &(w, h) in &sizes {
                for y in (one.bottom + 1).saturating_sub(h)..=one.top {
                    for x in one.left.saturating_sub(1)..=one.right {
                        read((x, y), (w, h), one.color);
                    }
                }
            }
        }
        all
    }
}

impl Written {
    pub fn places(&self) -> impl Iterator<Item = (usize, bool)> + '_ {
        self.bits.iter().enumerate().map(|(n, &bit)| ((self.y + n / self.size.0) * ROW + self.x + n % self.size.0, bit != 0))
    }

    fn ink(&self) -> impl Iterator<Item = usize> + '_ {
        self.places().filter(|one| one.1).map(|one| one.0)
    }

    fn has(&self, at: usize) -> bool {
        (at % ROW).checked_sub(self.x).zip((at / ROW).checked_sub(self.y)).is_some_and(|(x, y)| x < self.size.0 && y < self.size.1 && self.bits[y * self.size.0 + x] != 0)
    }

    fn many(&self) -> usize {
        self.bits.iter().filter(|&&bit| bit != 0).count()
    }

    fn is_plain(&self) -> bool {
        let across = |at: &usize| at % ROW;
        let (left, right) = (self.ink().map(|at| across(&at)).min().unwrap_or(0), self.ink().map(|at| across(&at)).max().unwrap_or(0));
        let (top, bottom) = (self.ink().next().unwrap_or(0) / ROW, self.ink().last().unwrap_or(0) / ROW);
        self.many() == (right + 1 - left) * (bottom + 1 - top)
    }

    fn shade(&self, sight: &Sight, taken: &[bool]) -> Option<Written> {
        SHADES.iter().find_map(|&(dx, dy)| {
            let places: Option<Vec<usize>> = self.ink().map(|at| beside(at, dx, dy)).collect();
            let shown: Vec<usize> = places?.into_iter().filter(|&at| !(taken[at] && sight.dots[at] == self.color)).collect();
            let color = sight.dots[*shown.first()?];
            let is_shade = shown.len() >= LEAST_SHADED && color != self.color && Some(color) != self.back;
            let is_whole = is_shade && shown.iter().all(|&at| sight.dots[at] == color && (self.back.is_some() || sight.is_odd(at)));
            let (x, y) = (self.x.checked_add_signed(dx as isize)?, self.y + dy as usize);
            (is_whole && x + self.size.0 <= ROW && y + self.size.1 <= ROWS).then(|| Written { x, y, color, ..self.clone() })
        })
    }

    fn goes_with(&self, other: &Written) -> bool {
        let (x, y) = (self.x as i32, self.y as i32);
        let (left, top) = (other.x as i32, other.y as i32);
        self.color == other.color && x < left + other.size.0 as i32 + NEAR && left < x + self.size.0 as i32 + NEAR && y < top + other.size.1 as i32 && top < y + self.size.1 as i32
    }
}

fn chosen(mut all: Vec<Written>, sight: &Sight, figures: &[Figure]) -> Vec<Written> {
    let (mut taken, mut own, mut shades) = (vec![false; DOTS], Vec::<Written>::new(), Vec::<Written>::new());
    all.sort_by_key(|one| (Reverse(one.many()), Reverse(one.size.0 * one.size.1), one.y, one.x));
    let rows = |all: &[Written], one: &Written| all.iter().filter(|other| other.y == one.y && other.bits == one.bits && other.color == one.color && other.x.abs_diff(one.x) <= IN_A_ROW).count() > LEAST_IN_A_ROW;
    for stage in [Stage::Odd, Stage::InLine, Stage::Near] {
        let is_plain = stage != Stage::Odd;
        loop {
            let (before, mut rest) = (own.len(), Vec::new());
            let in_a_row: Vec<bool> = all.iter().map(|one| stage == Stage::Near && one.is_plain() && rows(&all, one)).collect();
            for (one, is_in_a_row) in all.into_iter().zip(in_a_row) {
                if one.ink().any(|at| taken[at]) {
                    continue;
                }
                let touches = one.ink().any(|at| BESIDE.iter().filter_map(|&(dx, dy)| beside(at, dx, dy)).any(|at| sight.dots[at] == one.color && !taken[at] && !sight.shown[at] && !one.has(at)));
                if touches || one.is_plain() != is_plain || is_plain && !is_in_a_row && !own.iter().any(|other| one.goes_with(other) && (stage == Stage::Near || other.y == one.y && other.size.1 == one.size.1)) {
                    rest.push(one);
                    continue;
                }
                one.ink().for_each(|at| taken[at] = true);
                own.push(one);
            }
            all = rest;
            if own.len() == before {
                break;
            }
        }
        for figure in figures.iter().filter(|one| !is_plain && one.right - one.left >= LEAST_JOINED) {
            if figure.dots.iter().any(|&at| taken[at]) {
                continue;
            }
            let among: Vec<&Written> = all.iter().filter(|one| one.color == figure.color && one.ink().all(|at| !taken[at]) && figure.dots.iter().any(|&at| one.has(at))).collect();
            let mut left = figure.dots.clone();
            left.sort_unstable_by_key(|at| (at % ROW, at / ROW));
            let mut parts = Vec::new();
            if joined(&among, &left, &mut parts, &mut (MOST_TRIED * MOST_TRIED)) {
                for one in parts {
                    one.ink().for_each(|at| taken[at] = true);
                    own.push(one.clone());
                }
            }
        }
        shades = own.iter().filter_map(|one| one.shade(sight, &taken)).collect();
        shades.iter().for_each(|shade| shade.ink().filter(|&at| sight.dots[at] == shade.color).for_each(|at| taken[at] = true));
    }
    shades.into_iter().chain(own).collect()
}

fn joined<'a>(among: &[&'a Written], left: &[usize], parts: &mut Vec<&'a Written>, tries: &mut usize) -> bool {
    let Some(&first) = left.first() else { return true };
    *tries = tries.saturating_sub(1);
    if *tries == 0 || parts.len() >= MOST_JOINED {
        return false;
    }
    for one in among.iter().filter(|one| one.has(first)) {
        if parts.iter().any(|other| other.ink().any(|at| one.has(at))) {
            continue;
        }
        let rest: Vec<usize> = left.iter().copied().filter(|&at| !one.has(at)).collect();
        parts.push(one);
        if joined(among, &rest, parts, tries) {
            return true;
        }
        parts.pop();
    }
    false
}

fn enclosed(met: &[bool]) -> Vec<bool> {
    let mut ways = vec![0u8; DOTS];
    let mut look = |line: &mut dyn Iterator<Item = usize>, way: u8| {
        let mut met_one = false;
        for at in line {
            met_one |= met[at];
            ways[at] |= if met_one { way } else { 0 };
        }
    };
    for y in 0..ROWS {
        look(&mut (y * ROW..(y + 1) * ROW), 1);
        look(&mut (y * ROW..(y + 1) * ROW).rev(), 2);
    }
    for x in 0..ROW {
        look(&mut (x..DOTS).step_by(ROW), 4);
        look(&mut (x..DOTS).step_by(ROW).rev(), 8);
    }
    ways.iter().map(|&way| way == 15).collect()
}

pub fn lying(arts: &Arts, dots: &[u8], pointer: &[bool]) -> Lying {
    let all = arts.sheets();
    let mut sight = Sight { dots, pointer, shown: vec![false; DOTS], ground: vec![None; DOTS] };
    let mut sheets: Vec<Laid> = places(&all, dots, pointer).iter().filter_map(|place| sight.lay(&all, place)).collect();
    let mut last = vec![0; DOTS];
    sheets.iter().enumerate().for_each(|(which, laid)| laid.dots.iter().for_each(|one| last[one.0] = which));
    sheets.iter_mut().enumerate().for_each(|(which, laid)| laid.dots.retain(|one| last[one.0] == which));
    let figures = sight.figures();
    let letters = chosen(sight.written(arts, &figures), &sight, &figures);
    for letter in letters.iter().filter(|letter| letter.back.is_none()) {
        for at in letter.places().map(|one| one.0).filter(|&at| !sight.shown[at]) {
            if let Some(under) = sight.ground[at] {
                let piece = all[under.which].piece;
                sheets.iter_mut().filter(|laid| laid.piece == piece).take(1).for_each(|laid| laid.dots.push((at, under.dot, under.value)));
            }
        }
    }
    let mut taken = sight.shown;
    letters.iter().flat_map(|letter| letter.places()).for_each(|(at, _)| taken[at] = true);
    Lying { sheets, letters, taken }
}
