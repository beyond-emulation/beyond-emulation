use crate::pieces::{Interpreter, Lying, Pieces};
use crate::place::Place;
use std::ops::Range;

const WINDOW: usize = 16;
const WINDOWS: usize = 24;
const CONVENTIONAL: usize = 0xA0000;
const LOWEST: usize = 0x50;
const BEFORE_A_PROGRAM: usize = 0x100;

pub struct Part {
    pub name: String,
    pub file: Vec<u8>,
    pub header: usize,
    pub lead: usize,
    pub image: usize,
    pub size: usize,
    stem: String,
    program: bool,
    listed: bool,
    windows: Vec<(usize, [u8; WINDOW])>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Loaded {
    pub base: u32,
    pub end: u32,
    pub part: usize,
    pub by_dos: bool,
}

pub struct Parts {
    known: Vec<Part>,
    loaded: Vec<Loaded>,
    running: Vec<usize>,
    pieces: Option<Pieces>,
}

struct Block {
    at: usize,
    owner: usize,
    size: usize,
}

struct Program {
    segment: usize,
    name: String,
    paragraphs: usize,
}

fn word(data: &[u8], at: usize) -> usize {
    data.get(at..at + 2).map_or(0, |two| u16::from_le_bytes([two[0], two[1]]) as usize)
}

fn programs(ram: &[u8]) -> Vec<Program> {
    let is_one = |&segment: &usize| {
        let at = segment * 16;
        ram[at..].starts_with(&[0xCD, 0x20]) && matches!(ram[at - 16], b'M' | b'Z') && word(ram, at - 15) == segment
    };
    let told = |segment: usize| {
        let at = segment * 16;
        let name = ram[at - 8..at].iter().take_while(|&&letter| letter > b' ').map(|letter| letter.to_ascii_uppercase() as char).collect();
        Program { segment, name, paragraphs: word(ram, at - 13) }
    };
    (LOWEST..CONVENTIONAL / 16).filter(is_one).map(told).collect()
}

fn blocks(ram: &[u8]) -> Vec<Block> {
    let chain = |first: usize| {
        let (mut at, mut blocks) = (first, Vec::new());
        while at < CONVENTIONAL / 16 - 1 {
            let block = Block { at, owner: word(ram, at * 16 + 1), size: word(ram, at * 16 + 3) };
            let next = at + block.size + 1;
            blocks.push(block);
            match ram[at * 16] {
                b'M' => at = next,
                b'Z' => break,
                _ => return None,
            }
        }
        Some(blocks)
    };
    (LOWEST..CONVENTIONAL / 16).filter(|&first| ram[first * 16] == b'M').find_map(chain).unwrap_or_default()
}

impl Part {
    fn read(path: &str, file: Vec<u8>) -> Part {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_ascii_uppercase();
        let (stem, extension) = name.rsplit_once('.').unwrap_or((&name, ""));
        let exe = file.len() >= 28 && matches!(&file[..2], b"MZ" | b"ZM");
        let com = !exe && extension == "COM";
        let (header, end) = if exe {
            let end = (word(&file, 4) * 512).saturating_sub((512 - word(&file, 2) % 512) % 512).min(file.len());
            ((word(&file, 8) * 16).min(end), end)
        } else {
            (0, file.len())
        };
        let image = &file[header..end];
        let table = word(&file, 24);
        let fixed: Vec<usize> = if exe {
            (0..word(&file, 6)).map(|i| word(&file, table + i * 4 + 2) * 16 + word(&file, table + i * 4)).collect()
        } else {
            Vec::new()
        };
        let usable = |at: usize| -> Option<(usize, [u8; WINDOW])> {
            let window: [u8; WINDOW] = image.get(at..at + WINDOW)?.try_into().ok()?;
            let mut different = window.to_vec();
            different.sort_unstable();
            different.dedup();
            (different.len() >= 9 && !fixed.iter().any(|&f| f + 2 > at && f < at + WINDOW)).then_some((at, window))
        };
        let from = |start: usize| (start..image.len()).step_by(WINDOW).filter_map(usable).collect::<Vec<_>>();
        let code = if exe { from(word(&file, 22) * 16) } else { Vec::new() };
        let all = if code.len() >= WINDOWS { code } else { from(0) };
        let few = WINDOWS.min(all.len());
        let windows: Vec<(usize, [u8; WINDOW])> = (0..few).map(|i| all[i * all.len() / few]).collect();
        let (least, most) = (word(&file, 10), word(&file, 12));
        let lead = if com { BEFORE_A_PROGRAM } else { 0 };
        Part {
            name: stem.to_string(),
            stem: stem.to_string(),
            header,
            lead,
            image: image.len(),
            size: lead + image.len() + if exe { least * 16 } else { 0 },
            program: exe || com,
            listed: com || exe && (least, most) != (0, 0),
            windows: if windows.len() >= 4 { windows } else { Vec::new() },
            file,
        }
    }

    fn share(&self, ram: &[u8], base: usize) -> f32 {
        let (all, most) = (self.windows.len(), self.windows.len() / 2);
        let mut wrong = 0;
        for (at, window) in &self.windows {
            let at = base + self.lead + at;
            if ram.get(at..at + WINDOW) != Some(window.as_slice()) {
                wrong += 1;
                if wrong > most {
                    return 0.0;
                }
            }
        }
        if all == 0 { 0.0 } else { (all - wrong) as f32 / all as f32 }
    }

    fn places(&self, ram: &[u8]) -> Vec<(f32, usize)> {
        if self.windows.is_empty() {
            return Vec::new();
        }
        let end = CONVENTIONAL.saturating_sub(self.lead + self.image) / 16;
        (LOWEST..end).map(|segment| (self.share(ram, segment * 16), segment * 16)).filter(|found| found.0 >= 0.5).collect()
    }

    fn base_in(&self, segment: usize) -> usize {
        segment * 16 + BEFORE_A_PROGRAM - self.lead
    }
}

impl Parts {
    pub fn new(files: Vec<(String, Vec<u8>)>) -> Parts {
        let mut known: Vec<Part> = files.iter().map(|(path, file)| Part::read(path, file.clone())).collect();
        let stems: Vec<(String, bool)> = known.iter().map(|part| (part.stem.clone(), part.program)).collect();
        for (part, (path, _)) in known.iter_mut().zip(&files) {
            if stems.iter().filter(|(stem, program)| *stem == part.stem && (*program || !part.program)).count() > 1 {
                part.name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_ascii_uppercase();
            }
        }
        known.sort_by(|a, b| a.name.cmp(&b.name));
        Parts { known, loaded: Vec::new(), running: Vec::new(), pieces: None }
    }

    pub fn with_script(mut self, interpreter: Interpreter) -> Result<Parts, String> {
        self.pieces = Some(Pieces::new(interpreter)?);
        Ok(self)
    }

    pub fn pieces(&self) -> Option<&Pieces> {
        self.pieces.as_ref()
    }

    pub(crate) fn set_lying(&mut self, lying: Vec<Lying>) {
        self.pieces.iter_mut().for_each(|pieces| pieces.set_lying(lying.clone()));
    }

    fn within(&self) -> Range<usize> {
        match self.pieces.as_ref().map(|pieces| &pieces.told().within) {
            Some(Some((place, bytes))) => self.linear(place).map_or(0..0, |at| at as usize..(at + bytes) as usize),
            _ => 0..CONVENTIONAL,
        }
    }

    pub(crate) fn find_pieces(&mut self, ram: &[u8]) -> bool {
        let within = self.within();
        self.pieces.as_mut().is_some_and(|pieces| pieces.find(ram, within))
    }

    pub(crate) fn is_read(&self, ram: &[u8], read: Range<usize>) -> bool {
        self.pieces.as_ref().is_some_and(|pieces| pieces.touched(ram, read, self.within()))
    }

    fn missing(&self) -> impl Iterator<Item = &Part> {
        let is_there = |which: usize| self.loaded.iter().any(|loaded| loaded.part == which);
        self.known.iter().enumerate().filter(move |(which, part)| !part.program && !is_there(*which)).map(|one| one.1)
    }

    pub(crate) fn waits(&self) -> bool {
        self.missing().next().is_some()
    }

    pub(crate) fn comes(&self, ram: &[u8], read: Range<usize>) -> bool {
        let Some(first) = ram.get(read).and_then(|read| read.first_chunk::<WINDOW>()) else { return false };
        first.iter().any(|byte| byte != &first[0]) && self.missing().any(|part| part.file.windows(WINDOW).any(|window| window == first))
    }

    pub(crate) fn is_intact(&self, ram: &[u8], linear: u32, bytes: usize) -> bool {
        self.pieces.as_ref().is_none_or(|pieces| pieces.is_intact(ram, linear, bytes))
    }

    pub fn known(&self) -> &[Part] {
        &self.known
    }

    pub fn loaded(&self) -> &[Loaded] {
        &self.loaded
    }

    pub fn name(&self, loaded: &Loaded) -> &str {
        &self.known[loaded.part].name
    }

    pub(crate) fn set_loaded(&mut self, loaded: Vec<(String, u32, u32, bool)>) {
        self.running.clear();
        self.loaded = loaded
            .into_iter()
            .filter_map(|(name, base, end, by_dos)| Some(Loaded { base, end, by_dos, part: self.known.iter().position(|part| part.name == name)? }))
            .collect();
    }

    pub fn find(&mut self, ram: &[u8]) -> bool {
        let mut loaded: Vec<Loaded> = Vec::new();
        for program in programs(ram) {
            let named = self.known.iter().enumerate().filter(|(_, part)| part.listed && part.stem == program.name);
            let best = named.max_by(|a, b| {
                let share = |part: &Part| part.share(ram, part.base_in(program.segment));
                share(a.1).total_cmp(&share(b.1)).then(b.0.cmp(&a.0))
            });
            if let Some((part, known)) = best {
                let end = ((program.segment + program.paragraphs) * 16).min(CONVENTIONAL) as u32;
                loaded.push(Loaded { base: known.base_in(program.segment) as u32, end, part, by_dos: true });
            }
        }
        let free: Vec<(usize, usize)> = blocks(ram).iter().filter(|block| block.owner == 0).map(|block| ((block.at + 1) * 16, (block.at + 1 + block.size) * 16)).collect();
        let mut found: Vec<(f32, Loaded)> = Vec::new();
        for (part, known) in self.known.iter().enumerate().filter(|(part, _)| !loaded.iter().any(|old| old.part == *part)) {
            found.extend(known.places(ram).into_iter().map(|(share, base)| {
                (share, Loaded { base: base as u32, end: (base + known.size).min(CONVENTIONAL) as u32, part, by_dos: false })
            }));
        }
        found.retain(|(_, new)| !free.iter().any(|&(from, to)| (from..to).contains(&(new.base as usize + self.known[new.part].lead))));
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let span = |at: &Loaded| (at.base as usize + self.known[at.part].lead, at.base as usize + self.known[at.part].lead + self.known[at.part].image);
        for (_, new) in found {
            let (from, to) = span(&new);
            if !loaded.iter().map(span).any(|old| from < old.1 && old.0 < to) {
                loaded.push(new);
            }
        }
        loaded.sort_unstable();
        let changed = loaded != self.loaded;
        self.loaded = loaded;
        changed
    }

    pub(crate) fn others_run(&mut self, ram: &[u8]) -> bool {
        let running: Vec<usize> = blocks(ram).iter().map(|block| (block.at + 1, block.owner)).filter(|(own, owner)| own == owner).map(|block| block.0).collect();
        let changed = running != self.running;
        self.running = running;
        changed
    }

    pub fn is_there(&self, ram: &[u8], name: &str) -> bool {
        let known = || self.known.iter().filter(|part| part.name.eq_ignore_ascii_case(name));
        known().any(|part| part.listed && programs(ram).iter().any(|program| program.name == part.stem)) || known().any(|part| !part.places(ram).is_empty())
    }

    pub fn report(&self, ram: &[u8]) -> String {
        let programs: Vec<String> = programs(ram).iter().map(|program| format!("{} at {:04X}", program.name, program.segment)).collect();
        let parts: Vec<String> = self.loaded.iter().map(|at| format!("{} at {:05X}", self.name(at), at.base)).collect();
        format!("DOS lists: {}; found: {}", programs.join(", "), parts.join(", "))
    }

    pub fn all<'a>(&'a self, place: &'a Place) -> impl Iterator<Item = u32> + 'a {
        let (part, at) = (self.known.iter().position(|part| part.name == place.part), place.at);
        let pieces = self.pieces.iter().flat_map(move |pieces| pieces.spots(place)).map(|spot| spot.0);
        self.loaded.iter().filter(move |loaded| Some(loaded.part) == part).map(move |loaded| loaded.base + at).chain(pieces)
    }

    pub fn is_script(&self, linear: u32) -> bool {
        self.pieces.as_ref().is_some_and(|pieces| pieces.lying().iter().any(|lying| pieces.is_script(lying) && pieces.range(lying).contains(&linear)))
    }

    pub fn linear(&self, place: &Place) -> Option<u32> {
        self.all(place).next()
    }

    pub fn base(&self, name: &str) -> Option<u32> {
        self.linear(&Place::new(name, 0))
    }

    pub fn place_of(&self, linear: u32) -> Option<Place> {
        if let Some(place) = self.pieces.as_ref().and_then(|pieces| pieces.place_of(linear)) {
            return Some(place);
        }
        let inside = self.loaded.iter().filter(|loaded| (loaded.base..loaded.end).contains(&linear));
        inside.max_by_key(|loaded| loaded.base).map(|loaded| Place::new(self.name(loaded), linear - loaded.base))
    }
}
