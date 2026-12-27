use crate::sound::{Player, Write, SAMPLE};
use crate::stage::{Chips, Mark, BOTH_GATES, CHIP, CONTROL, GATE, SPEAKER};
use machine::FRAME_MS;
use session::{Put, Take};
use std::cell::{OnceCell, RefCell};

const SPEAKER_WAVE: u8 = 0xB6;
const CHIP_PORT: u16 = 0x388;
const FIRST: [u8; 3] = [0x01, 0x08, 0xBD];
const ORDER: [(u8, u8); 8] = [(0x20, 0x35), (0x40, 0x55), (0x60, 0x75), (0x80, 0x95), (0xE0, 0xF5), (0xC0, 0xC8), (0xA0, 0xA8), (0xB0, 0xB8)];

pub struct Heard {
    player: RefCell<Player>,
    ready: OnceCell<Vec<i16>>,
    from: (u64, u64),
    rate: u64,
    ends: u64,
    speed: u64,
    pub said: Vec<Write>,
}

pub fn registers() -> impl Iterator<Item = u8> {
    FIRST.into_iter().chain(ORDER.into_iter().flat_map(|(from, to)| from..=to))
}

pub fn ports(chips: &Chips, divisor: Option<u16>) -> Vec<(u16, u8)> {
    let mut list: Vec<(u16, u8)> = registers().flat_map(|register| [(CHIP_PORT, register), (CHIP_PORT + 1, chips.registers[register as usize])]).collect();
    if let Some(divisor) = divisor {
        let [low, high] = divisor.to_le_bytes();
        list.extend([(CONTROL, SPEAKER_WAVE), (SPEAKER, low), (SPEAKER, high)]);
    }
    list.push((GATE, chips.gates & BOTH_GATES));
    list
}

fn writes(marks: &[Mark]) -> Vec<(u16, u8)> {
    let mut list = Vec::new();
    for &(port, value) in marks {
        match port {
            _ if port & 0xFF00 == CHIP => list.extend([(CHIP_PORT, port as u8), (CHIP_PORT + 1, value)]),
            SPEAKER | GATE | SAMPLE | 0x220..=0x22F => list.push((port, value)),
            _ => {}
        }
    }
    list
}

impl Heard {
    pub fn new(speed: u64, now: u64) -> Heard {
        let mut player = Player::new(speed as u32);
        player.until(FRAME_MS);
        Heard { player: RefCell::new(player), ready: OnceCell::new(), from: (now, FRAME_MS * speed), rate: 1, ends: now + FRAME_MS, speed, said: Vec::new() }
    }

    fn cycles(&self, ms: u64, cycle: u64) -> u64 {
        self.from.1 + (ms.saturating_sub(self.from.0) * self.speed + cycle) / self.rate
    }

    pub fn pace(&mut self, now: u64, rate: u32) {
        if rate as u64 != self.rate {
            (self.from, self.rate) = ((now, self.cycles(now, 0)), rate as u64);
        }
    }

    pub fn begin(&mut self, now: u64) {
        let given = self.ready.take().is_some() && self.ends == now;
        let there = self.cycles(now, 0) / self.speed;
        if !given && there > 0 {
            self.player.get_mut().until(there);
        }
        self.ends = now + FRAME_MS;
        self.said.clear();
    }

    fn put(&mut self, list: &[(u16, u8)], (ms, cycle): (u64, u64), speed: u64) {
        let cycle = cycle * self.speed / speed.max(1);
        let there = self.cycles(ms, cycle);
        let at = Write { ms: there / self.speed + 1, cycle: (there % self.speed) as u32, port: 0, value: 0 };
        self.said.extend(list.iter().map(|&(port, value)| Write { ms: ms + 1, cycle: cycle as u32, port, value }));
        let player = self.player.get_mut();
        for &(port, value) in list {
            if port == GATE {
                player.read(&Write { port: GATE, ..at });
            }
            player.write(&Write { port, value, ..at });
        }
    }

    pub fn hear(&mut self, marks: &[Mark], at: (u64, u64), speed: u64) {
        self.put(&writes(marks), at, speed);
    }

    pub fn hear_registers(&mut self, chips: &Chips, changed: &[u8], at: (u64, u64), speed: u64) {
        let marks: Vec<Mark> = changed.iter().map(|&register| (CHIP | register as u16, chips.registers[register as usize])).collect();
        self.hear(&marks, at, speed);
    }

    pub fn take(&mut self, chips: &Chips, divisor: Option<u16>, at: (u64, u64), speed: u64) {
        self.put(&ports(chips, divisor), at, speed);
    }

    pub fn sound(&self) -> &[i16] {
        self.ready.get_or_init(|| self.player.borrow_mut().until(self.cycles(self.ends, 0) / self.speed))
    }

    pub fn keep(&self, to: &mut Put) {
        to.list([self.from.0, self.from.1, self.rate, self.ends, self.speed, self.ready.get().is_some() as u64]);
        to.bytes(&self.player.borrow().keep());
    }

    pub fn restore(from: &mut Take) -> Result<Heard, String> {
        let [zero, there, rate, ends, speed, taken] = from.list()?.try_into().map_err(|_| "the state of the sound does not fit")?;
        let player = Player::restore(from.bytes()?)?;
        let ready = OnceCell::new();
        if taken != 0 {
            let _ = ready.set(Vec::new());
        }
        Ok(Heard { player: RefCell::new(player), ready, from: (zero, there), rate: rate.max(1), ends, speed: speed.max(1), said: Vec::new() })
    }
}
