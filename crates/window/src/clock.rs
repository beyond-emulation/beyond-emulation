use std::time::{Duration, Instant};

const ROOM: usize = 60_000;
const LONGEST: usize = 6;

pub const GAMES: [&str; 8] = ["input", "game", "sharp picture", "sign", "laying", "sound", "asleep", "the check's start"];
pub const INPUT: usize = 0;
pub const GAME: usize = 1;
pub const SHARP: usize = 2;
pub const SIGN: usize = 3;
pub const LAYING: usize = 4;
pub const SOUNDING: usize = 5;
pub const ASLEEP: usize = 6;
pub const OPENING: usize = 7;

pub const WINDOWS: [&str; 3] = ["following", "shrinking", "drawing"];
pub const FOLLOWING: usize = 0;
pub const SHRINKING: usize = 1;
pub const DRAWING: usize = 2;

pub struct Clock {
    name: &'static str,
    all: Vec<f32>,
}

pub struct Busy {
    on: bool,
    names: &'static [&'static str],
    began: Instant,
    last: Instant,
    written: usize,
    parts: Vec<Duration>,
    longest: Vec<(Duration, Duration, Vec<Duration>)>,
    clocks: Vec<Clock>,
}

fn ms(took: Duration) -> f32 {
    took.as_secs_f32() * 1000.0
}

impl Clock {
    pub fn new(name: &'static str, on: bool) -> Self {
        Self { name, all: Vec::with_capacity(if on { ROOM } else { 0 }) }
    }

    pub fn add(&mut self, took: Duration) {
        if self.all.len() < self.all.capacity() {
            self.all.push(ms(took));
        }
    }

    pub fn tell(&mut self) {
        let many = self.all.len();
        if many == 0 {
            return;
        }
        self.all.sort_by(f32::total_cmp);
        let at = |part: usize| self.all[(many * part / 100).min(many - 1)];
        let sum = self.all.iter().sum::<f32>();
        println!(
            "{}: {many} times, mean {:.2} ms, middle {:.2}, 99 of 100 under {:.2}, worst {:.2}, {:.0} ms in all",
            self.name,
            sum / many as f32,
            at(50),
            at(99),
            at(100),
            sum
        );
    }
}

impl Busy {
    pub fn new(on: bool, names: &'static [&'static str]) -> Self {
        let now = Instant::now();
        Self {
            on,
            names,
            began: now,
            last: now,
            written: 0,
            parts: vec![Duration::ZERO; names.len()],
            longest: Vec::new(),
            clocks: names.iter().map(|name| Clock::new(name, on)).collect(),
        }
    }

    pub fn off() -> Self {
        Self::new(false, &[])
    }

    pub fn add(&mut self, part: usize, since: Instant) {
        if self.on {
            let took = since.elapsed();
            self.parts[part] += took;
            self.clocks[part].add(took);
        }
    }

    pub fn begin(&mut self) {
        self.last = Instant::now();
        self.parts.iter_mut().for_each(|part| *part = Duration::ZERO);
    }

    pub fn close(&mut self) {
        if !self.on {
            return;
        }
        let now = Instant::now();
        let parts = std::mem::replace(&mut self.parts, vec![Duration::ZERO; self.names.len()]);
        self.longest.push((now - self.last, now - self.began, parts));
        self.longest.sort_by_key(|one| std::cmp::Reverse(one.0));
        self.longest.truncate(LONGEST);
        self.last = now;
    }

    pub fn written(&mut self, written: usize) {
        if !self.on || written == self.written {
            return;
        }
        if self.written > 0 {
            self.close();
        } else {
            self.begin();
        }
        self.written = written;
    }

    pub fn tell(&mut self, between: &str) {
        self.clocks.iter_mut().for_each(Clock::tell);
        for (took, at, parts) in &self.longest {
            let rest = took.saturating_sub(parts.iter().sum());
            let told: Vec<_> = self.names.iter().zip(parts).chain([(&"elsewhere", &rest)]).filter(|one| ms(*one.1) >= 0.1).map(|(name, took)| format!("{name} {:.1}", ms(*took))).collect();
            println!("{:.1} ms {between} at {:.1} s: {}", ms(*took), at.as_secs_f32(), told.join(", "));
        }
    }
}
