use super::keep::{kept, Kept};
use super::mix::{Channel, Source};
use super::Clock;
use crate::listen::Inside;

const TICKS: u64 = 1_193_182;
const RATE: u64 = 65_536;
const LOUD: f64 = 10_000.0;
const SPEED: f64 = LOUD * 2.0 * 44_100.0 / (0.010 * RATE as f64);
const FIRST: u64 = 1321;
const ROOM: usize = 8192;

fn length(count: u64) -> f64 {
    (1000f32 / TICKS as f32 * count as f32) as f64
}

fn decimal(value: u16) -> u16 {
    (0..4).rev().fold(0, |sum, place| sum * 10 + (value >> (place * 4) & 15))
}

#[derive(Clone)]
struct Counter {
    wanted: u64,
    count: u64,
    delay: f64,
    start: f64,
    now: f64,
    value: u16,
    last: u16,
    mode: u8,
    reads: u8,
    writes: u8,
    decimal: bool,
    fresh: bool,
    new_mode: bool,
    status: bool,
    update: bool,
    gate: bool,
}

kept!(Counter { wanted, count, delay, start, now, value, last, mode, reads, writes, decimal, fresh, new_mode, status, update, gate });

impl Counter {
    fn new() -> Counter {
        let mut counter = Counter {
            wanted: FIRST,
            count: FIRST,
            delay: 0.0,
            start: 0.0,
            now: 0.0,
            value: 0,
            last: 0,
            mode: 3,
            reads: 3,
            writes: 3,
            decimal: false,
            fresh: true,
            new_mode: false,
            status: false,
            update: false,
            gate: false,
        };
        counter.load();
        counter
    }

    fn load(&mut self) {
        self.count = self.wanted;
        self.delay = (1000 * (self.count - (self.mode == 2) as u64)) as f64 / TICKS as f64;
        self.last = self.count as u16;
    }

    fn begin(&mut self, at: f64) {
        self.start = at;
        self.now = at;
    }

    fn turn_over(&mut self, length: f64) {
        if self.now >= self.start + length {
            self.start += length;
            if std::mem::take(&mut self.update) {
                self.load();
            }
        }
    }

    fn follow(&mut self, at: f64) {
        self.now = at;
        if self.mode >= 2 {
            let half = self.delay / 2.0;
            self.turn_over(if self.mode == 3 { half } else { self.delay });
            let length = if self.mode == 3 { half } else { self.delay };
            if self.now >= self.start + length {
                self.start += ((self.now - self.start) / length).floor() * length;
            }
        }
        self.now = self.now.max(self.start);
    }

    fn look(&mut self) {
        if self.gate && !self.new_mode && (self.mode != 0 || self.writes != 0) {
            let past = self.now - self.start;
            let count = self.count as f64;
            self.last = match self.mode {
                0 | 4 => {
                    let gone = (past * TICKS as f64 / 1000.0) as u64;
                    match self.decimal {
                        true => (self.count.wrapping_sub(gone % 10_000).wrapping_add(10_000) % 10_000) as u16,
                        false => self.count.wrapping_sub(gone) as u16,
                    }
                }
                1 | 5 if past > self.delay => 0xFFFF,
                1 | 5 => (count - past * (TICKS as f64 / 1000.0)) as i64 as u16,
                2 => (count - past % self.delay / self.delay * count) as i64 as u16,
                _ => {
                    let twice = past % self.delay * 2.0;
                    let twice = if twice >= self.delay { twice - self.delay } else { twice };
                    (count - twice * count / self.delay) as i64 as u16 & 0xFFFE
                }
            };
        }
    }

    fn set_gate(&mut self, on: bool) {
        if self.gate == on {
            return;
        }
        if !on {
            self.look();
        }
        if matches!(self.mode, 0 | 4) {
            self.start = self.now - (1000 * (self.count as u16).wrapping_sub(self.last) as u64) as f64 / TICKS as f64;
        } else if on {
            self.begin(self.now);
            self.load();
        }
        self.gate = on;
    }
}

#[derive(Clone)]
struct Change {
    at: f64,
    level: bool,
}

kept!(Change { at, level });

#[derive(Clone)]
pub struct Speaker {
    channel: Channel,
    counter: Counter,
    switches: u8,
    mode: u8,
    heard: bool,
    running: bool,
    counting: bool,
    awaits_count: bool,
    awaits_gate: bool,
    level: bool,
    said: bool,
    next_most: f64,
    next_half: f64,
    most: f64,
    half: f64,
    pending: f64,
    at: f64,
    last: f64,
    wish: f64,
    loud: f64,
    woken: u64,
    changes: Vec<Change>,
}

kept!(Speaker {
    channel, counter, switches, mode, heard, running, counting, awaits_count, awaits_gate, level, said, next_most, next_half, most, half, pending, at, last, wish, loud, woken, changes,
});

impl Speaker {
    pub fn new() -> Speaker {
        let mut channel = Channel::new(RATE);
        channel.set_low(10_000, 3);
        channel.turn(true);
        Speaker {
            channel,
            counter: Counter::new(),
            switches: 0,
            mode: 3,
            heard: false,
            running: false,
            counting: false,
            awaits_count: false,
            awaits_gate: true,
            level: true,
            said: false,
            next_most: length(FIRST),
            next_half: length(FIRST) / 2.0,
            most: length(FIRST),
            half: length(FIRST) / 2.0,
            pending: 0.0,
            at: 0.0,
            last: 0.0,
            wish: 0.0,
            loud: 0.0,
            woken: 0,
            changes: Vec::new(),
        }
    }

    pub fn inside(&self) -> Inside {
        Inside {
            mode: self.mode,
            counting: self.counting,
            level: self.level,
            heard: self.heard,
            waiting: self.changes.len() as u64,
            woken: self.woken,
            at: self.at,
            last: self.last,
            half: self.half,
            next_half: self.next_half,
            wish: self.wish,
            loud: self.loud,
            start: self.counter.start,
            now: self.counter.now,
            delay: self.counter.delay,
            count: self.counter.count,
            update: self.counter.update,
        }
    }

    pub fn write(&mut self, clock: Clock, port: u16, value: u8) {
        match port {
            0x42 => self.write_count(clock, value),
            0x43 => self.write_mode(clock, value),
            _ => self.write_switches(clock, value),
        }
    }

    pub fn read(&mut self, clock: Clock, port: u16) {
        match port {
            0x42 if std::mem::take(&mut self.counter.status) => (),
            0x42 => {
                if self.counter.fresh {
                    self.look(clock);
                    self.counter.fresh = false;
                }
                self.counter.fresh |= self.counter.reads != 3;
                self.counter.reads = match self.counter.reads {
                    0 => 3,
                    3 => 0,
                    reads => reads,
                };
            }
            0x61 => self.look(clock),
            _ => (),
        }
    }

    fn look(&mut self, clock: Clock) {
        self.counter.follow(clock.whole());
        self.counter.look();
    }

    fn write_switches(&mut self, clock: Clock, value: u8) {
        let change = self.switches ^ value;
        self.switches = value;
        if change & 1 != 0 {
            self.counter.follow(clock.whole());
            self.counter.set_gate(value & 1 != 0);
        }
        if change & 3 != 0 {
            self.switch(clock, value & 2 != 0);
        }
    }

    fn write_mode(&mut self, clock: Clock, value: u8) {
        if value >= 0xC0 {
            if value & 0x28 == 0x08 {
                self.look(clock);
                self.counter.fresh = false;
            }
            if value & 0x1E == 0x08 && !self.counter.status {
                self.look(clock);
                self.counter.status = true;
            }
            return;
        }
        if value & 0xC0 != 0x80 {
            return;
        }
        self.look(clock);
        if value & 0x30 == 0 {
            self.counter.fresh = false;
            return;
        }
        let mode = value >> 1 & 7;
        let mode = if mode > 5 { mode - 4 } else { mode };
        self.counter.decimal = value & 1 != 0;
        if self.counter.decimal {
            self.counter.wanted = self.counter.wanted.min(9999);
        }
        self.counter.status = false;
        self.counter.update = false;
        self.counter.reads = value >> 4 & 3;
        self.counter.writes = value >> 4 & 3;
        self.counter.mode = mode;
        self.counter.new_mode = true;
        self.switch(clock, self.heard);
        self.set_mode(clock, mode);
    }

    fn write_count(&mut self, clock: Clock, value: u8) {
        let counter = &mut self.counter;
        match counter.writes {
            0 => {
                counter.value |= (value as u16) << 8;
                counter.writes = 3;
            }
            3 => {
                counter.value = value as u16;
                counter.writes = 0;
                if matches!(counter.mode, 0 | 4) {
                    counter.follow(clock.whole());
                    counter.look();
                    counter.update = false;
                }
                return;
            }
            1 => counter.value = value as u16,
            _ => counter.value = (value as u16) << 8,
        }
        if counter.decimal {
            counter.value = decimal(counter.value);
        }
        counter.fresh = true;
        counter.follow(clock.whole());
        counter.update = true;
        counter.wanted = match (counter.value, counter.mode) {
            (0, _) if counter.decimal => 10_000,
            (0, _) => 0x10000,
            (1, 2 | 3) if counter.decimal => 10_001,
            (1, 2 | 3) => 0x10001,
            (value, _) => value as u64,
        };
        let (count, mode) = (counter.wanted, counter.mode);
        if counter.new_mode || matches!(mode, 0 | 4) {
            counter.begin(clock.whole());
            counter.load();
        } else if matches!(mode, 2 | 3) {
            self.retune(clock, count);
            return;
        }
        self.counter.new_mode = false;
        self.tune(clock, count, mode);
    }

    fn wake(&mut self, clock: Clock) {
        if self.woken == 0 {
            self.channel.turn(true);
            self.last = 0.0;
        }
        self.woken = clock.ms;
        self.forward(clock.part());
    }

    fn note(&mut self, at: f64, level: bool) {
        if self.said != level {
            self.said = level;
            if self.changes.len() < ROOM {
                self.changes.push(Change { at, level });
            }
        }
    }

    fn say(&mut self, at: f64) {
        if self.heard {
            self.note(at, self.level);
        }
    }

    fn forward(&mut self, to: f64) {
        let mut passed = to - self.last;
        let mut from = self.last;
        self.last = to;
        match self.mode {
            0 | 1 => {
                if self.mode == 1 && (self.awaits_count || self.awaits_gate) || self.at >= self.most {
                    return;
                }
                self.at += passed;
                if self.at >= self.most {
                    self.level = true;
                    self.say(from + (self.most - self.at + passed));
                    self.awaits_gate |= self.mode == 1;
                }
            }
            2 => {
                while passed > 0.0 {
                    let low = self.at < self.half;
                    let goal = if low { self.half } else { self.most };
                    if self.at + passed < goal {
                        self.at += passed;
                        return;
                    }
                    let gone = goal - self.at;
                    from += gone;
                    passed -= gone;
                    self.level = low;
                    self.say(from);
                    self.at = if low { self.half } else { 0.0 };
                }
            }
            3 if self.counting => {
                while passed > 0.0 {
                    if self.at + passed < self.half {
                        self.at += passed;
                        return;
                    }
                    let gone = self.half - self.at;
                    from += gone;
                    passed -= gone;
                    self.level = !self.level;
                    self.say(from);
                    self.at = 0.0;
                    self.half = self.next_half;
                    self.most = self.next_most;
                }
            }
            4 if self.at < self.most => {
                if self.at + passed >= self.most {
                    self.level = false;
                    self.say(from + (self.most - self.at));
                    self.at = self.most;
                } else {
                    self.at += passed;
                }
            }
            _ => (),
        }
    }

    fn agree(&mut self, clock: Clock) {
        if !self.running {
            return;
        }
        self.counter.follow(clock.whole());
        let there = (self.counter.now - self.counter.start) % self.counter.delay;
        let mut apart = self.at - there;
        if self.mode == 3 {
            if apart >= self.half / 2.0 {
                apart -= self.half;
            }
        } else if apart >= self.half {
            apart -= self.most;
        }
        match apart.abs() >= 4.1 / clock.cycles_a_ms as f64 {
            true => self.at = there,
            false => self.at -= apart * 0.005,
        }
    }

    fn set_mode(&mut self, clock: Clock, mode: u8) {
        self.forward(clock.part());
        match mode {
            1 => {
                self.awaits_count = true;
                self.awaits_gate = false;
                self.level = true;
            }
            3 => {
                self.counting = false;
                self.level = true;
            }
            0 => (),
            _ => return,
        }
        self.mode = mode;
        self.say(clock.part());
    }

    fn retune(&mut self, clock: Clock, count: u64) {
        self.wake(clock);
        if self.mode == 3 {
            self.next_most = length(count);
            self.next_half = self.next_most / 2.0;
            if !self.counting {
                self.at = 0.0;
                self.most = self.next_most;
                self.half = self.next_half;
            }
        }
    }

    fn tune(&mut self, clock: Clock, count: u64, mode: u8) {
        self.wake(clock);
        self.at = 0.0;
        match mode {
            0 => {
                self.level = false;
                self.most = length(count);
                self.say(clock.part());
            }
            1 => {
                self.pending = length(count);
                if self.awaits_count {
                    self.awaits_count = false;
                    self.awaits_gate = true;
                }
            }
            2 => {
                self.level = false;
                self.say(clock.part());
                self.half = length(1);
                self.most = length(count);
            }
            3 => {
                self.next_most = length(count);
                self.next_half = self.next_most / 2.0;
                if !self.counting {
                    self.most = self.next_most;
                    self.half = self.next_half;
                    if self.running {
                        self.counting = true;
                        self.level = true;
                        self.say(clock.part());
                    }
                }
            }
            4 => {
                self.level = true;
                self.say(clock.part());
                self.most = length(count);
            }
            _ => return,
        }
        self.mode = mode;
        self.switch(clock, self.heard);
        self.agree(clock);
    }

    fn switch(&mut self, clock: Clock, heard: bool) {
        self.wake(clock);
        let ran = std::mem::replace(&mut self.running, self.switches & 1 != 0 && !self.counter.new_mode);
        self.heard = heard;
        if self.running && !ran {
            match self.mode {
                1 if !self.awaits_count => {
                    self.level = false;
                    self.at = 0.0;
                    self.most = self.pending;
                    self.awaits_gate = false;
                }
                3 => {
                    self.counting = true;
                    self.next_half = self.next_most / 2.0;
                    self.at = 0.0;
                    self.most = self.next_most;
                    self.half = self.next_half;
                    self.level = true;
                }
                _ => (),
            }
        } else if !self.running && self.mode == 3 {
            self.level = true;
            self.counting = false;
        }
        self.note(clock.part(), heard && self.level);
        self.agree(clock);
    }

    fn sound(&mut self, clock: Clock, used: &mut usize, from: f64, to: f64) -> f64 {
        let (mut at, mut sum) = (from, 0.0);
        while at < to {
            let mut end = to;
            if let Some(change) = self.changes.get(*used) {
                if change.at <= at {
                    self.wish = if change.level { LOUD } else { 0.0 };
                    if self.mode != 3 || self.most >= 1000.0 / RATE as f64 {
                        self.woken = clock.ms;
                    }
                    *used += 1;
                    continue;
                }
                end = end.min(change.at);
            }
            let long = end - at;
            let gap = self.wish - self.loud;
            let time = gap.abs() / SPEED;
            if gap == 0.0 {
                sum += self.loud * long;
                at += long;
            } else if time <= long {
                sum += time * self.loud;
                sum += time * gap / 2.0;
                at += time;
                self.loud = self.wish;
            } else {
                sum += self.loud * long;
                sum += (SPEED * long * long / 2.0).copysign(gap);
                self.loud += (SPEED * long).copysign(gap);
                at += long;
            }
        }
        sum
    }
}

impl Source for Speaker {
    fn channel(&mut self) -> &mut Channel {
        &mut self.channel
    }

    fn more(&mut self, clock: Clock, count: usize) {
        self.forward(1.0 + clock.part());
        self.agree(clock);
        self.last = clock.part();
        let step = 1.0001 / count as f64;
        let (mut from, mut used) = (0.0, 0);
        let mut sounds = Vec::with_capacity(count);
        for _ in 0..count {
            let sound = (self.sound(clock, &mut used, from, from + step) / step) as i16 as i32;
            sounds.push([sound; 2]);
            from += step;
        }
        self.channel.add(&sounds, true);
        if self.woken + 10_000 < clock.ms || !self.heard && self.woken + 1000 < clock.ms {
            if self.wish == 0.0 {
                self.woken = 0;
                self.channel.turn(false);
            } else {
                self.wish -= 1.0;
            }
        }
        self.changes.drain(..used);
        self.changes.iter_mut().take_while(|change| change.at >= 1.0).for_each(|change| change.at -= 1.0);
    }
}
