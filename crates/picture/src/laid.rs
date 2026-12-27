use crate::scene::TOP;
use crate::stage::Top;

#[derive(Default, Clone)]
pub struct Laid {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

pub fn full(colour: [u8; 3]) -> [u8; 3] {
    colour.map(|part| part << 2 | part >> 4)
}

pub fn colour([red, green, blue]: [u8; 3]) -> u32 {
    (red as u32) << 16 | (green as u32) << 8 | blue as u32
}

impl Laid {
    pub fn plain(&mut self, tops: &[&Top], colours: &[[u8; 3]], dots: (usize, usize), times: usize) {
        (self.width, self.height) = (dots.0 * times, dots.1 * times);
        self.pixels.clear();
        self.pixels.resize(self.width * self.height, 0);
        for row in 0..dots.1 {
            let from = row * times * self.width;
            for across in 0..dots.0 {
                let at = row * dots.0 + across;
                if let Some(top) = tops.iter().rev().find(|top| top.marks[at] == TOP && top.is_flat(row)) {
                    let value = 0xFF00_0000 | colour(colours[top.dots[at] as usize]);
                    self.pixels[from + across * times..from + (across + 1) * times].fill(value);
                }
            }
            for below in 1..times {
                self.pixels.copy_within(from..from + self.width, from + below * self.width);
            }
        }
    }

    pub fn over(&self, into: &mut [u32]) {
        for (out, laid) in into.iter_mut().zip(&self.pixels) {
            match laid >> 24 {
                0 => {}
                0xFF => *out = laid & 0xFF_FFFF,
                part => {
                    let mix = |shift: u32| {
                        let (a, b) = (laid >> shift & 0xFF, *out >> shift & 0xFF);
                        (a + b * (255 - part) / 255).min(255) << shift
                    };
                    *out = mix(16) | mix(8) | mix(0);
                }
            }
        }
    }
}
