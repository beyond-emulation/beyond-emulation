use super::keep::{kept, Kept};
use super::mix::{Channel, Source};
use super::Clock;

const PLAIN_RATE: u32 = 22_050;
const MIDDLE: u8 = 0x80;
const FINE: u32 = 256;
const SMOOTH: u32 = 23_000;
const BUSY: f64 = 1000.0 / 1_000_000.0;
const DIRECT_BUSY: f64 = 26_173.0 / 1_000_000.0;
pub const DIRECT: u8 = 0x10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Idle,
    Direct,
    Held,
}

impl Kept for Mode {
    fn put(&self, to: &mut Vec<u8>) {
        to.push(*self as u8);
    }

    fn take(from: &mut &[u8]) -> Option<Mode> {
        [Mode::Idle, Mode::Direct, Mode::Held].get(u8::take(from)? as usize).copied()
    }
}

#[derive(Clone)]
pub struct Card {
    channel: Channel,
    mode: Mode,
    command: u8,
    given: Vec<u8>,
    resets: bool,
    passes: bool,
    busy: Option<f64>,
    rate: u32,
    held: u8,
    at: f64,
    index: u8,
    whole: [u8; 2],
    voice: [u8; 2],
    music: [u8; 2],
}

kept!(Card { channel, mode, command, given, resets, passes, busy, rate, held, at, index, whole, voice, music });

pub fn length(command: u8) -> usize {
    match command {
        0x04 | 0x08 | 0x0F | 0x10 | 0x38 | 0x40 | 0xE0 | 0xE2 | 0xE4 | 0xF9 => 1,
        0x05 | 0x0E | 0x14..=0x17 | 0x24 | 0x41 | 0x42 | 0x48 | 0x74..=0x77 | 0x80 | 0xFA => 2,
        0xB0..=0xCF => 3,
        _ => 0,
    }
}

fn loud(level: u8) -> f32 {
    let steps = 31 - level;
    let quieter = steps as f32 * 2.0 - if steps > 20 { 1.0 } else { 0.0 };
    10f32.powf(-0.05 * quieter)
}

fn both(one: [u8; 2], two: [u8; 2]) -> [f32; 2] {
    [0, 1].map(|side| loud(one[side]) * loud(two[side]))
}

impl Card {
    pub fn new() -> Card {
        let mut card = Card {
            channel: Channel::new(PLAIN_RATE as u64),
            mode: Mode::Idle,
            command: 0,
            given: Vec::new(),
            resets: false,
            passes: false,
            busy: None,
            rate: PLAIN_RATE,
            held: MIDDLE,
            at: 0.0,
            index: 0,
            whole: [31; 2],
            voice: [31; 2],
            music: [31; 2],
        };
        card.smooth();
        card.channel.turn(true);
        card
    }

    pub fn next(&mut self) {
        self.busy = self.busy.map(|until| until - 1.0);
    }

    fn deaf(&self, clock: Clock) -> bool {
        let began = clock.cycle as f64 - 1.0 - (clock.cycles_a_ms as u64 * 1020 * 3 / 4_000_000) as f64;
        self.busy.is_some_and(|until| began < until * clock.cycles_a_ms as f64)
    }

    fn completes(&self, value: u8) -> Option<u8> {
        match self.command {
            0 => (length(value) == 0).then_some(value),
            command => (self.given.len() + 1 >= length(command)).then_some(command),
        }
    }

    pub fn stirs(&self, clock: Clock, port: u16, value: u8) -> bool {
        match port {
            0x225 => matches!(self.index, 0x00 | 0x02 | 0x04 | 0x06 | 0x08 | 0x22 | 0x26 | 0x28 | 0x30..=0x37),
            0x226 => value & 1 != 0 && !self.resets && self.mode != Mode::Idle,
            0x22C if !self.passes && !self.deaf(clock) => match self.completes(value) {
                Some(DIRECT) => self.mode != Mode::Direct,
                Some(0x45 | 0x47 | 0xD0 | 0xD1 | 0xD3..=0xD6 | 0xD9 | 0xDA) => true,
                _ => false,
            },
            _ => false,
        }
    }

    pub fn starts(&self) -> bool {
        self.mode != Mode::Direct
    }

    pub fn sample(&mut self, clock: Clock, value: u8) {
        self.busy = Some(clock.part() + BUSY);
        self.command = 0;
        self.given.clear();
        self.play(clock, value);
    }

    pub fn write(&mut self, clock: Clock, port: u16, value: u8) {
        match port {
            0x224 => self.index = value,
            0x225 => self.set_level(value),
            0x226 => self.reset(value),
            0x22C if !self.deaf(clock) => self.hear(clock, value),
            _ => (),
        }
    }

    pub fn music(&self) -> [f32; 2] {
        both(self.whole, self.music)
    }

    fn set_level(&mut self, value: u8) {
        let pair = |value: u8| [(value >> 4) << 1 | 1, (value & 15) << 1 | 1];
        let twice = value & 15 | value << 4;
        match self.index {
            0x00 => [self.whole, self.voice, self.music] = [[31; 2]; 3],
            0x02 => self.whole = pair(twice),
            0x04 => self.voice = pair(value),
            0x06 => self.music = pair(twice),
            0x22 => self.whole = pair(value),
            0x26 => self.music = pair(value),
            0x30 | 0x31 => self.whole[self.index as usize & 1] = value >> 3,
            0x32 | 0x33 => self.voice[self.index as usize & 1] = value >> 3,
            0x34 | 0x35 => self.music[self.index as usize & 1] = value >> 3,
            0x0E => self.smooth(),
            _ => (),
        }
        self.channel.set_volume(1.0, both(self.whole, self.voice));
    }

    fn reset(&mut self, value: u8) {
        if value & 1 != 0 && !self.resets {
            self.mode = Mode::Idle;
            self.command = 0;
            self.given.clear();
            self.passes = false;
            self.rate = PLAIN_RATE;
            self.held = MIDDLE;
            self.channel.set_rate(PLAIN_RATE as u64, 1);
            self.smooth();
        }
        self.resets = value & 1 != 0;
        self.busy = None;
    }

    fn smooth(&mut self) {
        match self.mode {
            Mode::Direct => {
                self.channel.set_low(SMOOTH as u64, 2);
                self.channel.set_slope(SMOOTH * self.channel.parts());
            }
            _ => {
                self.channel.set_low(self.rate as u64 / 2, 1);
                self.channel.set_slope(0);
            }
        }
    }

    fn hear(&mut self, clock: Clock, value: u8) {
        self.busy = Some(clock.part() + if self.command == 0 && value == DIRECT { DIRECT_BUSY } else { BUSY });
        if self.passes {
            return;
        }
        let command = self.completes(value);
        match self.command {
            0 => self.command = value,
            _ => self.given.push(value),
        }
        let Some(command) = command else { return };
        match (command, &self.given[..]) {
            (DIRECT, &[sound]) => self.play(clock, sound),
            (0x40, &[steps]) => self.rate = 256_000_000 / (65_536 - ((steps as u32) << 8)),
            (0x41 | 0x42, &[high, low]) => self.rate = (high as u32) << 8 | low as u32,
            (0xD0 | 0xD5, _) => self.mode = Mode::Held,
            (0x34 | 0x35 | 0x37, _) => self.passes = true,
            _ => (),
        }
        self.command = 0;
        self.given.clear();
    }

    fn play(&mut self, clock: Clock, sound: u8) {
        self.mode = Mode::Direct;
        self.rate = PLAIN_RATE;
        let since = clock.whole() - self.at;
        self.at = clock.whole();
        self.channel.set_rate(((1000.0 / since).max(1000.0) * FINE as f64) as u64, FINE);
        self.smooth();
        for _ in 0..if self.channel.waiting() < 40 { 3 } else { 1 } {
            self.say(sound);
        }
        self.held = sound;
    }

    fn say(&mut self, sound: u8) {
        self.channel.add(&[[((sound ^ MIDDLE) as i8 as i32) << 8; 2]], true);
    }
}

impl Source for Card {
    fn channel(&mut self) -> &mut Channel {
        &mut self.channel
    }

    fn more(&mut self, _: Clock, count: usize) {
        match (self.mode, self.held) {
            (Mode::Direct, MIDDLE) => self.mode = Mode::Idle,
            (Mode::Direct, held) => (0..count).for_each(|_| self.say(held)),
            _ => (),
        }
    }
}
