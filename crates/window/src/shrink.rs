use std::arch::x86_64::*;
use std::ops::Range;

const APART: usize = 8;

type Size = (usize, usize);

#[derive(Default)]
struct Axis {
    from: usize,
    each: usize,
    firsts: Vec<usize>,
    shares: Vec<f32>,
}

#[derive(Default)]
pub struct Shrunk {
    from: Size,
    size: Size,
    across: Axis,
    down: Axis,
    seen: Vec<u32>,
    pub pixels: Vec<u32>,
}

impl Axis {
    fn new(from: usize, to: usize) -> Axis {
        let first = |at: usize| at * from / to;
        let end = |at: usize| ((at + 1) * from).div_ceil(to);
        let each = (0..to).map(|at| end(at) - first(at)).max().unwrap_or(1);
        let firsts: Vec<usize> = (0..to).map(|at| first(at).min(from - each)).collect();
        let shares = (0..to).flat_map(|at| (firsts[at]..firsts[at] + each).map(move |one| {
            let (left, right) = ((at * from).max(one * to), ((at + 1) * from).min((one + 1) * to));
            right.saturating_sub(left) as f32 / from as f32
        }));
        Axis { from, each, shares: shares.collect(), firsts }
    }

    fn of(&self, at: usize) -> (Range<usize>, &[f32]) {
        (self.firsts[at]..self.firsts[at] + self.each, &self.shares[at * self.each..][..self.each])
    }
}

fn bytes(row: &[u32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(row.as_ptr().cast(), row.len() * 4) }
}

#[inline(always)]
fn add_row(sums: &mut [f32], row: &[u8], share: f32) {
    for (sum, &part) in sums.iter_mut().zip(row) {
        *sum += part as i32 as f32 * share;
    }
}

#[inline(always)]
fn gather(line: &mut [u32], sums: &[f32], across: &Axis, each: usize) {
    for ((dot, &first), shares) in line.iter_mut().zip(&across.firsts).zip(across.shares.chunks_exact(each)) {
        let from = &sums[first * 4..][..each * 4];
        unsafe {
            let mut all = _mm_setzero_ps();
            for (one, share) in from.chunks_exact(4).zip(shares) {
                all = _mm_add_ps(all, _mm_mul_ps(_mm_loadu_ps(one.as_ptr()), _mm_set1_ps(*share)));
            }
            let whole = _mm_cvtps_epi32(all);
            let pairs = _mm_packs_epi32(whole, whole);
            *dot = _mm_cvtsi128_si32(_mm_packus_epi16(pairs, pairs)) as u32;
        }
    }
}

#[inline(always)]
fn lines((across, down): (&Axis, &Axis), from: &[u32], rows: Range<usize>, to: &mut [u32]) {
    let (wide, size) = (from.len() / down.from, across.firsts.len());
    let mut sums = vec![0f32; wide * 4];
    for (at, line) in rows.zip(to.chunks_exact_mut(size)) {
        sums.fill(0.0);
        let (rows, shares) = down.of(at);
        for (row, share) in rows.zip(shares).filter(|one| *one.1 > 0.0) {
            add_row(&mut sums, bytes(&from[row * wide..][..wide]), *share);
        }
        match across.each {
            1 => gather(line, &sums, across, 1),
            2 => gather(line, &sums, across, 2),
            3 => gather(line, &sums, across, 3),
            4 => gather(line, &sums, across, 4),
            many => gather(line, &sums, across, many),
        }
    }
}

#[target_feature(enable = "avx2,fma")]
unsafe fn lines_wide(axes: (&Axis, &Axis), from: &[u32], rows: Range<usize>, to: &mut [u32]) {
    lines(axes, from, rows, to);
}

impl Shrunk {
    pub fn fit(&mut self, from: Size, size: Size) -> bool {
        if (self.from, self.size) == (from, size) {
            return false;
        }
        let empty = |(wide, high): Size| vec![0; wide * high];
        *self = Shrunk { from, size, across: Axis::new(from.0, size.0), down: Axis::new(from.1, size.1), seen: empty(from), pixels: empty(size) };
        true
    }

    pub fn make(&mut self, rows: Range<usize>) {
        let (axes, wide) = ((&self.across, &self.down), self.size.0);
        let to = &mut self.pixels[rows.start * wide..rows.end * wide];
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            unsafe { lines_wide(axes, &self.seen, rows, to) }
        } else {
            lines(axes, &self.seen, rows, to);
        }
    }

    pub fn follow(&mut self, new: &[u32], rows: Range<usize>) -> Vec<Range<usize>> {
        let wide = self.from.0;
        let mut other = vec![false; self.from.1];
        for row in rows {
            let line = row * wide..(row + 1) * wide;
            if self.seen[line.clone()] != new[line.clone()] {
                self.seen[line.clone()].copy_from_slice(&new[line]);
                other[row] = true;
            }
        }
        let mut bands: Vec<Range<usize>> = Vec::new();
        for at in 0..self.size.1 {
            let (rows, shares) = self.down.of(at);
            if rows.zip(shares).any(|(row, share)| other[row] && *share > 0.0) {
                match bands.last_mut().filter(|band| band.end + APART >= at) {
                    Some(band) => band.end = at + 1,
                    None => bands.push(at..at + 1),
                }
            }
        }
        bands
    }
}
