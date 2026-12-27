use super::keep::{kept, Kept};
use super::mix::RATE;
use std::f64::consts::PI;
use std::sync::OnceLock;

const SPEED: f64 = 14_318_180.0 / 288.0 / RATE as f64;
const QUIET: i32 = 511;
const UNHEARD: i32 = 384;
const SLOW_STEP: u32 = 1 << 12;
const SLOW_ROUND: u32 = 256 << 12;
const FALLS: [u8; 16] = [64, 32, 24, 19, 16, 12, 11, 10, 8, 6, 5, 4, 3, 2, 1, 0];
const TIMES: [u8; 16] = [1, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 20, 24, 24, 30, 30];
const RISES: [i64; 13] = [69, 55, 46, 40, 35, 29, 23, 20, 19, 15, 11, 10, 9];
const PACES: [u32; 13] = [4, 5, 6, 7, 8, 10, 12, 14, 16, 20, 24, 28, 32];
const WAVE_AT: [usize; 8] = [0, 0x200, 0x200, 0x800, 0xA00, 0xC00, 0x100, 0x400];
const WAVE_MASK: [u32; 8] = [1023, 1023, 511, 511, 1023, 1023, 512, 1023];
const WAVE_START: [u32; 8] = [512, 0, 0, 0, 0, 512, 512, 256];
const SWAY: [i8; 8] = [1, 0, 1, 30, -127, -128, -127, -98];
const FALL_SHIFT: [u8; 4] = [31, 1, 2, 0];
const PAIRED: [u8; 18] = [0x01, 0x81, 0x02, 0x82, 0x04, 0x84, 0x40, 0x40, 0x40, 0x08, 0x88, 0x10, 0x90, 0x20, 0xA0, 0, 0, 0];
const FULL_RATE: u8 = 0x10;
const HOLD: u8 = 0x20;
const SWAYS: u8 = 0x40;

struct Tables {
    fade: [i32; 384],
    wave: [i32; 0x1000],
    falls: [u8; 128],
    swell: [u8; 52],
    times: [u32; 16],
    paces: [u32; 76],
    rises: [u32; 76],
    pulse: u32,
}

fn pace(rate: usize) -> (usize, u32) {
    match rate {
        0..=51 => (rate & 3, 12 - (rate as u32 >> 2)),
        52..=59 => (rate - 48, 0),
        _ => (12, 0),
    }
}

fn rise(rate: usize) -> u32 {
    let (index, shift) = pace(rate);
    let wanted = ((RISES[index] << shift) as f64 / SPEED) as i64 as i32;
    let mut guess = (SPEED * (PACES[index] << (21 - shift)) as f64) as i64 as i32;
    let (mut best, mut nearest) = (guess, 1 << 30);
    for _ in 0..16 {
        let (mut volume, mut samples, mut count) = (QUIET, 0, 0u32);
        while volume > 0 && samples < wanted * 2 {
            count = count.wrapping_add(guess as u32);
            let change = (count >> 24) as i32;
            count &= 0xFF_FFFF;
            if change != 0 {
                volume += (!volume * change) >> 3;
            }
            samples += 1;
        }
        let gap = wanted - samples;
        if gap.abs() < nearest {
            nearest = gap.abs();
            best = guess;
            if nearest == 0 {
                break;
            }
        }
        guess = (guess as f64 * ((wanted - gap) as f64 / wanted as f64)) as i64 as i32;
        if gap < 0 {
            guess += 1;
        }
    }
    best as u32
}

impl Tables {
    fn get() -> &'static Tables {
        static TABLES: OnceLock<Tables> = OnceLock::new();
        TABLES.get_or_init(Tables::new)
    }

    fn new() -> Tables {
        let decay = |i: usize| 2f64.powf(-1.0 + (255.0 - i as f64 * 8.0) * (1.0 / 256.0));
        let mut wave = [0; 0x1000];
        for i in 0..512 {
            wave[0x200 + i] = (((i as f64 + 0.5) * (PI / 512.0)).sin() * 4084.0) as i32;
            wave[i] = -wave[0x200 + i];
        }
        for i in 0..256 {
            wave[0x700 + i] = (0.5 + decay(i) * 4085.0) as i32;
            wave[0x6FF - i] = -wave[0x700 + i];
        }
        for i in 0..256 {
            for flat in [0x400, 0x500, 0x900, 0xC00, 0xD00] {
                wave[flat + i] = wave[0];
            }
            wave[0x800 + i] = wave[0x200 + i];
            wave[0xA00 + i] = wave[0x200 + i * 2];
            wave[0xB00 + i] = wave[i * 2];
            wave[0xE00 + i] = wave[0x200 + i * 2];
            wave[0xF00 + i] = wave[0x200 + i * 2];
        }
        let pitch = (0.5 + SPEED * 2048.0) as u32;
        Tables {
            fade: std::array::from_fn(|i| (0.5 + decay(i) * 65536.0) as i32 & 0xFFFF),
            wave,
            falls: std::array::from_fn(|i| ((i as i32 / 16 * 8 - FALLS[i % 16] as i32).max(0) * 4) as u8),
            swell: std::array::from_fn(|i| i.min(51 - i) as u8),
            times: TIMES.map(|times| pitch * times as u32),
            paces: std::array::from_fn(|rate| {
                let (index, shift) = pace(rate);
                (SPEED * (PACES[index] << (21 - shift)) as f64) as u32
            }),
            rises: std::array::from_fn(|rate| if rate < 62 { rise(rate) } else { 8 << 24 }),
            pulse: (0.5 + SPEED * SLOW_STEP as f64) as u32,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Off,
    Release,
    Hold,
    Decay,
    Attack,
}

impl Kept for Stage {
    fn put(&self, to: &mut Vec<u8>) {
        to.push(*self as u8);
    }

    fn take(from: &mut &[u8]) -> Option<Stage> {
        [Stage::Off, Stage::Release, Stage::Hold, Stage::Decay, Stage::Attack].get(u8::take(from)? as usize).copied()
    }
}

#[derive(Clone, Copy)]
struct Sway {
    shift: u32,
    down: bool,
    swell: u8,
}

#[derive(Clone)]
struct Operator {
    form: u8,
    wave: u32,
    pitch: u32,
    moving: u32,
    note: u32,
    times: u32,
    sway: u32,
    swaying: u8,
    hold_at: i32,
    quiet: i32,
    base: i32,
    volume: i32,
    attack: u32,
    decay: u32,
    release: u32,
    part: u32,
    still: u8,
    keys: u8,
    r20: u8,
    r40: u8,
    r60: u8,
    r80: u8,
    re0: u8,
    stage: Stage,
    swells: u8,
    scale: u8,
}

kept!(Operator {
    form, wave, pitch, moving, note, times, sway, swaying, hold_at, quiet, base, volume, attack, decay, release, part, still, keys, r20, r40, r60, r80, re0, stage, swells, scale,
});

impl Operator {
    fn new() -> Operator {
        Operator {
            form: 0,
            wave: 0,
            pitch: 0,
            moving: 0,
            note: 0,
            times: 0,
            sway: 0,
            swaying: 0,
            hold_at: QUIET,
            quiet: QUIET,
            base: QUIET,
            volume: QUIET,
            attack: 0,
            decay: 0,
            release: 0,
            part: 0,
            still: 1 << Stage::Off as u8,
            keys: 0,
            r20: 0,
            r40: 0,
            r60: 0,
            r80: 0,
            re0: 0,
            stage: Stage::Off,
            swells: 0,
            scale: 0,
        }
    }

    fn stand(&mut self, stage: Stage, still: bool) {
        self.still = self.still & !(1 << stage as u8) | (still as u8) << stage as u8;
    }

    fn pace(&self, table: &[u32; 76], rate: u8) -> u32 {
        match rate {
            0 => 0,
            rate => table[(rate as usize * 4) + self.scale as usize],
        }
    }

    fn shape_attack(&mut self) {
        self.attack = self.pace(&Tables::get().rises, self.r60 >> 4);
        self.stand(Stage::Attack, self.r60 >> 4 == 0);
    }

    fn shape_decay(&mut self) {
        self.decay = self.pace(&Tables::get().paces, self.r60 & 15);
        self.stand(Stage::Decay, self.r60 & 15 == 0);
    }

    fn shape_release(&mut self) {
        self.release = self.pace(&Tables::get().paces, self.r80 & 15);
        self.stand(Stage::Release, self.r80 & 15 == 0);
        if self.r20 & HOLD == 0 {
            self.stand(Stage::Hold, self.r80 & 15 == 0);
        }
    }

    fn shape_quiet(&mut self) {
        let falls = (self.note >> 16 & 0xFF) >> FALL_SHIFT[self.r40 as usize >> 6];
        self.quiet = ((self.r40 as i32 & 0x3F) << 2) + falls as i32;
    }

    fn shape_pitch(&mut self) {
        let (number, octave) = (self.note & 0x3FF, self.note >> 10 & 0xFF);
        self.pitch = (number << octave).wrapping_mul(self.times);
        self.swaying = 0;
        self.sway = 0;
        if self.r20 & SWAYS != 0 {
            self.swaying = (number >> 7) as u8;
            self.sway = ((self.swaying as u32) << octave).wrapping_mul(self.times);
        }
    }

    fn shape_scale(&mut self) {
        let mut scale = (self.note >> 24) as u8;
        if self.r20 & FULL_RATE == 0 {
            scale >>= 2;
        }
        if scale != self.scale {
            self.scale = scale;
            self.shape_attack();
            self.shape_decay();
            self.shape_release();
        }
    }

    fn write_20(&mut self, value: u8) {
        let change = self.r20 ^ value;
        if change == 0 {
            return;
        }
        self.r20 = value;
        self.swells = ((value as i8) >> 7) as u8;
        if change & FULL_RATE != 0 {
            self.shape_scale();
        }
        self.stand(Stage::Hold, value & HOLD != 0 || self.release == 0);
        if change & (0x0F | SWAYS) != 0 {
            self.times = Tables::get().times[value as usize & 15];
            self.shape_pitch();
        }
    }

    fn write_40(&mut self, value: u8) {
        if self.r40 != value {
            self.r40 = value;
            self.shape_quiet();
        }
    }

    fn write_60(&mut self, value: u8) {
        let change = self.r60 ^ value;
        self.r60 = value;
        if change & 0x0F != 0 {
            self.shape_decay();
        }
        if change & 0xF0 != 0 {
            self.shape_attack();
        }
    }

    fn write_80(&mut self, value: u8) {
        let change = self.r80 ^ value;
        if change == 0 {
            return;
        }
        self.r80 = value;
        let hold = value >> 4;
        self.hold_at = ((hold | (hold + 1) & 0x10) as i32) << 4;
        if change & 0x0F != 0 {
            self.shape_release();
        }
    }

    fn write_e0(&mut self, value: u8, forms: u8) {
        if self.re0 != value {
            self.re0 = value;
            self.form = value & forms;
        }
    }

    fn silent(&self) -> bool {
        self.quiet + self.volume >= UNHEARD && self.still & 1 << self.stage as u8 != 0
    }

    fn prepare(&mut self, sway: Sway) {
        self.base = self.quiet + (sway.swell & self.swells) as i32;
        self.moving = self.pitch;
        if (self.swaying as u32) >> sway.shift != 0 {
            let more = self.sway >> sway.shift;
            self.moving = match sway.down {
                true => self.moving.wrapping_sub(more),
                false => self.moving.wrapping_add(more),
            };
        }
    }

    fn key(&mut self, mask: u8, on: bool) {
        if on {
            if self.keys == 0 {
                self.wave = WAVE_START[self.form as usize] << 22;
                self.part = 0;
                self.stage = Stage::Attack;
            }
            self.keys |= mask;
        } else {
            self.keys &= !mask;
            if self.keys == 0 && self.stage != Stage::Off {
                self.stage = Stage::Release;
            }
        }
    }

    fn step(&mut self, add: u32) -> i32 {
        self.part = self.part.wrapping_add(add);
        let whole = self.part >> 24;
        self.part &= 0xFF_FFFF;
        whole as i32
    }

    fn fall(&mut self) -> i32 {
        self.volume += self.step(self.release);
        if self.volume >= QUIET {
            self.volume = QUIET;
            self.stage = Stage::Off;
        }
        self.volume
    }

    fn level(&mut self) -> i32 {
        self.base + self.shape()
    }

    fn shape(&mut self) -> i32 {
        match self.stage {
            Stage::Off => QUIET,
            Stage::Attack => {
                let change = self.step(self.attack);
                if change != 0 {
                    self.volume += (!self.volume * change) >> 3;
                    if self.volume < 0 {
                        self.volume = 0;
                        self.part = 0;
                        self.stage = Stage::Decay;
                    }
                }
                self.volume
            }
            Stage::Decay => {
                self.volume += self.step(self.decay);
                if self.volume >= self.hold_at {
                    if self.volume >= QUIET {
                        self.volume = QUIET;
                        self.stage = Stage::Off;
                    } else {
                        self.part = 0;
                        self.stage = Stage::Hold;
                    }
                }
                self.volume
            }
            Stage::Hold if self.r20 & HOLD != 0 => self.volume,
            Stage::Hold | Stage::Release => self.fall(),
        }
    }

    fn turn(&mut self) -> u32 {
        self.wave = self.wave.wrapping_add(self.moving);
        self.wave >> 22
    }

    fn heard(&self, at: u32, level: i32) -> i32 {
        if level >= UNHEARD {
            return 0;
        }
        let tables = Tables::get();
        let form = self.form as usize;
        (tables.wave[WAVE_AT[form] + (at & WAVE_MASK[form]) as usize] * tables.fade[level as usize]) >> 16
    }

    fn sound(&mut self, moved: i32) -> i32 {
        let level = self.level();
        let at = self.turn();
        self.heard(at.wrapping_add(moved as u32), level)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Join {
    Add,
    Chain,
    ChainChain,
    AddChain,
    ChainAdd,
    AddAdd,
    Drums,
}

impl Kept for Join {
    fn put(&self, to: &mut Vec<u8>) {
        to.push(*self as u8);
    }

    fn take(from: &mut &[u8]) -> Option<Join> {
        [Join::Add, Join::Chain, Join::ChainChain, Join::AddChain, Join::ChainAdd, Join::AddAdd, Join::Drums].get(u8::take(from)? as usize).copied()
    }
}

#[derive(Clone)]
struct Voice {
    parts: [Operator; 2],
    join: Join,
    wide: bool,
    note: u32,
    old: [i32; 2],
    back: u8,
    b0: u8,
    c0: u8,
    sides: [bool; 2],
}

kept!(Voice { parts, join, wide, note, old, back, b0, c0, sides });

#[derive(Clone)]
pub struct Chip {
    voices: [Voice; 18],
    slow: u32,
    sway_at: u8,
    swell_at: u8,
    sway_less: u8,
    swell_less: u8,
    noise_part: u32,
    noise: u32,
    r08: u8,
    r104: u8,
    rbd: u8,
    wide: bool,
}

kept!(Chip { voices, slow, sway_at, swell_at, sway_less, swell_less, noise_part, noise, r08, r104, rbd, wide });

impl Chip {
    pub fn new() -> Chip {
        let voice = Voice { parts: [Operator::new(), Operator::new()], join: Join::Chain, wide: false, note: 0, old: [0; 2], back: 31, b0: 0, c0: 0, sides: [true; 2] };
        let mut chip = Chip {
            voices: std::array::from_fn(|_| voice.clone()),
            slow: 0,
            sway_at: 0,
            swell_at: 0,
            sway_less: 0,
            swell_less: 0,
            noise_part: 0,
            noise: 1,
            r08: 0,
            r104: 0,
            rbd: 0,
            wide: false,
        };
        chip.write(0x105, 1);
        for register in (0..0x200).filter(|&register| register != 0x105) {
            chip.write(register, 0xFF);
            chip.write(register, 0);
        }
        chip.write(0x105, 0);
        for register in 0..0xFF {
            chip.write(register, 0xFF);
            chip.write(register, 0);
        }
        chip
    }

    pub fn is_wide(&self) -> bool {
        self.wide
    }

    fn pairs(&self, voice: usize) -> u8 {
        if self.wide { self.r104 & PAIRED[voice] } else { 0 }
    }

    fn set_note(&mut self, voice: usize, note: u32) {
        let voice = &mut self.voices[voice];
        let change = voice.note ^ note;
        voice.note = note;
        for part in &mut voice.parts {
            part.note = note;
            part.shape_pitch();
        }
        if change & 0xFF_0000 != 0 {
            voice.parts.iter_mut().for_each(Operator::shape_quiet);
        }
        if change & 0xFF00_0000 != 0 {
            voice.parts.iter_mut().for_each(Operator::shape_scale);
        }
    }

    fn tune(&mut self, voice: usize, pairs: u8) {
        let note = self.voices[voice].note & 0xFFFF;
        let falls = Tables::get().falls[note as usize >> 6] as u32;
        let split = if self.r08 & 0x40 != 0 { (note & 0x100) >> 8 } else { (note & 0x200) >> 9 };
        let note = note | ((note & 0x1C00) >> 9 | split) << 24 | falls << 16;
        self.set_note(voice, note);
        if pairs & 0x3F != 0 {
            self.set_note(voice + 1, note);
        }
    }

    fn write_a0(&mut self, voice: usize, value: u8) {
        let pairs = self.pairs(voice);
        if pairs > 0x80 {
            return;
        }
        let change = (self.voices[voice].note ^ value as u32) & 0xFF;
        if change != 0 {
            self.voices[voice].note ^= change;
            self.tune(voice, pairs);
        }
    }

    fn write_b0(&mut self, voice: usize, value: u8) {
        let pairs = self.pairs(voice);
        if pairs > 0x80 {
            return;
        }
        let change = (self.voices[voice].note ^ (value as u32) << 8) & 0x1F00;
        if change != 0 {
            self.voices[voice].note ^= change;
            self.tune(voice, pairs);
        }
        if (value ^ self.voices[voice].b0) & 0x20 != 0 {
            self.voices[voice].b0 = value;
            for voice in voice..=voice + (pairs & 0x3F != 0) as usize {
                self.voices[voice].parts.iter_mut().for_each(|part| part.key(1, value & 0x20 != 0));
            }
        }
    }

    fn write_c0(&mut self, voice: usize, value: u8) {
        if self.voices[voice].c0 != value {
            self.voices[voice].c0 = value;
            let back = value >> 1 & 7;
            self.voices[voice].back = if back == 0 { 31 } else { 9 - back };
            self.join(voice);
        }
    }

    fn join(&mut self, voice: usize) {
        let c0 = self.voices[voice].c0;
        if self.pairs(voice) & 0x3F != 0 {
            let first = voice - (PAIRED[voice] >> 7) as usize;
            let join = match (self.voices[first].c0 & 1, self.voices[first + 1].c0 & 1) {
                (0, 0) => Join::ChainChain,
                (1, 0) => Join::AddChain,
                (0, _) => Join::ChainAdd,
                _ => Join::AddAdd,
            };
            self.set_join(first, join);
        } else if PAIRED[voice] & 0x40 == 0 || self.rbd & 0x20 == 0 {
            self.set_join(voice, if c0 & 1 != 0 { Join::Add } else { Join::Chain });
        }
        if self.wide {
            self.voices[voice].sides = [c0 & 0x10 != 0, c0 & 0x20 != 0];
        }
    }

    fn set_join(&mut self, voice: usize, join: Join) {
        self.voices[voice].join = join;
        self.voices[voice].wide = self.wide;
    }

    fn write_bd(&mut self, value: u8) {
        let change = self.rbd ^ value;
        if change == 0 {
            return;
        }
        self.rbd = value;
        self.sway_less = if value & 0x40 != 0 { 0 } else { 1 };
        self.swell_less = if value & 0x80 != 0 { 0 } else { 2 };
        if value & 0x20 != 0 {
            if change & 0x20 != 0 {
                self.set_join(6, Join::Drums);
            }
            for (bit, voice, part) in [(0x10, 6, 0), (0x10, 6, 1), (0x01, 7, 0), (0x08, 7, 1), (0x04, 8, 0), (0x02, 8, 1)] {
                self.voices[voice].parts[part].key(2, value & bit != 0);
            }
        } else if change & 0x20 != 0 {
            self.join(6);
            self.voices[6..9].iter_mut().flat_map(|voice| &mut voice.parts).for_each(|part| part.key(2, false));
        }
    }

    fn part(&mut self, register: u16) -> Option<&mut Operator> {
        let (row, column) = (register / 8 % 4, register % 8);
        let voice = Chip::voice(register & 0x100 | row * 3 + column % 3)?;
        (row < 3 && column < 6).then(|| &mut self.voices[voice].parts[column as usize / 3])
    }

    fn voice(register: u16) -> Option<usize> {
        let at = register as usize & 0xF;
        let voice = if at < 6 { at % 3 * 2 + at / 3 } else { at };
        (at < 9).then_some(voice + if register & 0x100 != 0 { 9 } else { 0 })
    }

    pub fn write(&mut self, register: u16, value: u8) {
        match register & 0xFF {
            0x04 if register == 0x104 => {
                if (self.r104 ^ value) & 0x3F != 0 {
                    self.r104 = 0x80 | value & 0x3F;
                    (0..18).for_each(|voice| self.join(voice));
                }
            }
            0x05 if register == 0x105 => {
                if self.wide != (value & 1 != 0) {
                    self.wide = value & 1 != 0;
                    (0..18).for_each(|voice| self.join(voice));
                }
            }
            0x08 if register == 0x08 => self.r08 = value,
            0x20..=0x3F => self.part(register).into_iter().for_each(|part| part.write_20(value)),
            0x40..=0x5F => self.part(register).into_iter().for_each(|part| part.write_40(value)),
            0x60..=0x7F => self.part(register).into_iter().for_each(|part| part.write_60(value)),
            0x80..=0x9F => self.part(register).into_iter().for_each(|part| part.write_80(value)),
            0xA0..=0xAF => Chip::voice(register).into_iter().for_each(|voice| self.write_a0(voice, value)),
            0xBD if register == 0xBD => self.write_bd(value),
            0xB0..=0xBF => Chip::voice(register).into_iter().for_each(|voice| self.write_b0(voice, value)),
            0xC0..=0xCF => Chip::voice(register).into_iter().for_each(|voice| self.write_c0(voice, value)),
            0xE0..=0xFF => {
                let forms = if self.wide { 7 } else { 3 };
                self.part(register).into_iter().for_each(|part| part.write_e0(value, forms));
            }
            _ => (),
        }
    }

    fn sway(&mut self, samples: usize) -> (Sway, usize) {
        let tables = Tables::get();
        let sway = SWAY[self.sway_at as usize >> 2];
        let now = Sway { shift: (sway & 7) as u32 + self.sway_less as u32, down: sway < 0, swell: tables.swell[self.swell_at as usize] >> self.swell_less };
        let left = (SLOW_ROUND - self.slow + tables.pulse - 1) / tables.pulse;
        if left as usize > samples {
            self.slow += samples as u32 * tables.pulse;
            return (now, samples);
        }
        self.slow = (self.slow + left * tables.pulse) & (SLOW_ROUND - 1);
        self.sway_at = (self.sway_at + 1) & 31;
        self.swell_at = (self.swell_at + 1) % 52;
        (now, left as usize)
    }

    fn hiss(&mut self) -> u32 {
        self.noise_part += Tables::get().pulse;
        for _ in 0..self.noise_part >> 12 {
            self.noise ^= 0x80_0302 & 0u32.wrapping_sub(self.noise & 1);
            self.noise >>= 1;
        }
        self.noise_part &= SLOW_STEP - 1;
        self.noise
    }

    fn drums(&mut self) -> i32 {
        let hiss = self.hiss() & 1;
        let [base, snares, others] = &mut self.voices[6..9] else { unreachable!() };
        let [hat, snare] = &mut snares.parts;
        let [tom, cymbal] = &mut others.parts;
        let moved = base.feed();
        let mut sound = base.parts[1].sound(if base.c0 & 1 != 0 { 0 } else { moved });
        let (two, five) = (hat.turn(), cymbal.turn());
        let phase = match ((two & 0x88) ^ (two << 5 & 0x80)) | ((five ^ five << 2) & 0x20) {
            0 => 0,
            _ => 2,
        };
        let level = hat.level();
        sound += hat.heard(phase << 8 | 0x34 << (phase ^ hiss << 1), level);
        let level = snare.level();
        sound += snare.heard((0x100 + (two & 0x100)) ^ hiss << 8, level);
        sound += tom.sound(0);
        let level = cymbal.level();
        sound += cymbal.heard((1 + phase) << 8, level);
        sound << 1
    }

    fn silent(&self, voice: usize) -> bool {
        let part = |at: usize| self.voices[voice + at / 2].parts[at % 2].silent();
        match self.voices[voice].join {
            Join::Add => part(0) && part(1),
            Join::Chain => part(1),
            Join::ChainChain => part(3),
            Join::AddChain => part(0) && part(3),
            Join::ChainAdd => part(1) && part(3),
            Join::AddAdd => part(0) && part(2) && part(3),
            Join::Drums => false,
        }
    }

    fn sound(&mut self, voice: usize) -> i32 {
        let join = self.voices[voice].join;
        if join == Join::Drums {
            return self.drums();
        }
        let first = self.voices[voice].feed();
        let mut part = |at: usize, moved: i32| self.voices[voice + at / 2].parts[at % 2].sound(moved);
        match join {
            Join::Add => first + part(1, 0),
            Join::Chain => part(1, first),
            Join::ChainChain => {
                let next = part(1, first);
                let next = part(2, next);
                part(3, next)
            }
            Join::AddChain => {
                let next = part(1, 0);
                let next = part(2, next);
                first + part(3, next)
            }
            Join::ChainAdd => {
                let one = part(1, first);
                let next = part(2, 0);
                one + part(3, next)
            }
            _ => {
                let next = part(1, 0);
                let two = part(2, next);
                first + two + part(3, 0)
            }
        }
    }

    pub fn sounds(&mut self, count: usize) -> Vec<[i32; 2]> {
        let mut sounds = vec![[0; 2]; count];
        let mut from = 0;
        while from < count {
            let (sway, samples) = self.sway(count - from);
            let mut voice = 0;
            while voice < if self.wide { 18 } else { 9 } {
                let join = self.voices[voice].join;
                let used = match join {
                    Join::Add | Join::Chain => 1,
                    Join::Drums => 3,
                    _ => 2,
                };
                if self.silent(voice) {
                    self.voices[voice].old = [0; 2];
                    voice += used;
                    continue;
                }
                self.voices[voice..voice + used].iter_mut().flat_map(|voice| &mut voice.parts).for_each(|part| part.prepare(sway));
                let wide = self.voices[voice].wide;
                let sides = if wide && join != Join::Drums { self.voices[voice].sides } else { [true; 2] };
                let here = &mut sounds[from..from + samples];
                for at in 0..samples {
                    let more = self.sound(voice);
                    match (self.wide, wide) {
                        (true, false) => here[at / 2][at % 2] += more,
                        (false, true) => here.iter_mut().skip(at * 2).zip(sides).filter(|(_, heard)| *heard).for_each(|(sound, _)| *sound = sound.map(|side| side + more)),
                        _ => (0..2).filter(|&side| sides[side]).for_each(|side| here[at][side] += more),
                    }
                }
                voice += used;
            }
            from += samples;
        }
        sounds
    }
}

impl Voice {
    fn feed(&mut self) -> i32 {
        let moved = (self.old[0].wrapping_add(self.old[1]) as u32) >> self.back;
        self.old = [self.old[1], self.parts[0].sound(moved as i32)];
        self.old[0]
    }
}
