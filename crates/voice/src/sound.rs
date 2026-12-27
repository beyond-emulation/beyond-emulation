mod card;
mod chip;
mod keep;
mod mix;
mod music;
mod speaker;

use crate::listen::Inside;
use card::Card;
pub use card::{length, DIRECT};
use keep::{kept, Kept};
use mix::Mixer;
use music::Music;
use speaker::Speaker;

const MARK: [u8; 4] = *b"snd1";
const FIRST_CYCLES: u32 = 3000;
const AHEAD: u64 = 1;
pub const SAMPLE: u16 = 0x378;
pub const RESET: u16 = 0x226;
pub const TO_CARD: u16 = 0x22C;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Write {
    pub ms: u64,
    pub cycle: u32,
    pub port: u16,
    pub value: u8,
}

#[derive(Clone, Copy)]
struct Clock {
    cycles_a_ms: u32,
    ms: u64,
    cycle: u32,
}

kept!(Clock { cycles_a_ms, ms, cycle });

impl Clock {
    fn part(&self) -> f64 {
        self.cycle as f64 / self.cycles_a_ms as f64
    }

    fn whole(&self) -> f64 {
        self.ms as f64 + self.part()
    }
}

#[derive(Clone)]
pub struct Player {
    clock: Clock,
    begins: u32,
    mixer: Mixer,
    music: Music,
    speaker: Speaker,
    card: Card,
    samples: Vec<i16>,
}

kept!(Player { clock, begins, mixer, music, speaker, card, samples });

impl Player {
    pub fn new(cycles_a_ms: u32) -> Player {
        let mut player = Player {
            clock: Clock { cycles_a_ms, ms: 0, cycle: cycles_a_ms.saturating_sub(FIRST_CYCLES) },
            begins: 1,
            mixer: Mixer::new(),
            music: Music::new(),
            speaker: Speaker::new(),
            card: Card::new(),
            samples: Vec::new(),
        };
        player.fill(player.clock.part());
        player.samples.clear();
        player
    }

    pub fn begin(&mut self, ms: u64, cycle: u32) {
        self.go_to(ms.saturating_sub(1));
        self.begins = cycle;
        self.go_to(ms);
    }

    pub fn read(&mut self, look: &Write) {
        let Write { ms, cycle, port, value: early } = *look;
        self.go_to(ms);
        self.clock.cycle = cycle;
        match port {
            0x388 | 0x38A | 0x220 | 0x222 | 0x228 => {
                self.clock.cycle = cycle.saturating_add_signed(-(early as i8 as i32));
                self.fill(self.clock.part());
                self.clock.cycle = cycle;
            }
            0x42 | 0x61 => self.speaker.read(self.clock, port),
            _ => (),
        }
    }

    pub fn write(&mut self, write: &Write) {
        let Write { ms, cycle, port, value } = *write;
        self.go_to(ms);
        self.clock.cycle = cycle;
        match port {
            0x388..=0x38B | 0x220..=0x223 | 0x228 | 0x229 => {
                if port & 1 != 0 {
                    self.fill(self.clock.part());
                }
                self.music.write(self.clock, port, value);
            }
            0x42 | 0x43 | 0x61 => self.speaker.write(self.clock, port, value),
            SAMPLE => {
                if self.card.starts() {
                    self.fill(self.clock.part());
                }
                self.card.sample(self.clock, value);
            }
            0x224..=0x226 | 0x22C => {
                if self.card.stirs(self.clock, port, value) {
                    self.fill(self.clock.part());
                }
                self.card.write(self.clock, port, value);
                self.music.set_volume(self.card.music());
            }
            _ => (),
        }
    }

    pub fn inside(&self) -> Inside {
        self.speaker.inside()
    }

    pub fn until(&mut self, ms: u64) -> Vec<i16> {
        self.go_to(ms);
        std::mem::take(&mut self.samples)
    }

    pub fn keep(&self) -> Vec<u8> {
        let mut kept = MARK.to_vec();
        self.put(&mut kept);
        kept
    }

    pub fn restore(kept: &[u8]) -> Result<Player, String> {
        let mut rest = kept.strip_prefix(&MARK).ok_or("this is no kept sound")?;
        match Player::take(&mut rest) {
            Some(player) if rest.is_empty() => Ok(player),
            _ => Err("the kept sound is damaged".to_string()),
        }
    }

    fn go_to(&mut self, ms: u64) {
        while self.clock.ms + AHEAD < ms {
            let late = (self.clock.cycle + 1).saturating_sub(self.clock.cycles_a_ms);
            self.clock.ms += 1;
            self.clock.cycle = std::mem::replace(&mut self.begins, 1).max(late);
            self.fill(1.0);
            self.mixer.next();
            self.card.next();
            self.fill(self.clock.part());
        }
    }

    fn fill(&mut self, part: f64) {
        self.mixer.fill(self.clock, part, [&mut self.music, &mut self.speaker, &mut self.card], &mut self.samples);
    }
}
