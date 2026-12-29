use session::Picture;

const REACH: f32 = 2.0;

struct Taps {
    first: Vec<usize>,
    shares: Vec<f32>,
    each: usize,
}

fn cubic(at: f32) -> f32 {
    let at = at.abs();
    if at < 1.0 {
        1.0 + at * at * (1.5 * at - 2.5)
    } else if at < 2.0 {
        2.0 + at * (at * (2.5 - 0.5 * at) - 4.0)
    } else {
        0.0
    }
}

impl Taps {
    fn new(from: usize, to: usize) -> Self {
        let step = from as f32 / to as f32;
        let coarse = step.max(1.0);
        let each = ((REACH * coarse * 2.0).ceil() as usize + 1).min(from);
        let (mut first, mut shares) = (Vec::with_capacity(to), Vec::with_capacity(to * each));
        for at in 0..to {
            let middle = (at as f32 + 0.5) * step - 0.5;
            let start = ((middle - REACH * coarse).ceil().max(0.0) as usize).min(from - each);
            let own: Vec<f32> = (start..start + each).map(|one| cubic((one as f32 - middle) / coarse)).collect();
            let sum: f32 = own.iter().sum();
            first.push(start);
            shares.extend(own.iter().map(|share| share / sum));
        }
        Self { first, shares, each }
    }

    fn of(&self, at: usize) -> (usize, &[f32]) {
        (self.first[at], &self.shares[at * self.each..][..self.each])
    }
}

pub fn scaled(picture: &Picture, (wide, high): (usize, usize)) -> Vec<u32> {
    let (across, along) = (Taps::new(picture.width, wide), Taps::new(picture.height, high));
    let mut out = Vec::with_capacity(wide * high);
    let mut row = vec![[0f32; 4]; picture.width];
    for y in 0..high {
        row.fill([0.0; 4]);
        let (first, shares) = along.of(y);
        for (line, share) in picture.pixels.chunks_exact(picture.width).skip(first).zip(shares) {
            for (sum, dot) in row.iter_mut().zip(line) {
                for (part, byte) in sum.iter_mut().zip(dot.to_le_bytes()) {
                    *part += byte as f32 * share;
                }
            }
        }
        for x in 0..wide {
            let (first, shares) = across.of(x);
            let mut all = [0.5f32; 4];
            for (dot, share) in row[first..].iter().zip(shares) {
                for (part, one) in all.iter_mut().zip(dot) {
                    *part += one * share;
                }
            }
            out.push(u32::from_le_bytes(all.map(|part| part as u8)));
        }
    }
    out
}
