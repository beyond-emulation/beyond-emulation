use crate::plan::Plan;
use crate::scene::{Line, Round, Scene, TOP};

const TABLE: usize = 256;

#[derive(Clone)]
pub struct Tables {
    down: [i16; TABLE],
    up: [i16; TABLE],
    pub filled: Vec<usize>,
}

impl Default for Tables {
    fn default() -> Tables {
        Tables { down: [0; TABLE], up: [0; TABLE], filled: Vec::new() }
    }
}

fn walk(from: [i16; 2], to: [i16; 2], start: u16, into: &mut [i16; TABLE]) {
    let dy = to[1].wrapping_sub(from[1]) as u16 as u32;
    let dx = to[0].wrapping_sub(from[0]);
    let left = dx < 0;
    let run = (dx as i32).unsigned_abs();
    if dy == 0 || run / dy > 0xFFFF {
        return;
    }
    let whole = (run / dy) as u16;
    let rest = (((run % dy) << 16) / dy) as u16;
    let mut x = from[0] as u16;
    let mut sum = start.wrapping_add(rest);
    for row in 0..=dy as usize {
        let at = from[1] as i32 + row as i32;
        if (0..TABLE as i32).contains(&at) {
            into[at as usize] = x as i16;
        }
        let (next, more) = if left { sum.overflowing_sub(rest) } else { sum.overflowing_add(rest) };
        sum = next;
        x = if left { x.wrapping_sub(whole).wrapping_sub(more as u16) } else { x.wrapping_add(whole).wrapping_add(more as u16) };
    }
}

pub fn widths(far: i16) -> Vec<i16> {
    enum Next {
        Down,
        Both,
        Test,
    }
    let mut table = vec![0i16; far.max(0) as usize + 4];
    let (mut down, mut up) = (0usize, far.max(0) as usize);
    let (mut left, mut wide, mut thin) = (far as i32, -2 * far as i32, 0i32);
    let mut next = if left < 2 { Next::Both } else { Next::Down };
    loop {
        next = match next {
            Next::Test if wide <= thin => Next::Both,
            Next::Test => return table.iter().map(|value| value.wrapping_neg() >> 1).collect(),
            one => {
                let both = matches!(one, Next::Both);
                if let Some(out) = table.get_mut(down) {
                    *out = wide as i16;
                }
                down += 1;
                if both {
                    table[up] = thin as i16;
                    up = up.saturating_sub(1);
                    wide += 2;
                }
                thin -= 2;
                left += thin - if both { wide } else { 0 };
                left -= (left > 0) as i32;
                match (left > 0, both) {
                    (true, _) => Next::Down,
                    (false, false) => Next::Both,
                    (false, true) => Next::Test,
                }
            }
        };
    }
}

fn round(round: &Round, colour: u8, into: &mut [u8], width: usize) {
    let widths = widths(round.far);
    let ([x, y], far) = (round.middle.map(|one| one as i32), round.far as i32);
    let [left, right, top, bottom] = round.limits.map(|one| one as i32);
    let middle = x.min(right).max(left);
    let before = [far.min(x - left), (x - right).max(0)];
    let after = [(x - left).min(0), if middle + far > right { right - middle } else { far }];
    let mut rows = |from: i32, way: i32, first: i32, count: i32| {
        for row in 0..count {
            let wide = widths.get((first + row) as usize).copied().unwrap_or(0) as i32;
            let at = ((from + row * way) * width as i32 + middle) as isize;
            let one = if wide.min(before[0]) > 0 { (wide.min(before[0]) - before[1]).max(0) } else { 0 };
            let two = (wide + after[0]).min(after[1]).max(0);
            let (from, to) = ((at - one as isize).max(0) as usize, (at + two as isize).max(0) as usize);
            let end = into.len();
            into[from.min(end)..to.min(end)].fill(colour);
        }
    };
    let upper = if y - far < top { y - top } else { far };
    if y >= bottom {
        rows(bottom, -1, y - bottom, upper - (y - bottom));
        return;
    }
    rows(y, -1, 0, upper);
    let (from, lost) = (y.max(top), (top - y).max(0));
    let lower = far - lost;
    if lower > 0 {
        rows(from + 1, 1, lost, lower - (from + lower - bottom).max(0));
    }
}

impl Tables {
    fn line(&mut self, line: &Line, start: [u16; 2]) {
        if line.to[1] > line.from[1] {
            walk(line.from, line.to, start[0], &mut self.down);
        } else if line.to[1] < line.from[1] {
            walk(line.to, line.from, start[1], &mut self.up);
        }
    }

    pub fn draw(&mut self, scene: &Scene, plan: &Plan, into: &mut [u8]) {
        let (width, height) = plan.dots;
        if scene.grounds > 0 {
            let [first, last] = plan.ground_rows;
            into[first * width..(last + 1) * width].fill(plan.ground_colour);
        }
        self.filled.clear();
        for face in &scene.faces {
            self.filled.push(0);
            if let Some(disc) = &face.round {
                round(disc, face.colour, into, width);
                continue;
            }
            for line in scene.of(face) {
                self.line(line, plan.start);
            }
            for row in face.rows[0].max(0)..=face.rows[1].min(height as i16 - 1) {
                let (a, b) = (self.up[row as usize], self.down[row as usize]);
                let (from, to) = (a.min(b) as isize, a.max(b) as isize);
                let at = row as isize * width as isize;
                let (from, to) = ((at + from).max(0) as usize, (at + to + 1).max(0) as usize);
                let end = into.len();
                into[from.min(end)..to.min(end)].fill(face.colour);
                *self.filled.last_mut().unwrap() += to.min(end) - from.min(end);
            }
        }
    }
}

pub fn unlike(scene: &Scene, ours: &[u8], theirs: &[u8]) -> Vec<usize> {
    (0..ours.len()).filter(|&at| scene.marks[at] != TOP && ours[at] != theirs[at]).collect()
}
