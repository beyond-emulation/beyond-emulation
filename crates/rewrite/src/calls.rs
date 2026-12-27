use crate::cpu::{here, Border, Code, Field, Way, WORLD};
use session::{Place, Put, Regs, Take, EIP, ESP, FLAGS};
use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

pub const PAGE: usize = 1024;
const MAGIC: &str = "port rewrite calls 3";
const BORDERS: [Border; 6] = [Border::Call, Border::Interrupt, Border::Return, Border::Device, Border::Away, Border::Lent];

pub type Bytes = Vec<(u32, u8)>;

#[derive(Default)]
pub struct Pages {
    pub all: Vec<Vec<u8>>,
    index: HashMap<u64, Vec<u32>>,
}

#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub after: u32,
    pub regs: Vec<(usize, u32)>,
    pub flags: u32,
    pub moved: u32,
    pub memory: Bytes,
}

#[derive(Clone, Debug)]
pub struct Leg {
    pub site: u32,
    pub border: Border,
    pub regs: Regs,
    pub changes: Bytes,
    pub count: u64,
    pub lowest: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Call {
    pub from: String,
    pub image: usize,
    pub patches: Bytes,
    pub regs: Regs,
    pub legs: Vec<Leg>,
    pub replies: Vec<Reply>,
}

#[derive(Clone, Debug)]
pub struct Site {
    pub border: Border,
    pub after: u32,
    pub next: u32,
    pub text: String,
    pub asked: u64,
    pub known: bool,
}

pub struct Bank {
    pub place: Place,
    pub judge: String,
    pub started: u64,
    pub plays: Vec<String>,
    pub seen: u64,
    pub seconds: u64,
    pub pages: Pages,
    pub images: Vec<Vec<u32>>,
    pub captured: Vec<Call>,
    pub altered: Vec<Call>,
    pub flags: BTreeMap<u32, u32>,
    pub sites: BTreeMap<u32, Site>,
    pub body: Vec<u32>,
    pub reached: Vec<(u32, u8)>,
    pub notes: Vec<(String, u64)>,
    pub owed: Vec<String>,
    pub refused: Vec<String>,
}

fn print(bytes: &[u8]) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one(bytes)
}

impl Pages {
    pub fn take(&mut self, ram: &[u8], last: &[u32]) -> Vec<u32> {
        let one = |which: usize| {
            let bytes = &ram[which * PAGE..][..PAGE];
            if let Some(&same) = last.get(which).filter(|&&same| self.all[same as usize] == bytes) {
                return same;
            }
            let named = self.index.entry(print(bytes)).or_default();
            if let Some(&same) = named.iter().find(|&&same| self.all[same as usize] == bytes) {
                return same;
            }
            named.push(self.all.len() as u32);
            self.all.push(bytes.to_vec());
            self.all.len() as u32 - 1
        };
        (0..WORLD / PAGE).map(one).collect()
    }

    pub fn give(&self, image: &[u32], ram: &mut [u8]) {
        for (which, &page) in image.iter().enumerate() {
            ram[which * PAGE..][..PAGE].copy_from_slice(&self.all[page as usize]);
        }
    }
}

impl Reply {
    pub fn between(asked: &Regs, given: &Regs, site: u32, memory: Bytes) -> Reply {
        let regs = crate::cpu::KEPT.into_iter().filter(|&which| which != ESP && asked[which] != given[which]).map(|which| (which, given[which])).collect();
        let after = site.wrapping_add(given[EIP].wrapping_sub(asked[EIP]) & 0xFFFF);
        Reply { after, regs, flags: given[FLAGS], moved: given[ESP].wrapping_sub(asked[ESP]) & 0xFFFF, memory }
    }

    pub fn give(&self, site: u32, regs: &mut Regs, field: &mut Field) {
        self.regs.iter().for_each(|&(which, value)| regs[which] = value);
        regs[FLAGS] = self.flags;
        regs[ESP] = regs[ESP] & 0xFFFF_0000 | regs[ESP].wrapping_add(self.moved) & 0xFFFF;
        regs[EIP] = regs[EIP].wrapping_add(self.after.wrapping_sub(site)) & 0xFFFF;
        self.memory.iter().for_each(|&(at, value)| field.put(at as usize, 1, value as u32));
    }
}

pub fn leg(code: &mut Code, base: u32, regs: &mut Regs, field: &mut Field, limit: u64) -> Result<Leg, String> {
    let from = field.log.len();
    let Way { count, lowest, border } = code.run(regs, field, limit)?;
    Ok(Leg { site: (here(regs) as u32).wrapping_sub(base), border, regs: *regs, changes: field.changes(from), count, lowest })
}

impl Site {
    pub fn carries(&self) -> bool {
        self.known && self.after != self.next
    }
}

impl Call {
    pub fn base(&self, place: &Place) -> u32 {
        (here(&self.regs) as u32).wrapping_sub(place.at)
    }
}

fn put_bytes(to: &mut Put, all: &Bytes) {
    let mut runs: Vec<(u32, Vec<u8>)> = Vec::new();
    for &(at, value) in all {
        match runs.last_mut() {
            Some((from, bytes)) if *from + bytes.len() as u32 == at => bytes.push(value),
            _ => runs.push((at, vec![value])),
        }
    }
    to.number(runs.len() as u64);
    for (at, bytes) in runs {
        to.number(at);
        to.bytes(&bytes);
    }
}

fn take_bytes(from: &mut Take) -> Result<Bytes, String> {
    let mut all = Vec::new();
    for _ in 0..from.number()? {
        let at: u32 = from.small()?;
        all.extend(from.bytes()?.iter().enumerate().map(|(one, &value)| (at + one as u32, value)));
    }
    Ok(all)
}

fn put_regs(to: &mut Put, regs: &Regs) {
    to.list(regs.iter().map(|&value| value as u64));
}

fn take_regs(from: &mut Take) -> Result<Regs, String> {
    let all: Vec<u32> = from.list()?.into_iter().map(|value| value as u32).collect();
    all.try_into().map_err(|_| "the registers of a kept call do not fit".to_string())
}

fn border(from: &mut Take) -> Result<Border, String> {
    BORDERS.get(from.small::<usize>()?).copied().ok_or("a kept call does not fit".to_string())
}

fn put_border(to: &mut Put, border: Border) {
    to.number(BORDERS.iter().position(|known| *known == border).unwrap_or(0) as u64);
}

fn put_call(to: &mut Put, call: &Call) {
    to.text(&call.from);
    to.number(call.image as u64);
    put_bytes(to, &call.patches);
    put_regs(to, &call.regs);
    to.number(call.legs.len() as u64);
    for leg in &call.legs {
        to.list([leg.site as u64, leg.count, leg.lowest as u64]);
        put_border(to, leg.border);
        put_regs(to, &leg.regs);
        put_bytes(to, &leg.changes);
    }
    to.number(call.replies.len() as u64);
    for reply in &call.replies {
        to.list([reply.after as u64, reply.flags as u64, reply.moved as u64]);
        to.list(reply.regs.iter().flat_map(|&(which, value)| [which as u64, value as u64]));
        put_bytes(to, &reply.memory);
    }
}

fn take_call(from: &mut Take) -> Result<Call, String> {
    let odd = "a kept call does not fit";
    let (name, image, patches, regs) = (from.text()?, from.small()?, take_bytes(from)?, take_regs(from)?);
    let legs = (0..from.number()?)
        .map(|_| {
            let [site, count, lowest] = from.list()?.try_into().map_err(|_| odd)?;
            Ok(Leg { site: site as u32, count, lowest: lowest as u32, border: border(from)?, regs: take_regs(from)?, changes: take_bytes(from)? })
        })
        .collect::<Result<_, String>>()?;
    let replies = (0..from.number()?)
        .map(|_| {
            let [after, flags, moved] = from.list()?.try_into().map_err(|_| odd)?;
            let regs = from.list()?.chunks_exact(2).map(|pair| (pair[0] as usize % 16, pair[1] as u32)).collect();
            Ok(Reply { after: after as u32, flags: flags as u32, moved: moved as u32, regs, memory: take_bytes(from)? })
        })
        .collect::<Result<_, String>>()?;
    Ok(Call { from: name, image, patches, regs, legs, replies })
}

impl Bank {
    pub fn new(place: Place, judge: &str) -> Bank {
        Bank {
            place,
            judge: judge.to_string(),
            started: 0,
            plays: Vec::new(),
            seen: 0,
            seconds: 0,
            pages: Pages::default(),
            images: Vec::new(),
            captured: Vec::new(),
            altered: Vec::new(),
            flags: BTreeMap::new(),
            sites: BTreeMap::new(),
            body: Vec::new(),
            reached: Vec::new(),
            notes: Vec::new(),
            owed: Vec::new(),
            refused: Vec::new(),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut to = Put::default();
        [MAGIC, &self.place.to_string(), &self.judge].into_iter().for_each(|text| to.text(text));
        to.list([self.started, self.seen, self.seconds]);
        to.text(&self.plays.join("\n"));
        to.number(self.pages.all.len() as u64);
        self.pages.all.iter().for_each(|page| to.bytes(page));
        to.number(self.images.len() as u64);
        self.images.iter().for_each(|image| to.bytes(&image.iter().flat_map(|page| page.to_le_bytes()).collect::<Vec<u8>>()));
        for calls in [&self.captured, &self.altered] {
            to.number(calls.len() as u64);
            calls.iter().for_each(|call| put_call(&mut to, call));
        }
        to.list(self.flags.iter().flat_map(|(&site, &mask)| [site as u64, mask as u64]));
        to.number(self.sites.len() as u64);
        for (&at, site) in &self.sites {
            to.list([at as u64, site.after as u64, site.next as u64, site.asked, site.known as u64]);
            put_border(&mut to, site.border);
            to.text(&site.text);
        }
        to.list(self.body.iter().map(|&at| at as u64));
        to.list(self.reached.iter().flat_map(|&(at, way)| [at as u64, way as u64]));
        to.number(self.notes.len() as u64);
        for (text, count) in &self.notes {
            to.text(text);
            to.number(*count);
        }
        for lines in [&self.owed, &self.refused] {
            to.number(lines.len() as u64);
            lines.iter().for_each(|line| to.text(line));
        }
        to.into_bytes()
    }

    pub fn began(data: &[u8]) -> Option<u64> {
        let from = &mut Take::new(data);
        (0..3).try_for_each(|_| from.text().map(|_| ())).ok()?;
        from.list().ok()?.first().copied()
    }

    pub fn from_bytes(data: &[u8]) -> Result<Bank, String> {
        let from = &mut Take::new(data);
        if from.text()? != MAGIC {
            return Err("this is no file of kept calls".to_string());
        }
        let place = from.text()?.parse()?;
        let mut bank = Bank::new(place, &from.text()?);
        [bank.started, bank.seen, bank.seconds] = from.list()?.try_into().map_err(|_| "the head of the kept calls does not fit")?;
        bank.plays = from.text()?.lines().map(str::to_string).collect();
        bank.pages.all = (0..from.number()?).map(|_| Ok(from.bytes()?.to_vec())).collect::<Result<_, String>>()?;
        let image = |bytes: &[u8]| bytes.chunks_exact(4).map(|page| u32::from_le_bytes(page.try_into().unwrap())).collect();
        bank.images = (0..from.number()?).map(|_| Ok(image(from.bytes()?))).collect::<Result<_, String>>()?;
        bank.captured = (0..from.number()?).map(|_| take_call(from)).collect::<Result<_, String>>()?;
        bank.altered = (0..from.number()?).map(|_| take_call(from)).collect::<Result<_, String>>()?;
        bank.flags = from.list()?.chunks_exact(2).map(|pair| (pair[0] as u32, pair[1] as u32)).collect();
        for _ in 0..from.number()? {
            let [at, after, next, asked, known] = from.list()?.try_into().map_err(|_| "a place called does not fit")?;
            let (border, text) = (border(from)?, from.text()?);
            bank.sites.insert(at as u32, Site { border, after: after as u32, next: next as u32, text, asked, known: known != 0 });
        }
        bank.body = from.list()?.into_iter().map(|at| at as u32).collect();
        bank.reached = from.list()?.chunks_exact(2).map(|pair| (pair[0] as u32, pair[1] as u8)).collect();
        bank.notes = (0..from.number()?).map(|_| Ok((from.text()?, from.number()?))).collect::<Result<_, String>>()?;
        bank.owed = (0..from.number()?).map(|_| from.text()).collect::<Result<_, String>>()?;
        bank.refused = (0..from.number()?).map(|_| from.text()).collect::<Result<_, String>>()?;
        Ok(bank)
    }

    pub fn note(&mut self, text: &str) {
        match self.notes.iter_mut().find(|note| note.0 == text) {
            Some(note) => note.1 += 1,
            None => self.notes.push((text.to_string(), 1)),
        }
    }
}
