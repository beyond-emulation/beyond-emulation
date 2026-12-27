use crate::code::{compile, Program};
use crate::shadow::word;
use game::{read, Game};
use session::{Parts, Place, Regs, CS, EIP, ESP, SS};
use std::path::Path;
use std::rc::Rc;

const FOLDER: &str = "voice";
const ENDING: &str = "say";
const KNOWN: [&str; 6] = ["name", "means", "leaves out", "place", "returns", "time"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Back {
    Near,
    Far,
    Interrupt,
    To(i32),
}

pub struct Statement {
    pub name: String,
    pub means: String,
    pub leaves_out: String,
    pub place: Place,
    pub back: Back,
    pub more: u16,
    pub time: Option<(f64, f64)>,
    pub text: String,
    pub program: Rc<Program>,
}

impl Back {
    pub fn bytes(self) -> u16 {
        match self {
            Back::Near => 2,
            Back::Far => 4,
            Back::Interrupt => 6,
            Back::To(_) => 0,
        }
    }
}

impl Statement {
    pub fn new(text: &str) -> Result<Statement, String> {
        let text = text.replace("\r\n", "\n");
        let (head, code) = text.split_once("\n\n").ok_or("an empty line has to stand between the head and the function")?;
        let mut lines = Vec::new();
        for line in head.lines() {
            let (key, value) = line.split_once(':').ok_or_else(|| format!("{line}: write KEY: VALUE"))?;
            if !KNOWN.contains(&key.trim()) {
                return Err(format!("{key} is not known in a statement; known are {}", KNOWN.join(", ")));
            }
            lines.push((key.trim(), value.trim()));
        }
        let told = |wanted: &str| lines.iter().find(|line| line.0 == wanted).map(|line| line.1);
        let need = |wanted: &str| told(wanted).ok_or_else(|| format!("the line {wanted}: is missing"));
        let place: Place = need("place")?.parse()?;
        let mut words = need("returns")?.split_whitespace();
        let back = match words.next() {
            Some("near") => Back::Near,
            Some("far") => Back::Far,
            Some("interrupt") => Back::Interrupt,
            Some("to") => {
                let on: Place = words.next().ok_or("returns: write the place where the program goes on")?.parse()?;
                if on.part != place.part {
                    return Err(format!("returns: {on} is not in the part of {place}"));
                }
                Back::To(on.at as i32 - place.at as i32)
            }
            _ => return Err("returns: write near, far, interrupt or to PLACE".to_string()),
        };
        let more = words.next().map_or(Ok(0), str::parse).map_err(|_| "returns: the bytes taken off the stack are no number")?;
        let time = match told("time") {
            None => None,
            Some(text) => {
                let numbers: Vec<f64> = text.split_whitespace().filter_map(|word| word.parse().ok()).collect();
                let [once, each] = numbers[..] else { return Err("time: write the cycles for a call and for a dot".to_string()) };
                Some((once, each))
            }
        };
        Ok(Statement {
            name: need("name")?.to_string(),
            means: need("means")?.to_string(),
            leaves_out: need("leaves out")?.to_string(),
            place,
            back,
            more,
            time,
            program: Rc::new(compile(code)?),
            text,
        })
    }

    pub fn segment(&self, parts: &Parts) -> Option<u16> {
        parts.base(&self.place.part).map(|base| (base >> 4) as u16)
    }

    pub fn taken_off(&self) -> u16 {
        self.back.bytes() + self.more
    }

    pub fn way_back(&self, regs: &Regs, ram: &[u8]) -> (u32, u32) {
        let stack = regs[SS] * 16 + (regs[ESP] & 0xFFFF);
        match self.back {
            Back::Near => (regs[CS], word(ram, stack)),
            Back::Far | Back::Interrupt => (word(ram, stack + 2), word(ram, stack)),
            Back::To(on) => (regs[CS], regs[EIP].wrapping_add_signed(on) & 0xFFFF),
        }
    }
}

fn texts(folder: &Path) -> Result<Vec<(String, String)>, String> {
    let mut texts = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|ending| ending == ENDING) {
            let text = String::from_utf8(read(&path)?).map_err(|e| format!("{}: {e}", path.display()))?;
            texts.push((path.display().to_string(), text));
        }
    }
    texts.sort();
    Ok(texts)
}

pub fn statements(game: &Game) -> Result<Vec<Statement>, String> {
    let folder = game.path(FOLDER);
    if !folder.is_dir() {
        return Ok(Vec::new());
    }
    let mut all: Vec<Statement> = Vec::new();
    for (path, text) in texts(&folder)? {
        let one = Statement::new(&text).map_err(|why| format!("{path}: {why}"))?;
        if all.iter().any(|other| other.place == one.place) {
            return Err(format!("{path}: {} has a statement already", one.place));
        }
        all.push(one);
    }
    Ok(all)
}
