use super::differing;
use crate::mind::{Mind, Need};
use crate::request::Request;
use crate::screen::Screen;
use crate::stage::{Cells, Stage, VISIBLE};
use crate::stated::Statement;
use std::collections::HashMap;

const LOOKING: [&str; 4] = ["m.grab(", "m.copy(", "m.recolour(", "m.layer("];

pub struct Ground<'a> {
    pub own: &'a [u8],
    pub pointed: bool,
    pub pool: &'a mut Vec<Box<Stage>>,
}

pub struct Witness {
    pub mind: Mind,
    pub stage: Box<Stage>,
    pub need: Need,
    pub request: Request,
    pub pointer: Vec<u32>,
}

#[derive(Clone, Default)]
pub struct Shaded {
    pub calls: u64,
    pub dots: u64,
    pub under: u64,
    pub first: String,
}

pub fn looks(statement: &Statement) -> bool {
    LOOKING.iter().any(|word| statement.text.contains(word))
}

fn spread(screen: Screen, dots: impl Iterator<Item = u32>) -> String {
    let places: Vec<(usize, usize)> = dots.map(|at| screen.place_of(at as usize)).collect();
    let span = |part: fn(&(usize, usize)) -> usize| format!("{} to {}", places.iter().map(part).min().unwrap_or(0), places.iter().map(part).max().unwrap_or(0));
    format!("x {}, y {}", span(|one| one.0), span(|one| one.1))
}

impl Witness {
    pub fn of(mind: &Mind, stage: &Stage, ground: &mut Ground, there: &[u8]) -> Box<Witness> {
        let mut twin = ground.pool.pop().unwrap_or_else(|| Box::new(Stage::new()));
        twin.like(stage);
        let mut pointer = Vec::new();
        differing(&ground.own[..VISIBLE], &there[..VISIBLE], &mut |at| pointer.push(at as u32));
        Box::new(Witness { mind: mind.clone(), stage: twin, need: Need::More, request: Request::default(), pointer })
    }

    pub fn goes_with(&self, need: &Need) -> bool {
        match (&self.need, need) {
            (Need::Write { handle, .. }, Need::Write { handle: other, .. }) => handle == other,
            (one, other) => one == other,
        }
    }
}

pub fn settle(clean: &Cells, seen: &Cells, own: &mut [u8], pointed: &mut HashMap<u32, u8>) -> Vec<(u32, u8)> {
    let mut shaded = Vec::new();
    for &at in clean.touched.iter().chain(&seen.touched) {
        let theirs = own[at as usize];
        let ours = clean.get(at as usize).unwrap_or(theirs);
        if ours != theirs {
            pointed.entry(at).or_insert(theirs);
            own[at as usize] = ours;
            shaded.push((at, ours));
        }
    }
    shaded
}

impl Shaded {
    pub fn add(&mut self, screen: Screen, shaded: &[(u32, u8)], pointer: &[u32], now: u64) {
        self.calls += 1;
        self.dots += shaded.len() as u64;
        self.under += shaded.iter().filter(|one| pointer.contains(&one.0)).count() as u64;
        if self.first.is_empty() {
            self.first = format!("first at {now} ms, dots in {}, its pointer then {} dots in {}", spread(screen, shaded.iter().map(|one| one.0)), pointer.len(), spread(screen, pointer.iter().copied()));
        }
    }
}
