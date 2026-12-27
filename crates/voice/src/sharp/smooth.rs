use crate::words::{DOTS, HIGH, WIDE};
use std::ops::Range;

const ROW: usize = WIDE as usize;
const ROWS: usize = HIGH as usize;

#[derive(Default)]
pub struct Smooth {
    levels: Vec<Vec<u8>>,
    wanted: Vec<Vec<u8>>,
}

pub fn corners(own: u8, up: u8, right: u8, left: u8, down: u8) -> [u8; 4] {
    if up == down || left == right {
        return [own; 4];
    }
    [if left == up { up } else { own }, if up == right { right } else { own }, if down == left { left } else { own }, if right == down { down } else { own }]
}

pub fn twice(from: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut to = vec![0; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let at = y * w + x;
            let own = from[at];
            let up = if y > 0 { from[at - w] } else { own };
            let down = if y + 1 < h { from[at + w] } else { own };
            let left = if x > 0 { from[at - 1] } else { own };
            let right = if x + 1 < w { from[at + 1] } else { own };
            let four = corners(own, up, right, left, down);
            let first = y * 2 * w * 2 + x * 2;
            to[first..first + 2].copy_from_slice(&four[..2]);
            to[first + w * 2..first + w * 2 + 2].copy_from_slice(&four[2..]);
        }
    }
    to
}

fn finer(from: &[u8], side: usize, at: usize, to: &mut [u8]) {
    let (many, x) = (side * side, at % ROW);
    let block = |at: usize| &from[at * many..(at + 1) * many];
    let own = block(at);
    let up = (at >= ROW).then(|| block(at - ROW));
    let down = (at + ROW < DOTS).then(|| block(at + ROW));
    let left = (x > 0).then(|| block(at - 1));
    let right = (x + 1 < ROW).then(|| block(at + 1));
    for (part, &mid) in own.iter().enumerate() {
        let (across, along) = (part % side, part / side);
        let above = if along > 0 { own[part - side] } else { up.map_or(mid, |up| up[many - side + across]) };
        let below = if along + 1 < side { own[part + side] } else { down.map_or(mid, |down| down[across]) };
        let before = if across > 0 { own[part - 1] } else { left.map_or(mid, |left| left[part + side - 1]) };
        let after = if across + 1 < side { own[part + 1] } else { right.map_or(mid, |right| right[part + 1 - side]) };
        let four = corners(mid, above, after, before, below);
        let first = (along * 2 * side + across) * 2;
        to[first..first + 2].copy_from_slice(&four[..2]);
        to[first + side * 2..first + side * 2 + 2].copy_from_slice(&four[2..]);
    }
}

pub fn spread(from: &[u8], to: &mut [u8], rows: Range<usize>) {
    for y in rows {
        let row = y * ROW..(y + 1) * ROW;
        let (own, line) = (&from[row.clone()], &mut to[row.clone()]);
        line.copy_from_slice(own);
        line[1..].iter_mut().zip(own).for_each(|(to, one)| *to |= one);
        line.iter_mut().zip(&own[1..]).for_each(|(to, one)| *to |= one);
        if y > 0 {
            line.iter_mut().zip(&from[row.start - ROW..]).for_each(|(to, one)| *to |= one);
        }
        if y + 1 < ROWS {
            line.iter_mut().zip(&from[row.end..]).for_each(|(to, one)| *to |= one);
        }
    }
}

impl Smooth {
    pub fn new(zoom: usize) -> Smooth {
        let steps = zoom.trailing_zeros();
        Smooth { levels: (0..=steps).map(|step| vec![0; DOTS << (2 * step)]).collect(), wanted: vec![vec![0; DOTS]; steps as usize + 1] }
    }

    pub fn steps(&self) -> usize {
        self.wanted.len() - 1
    }

    pub fn base(&self) -> &[u8] {
        &self.levels[0]
    }

    pub fn set(&mut self, at: usize, base: u8) {
        self.levels[0][at] = base;
    }

    pub fn want(&mut self) -> &mut [u8] {
        let last = self.steps();
        &mut self.wanted[last]
    }

    pub fn make(&mut self, rows: Range<usize>) {
        let steps = self.steps();
        let near = |far: usize| rows.start.saturating_sub(far)..(rows.end + far).min(ROWS);
        for step in (1..steps).rev() {
            let (low, high) = self.wanted.split_at_mut(step + 1);
            spread(&high[0], &mut low[step], near(steps - step));
        }
        for step in 1..=steps {
            let (low, high) = self.levels.split_at_mut(step);
            let (side, many) = (1 << (step - 1), 1 << (2 * step));
            let wanted = &self.wanted[step];
            for y in near(steps - step) {
                for at in (y * ROW..(y + 1) * ROW).filter(|&at| wanted[at] != 0) {
                    finer(&low[step - 1], side, at, &mut high[0][at * many..(at + 1) * many]);
                }
            }
        }
    }

    pub fn block(&self, at: usize) -> &[u8] {
        let steps = self.steps();
        let many = 1 << (2 * steps);
        &self.levels[steps][at * many..(at + 1) * many]
    }
}
