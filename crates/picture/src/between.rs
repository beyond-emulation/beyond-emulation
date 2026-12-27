use crate::plan::{Camera, Plan, Square, Turned};
use crate::side::{Side, Table};
use session::Place;
use std::f64::consts::TAU;

#[derive(Clone, PartialEq, Debug)]
struct Group {
    first: usize,
    each: usize,
    count: usize,
    same: Vec<usize>,
    only: Option<u16>,
    free: u16,
    words: Vec<usize>,
    pairs: Vec<[usize; 2]>,
    turned: Vec<Turned<usize>>,
    near: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Between {
    camera: Group,
    squares: Vec<Square<usize>>,
    moving: Vec<Group>,
    tables: Vec<Table>,
}

const CLOSE: f64 = 0.001;

fn word(ram: &[u8], at: usize) -> i16 {
    i16::from_le_bytes([ram[at], ram[at + 1]])
}

fn way(before: i16, after: i16) -> f64 {
    after.wrapping_sub(before) as f64
}

fn turn_way(before: i16, after: i16, turn: f64) -> f64 {
    (after as f64 - before as f64 + turn / 2.0).rem_euclid(turn) - turn / 2.0
}

fn put(side: &mut Side, at: usize, value: f64, grain: f64) {
    let near = (value / grain).round() * grain;
    let close = (value - near).abs() < CLOSE;
    let whole = if close { near } else { (value / grain).floor() * grain };
    side.put_word(at, whole as i32 as u16, if close { 0.0 } else { (value - whole) as f32 });
}

impl Group {
    fn is_near(&self, before: &[u8], after: &[u8]) -> bool {
        let whole = self.first == 0;
        (whole || word(after, self.first) as u16 != self.free || !self.same.contains(&0))
            && self.same.iter().all(|at| word(before, self.first + at) == word(after, self.first + at) && word(after, self.first + at) as u16 != self.free)
            && self.only.is_none_or(|only| self.same.first().is_some_and(|at| word(after, self.first + at) as u16 == only))
            && self.words.iter().all(|at| way(word(before, self.first + at), word(after, self.first + at)).abs() <= self.near)
    }

    fn set(&self, side: &mut Side, before: &[u8], after: &[u8], share: f64) {
        for at in &self.words {
            let (a, b) = (word(before, self.first + at), word(after, self.first + at));
            put(side, self.first + at, a as f64 + way(a, b) * share, 1.0);
        }
        for one in &self.turned {
            let at = self.first + one.at;
            let (a, b) = (word(before, at), word(after, at));
            let value = a as f64 + turn_way(a, b, one.turn) * share;
            put(side, at, one.least.map_or(value, |least| least + (value - least).rem_euclid(one.turn)), one.grain);
        }
        for pair in &self.pairs {
            let [a, b] = [before, after].map(|ram| pair.map(|at| word(ram, self.first + at) as f64));
            let (from, to) = (a[0].atan2(a[1]), b[0].atan2(b[1]));
            let long = a[0].hypot(a[1]) * (1.0 - share) + b[0].hypot(b[1]) * share;
            let angle = from + ((to - from + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0) * share;
            put(side, self.first + pair[0], angle.sin() * long, 1.0);
            put(side, self.first + pair[1], angle.cos() * long, 1.0);
        }
    }

    fn stay(&self, side: &mut Side, before: &[u8]) {
        for at in (self.first..self.first + self.each).step_by(2) {
            side.put_word(at, word(before, at) as u16, 0.0);
        }
    }

    fn slot(&self, which: usize) -> Group {
        Group { first: self.first + which * self.each, ..self.clone() }
    }
}

impl Between {
    pub fn new(plan: &Plan, find: impl Fn(&Place) -> Option<usize>) -> Option<Between> {
        let camera: &Camera = plan.camera.as_ref()?;
        let all = |places: &[Place]| places.iter().map(&find).collect::<Option<Vec<usize>>>();
        let tables = camera.tables.iter().map(|one| find(&one.at).map(|from| Table { from, after: from + one.bytes, curve: one.curve }));
        Some(Between {
            camera: Group {
                first: 0,
                each: 0,
                count: 1,
                same: Vec::new(),
                only: None,
                free: 0,
                words: all(&camera.words)?,
                pairs: camera.pairs.iter().map(|[a, b]| Some([find(a)?, find(b)?])).collect::<Option<Vec<_>>>()?,
                turned: camera.turned.iter().map(|one| Some(Turned { at: find(&one.at)?, turn: one.turn, grain: one.grain, least: one.least })).collect::<Option<Vec<_>>>()?,
                near: camera.near,
            },
            squares: camera.squares.iter().map(|one| Some(Square { at: find(&one.at)?, of: find(&one.of)?, size: one.size })).collect::<Option<Vec<_>>>()?,
            moving: camera
                .moving
                .iter()
                .map(|one| {
                    Some(Group {
                        first: find(&one.first)?,
                        each: one.each,
                        count: one.count,
                        same: one.same.clone(),
                        only: one.only,
                        free: one.free,
                        words: one.words.clone(),
                        pairs: one.pairs.clone(),
                        turned: one.turned.clone(),
                        near: one.near,
                    })
                })
                .collect::<Option<Vec<_>>>()?,
            tables: tables.collect::<Option<Vec<_>>>()?,
        })
    }

    pub fn tables(&self) -> Vec<Table> {
        self.tables.clone()
    }

    pub fn leave_things(&mut self) {
        self.moving.clear();
    }

    pub fn fits(&self, before: &[u8], after: &[u8]) -> bool {
        self.camera.is_near(before, after)
    }

    pub fn set(&self, side: &mut Side, before: &[u8], after: &[u8], share: f64) -> usize {
        side.tables.clone_from(&self.tables);
        side.settled = true;
        self.camera.set(side, before, after, share);
        for square in &self.squares {
            side.put_word(square.at, side.word(square.of) / square.size, 0.0);
        }
        let mut moved = 0;
        for group in &self.moving {
            for which in 0..group.count {
                let slot = group.slot(which);
                if slot.is_near(before, after) {
                    slot.set(side, before, after, share);
                    moved += 1;
                } else if share < 1.0 && group.only.is_none() {
                    slot.stay(side, before);
                }
            }
        }
        moved
    }
}
