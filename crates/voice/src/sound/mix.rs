use super::keep::{kept, Kept};
use super::Clock;

pub const RATE: u32 = 44_100;
pub const WIDEST: usize = 45;
const PARTS: usize = 1000;
const LOUD: u32 = 13;
const ROOM: usize = 2048;
const STEP: i64 = (1 << 24) / RATE as i64;
const NEAR_FULL: i32 = 30_000 << LOUD;

#[derive(Clone)]
pub struct Channel {
    on: bool,
    volume: [i32; 2],
    low: [[i32; 2]; 3],
    low_share: i32,
    low_limit: u64,
    low_rounds: usize,
    low_in: bool,
    low_out: bool,
    at: u32,
    slope_at: u32,
    slope: u32,
    slope_wish: u32,
    rate: u32,
    full: u32,
    parts: u32,
    loaded: bool,
    now: [i32; 2],
    before: [i32; 2],
    step: [i32; 2],
    most: i32,
    ready: Vec<[i32; 2]>,
    taken: usize,
    done: usize,
}

kept!(Channel {
    on, volume, low, low_share, low_limit, low_rounds, low_in, low_out, at, slope_at, slope, slope_wish, rate, full, parts, loaded, now, before, step, most, ready, taken, done,
});

impl Channel {
    pub fn new(rate: u64) -> Channel {
        let mut channel = Channel {
            on: false,
            volume: [0; 2],
            low: [[0; 2]; 3],
            low_share: 0,
            low_limit: 0,
            low_rounds: 0,
            low_in: false,
            low_out: false,
            at: 0,
            slope_at: 0,
            slope: 0,
            slope_wish: 0,
            rate: 1,
            full: 1,
            parts: 1,
            loaded: false,
            now: [0; 2],
            before: [0; 2],
            step: [0; 2],
            most: 0,
            ready: Vec::with_capacity(ROOM),
            taken: 0,
            done: 0,
        };
        channel.set_rate(rate, 1);
        channel.set_volume(1.0, [1.0; 2]);
        channel
    }

    pub fn set_volume(&mut self, scale: f32, sides: [f32; 2]) {
        self.volume = sides.map(|side| ((1 << LOUD) as f32 * scale * side) as i64 as i32);
    }

    pub fn turn(&mut self, on: bool) {
        if on != self.on {
            self.on = on;
            if !on {
                self.at = 0;
            }
        }
    }

    pub fn parts(&self) -> u32 {
        self.parts
    }

    pub fn waiting(&self) -> usize {
        self.ready.len()
    }

    pub fn set_rate(&mut self, rate: u64, parts: u32) {
        if self.rate as u64 == rate && self.full == self.parts {
            return;
        }
        if self.parts != parts {
            let there = (self.at as u64).wrapping_mul(parts as u64).wrapping_mul(RATE as u64);
            self.at = (there / self.parts as u64) as u32;
            self.slope_at = self.at;
        }
        self.rate = rate as u32;
        self.full = parts.wrapping_mul(RATE);
        self.parts = parts;
        self.shape_slope();
        self.shape_low();
    }

    pub fn set_low(&mut self, limit: u64, rounds: usize) {
        if limit != self.low_limit || rounds != self.low_rounds {
            self.low_rounds = rounds;
            self.low_limit = limit;
            self.shape_low();
        }
    }

    pub fn set_slope(&mut self, wish: u32) {
        self.slope_wish = wish;
        self.shape_slope();
    }

    fn shape_slope(&mut self) {
        self.slope = self.slope_wish.max(self.rate);
        self.most = match self.slope_wish > 0 && self.slope_wish < self.rate {
            true => (self.slope_wish as u64 * 0x8000 / self.rate as u64) as i32,
            false => i32::MAX,
        };
    }

    fn shape_low(&mut self) {
        if self.low_limit == 0 {
            self.low_in = false;
            self.low_out = false;
            return;
        }
        self.low_in = self.rate > self.full;
        self.low_out = !self.low_in;
        let gap = match self.low_in {
            true => self.parts as f64 / self.rate as f64,
            false => 1.0 / RATE as f64,
        };
        let slowness = 1.0 / ((self.low_limit * 2) as f64 * std::f64::consts::PI);
        self.low_share = (gap / (slowness + gap) * 65536.0) as i32;
    }

    fn soften(&mut self, mut sound: [i32; 2]) -> [i32; 2] {
        let share = self.low_share as i64;
        for stage in &mut self.low[..self.low_rounds] {
            for (side, held) in sound.iter_mut().zip(stage) {
                let kept = *held as i64;
                *held = ((*side as i64 * share + ((kept << 16) - kept * share)) >> 16) as i32;
                *side = *held;
            }
        }
        sound
    }

    fn load(&mut self, sound: [i32; 2], one_side: bool, soften: bool) {
        self.before = self.now;
        self.now = match soften {
            true => self.soften(sound),
            false => sound,
        };
        self.step[0] = self.now[0].wrapping_sub(self.before[0]);
        self.step[1] = match one_side {
            true => self.step[0],
            false => self.now[1].wrapping_sub(self.before[1]),
        };
        if self.slope_wish != 0 {
            self.step = self.step.map(|step| step.max(-self.most).min(self.most));
        }
        self.loaded = true;
    }

    fn loud(&self, sound: [i32; 2]) -> [i32; 2] {
        [sound[0].wrapping_mul(self.volume[0]), sound[1].wrapping_mul(self.volume[1])]
    }

    fn run(&mut self, to: usize) -> bool {
        if self.ready.len() >= to {
            return false;
        }
        while self.slope_at < self.full {
            let part = |side: usize| self.before[side].wrapping_add((self.step[side] as i64 * self.slope_at as i64 / self.full as i64) as i32);
            self.ready.push(self.loud([part(0), part(1)]));
            self.at = self.at.wrapping_add(self.rate);
            self.slope_at = self.slope_at.wrapping_add(self.slope);
            if self.ready.len() >= to {
                return false;
            }
        }
        self.now = [0, 1].map(|side| self.before[side].wrapping_add(self.step[side]));
        while self.at < self.full {
            self.ready.push(self.loud(self.now));
            self.at = self.at.wrapping_add(self.rate);
            if self.ready.len() >= to {
                return false;
            }
        }
        true
    }

    pub fn add(&mut self, sounds: &[[i32; 2]], one_side: bool) {
        if self.ready.len() >= ROOM {
            return;
        }
        let mut sounds = sounds.iter().copied();
        if !self.loaded {
            let Some(first) = sounds.next() else { return };
            self.load(first, one_side, false);
            let Some(second) = sounds.next() else {
                self.at = self.full;
                self.slope_at = self.full;
                return;
            };
            self.load(second, one_side, false);
            self.at = 0;
            self.slope_at = 0;
        }
        loop {
            if self.at >= self.full {
                let Some(next) = sounds.next() else { return };
                self.load(next, one_side, self.low_in);
                self.at -= self.full;
                self.slope_at = self.at;
            }
            if !self.run(ROOM) {
                return;
            }
        }
    }

    fn short(&self, whole: usize) -> usize {
        let short = whole.saturating_sub(self.ready.len()) as u64;
        match short {
            0 => 0,
            _ => ((short * self.rate as u64 + self.at as u64 + self.full as u64 - 1) / self.full as u64) as usize + !self.loaded as usize,
        }
    }

    fn mix(&mut self, whole: usize, work: &mut [[i32; 2]; WIDEST]) {
        if self.ready.len() < whole {
            if self.loaded {
                self.run(whole);
            }
            if self.ready.len() < whole {
                self.at = self.at.min(self.full);
                self.ready.resize(whole, self.now);
            }
        }
        let count = (whole - self.done).min(whole.saturating_sub(self.taken));
        for step in 0..count {
            if self.low_out {
                self.ready[self.taken + step] = self.soften(self.ready[self.taken + step]);
            }
            let sound = self.ready[self.taken + step];
            for side in 0..2 {
                work[self.done + step][side] = work[self.done + step][side].wrapping_add(sound[side]);
            }
        }
        self.taken += count;
    }

    fn end(&mut self, width: usize) {
        self.done = 0;
        if self.ready.len() <= width {
            self.ready.clear();
            self.taken = 0;
        } else {
            self.ready.drain(..width);
            self.taken = self.taken.saturating_sub(width);
        }
    }
}

#[derive(Clone)]
pub struct Mixer {
    work: [[i32; 2]; WIDEST],
    width: usize,
    carry: usize,
    done: usize,
    centre: [i32; 2],
}

kept!(Mixer { work, width, carry, done, centre });

pub trait Source {
    fn channel(&mut self) -> &mut Channel;
    fn more(&mut self, clock: Clock, count: usize);
}

impl Mixer {
    pub fn new() -> Mixer {
        Mixer { work: [[0; 2]; WIDEST], width: RATE as usize / PARTS, carry: 0, done: 0, centre: [0; 2] }
    }

    pub fn fill(&mut self, clock: Clock, part: f64, sources: [&mut dyn Source; 3], out: &mut Vec<i16>) {
        let whole = ((part as f32 as f64 * (self.width * PARTS) as f64) as usize / PARTS).min(self.width);
        if whole <= self.done {
            return;
        }
        for source in sources {
            if source.channel().on {
                for _ in 0..2 {
                    match source.channel().short(whole) {
                        0 => break,
                        short => source.more(clock, short),
                    }
                }
                source.channel().mix(whole, &mut self.work);
            }
            source.channel().done = whole;
            if whole == self.width {
                source.channel().end(self.width);
            }
        }
        for sound in &mut self.work[self.done..whole] {
            for side in 0..2 {
                let moved = sound[side].wrapping_add(self.centre[side]);
                let hurry = if moved > -NEAR_FULL && moved < NEAR_FULL { 1 } else { 64 };
                self.centre[side] = self.centre[side].wrapping_sub(((moved as i64 * STEP * hurry) >> 24) as i32);
                sound[side] = moved;
                out.push(((moved as i64 * (1 << LOUD)) >> (LOUD * 2)).clamp(i16::MIN as i64, i16::MAX as i64) as i16);
            }
        }
        self.done = whole;
    }

    pub fn next(&mut self) {
        self.carry += RATE as usize % PARTS;
        self.width = RATE as usize / PARTS + self.carry / PARTS;
        self.carry %= PARTS;
        self.work = [[0; 2]; WIDEST];
        self.done = 0;
    }
}
