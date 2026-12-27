use crate::fine::Point;
use crate::scene::TOP;
use std::sync::LazyLock;

pub const HOLE: u16 = 256;
const NONE: u32 = u32::MAX;
const LONGEST: usize = 320;
const LOOSE: f64 = 0.12;
const EDGE: f64 = 0.03;
const BAND: f32 = 0.3;
const ROUND: f64 = 0.2;
const WIDEST: f64 = 6.0;
const AROUND: usize = 3;
const CURVE: usize = 40;
const ALONE: i32 = 5;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Kind {
    #[default]
    Pair,
    Three,
    Two,
    Four,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Cell {
    at: u32,
    kind: Kind,
    pairs: [[u8; 2]; 2],
    ends: u8,
    sharp: [bool; 2],
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Shape {
    dots: (usize, usize),
    label: Vec<u16>,
    cells: Vec<Cell>,
    part: Vec<f32>,
}

const UP: u8 = 0;
const RIGHT: u8 = 1;
const LOW: u8 = 2;
const LEFT: u8 = 3;

struct Grid<'a> {
    wide: usize,
    high: usize,
    label: &'a [u16],
    colours: &'a [[u8; 3]],
}

impl Grid<'_> {
    fn side(&self, cell: usize, which: u8) -> u32 {
        (match which {
            UP => cell * 2,
            RIGHT => (cell + 1) * 2 + 1,
            LOW => (cell + self.wide) * 2,
            _ => cell * 2 + 1,
        }) as u32
    }

    fn apart(&self, a: u16, b: u16) -> u32 {
        if a == HOLE || b == HOLE {
            return u32::MAX;
        }
        let [one, two] = [a, b].map(|label| self.colours.get(label as usize).copied().unwrap_or_default());
        let part = |which: usize, weight: u32| (one[which].abs_diff(two[which]) as u32).pow(2) * weight;
        part(0, 3) + part(1, 6) + part(2, 1)
    }

    fn many(&self, cell: usize, label: u16) -> usize {
        let (x, y) = (cell % self.wide, cell / self.wide);
        let rows = y.saturating_sub(AROUND)..(y + AROUND + 2).min(self.high);
        let across = x.saturating_sub(AROUND)..(x + AROUND + 2).min(self.wide);
        rows.map(|row| self.label[row * self.wide + across.start..row * self.wide + across.end].iter().filter(|one| **one == label).count()).sum()
    }

    fn joined(&self, dot: usize, into: &mut [usize; 8]) -> usize {
        let (x, y) = ((dot % self.wide) as isize, (dot / self.wide) as isize);
        let own = self.label[dot];
        let is = |dx: isize, dy: isize| {
            let (x, y) = (x + dx, y + dy);
            x >= 0 && y >= 0 && x < self.wide as isize && y < self.high as isize && self.label[y as usize * self.wide + x as usize] == own
        };
        let mut count = 0;
        for (dx, dy) in [(0, -1), (1, 0), (0, 1), (-1, 0), (1, -1), (1, 1), (-1, 1), (-1, -1)] {
            if is(dx, dy) && (dx == 0 || dy == 0 || !is(dx, 0) && !is(0, dy)) {
                into[count] = (y + dy) as usize * self.wide + (x + dx) as usize;
                count += 1;
            }
        }
        count
    }

    fn curve(&self, one: usize, two: usize) -> (usize, bool) {
        let (mut long, mut alone) = (1, false);
        for (mut from, mut at) in [(one, two), (two, one)] {
            let begin = from;
            loop {
                let mut near = [0; 8];
                let count = self.joined(at, &mut near);
                alone |= count == 1 && long == 1;
                if count != 2 || long >= CURVE {
                    break;
                }
                let next = if near[0] == from { near[1] } else { near[0] };
                if next == begin {
                    break;
                }
                (from, at) = (at, next);
                long += 1;
            }
        }
        (long, alone)
    }

    fn falls(&self, at: usize) -> bool {
        let [a, b, c, d] = [at, at + 1, at + self.wide, at + self.wide + 1];
        let ((one, alone), (two, lonely)) = (self.curve(a, d), self.curve(b, c));
        let rarer = self.many(at, self.label[b]) as i32 - self.many(at, self.label[a]) as i32;
        one as i32 - two as i32 + rarer + ALONE * (alone as i32 - lonely as i32) > 0
    }

    fn cell(&self, at: usize) -> Option<Cell> {
        let [a, b, c, d] = [at, at + 1, at + self.wide, at + self.wide + 1].map(|dot| self.label[dot]);
        let cross = [a != b, b != d, c != d, a != c];
        let count = cross.iter().filter(|one| **one).count();
        let mut cell = Cell { at: at as u32, ..Cell::default() };
        let around = |corner: usize| [[UP, LEFT], [UP, RIGHT], [LEFT, LOW], [RIGHT, LOW]][corner];
        match count {
            0 => return None,
            2 => {
                let mut sides = (0..4u8).filter(|which| cross[*which as usize]);
                cell.pairs[0] = [sides.next()?, sides.next()?];
            }
            3 => {
                let far = [self.apart(a, b), self.apart(b, d), self.apart(c, d), self.apart(a, c)];
                cell.kind = Kind::Three;
                cell.ends = (0..4u8).filter(|which| cross[*which as usize]).min_by_key(|which| far[*which as usize])?;
                let mut sides = (0..4u8).filter(|which| cross[*which as usize] && *which != cell.ends);
                cell.pairs[0] = [sides.next()?, sides.next()?];
            }
            _ => {
                let falls = match (a == d, b == c) {
                    (true, true) => self.falls(at),
                    (falls, rises) if falls || rises => falls,
                    _ => {
                        cell.kind = Kind::Four;
                        return Some(cell);
                    }
                };
                cell.kind = Kind::Two;
                cell.pairs = if falls { [around(1), around(2)] } else { [around(0), around(3)] };
            }
        }
        Some(cell)
    }

    fn middle(&self, side: u32) -> [f64; 2] {
        let (dot, down) = (side as usize / 2, side & 1);
        let (x, y) = ((dot % self.wide) as f64, (dot / self.wide) as f64);
        if down == 1 { [x, y + 0.5] } else { [x + 0.5, y] }
    }
}

struct Sums {
    of: Vec<[f64; 5]>,
}

impl Sums {
    fn new(points: &[[f64; 2]]) -> Sums {
        let mut of = Vec::with_capacity(points.len() + 1);
        let mut sum = [0.0; 5];
        of.push(sum);
        for [x, y] in points {
            for (to, more) in sum.iter_mut().zip([*x, *y, x * x, y * y, x * y]) {
                *to += more;
            }
            of.push(sum);
        }
        Sums { of }
    }

    fn line(&self, from: usize, to: usize) -> ([f64; 2], [f64; 2]) {
        let count = (to - from) as f64;
        let [x, y, xx, yy, xy] = std::array::from_fn(|which| (self.of[to][which] - self.of[from][which]) / count);
        let (a, b, c) = (xx - x * x, yy - y * y, xy - x * y);
        let long = ((a - b).powi(2) + 4.0 * c * c).sqrt();
        let way = if a >= b { [(a - b + long) / 2.0, c] } else { [c, (b - a + long) / 2.0] };
        ([x, y], way)
    }
}

fn crossing(line: ([f64; 2], [f64; 2]), middle: [f64; 2], down: bool) -> f64 {
    let ([x, y], [dx, dy]) = line;
    let (off, along, across) = if down { (y - middle[1], (middle[0] - x) * dy, dx) } else { (x - middle[0], (middle[1] - y) * dx, dy) };
    if along.abs() <= 1e-9 { off } else { off + along / across }
}

fn straighten(sides: &[u32], grid: &Grid, round: bool, part: &mut [f32]) {
    let count = sides.len();
    if count < 2 {
        return;
    }
    let more = if round { count.min(LONGEST) } else { 0 };
    let order: Vec<u32> = (0..count + 2 * more).map(|at| sides[(at + count - more % count) % count]).collect();
    let points: Vec<[f64; 2]> = order.iter().map(|side| grid.middle(*side)).collect();
    let sums = Sums::new(&points);
    let mut level: Vec<usize> = (0..order.len()).collect();
    for at in (1..order.len()).rev() {
        let across = order[at] & 1 == 0;
        if order[at] & 1 == order[at - 1] & 1 && points[at][across as usize ^ 1] == points[at - 1][across as usize ^ 1] {
            level[at - 1] = level[at];
        }
    }
    let straight = |from: usize, to: usize| {
        let line = sums.line(from, to);
        let flat = line.1[0].abs() >= line.1[1].abs();
        let near = |at: usize| crossing(line, points[at], flat).abs() <= 0.5 + LOOSE;
        let mut at = from;
        while at < to {
            let end = level[at].min(to - 1);
            if !near(at) || !near(end) {
                return false;
            }
            at = end + 1;
        }
        true
    };
    let mut sum = vec![(0.0f64, 0.0f64, 0.0f64); order.len()];
    let (mut to, mut last) = (1, 0);
    for from in 0..order.len() {
        to = to.max(from + 1);
        while to < order.len() && to - from < LONGEST && straight(from, to + 1) {
            to += 1;
        }
        if to <= last {
            continue;
        }
        last = to;
        if to - from < 2 {
            continue;
        }
        let (line, long) = (sums.line(from, to), (to - from) as f64);
        for at in from..to {
            let along = ((at - from) as f64 + 0.5) / long;
            let weight = (along * (1.0 - along)).powi(3);
            let off = crossing(line, points[at], order[at] & 1 == 1).clamp(-1.0, 1.0);
            sum[at].0 += weight * off;
            sum[at].1 += weight;
            sum[at].2 += weight * long;
        }
    }
    let laid: Vec<([f64; 2], f64)> = (0..order.len())
        .map(|at| {
            let (off, weight, long) = sum[at];
            let mut spot = points[at];
            if weight <= 0.0 {
                return (spot, 0.0);
            }
            spot[(order[at] & 1) as usize] += (off / weight).clamp(EDGE - 0.5, 0.5 - EDGE);
            (spot, long / weight)
        })
        .collect();
    for at in more..more + count {
        let axis = (order[at] & 1) as usize;
        let (mut spot, long) = laid[at];
        let wide = (long * ROUND).min(WIDEST);
        if wide >= 0.5 {
            spot[axis] = rounded(&laid, at, wide, points[at], axis);
        }
        part[order[at] as usize] = (0.5 + spot[axis] - points[at][axis]).clamp(EDGE, 1.0 - EDGE) as f32;
    }
}

fn rounded(laid: &[([f64; 2], f64)], at: usize, wide: f64, middle: [f64; 2], axis: usize) -> f64 {
    let far = (wide * 4.0).round() as usize;
    let bell = &BELLS[far];
    let first = at.saturating_sub(far);
    let last = (at + far).min(laid.len() - 1);
    let mut near = [[0.0f64; 3]; 2];
    for (which, (spot, _)) in laid[first..=last].iter().enumerate() {
        let weights = bell[(first + which).abs_diff(at)];
        for (sum, weight) in near.iter_mut().zip(weights) {
            sum[0] += weight * spot[0];
            sum[1] += weight * spot[1];
            sum[2] += weight;
        }
    }
    let [close, broad] = near;
    let spot: [f64; 2] = std::array::from_fn(|which| 2.0 * close[which] / close[2] - broad[which] / broad[2]);
    let step = (wide.round() as usize).max(1);
    let (before, after) = (laid[at.saturating_sub(step)].0, laid[(at + step).min(laid.len() - 1)].0);
    let way = [after[0] - before[0], after[1] - before[1]];
    let gap = middle[1 - axis] - spot[1 - axis];
    if gap.abs() <= 1e-9 || way[1 - axis].abs() <= 1e-9 { spot[axis] } else { spot[axis] + gap * way[axis] / way[1 - axis] }
}

static BELLS: LazyLock<Vec<Vec<[f64; 2]>>> = LazyLock::new(|| {
    let bell = |far: usize, apart: usize| {
        let steps = 4.0 * apart as f64 / far.max(1) as f64;
        [(-0.5 * steps * steps).exp(), (-0.25 * steps * steps).exp()]
    };
    (0..=(WIDEST * 4.0) as usize).map(|far| (0..=far).map(|apart| bell(far, apart)).collect()).collect()
});

struct Strands<'a> {
    grid: Grid<'a>,
    next: Vec<[u32; 2]>,
    cell: Vec<[u32; 2]>,
}

impl Strands<'_> {
    fn follow(&self, from: u32, way: usize, seen: &mut [bool]) -> (Vec<u32>, Vec<u32>, bool) {
        let (mut sides, mut cells) = (Vec::new(), Vec::new());
        let (mut side, mut way) = (from, way);
        loop {
            let next = self.next[side as usize][way];
            if next == NONE {
                return (sides, cells, false);
            }
            let through = self.cell[side as usize][way];
            cells.push(through);
            if next == from {
                return (sides, cells, true);
            }
            sides.push(next);
            seen[next as usize] = true;
            way = if self.next[next as usize][0] == side && self.cell[next as usize][0] == through { 1 } else { 0 };
            side = next;
        }
    }
}

fn turns(sides: &[u32], grid: &Grid, round: bool) -> Vec<bool> {
    let count = sides.len();
    let gaps = if round { count } else { count - 1 };
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for at in 0..count {
        match runs.last_mut() {
            Some((_, long)) if sides[at] & 1 == sides[at - 1] & 1 => *long += 1,
            _ => runs.push((at, 1)),
        }
    }
    let joined = round && runs.len() > 1 && sides[0] & 1 == sides[count - 1] & 1;
    if joined {
        let (_, long) = runs.remove(0);
        if let Some(last) = runs.last_mut() {
            last.1 += long;
        }
    }
    let mut sharp = vec![false; gaps];
    let all = runs.len();
    if all < 2 {
        return sharp;
    }
    let gap = |run: usize| (runs[run].0 + runs[run].1 - 1) % count;
    let way = |at: usize| {
        let (a, b) = (grid.middle(sides[at]), grid.middle(sides[(at + 1) % count]));
        let (first, second) = if sides[at] & 1 == 0 { ([0.0, b[1] - a[1]], [b[0] - a[0], 0.0]) } else { ([b[0] - a[0], 0.0], [0.0, b[1] - a[1]]) };
        first[0] * second[1] - first[1] * second[0] > 0.0
    };
    let bends = if round { all } else { all - 1 };
    for run in 0..bends {
        let (one, two) = (runs[run].1, runs[(run + 1) % all].1);
        if one.min(two) >= 2 && one.max(two) >= 3 {
            sharp[gap(run)] = true;
        }
        let after = run + 2;
        if two == 1 && (round || after < all) && (one >= 2 && runs[after % all].1 >= 2 || round && count == 4) && way(gap(run)) == way(gap((run + 1) % all)) {
            sharp[gap(run)] = true;
            sharp[gap((run + 1) % all)] = true;
        }
    }
    for tip in 0..all {
        let run = |away: isize| (tip as isize + away).rem_euclid(all as isize) as usize;
        let there = |away: isize| (round && all > 4) || (0..all as isize).contains(&(tip as isize + away));
        let bend = |away: isize| way(gap(run(away)));
        if !(-2..=2).all(there) || (-1..=1).any(|away| runs[run(away)].1 != 1) {
            continue;
        }
        let out = bend(-1);
        if bend(0) != out || bend(-2) == out || bend(1) == out {
            continue;
        }
        let before = runs[run(-2)].1 >= 3 || there(-4) && runs[run(-3)].1 == 1 && bend(-3) == out && bend(-4) == out;
        let after = runs[run(2)].1 >= 3 || there(4) && runs[run(3)].1 == 1 && bend(2) == out && bend(3) == out;
        if before && after {
            for away in -2..=1 {
                sharp[gap(run(away))] = true;
            }
        }
    }
    sharp
}

impl Shape {
    pub fn of(dots: &[u8], marks: &[u8], size: (usize, usize), colours: &[[u8; 3]]) -> Shape {
        let (wide, high) = (size.0 + 2, size.1 + 2);
        let mut label = vec![HOLE; wide * high];
        for row in 0..high {
            for across in 0..wide {
                let at = (row.clamp(1, size.1) - 1) * size.0 + across.clamp(1, size.0) - 1;
                if marks[at] == TOP {
                    label[row * wide + across] = dots[at] as u16;
                }
            }
        }
        let grid = Grid { wide, high, label: &label, colours };
        let mut cells = Vec::new();
        let mut strands = Strands { grid, next: vec![[NONE; 2]; wide * high * 2], cell: vec![[NONE; 2]; wide * high * 2] };
        for row in 0..high - 1 {
            for across in 0..wide - 1 {
                let at = row * wide + across;
                let Some(cell) = strands.grid.cell(at) else { continue };
                let which = cells.len() as u32 * 2;
                let pairs = match cell.kind {
                    Kind::Two => 2,
                    Kind::Four => 0,
                    _ => 1,
                };
                for (more, [a, b]) in cell.pairs.into_iter().take(pairs).enumerate() {
                    let (one, two) = (strands.grid.side(at, a), strands.grid.side(at, b));
                    for (from, side, to) in [(one, a, two), (two, b, one)] {
                        let slot = matches!(side, UP | LEFT) as usize;
                        strands.next[from as usize][slot] = to;
                        strands.cell[from as usize][slot] = which + more as u32;
                    }
                }
                cells.push(cell);
            }
        }
        let mut part = vec![0.5f32; wide * high * 2];
        let mut seen = vec![false; wide * high * 2];
        for side in 0..seen.len() {
            if seen[side] || strands.next[side] == [NONE; 2] {
                continue;
            }
            seen[side] = true;
            let (after, mut through, round) = strands.follow(side as u32, 1, &mut seen);
            let mut sides = Vec::new();
            if !round {
                let (before, mut earlier, _) = strands.follow(side as u32, 0, &mut seen);
                sides.extend(before.into_iter().rev());
                earlier.reverse();
                earlier.append(&mut through);
                through = earlier;
            }
            sides.push(side as u32);
            sides.extend(after);
            let sharp = turns(&sides, &strands.grid, round);
            for (which, _) in sharp.iter().zip(&through).filter(|(sharp, _)| **sharp).map(|(_, which)| (*which, ())) {
                cells[which as usize / 2].sharp[which as usize % 2] = true;
            }
            let cuts: Vec<usize> = (0..sharp.len()).filter(|at| sharp[*at]).collect();
            match cuts.as_slice() {
                [] => straighten(&sides, &strands.grid, round, &mut part),
                [first, ..] if round => {
                    let count = sides.len();
                    let turned: Vec<u32> = (0..count).map(|at| sides[(first + 1 + at) % count]).collect();
                    let mut from = 0;
                    for cut in cuts.iter().skip(1).map(|cut| cut - first).chain([count]) {
                        straighten(&turned[from..cut], &strands.grid, false, &mut part);
                        from = cut;
                    }
                }
                _ => {
                    let mut from = 0;
                    for cut in cuts.iter().map(|cut| cut + 1).chain([sides.len()]) {
                        straighten(&sides[from..cut], &strands.grid, false, &mut part);
                        from = cut;
                    }
                }
            }
        }
        Shape { dots: size, label, cells, part }
    }
}

pub type Spot = [f32; 2];

const CORNERS: [Spot; 4] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];

pub struct Pieces {
    pub count: usize,
    pub label: [u16; 4],
    pub long: [usize; 4],
    pub spot: [[Spot; 6]; 4],
}

impl Pieces {
    fn add(&mut self, label: u16, spots: &[Spot]) {
        self.label[self.count] = label;
        self.long[self.count] = spots.len();
        self.spot[self.count][..spots.len()].copy_from_slice(spots);
        self.count += 1;
    }
}

impl Shape {
    fn wide(&self) -> usize {
        self.dots.0 + 2
    }

    fn spot(&self, cell: usize, which: u8) -> Spot {
        let part = |side: usize| self.part[side];
        match which {
            UP => [part(cell * 2), 0.0],
            RIGHT => [1.0, part((cell + 1) * 2 + 1)],
            LOW => [part((cell + self.wide()) * 2), 1.0],
            _ => [0.0, part(cell * 2 + 1)],
        }
    }

    fn pieces(&self, cell: &Cell, into: &mut Pieces) {
        into.count = 0;
        let at = cell.at as usize;
        let label = [at, at + 1, at + self.wide(), at + self.wide() + 1].map(|dot| self.label[dot]);
        let bend = |[a, b]: [u8; 2], sharp: bool| {
            let (one, two) = (self.spot(at, a), self.spot(at, b));
            let middle = if a == UP || a == LOW { [one[0], two[1]] } else { [two[0], one[1]] };
            (one, two, if sharp { middle } else { [(one[0] + two[0]) / 2.0, (one[1] + two[1]) / 2.0] })
        };
        let corner = |[a, b]: [u8; 2]| match (a, b) {
            (UP, LEFT) => Some(0),
            (UP, RIGHT) => Some(1),
            (LOW, LEFT) | (LEFT, LOW) => Some(2),
            (RIGHT, LOW) => Some(3),
            _ => None,
        };
        match cell.kind {
            Kind::Pair => {
                let (one, two, middle) = bend(cell.pairs[0], cell.sharp[0]);
                match corner(cell.pairs[0]) {
                    Some(own) => {
                        into.add(label[own], &[middle, one, CORNERS[own], two]);
                        let [near_one, far, near_two] = beside(own, cell.pairs[0]);
                        into.add(label[far], &[middle, one, CORNERS[near_one], CORNERS[far], CORNERS[near_two], two]);
                    }
                    None if cell.pairs[0] == [UP, LOW] => {
                        into.add(label[0], &[CORNERS[0], one, two, CORNERS[2]]);
                        into.add(label[1], &[CORNERS[1], one, two, CORNERS[3]]);
                    }
                    None => {
                        let (left, right) = if cell.pairs[0][0] == LEFT { (one, two) } else { (two, one) };
                        into.add(label[0], &[CORNERS[0], CORNERS[1], right, left]);
                        into.add(label[2], &[CORNERS[2], CORNERS[3], right, left]);
                    }
                }
            }
            Kind::Two => {
                let own = cell.pairs.map(|pair| corner(pair).unwrap_or(0));
                let (one, two, mut first) = bend(cell.pairs[0], cell.sharp[0]);
                let (three, four, mut second) = bend(cell.pairs[1], cell.sharp[1]);
                let falls = own[0] == 1;
                let way = if falls { [1.0, -1.0] } else { [-1.0, -1.0] };
                let wide = (first[0] - second[0]) * way[0] + (first[1] - second[1]) * way[1];
                if wide < BAND {
                    for axis in 0..2 {
                        let push = (BAND - wide) / 4.0 * way[axis];
                        first[axis] = (first[axis] + push).clamp(0.0, 1.0);
                        second[axis] = (second[axis] - push).clamp(0.0, 1.0);
                    }
                }
                into.add(label[own[0]], &[first, one, CORNERS[own[0]], two]);
                into.add(label[own[1]], &[second, three, CORNERS[own[1]], four]);
                let (a, b) = if falls { (0, 3) } else { (1, 2) };
                into.add(label[a], &[CORNERS[a], one, first, second, three]);
                into.add(label[b], &[CORNERS[b], two, first, second, four]);
            }
            Kind::Three => {
                let end = self.spot(at, cell.ends);
                let (one, two, middle) = bend(cell.pairs[0], cell.sharp[0]);
                let axis = matches!(cell.ends, LEFT | RIGHT) as usize;
                let meet = if cell.sharp[0] {
                    middle
                } else {
                    let along = if (two[axis] - one[axis]).abs() < 1e-6 { 0.5 } else { ((end[axis] - one[axis]) / (two[axis] - one[axis])).clamp(0.0, 1.0) };
                    [one[0] + (two[0] - one[0]) * along, one[1] + (two[1] - one[1]) * along]
                };
                match corner(cell.pairs[0]) {
                    Some(own) => {
                        into.add(label[own], &[meet, one, CORNERS[own], two]);
                        let [near_one, far, near_two] = beside(own, cell.pairs[0]);
                        let first = ends_beside(cell.ends, near_one, far);
                        if first {
                            into.add(label[near_one], &[meet, one, CORNERS[near_one], end]);
                            into.add(label[far], &[meet, end, CORNERS[far], CORNERS[near_two], two]);
                        } else {
                            into.add(label[near_one], &[meet, one, CORNERS[near_one], CORNERS[far], end]);
                            into.add(label[near_two], &[meet, end, CORNERS[near_two], two]);
                        }
                    }
                    None => {
                        let whole = match cell.ends {
                            UP => [2, 3, 0, 1],
                            LOW => [0, 1, 2, 3],
                            LEFT => [1, 3, 0, 2],
                            _ => [0, 2, 1, 3],
                        };
                        let near = |corner: usize| {
                            let spot = CORNERS[corner];
                            let far = |to: Spot| (to[0] - spot[0]).abs() + (to[1] - spot[1]).abs();
                            if far(one) < far(two) { one } else { two }
                        };
                        into.add(label[whole[0]], &[CORNERS[whole[0]], CORNERS[whole[1]], near(whole[1]), meet, near(whole[0])]);
                        into.add(label[whole[2]], &[CORNERS[whole[2]], near(whole[2]), meet, end]);
                        into.add(label[whole[3]], &[CORNERS[whole[3]], near(whole[3]), meet, end]);
                    }
                }
            }
            Kind::Four => {
                let middle = [0.5, 0.5];
                for (own, pair) in [[UP, LEFT], [UP, RIGHT], [LOW, LEFT], [LOW, RIGHT]].into_iter().enumerate() {
                    into.add(label[own], &[middle, self.spot(at, pair[0]), CORNERS[own], self.spot(at, pair[1])]);
                }
            }
        }
    }

    pub fn each(&self, mut to: impl FnMut(u16, &[Spot])) {
        let wide = self.wide();
        let mut pieces = Pieces { count: 0, label: [0; 4], long: [0; 4], spot: [[[0.0; 2]; 6]; 4] };
        let mut cells = self.cells.iter().peekable();
        for row in 0..self.dots.1 + 1 {
            let mut across = 0;
            while across + 1 < wide {
                let at = row * wide + across;
                let (x, y) = (across as f32 - 0.5, row as f32 - 0.5);
                if let Some(cell) = cells.next_if(|cell| cell.at as usize == at) {
                    self.pieces(cell, &mut pieces);
                    for which in (0..pieces.count).rev().filter(|&which| pieces.label[which] != HOLE) {
                        let spots = pieces.spot[which].map(|spot| [x + spot[0], y + spot[1]]);
                        to(pieces.label[which], &spots[..pieces.long[which]]);
                    }
                    across += 1;
                    continue;
                }
                let end = cells.peek().map_or(usize::MAX, |cell| cell.at as usize).min(row * wide + wide - 1);
                if self.label[at] != HOLE {
                    let far = x + (end - at) as f32;
                    to(self.label[at], &[[x, y], [far, y], [far, y + 1.0], [x, y + 1.0]]);
                }
                across += end - at;
            }
        }
    }

    pub fn spread(&self, down: f32, into: &mut Vec<Point>) {
        into.clear();
        self.each(|label, spots| {
            for two in spots[1..].windows(2) {
                into.extend([spots[0], two[0], two[1]].map(|[x, y]| Point { at: [x, y + down], colour: [label as u8, 0, 0, 255] }));
            }
        });
    }
}

fn beside(own: usize, pair: [u8; 2]) -> [usize; 3] {
    let far = 3 - own;
    let by = |side: u8| {
        let [a, b] = match side {
            UP => [0, 1],
            RIGHT => [1, 3],
            LOW => [2, 3],
            _ => [0, 2],
        };
        if a == own { b } else { a }
    };
    [by(pair[0]), far, by(pair[1])]
}

fn ends_beside(side: u8, one: usize, two: usize) -> bool {
    let pair = match side {
        UP => [0, 1],
        RIGHT => [1, 3],
        LOW => [2, 3],
        _ => [0, 2],
    };
    pair.contains(&one) && pair.contains(&two)
}
