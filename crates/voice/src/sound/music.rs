use super::chip::Chip;
use super::keep::{kept, Kept};
use super::mix::{Channel, Source, RATE};
use super::Clock;

const LOUD: f32 = 1.5;
const LONG_AGO: u64 = 30_000;

#[derive(Clone)]
pub struct Music {
    channel: Channel,
    chip: Chip,
    register: u16,
    used: u64,
    keys: [bool; 18],
}

kept!(Music { channel, chip, register, used, keys });

impl Music {
    pub fn new() -> Music {
        let mut channel = Channel::new(RATE as u64);
        channel.set_volume(LOUD, [1.0; 2]);
        Music { channel, chip: Chip::new(), register: 0, used: 0, keys: [false; 18] }
    }

    pub fn set_volume(&mut self, sides: [f32; 2]) {
        self.channel.set_volume(LOUD, sides);
    }

    pub fn write(&mut self, clock: Clock, port: u16, value: u8) {
        self.used = clock.ms;
        self.channel.turn(true);
        if port & 1 == 0 {
            self.register = value as u16 | if port & 2 != 0 && (self.chip.is_wide() || value == 5) { 0x100 } else { 0 };
        } else if !matches!(self.register, 2..=4) {
            self.chip.write(self.register, value);
            if matches!(self.register & 0xFF, 0xB0..=0xB8) {
                self.keys[(self.register & 0xF) as usize + if self.register & 0x100 != 0 { 9 } else { 0 }] = value & 0x20 != 0;
            }
        }
    }
}

impl Source for Music {
    fn channel(&mut self) -> &mut Channel {
        &mut self.channel
    }

    fn more(&mut self, clock: Clock, count: usize) {
        self.channel.add(&self.chip.sounds(count.min(512)), !self.chip.is_wide());
        if clock.ms - self.used > LONG_AGO {
            match self.keys.contains(&true) {
                true => self.used = clock.ms,
                false => self.channel.turn(false),
            }
        }
    }
}
