use super::art::{Pointer, OWN_COLOUR};
use super::letters::{FULL, NOTHING};
use super::looks::{What, FLAT};
use super::{leaning, Paper, Sharp};
use crate::words::Ground;

pub const SMALL: i32 = 16;
const LATELY: usize = 256;

impl Sharp {
    pub fn piece(&mut self, paper: &Paper, places: &[(i32, i32)], color: u8, ground: &mut dyn Ground) {
        let dots: Vec<usize> = places.iter().filter_map(|&(x, y)| paper.beside(0, x, y)).collect();
        for &at in &dots {
            let value = paper.get(ground, at);
            let look = self.there(paper.first + at, value);
            self.lately.push_back((paper.first + at, value, look));
        }
        while self.lately.len() > LATELY {
            self.lately.pop_front();
        }
        dots.iter().for_each(|at| self.put(paper.first + at, color, FLAT));
        let Some(&(x, y)) = places.last() else { return };
        for mark in self.arts.marks() {
            let drawn = self.arts.dots(&mark).to_vec();
            let near = (0..drawn.len() as i32).filter(|&n| drawn[n as usize].is_some());
            if let Some((left, top, own)) = near.map(|n| (x - n % mark.w, y - n / mark.w)).find_map(|(left, top)| Some((left, top, self.stands(paper, &mark, &drawn, (left, top))?))) {
                return self.draw(paper, &mark, &drawn, (left, top), own, ground);
            }
        }
    }

    fn stands(&self, paper: &Paper, mark: &Pointer, drawn: &[Option<u8>], (left, top): (i32, i32)) -> Option<u8> {
        let mut own = None;
        for (n, wanted) in drawn.iter().enumerate() {
            let Some(wanted) = wanted else { continue };
            let place = paper.first + paper.beside(0, left + n as i32 % mark.w, top + n as i32 / mark.w)?;
            let value = *self.guard.get(place)?;
            let is_so = if *wanted == OWN_COLOUR { *own.get_or_insert(value) == value } else { *wanted == value };
            if !is_so || self.looks[place] != FLAT {
                return None;
            }
        }
        own
    }

    fn draw(&mut self, paper: &Paper, mark: &Pointer, drawn: &[Option<u8>], (left, top): (i32, i32), own: u8, ground: &mut dyn Ground) {
        let rim = drawn.iter().flatten().copied().find(|&one| one != OWN_COLOUR).unwrap_or(own);
        let value_of = |n: usize| drawn[n].map(|one| if one == OWN_COLOUR { own } else { one });
        for n in 0..drawn.len() {
            let Some(at) = paper.beside(0, left + n as i32 % mark.w, top + n as i32 / mark.w) else { continue };
            let place = paper.first + at;
            let [whole, inner] = self.arts.parts_of_mark(mark, n).map(|cover| self.letters.covers.id(&cover));
            let Some(value) = value_of(n) else {
                let lean = leaning(n, mark.w, mark.h, value_of);
                if whole != NOTHING && lean.is_some() {
                    let value = paper.get(ground, at);
                    let under = (self.there(place, value), value);
                    let look = self.above(What::Ink(whole), rim, under, lean);
                    self.put(place, value, look);
                }
                continue;
            };
            let before = self.lately.iter().rev().find(|one| one.0 == place && one.2 != FLAT).map_or((FLAT, value), |one| (one.2, one.1));
            let mut under = self.cleared(before, FULL);
            for (cover, ink) in [(whole, rim), (inner, own)] {
                if cover == FULL {
                    under = (FLAT, ink);
                } else if cover != NOTHING {
                    under = (self.above(What::Ink(cover), ink, under, None), ink);
                }
            }
            self.put(place, value, under.0);
        }
    }
}
