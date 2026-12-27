use crate::plan::Plan;
use crate::scene::Scene;
use crate::stage::Inner;
use std::f32::consts::{PI, TAU};
use std::ops::Range;

const PART: f32 = 256.0;
const PARTS: i32 = 256;
const BAND: usize = 16;
const BEYOND: f32 = 2.0;
const STEEPEST: f32 = 4.0;
const SLICE: f32 = 3.0;
const FLAT: f32 = 0.1;
const THIN: f32 = 0.75;
const STRAIGHT: f32 = 0.5;
const NEXT_SIDE: [usize; 4] = [3, 2, 0, 1];
const CORNERS: [f32; 2] = [8.0, 400.0];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Size {
    pub width: usize,
    pub height: usize,
    pub lines: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Point {
    pub at: [f32; 2],
    pub colour: [u8; 4],
}

#[derive(Clone, Copy)]
struct Shape {
    colour: u8,
    first: u32,
    after: u32,
    top: f32,
    bottom: f32,
}

#[derive(Default, Clone)]
pub struct Shapes {
    corners: Vec<[f32; 2]>,
    all: Vec<Shape>,
    ring: Vec<[f32; 2]>,
    open: Vec<[f32; 2]>,
}

fn on(borders: &[Vec<f32>; 4], corner: [f32; 2]) -> [bool; 4] {
    let is = |side: usize, value: f32| borders[side].contains(&value);
    [is(0, corner[0]), is(1, corner[0]), is(2, corner[1]), is(3, corner[1])]
}

fn turns(corners: &[[f32; 2]]) -> [f32; 2] {
    let (mut area, mut around) = (0.0, 0.0);
    for which in 0..corners.len() {
        let (a, b) = (corners[which], corners[(which + 1) % corners.len()]);
        area += (a[0] - corners[0][0]) * (b[1] - corners[0][1]) - (b[0] - corners[0][0]) * (a[1] - corners[0][1]);
        around += (b[0] - a[0]).hypot(b[1] - a[1]);
    }
    [area / 2.0, around]
}

fn walked_right(ring: &mut Vec<[f32; 2]>, borders: &[Vec<f32>; 4]) {
    let is_view = |corner: &[f32; 2]| on(borders, *corner).iter().filter(|side| **side).count() > 1;
    let own: Vec<[f32; 2]> = ring.iter().copied().filter(|corner| !is_view(corner)).collect();
    if own.len() == ring.len() || own.len() < 3 {
        return;
    }
    let first = ring.iter().position(|corner| !is_view(corner)).unwrap_or(0);
    ring.rotate_left(first);
    let [area, around] = turns(&own);
    let mut out = Vec::with_capacity(ring.len() + 2);
    let mut which = 0;
    while which < ring.len() {
        out.push(ring[which]);
        let count = ring[which + 1..].iter().take_while(|corner| is_view(corner)).count();
        which += 1;
        if count == 0 {
            continue;
        }
        let run = &ring[which..which + count];
        which += count;
        let (left, met) = (on(borders, out[out.len() - 1]), on(borders, run[0]));
        let Some(from) = (0..4).find(|side| left[*side] && met[*side]) else {
            out.extend_from_slice(run);
            continue;
        };
        let is_against = met[NEXT_SIDE[from]];
        let (gone, back) = (out[out.len() - 1], ring[which % ring.len()]);
        let apart = (back[0] - gone[0]).hypot(back[1] - gone[1]);
        let is_thin = area.abs() < THIN * around;
        if is_thin && apart < STRAIGHT * (around - apart) {
            continue;
        }
        if is_thin || count < 3 || (area < 0.0) == is_against {
            out.extend_from_slice(run);
            continue;
        }
        let mut side = from;
        for _ in 0..4 - count.min(4) {
            let next = if is_against { (0..4).find(|next| NEXT_SIDE[*next] == side).unwrap_or(side) } else { NEXT_SIDE[side] };
            let end = |side: usize| borders[side].last().copied().unwrap_or(0.0);
            out.push(if side < 2 { [end(side), end(next)] } else { [end(next), end(side)] });
            side = next;
        }
    }
    *ring = out;
}

fn stretched(inner: [f32; 2], corner: [f32; 2], axis: usize, to: f32) -> [f32; 2] {
    let run = corner[axis] - inner[axis];
    let mut out = corner;
    out[axis] = to;
    let other = 1 - axis;
    if run.abs() > 0.01 {
        let slope = ((corner[other] - inner[other]) / run).clamp(-STEEPEST, STEEPEST);
        out[other] += slope * (to - corner[axis]);
    }
    out
}

impl Shapes {
    pub fn take(&mut self, scene: &Scene, plan: &Plan, size: Size) {
        self.corners.clear();
        self.all.clear();
        let across = size.width as f32 / plan.dots.0 as f32;
        let down = size.height as f32 / plan.dots.1 as f32;
        let outer = [-0.5 - BEYOND, plan.dots.0 as f32 - 0.5 + BEYOND, plan.ground_rows[0] as f32 - 0.5 - BEYOND, plan.ground_rows[1] as f32 + 0.5 + BEYOND];
        for face in &scene.faces {
            if let Some(round) = &face.round {
                self.disc(round.exact, face.colour, [across, down]);
                continue;
            }
            self.ring.clear();
            for line in scene.ring(face) {
                if self.ring.last() != Some(&line.exact[0]) {
                    self.ring.push(line.exact[0]);
                }
                if self.ring.last() != Some(&line.exact[1]) {
                    self.ring.push(line.exact[1]);
                }
            }
            while self.ring.len() > 1 && self.ring.first() == self.ring.last() {
                self.ring.pop();
            }
            if self.ring.len() < 3 {
                continue;
            }
            walked_right(&mut self.ring, &plan.borders);
            self.widen(plan, &outer);
            let first = self.corners.len() as u32;
            let (mut top, mut bottom) = (f32::MAX, f32::MIN);
            for corner in &self.open {
                let placed = [(corner[0] + 0.5) * across, (corner[1] + 0.5) * down];
                top = top.min(placed[1]);
                bottom = bottom.max(placed[1]);
                self.corners.push(placed);
            }
            self.all.push(Shape { colour: face.colour, first, after: self.corners.len() as u32, top, bottom });
        }
    }

    fn disc(&mut self, [x, y, far]: [f32; 3], colour: u8, [across, down]: [f32; 2]) {
        let (wide, high) = (far * across, far * down);
        let middle = [(x + 0.5) * across, (y + 0.5) * down];
        let count = (PI * (wide.max(high) / (2.0 * FLAT)).sqrt()).ceil().clamp(CORNERS[0], CORNERS[1]);
        let first = self.corners.len() as u32;
        self.corners.extend((0..count as usize).map(|one| {
            let (sine, cosine) = (one as f32 * TAU / count).sin_cos();
            [middle[0] + wide * cosine, middle[1] + high * sine]
        }));
        self.all.push(Shape { colour, first, after: self.corners.len() as u32, top: middle[1] - high, bottom: middle[1] + high });
    }

    fn widen(&mut self, plan: &Plan, outer: &[f32; 4]) {
        self.open.clear();
        let count = self.ring.len();
        for which in 0..count {
            let corner = self.ring[which];
            let sides = on(&plan.borders, corner);
            if !sides.contains(&true) {
                self.open.push(corner);
                continue;
            }
            let (before, after) = (self.ring[(which + count - 1) % count], self.ring[(which + 1) % count]);
            let (was, will) = (on(&plan.borders, before), on(&plan.borders, after));
            let mut out = corner;
            for side in (0..4).filter(|&side| sides[side]) {
                let axis = side / 2;
                let inner = match (was[side], will[side]) {
                    (true, false) => Some(after),
                    (false, true) => Some(before),
                    _ => None,
                };
                match inner {
                    Some(inner) if sides.iter().filter(|&&side| side).count() == 1 => out = stretched(inner, corner, axis, outer[side]),
                    _ if was[side] || will[side] => out[axis] = outer[side],
                    _ => {}
                }
            }
            self.open.push(out);
        }
        for which in 0..count {
            let next = (which + 1) % count;
            let (a, b, p, q) = (self.ring[which], self.ring[next], self.open[which], self.open[next]);
            let (one, two) = (on(&plan.borders, a), on(&plan.borders, b));
            let is_single = |sides: [bool; 4]| sides.iter().filter(|side| **side).count() == 1;
            if one != two || !is_single(one) {
                continue;
            }
            let other = if one[0] || one[1] { 1 } else { 0 };
            let (was, now) = (b[other] - a[other], q[other] - p[other]);
            if was * now < 0.0 {
                let share = was / (was - now);
                let met = [a[0] + share * (p[0] - a[0]), a[1] + share * (p[1] - a[1])];
                (self.open[which], self.open[next]) = (met, met);
            }
        }
    }

    pub fn lay(&mut self, inner: &Inner, plan: &Plan, size: Size) {
        let (across, down) = (size.width as f32 / plan.dots.0 as f32, size.height as f32 / plan.dots.1 as f32);
        let first = inner.rows.start as f32;
        inner.shape.each(|label, spots| {
            let from = self.corners.len() as u32;
            let (mut top, mut bottom) = (f32::MAX, f32::MIN);
            for [x, y] in spots {
                let placed = [x * across, (y + first) * down];
                top = top.min(placed[1]);
                bottom = bottom.max(placed[1]);
                self.corners.push(placed);
            }
            self.all.push(Shape { colour: label as u8, first: from, after: self.corners.len() as u32, top, bottom });
        });
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn spread(&self, colours: &[[u8; 3]], ground: u8, size: Size, rows: [f32; 2], into: &mut Vec<Point>) -> usize {
        let paint = |colour: u8| {
            let [red, green, blue] = colours[colour as usize];
            [red, green, blue, 255]
        };
        let mut bent = 0;
        into.clear();
        four([[0.0, rows[0]], [size.width as f32, rows[0]], [0.0, rows[1]], [size.width as f32, rows[1]]], paint(ground), into);
        for shape in &self.all {
            let corners = &self.corners[shape.first as usize..shape.after as usize];
            let colour = paint(shape.colour);
            if is_round(corners) {
                for two in corners[1..].windows(2) {
                    into.extend([corners[0], two[0], two[1]].map(|at| Point { at, colour }));
                }
            } else {
                bent += 1;
                slices(corners, rows, colour, into);
            }
        }
        bent
    }
}

fn four([a, b, c, d]: [[f32; 2]; 4], colour: [u8; 4], into: &mut Vec<Point>) {
    into.extend([a, b, c, c, b, d].map(|at| Point { at, colour }));
}

fn is_round(corners: &[[f32; 2]]) -> bool {
    let count = corners.len();
    let (mut left, mut right, mut turns) = (false, false, 0);
    let way = |which: usize| corners[(which + 1) % count][1] > corners[which % count][1];
    for which in 0..count {
        let (a, b, c) = (corners[which], corners[(which + 1) % count], corners[(which + 2) % count]);
        let cross = (b[0] - a[0]) as f64 * (c[1] - b[1]) as f64 - (b[1] - a[1]) as f64 * (c[0] - b[0]) as f64;
        left |= cross < 0.0;
        right |= cross > 0.0;
        turns += (way(which) != way(which + 1)) as usize;
    }
    !(left && right) && turns <= 2
}

fn slices(corners: &[[f32; 2]], rows: [f32; 2], colour: [u8; 4], into: &mut Vec<Point>) {
    let mut cuts: Vec<f32> = corners.iter().map(|corner| corner[1].clamp(rows[0], rows[1])).collect();
    cuts.sort_by(f32::total_cmp);
    cuts.dedup();
    for band in cuts.windows(2) {
        let parts = ((band[1] - band[0]) / SLICE).ceil().max(1.0);
        for part in 0..parts as usize {
            let at = |part: f32| band[0] + (band[1] - band[0]) * part / parts;
            let (top, bottom) = (at(part as f32), at(part as f32 + 1.0));
            let (mut above, mut below) = ([f32::NAN; 2], [f32::NAN; 2]);
            let middle = (top + bottom) / 2.0;
            for which in 0..corners.len() {
                let (a, b) = (corners[which], corners[(which + 1) % corners.len()]);
                if (a[1] <= middle) == (b[1] <= middle) {
                    continue;
                }
                let x = |y: f32| a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
                let falls = (a[1] < b[1]) as usize;
                (above[falls], below[falls]) = (x(top), x(bottom));
            }
            if !above[0].is_nan() && !above[1].is_nan() {
                four([[above[0], top], [above[1], top], [below[0], bottom], [below[1], bottom]], colour, into);
            }
        }
    }
}

#[derive(Default)]
pub struct Brush {
    gaps: Vec<Vec<[i32; 2]>>,
    ends: Vec<[f32; 2]>,
    sums: Vec<[i32; 4]>,
}

fn add(sums: &mut [[i32; 4]], at: i32, colour: [i32; 3], sign: i32) {
    let (whole, part) = ((at >> 8) as usize, at & (PARTS - 1));
    let (near, far) = (sign * (PARTS - part), sign * part);
    let [one, two] = &mut sums[whole..whole + 2] else { return };
    for channel in 0..3 {
        one[channel] += colour[channel] * near;
        two[channel] += colour[channel] * far;
    }
}

impl Brush {
    pub fn draw(&mut self, shapes: &Shapes, size: Size, colours: &[[u8; 3]], ground: u8, rows: Range<usize>, into: &mut [u32]) {
        let mut from = rows.start;
        while from < rows.end {
            let to = (from + BAND).min(rows.end);
            let place = (from - rows.start) * size.width;
            self.band(shapes, size, colours, ground, from..to, &mut into[place..place + (to - from) * size.width]);
            from = to;
        }
    }

    fn band(&mut self, shapes: &Shapes, size: Size, colours: &[[u8; 3]], ground: u8, rows: Range<usize>, into: &mut [u32]) {
        let lines = size.lines;
        let count = rows.len() * lines;
        let wide = size.width + 2;
        let whole = size.width as i32 * PARTS;
        let step = 1.0 / lines as f32;
        let start = rows.start as f32;
        self.gaps.resize_with(count.max(self.gaps.len()), Vec::new);
        for gaps in &mut self.gaps[..count] {
            gaps.clear();
            gaps.push([0, whole]);
        }
        self.ends.clear();
        self.ends.resize(count, [f32::NAN; 2]);
        self.sums.clear();
        self.sums.resize(rows.len() * wide, [0; 4]);
        let mut left = count;
        let (top, bottom) = (rows.start as f32, rows.end as f32);
        let line_of = |y: f32| (((y - start) * lines as f32 - 0.5).ceil().max(0.0) as usize).min(count);
        for shape in shapes.all.iter().rev() {
            if shape.bottom <= top || shape.top >= bottom {
                continue;
            }
            let corners = &shapes.corners[shape.first as usize..shape.after as usize];
            let (first, after) = (line_of(shape.top), line_of(shape.bottom));
            if first >= after {
                continue;
            }
            self.ends[first..after].fill([f32::NAN; 2]);
            for which in 0..corners.len() {
                let (a, b) = (corners[which], corners[(which + 1) % corners.len()]);
                let falls = a[1] < b[1];
                let (a, b) = if falls { (a, b) } else { (b, a) };
                let (from, to) = (line_of(a[1]), line_of(b[1]));
                if from >= to {
                    continue;
                }
                let slope = (b[0] - a[0]) / (b[1] - a[1]);
                let begin = a[0] + (start + (from as f32 + 0.5) * step - a[1]) * slope;
                for (away, ends) in self.ends[from..to].iter_mut().enumerate() {
                    ends[falls as usize] = begin + away as f32 * step * slope;
                }
            }
            let colour = colours[shape.colour as usize].map(|part| part as i32);
            for line in first..after {
                let [a, b] = self.ends[line];
                let (a, b) = if a.is_nan() || b.is_nan() { continue } else { (a.min(b), a.max(b)) };
                let [a, b] = [a, b].map(|x| (x * PART).clamp(0.0, whole as f32) as i32);
                if a < b {
                    let row = line / lines * wide;
                    left -= fill(&mut self.gaps[line], a, b, colour, &mut self.sums[row..row + wide]);
                }
            }
            if left == 0 {
                break;
            }
        }
        let colour = colours[ground as usize].map(|part| part as i32);
        for line in 0..count {
            let row = line / lines * wide;
            for [a, b] in std::mem::take(&mut self.gaps[line]) {
                add(&mut self.sums[row..row + wide], a, colour, 1);
                add(&mut self.sums[row..row + wide], b, colour, -1);
            }
        }
        let share = lines as i32 * PARTS;
        for (sums, out) in self.sums.chunks_exact(wide).zip(into.chunks_exact_mut(size.width)) {
            let mut run = [share / 2; 3];
            for (sum, out) in sums.iter().zip(out) {
                for channel in 0..3 {
                    run[channel] += sum[channel];
                }
                *out = (run[0] / share) as u32 * 65536 + (run[1] / share) as u32 * 256 + (run[2] / share) as u32;
            }
        }
    }
}

fn fill(gaps: &mut Vec<[i32; 2]>, a: i32, b: i32, colour: [i32; 3], sums: &mut [[i32; 4]]) -> usize {
    if gaps.is_empty() {
        return 0;
    }
    let mut at = 0;
    while at < gaps.len() {
        let [from, to] = gaps[at];
        if to <= a {
            at += 1;
            continue;
        }
        if from >= b {
            break;
        }
        let (start, end) = (from.max(a), to.min(b));
        add(sums, start, colour, 1);
        add(sums, end, colour, -1);
        match (from < start, end < to) {
            (true, true) => {
                gaps[at] = [from, start];
                gaps.insert(at + 1, [end, to]);
                break;
            }
            (true, false) => {
                gaps[at] = [from, start];
                at += 1;
            }
            (false, true) => {
                gaps[at] = [end, to];
                break;
            }
            (false, false) => {
                gaps.remove(at);
            }
        }
    }
    gaps.is_empty() as usize
}
