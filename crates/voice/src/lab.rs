use crate::code::compile;
use crate::mind::{Given, Host, Mind, Need};
use crate::words::{Area, Ground, Word, DOTS};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::rc::Rc;

const ENOUGH: usize = 3_000;
const LONG: u64 = 300_000_000;

fn print(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811C_9DC5, |print, &byte| (print ^ byte as u32).wrapping_mul(0x0100_0193))
}

struct Dice(u32);

impl Dice {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    fn byte(&mut self) -> u8 {
        let roll = self.next();
        match roll & 3 {
            0 | 1 => 0,
            2 => (roll >> 8) as u8 & 15,
            _ => (roll >> 8) as u8,
        }
    }
}

struct Stage {
    memory: Vec<u8>,
    lands: BTreeMap<u16, Vec<u8>>,
    colours: Vec<u8>,
    chip: [u8; 256],
    log: Vec<String>,
    said: usize,
}

impl Ground for Stage {
    fn get(&mut self, on: u16, at: usize) -> u8 {
        self.land(on)[at]
    }

    fn put(&mut self, on: u16, at: usize, color: u8) {
        self.land(on)[at] = color;
    }
}

impl Stage {
    fn land(&mut self, on: u16) -> &mut Vec<u8> {
        self.lands.entry(on).or_insert_with(|| (0..DOTS).map(|n| (n * 7 + on as usize) as u8).collect())
    }

    fn tell(&mut self, line: String) -> Result<(), String> {
        self.log.push(line);
        self.said += 1;
        if self.said > ENOUGH { Err("(enough".to_string()) } else { Ok(()) }
    }
}

fn at(segment: u16, offset: u16) -> Result<usize, String> {
    let at = (segment as usize * 16 + offset as usize) & 0xF_FFFF;
    if (0xA_0000..0xC_0000).contains(&at) { Err("picture memory".to_string()) } else { Ok(at) }
}

fn place(area: &Area) -> String {
    format!("{} {} {} {} {}", area.on, area.x, area.y, area.w, area.h)
}

fn or(value: Option<u8>) -> i32 {
    value.map_or(-1, i32::from)
}

impl Host for Stage {
    fn read(&mut self, segment: u16, offset: u16) -> Result<u8, String> {
        Ok(self.memory[at(segment, offset)?])
    }

    fn write(&mut self, segment: u16, offset: u16, value: u8) -> Result<(), String> {
        let at = at(segment, offset)?;
        self.memory[at] = value;
        self.tell(format!("w {at} {value}"))
    }

    fn grab(&mut self, area: Area) -> Result<Vec<u8>, String> {
        self.tell(format!("grab {}", place(&area)))?;
        self.land(area.on);
        Ok(area.grab(self))
    }

    fn colours(&mut self, first: usize, count: usize) -> Result<Vec<u8>, String> {
        self.tell("readPalette".to_string())?;
        Ok(self.colours[(first * 3).min(768)..((first + count) * 3).min(768)].to_vec())
    }

    fn say(&mut self, word: Word) -> Result<(), String> {
        let line = match &word {
            Word::Fill { to, color } => format!("fill {} {color}", place(to)),
            Word::Image { to, px, key } => format!("image {} {} {}", place(to), print(px), or(*key)),
            Word::Mask { to, bits, color, back, code } => format!("mask {} {} {color} {} {}", place(to), print(bits), or(*back), code.unwrap_or(-1)),
            Word::Copy { from, fx, fy, to, key } => format!("copy {from} {fx} {fy} {} {}", place(to), or(*key)),
            Word::Recolour { to, map } => format!("recolour {} {}", place(to), print(map)),
            Word::Line { on, ends: [x0, y0, x1, y1], color, dots } => {
                let dots = dots.iter().map(|(x, y)| format!("{x},{y}")).collect::<Vec<_>>().join(" ");
                format!("line {on} {x0} {y0} {x1} {y1} {color} {}", print(dots.as_bytes()))
            }
            Word::Palette { first, rgb } => {
                for (n, value) in rgb.iter().enumerate() {
                    self.colours[(*first as usize * 3 + n) % 768] = *value;
                }
                format!("palette {first} {}", rgb.iter().map(u8::to_string).collect::<Vec<_>>().join(","))
            }
            Word::Areas(picks) => format!("areas {}", picks.iter().map(|one| format!("{},{},{},{},{}", one.x0, one.y0, one.x1, one.y1, one.code)).collect::<Vec<_>>().join(" ")),
            Word::Tone { divisor, on } => format!("tone {} {}", divisor.map_or(-1, i32::from), on.map_or(-1, i32::from)),
            Word::Sample(value) => format!("sample {value}"),
            _ => {
                for (register, value) in word.chip(&self.chip) {
                    self.chip[register as usize] = value;
                    self.tell(format!("chip {register} {value}"))?;
                }
                return Ok(());
            }
        };
        self.tell(line)?;
        match &word {
            Word::Fill { to, .. } | Word::Image { to, .. } | Word::Mask { to, .. } | Word::Recolour { to, .. } => drop(self.land(to.on)),
            Word::Line { on, .. } => drop(self.land(*on)),
            Word::Copy { from, to, .. } => drop((self.land(*from).len(), self.land(to.on).len())),
            _ => {}
        }
        word.draw(self);
        Ok(())
    }
}

fn play(code: &str, seed: u32, saving: bool) -> (String, Vec<String>) {
    let program = match compile(code) {
        Ok(program) => Rc::new(program),
        Err(text) => return (format!("refused {text}"), Vec::new()),
    };
    let mut dice = Dice(seed.wrapping_mul(2_654_435_761).wrapping_add(12_345).max(1));
    let memory = (0..1 << 20).map(|_| dice.byte()).collect();
    let mut mind = Mind::new(program.clone());
    for register in &mut mind.registers {
        *register = dice.byte() as u16 | (dice.byte() as u16) << 8;
    }
    mind.registers[4] = 0x1000 + (dice.next() & 0x7FFF) as u16;
    for register in &mut mind.registers[8..] {
        *register = (dice.next() % 0x9000) as u16;
    }
    mind.flags = [dice.byte() & 1 != 0, dice.byte() & 1 != 0];
    mind.base = (dice.next() % 0x8000) as u16;
    let mut stage = Stage { memory, lands: BTreeMap::new(), colours: (0..768).map(|n| (n * 5 & 63) as u8).collect(), chip: [0; 256], log: Vec::new(), said: 0 };
    let end = loop {
        let need = mind.run(&mut stage, LONG);
        if saving {
            let mut put = session::Put::default();
            mind.keep(&mut put);
            let bytes = put.into_bytes();
            mind = Mind::restore(program.clone(), &mut session::Take::new(&bytes)).unwrap();
        }
        let line = match &need {
            Need::Done => break "done".to_string(),
            Need::More => break "long".to_string(),
            Need::Unseen(why) => break format!("unseen {why}"),
            Need::Fault(text) if text.contains("(enough") => break "enough".to_string(),
            Need::Fault(text) => {
                stage.log.push(format!("# {text}"));
                break "fault".to_string();
            }
            Need::Call { segment, offset, far } => format!("call {segment} {offset} {far}"),
            Need::Key => "key".to_string(),
            Need::KeyCode => "keyCode".to_string(),
            Need::Clicks(button) => format!("clicks {button}"),
            Need::Mouse => "mouse".to_string(),
            Need::PlaceMouse(x, y) => format!("placeMouse {x} {y}"),
            Need::Pointer { x, y, dots } => format!("pointer {x} {y} {}", print(dots)),
            Need::Wait(ms) => format!("wait {}", (ms * 1000.0 + 0.5).floor()),
            Need::WaitFrame => "waitFrame".to_string(),
            Need::Clock(divisor) => format!("clock {divisor}"),
            Need::SystemTick => "systemTick".to_string(),
            Need::TickDone => "tickDone".to_string(),
            Need::Mode(_) => "mode".to_string(),
            Need::Dos => format!("dos {}", mind.registers[..4].iter().map(u16::to_string).collect::<Vec<_>>().join(",")),
            Need::Write { handle, bytes } => format!("fileWrite {handle} {}", print(bytes)),
            Need::Read { handle, count } => format!("fileRead {handle} {count}"),
        };
        if stage.tell(line).is_err() {
            break "enough".to_string();
        }
        let given = match &need {
            Need::Call { .. } => {
                mind.registers[0] = dice.next() as u16;
                mind.registers[2] = dice.next() as u16;
                Given::Nothing
            }
            Need::Key => {
                let roll = dice.next();
                Given::Key((roll & 1 == 0).then_some(if roll & 2 != 0 { ((roll >> 8) as u8, 0) } else { (0, (roll >> 8) as u8) }))
            }
            Need::KeyCode => Given::Number((dice.next() & 255) as f64),
            Need::Clicks(_) => {
                let roll = dice.next();
                Given::Clicks { buttons: roll as u16 & 3, count: (roll >> 2) as u16 & 1, x: (dice.next() % 640) as u16, y: (dice.next() % 200) as u16 }
            }
            Need::Mouse => {
                let roll = dice.next();
                Given::Mouse { buttons: roll as u16 & 3, x: (dice.next() % 640) as u16, y: (dice.next() % 200) as u16 }
            }
            Need::Dos => {
                mind.registers[0] = dice.next() as u16;
                mind.flags[0] = dice.next() & 1 != 0;
                Given::Nothing
            }
            Need::Write { bytes, .. } => Given::Number(bytes.len() as f64),
            Need::Read { count, .. } => {
                let many = (*count).min(dice.next() as u16);
                Given::Bytes((0..many).map(|_| dice.byte()).collect())
            }
            _ => Given::Nothing,
        };
        mind.give(given);
    };
    let mut log = stage.log;
    if end != "fault" {
        let mut line = "r ".to_string() + &mind.registers.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
        let _ = write!(line, " {},{}", mind.flags[0] as u8, mind.flags[1] as u8);
        log.push(line);
    }
    log.push(format!("p {}", stage.lands.iter().map(|(on, land)| format!("{on}:{}", print(land))).collect::<Vec<_>>().join(",")));
    (end, log)
}

#[test]
fn like_node() {
    let Ok(folder) = std::env::var("VOICE_LAB") else { return };
    let read = |name: &str, usual: &str| std::env::var(name).unwrap_or(usual.to_string());
    let (seeds, only, detail, saving): (u32, _, _, _) = (read("VOICE_SEEDS", "2").parse().unwrap(), read("VOICE_ONLY", ""), read("VOICE_DETAIL", "") == "1", read("VOICE_SAVING", "") == "1");
    let list = std::fs::read_to_string(format!("{folder}/list.txt")).unwrap();
    let mut out = String::new();
    for line in list.lines() {
        let (key, file) = line.split_once(' ').unwrap();
        if !only.split(',').any(|part| key.contains(part)) {
            continue;
        }
        let code = std::fs::read_to_string(format!("{folder}/{file}")).unwrap();
        for seed in 1..=seeds {
            let (end, log) = play(&code, seed, saving);
            if detail {
                log.iter().for_each(|line| out += &format!("{line}\n"));
            }
            let counted: Vec<&str> = log.iter().map(String::as_str).filter(|line| !line.starts_with('#')).collect();
            out += &format!("{key} {seed} {end} {} {}\n", counted.len(), print(counted.join("\n").as_bytes()));
        }
    }
    std::fs::write(format!("{folder}/{}", read("VOICE_OUT", "r1.txt")), out).unwrap();
}
