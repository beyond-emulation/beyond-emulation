use crate::pack::{put, squeezed, Block, Model, Turn, BLOCK};
use crate::tape::{Mark, Tape};
use machine::{RAM, VIDEO};
use session::{area_of, kind_of, Area, At, Doer, Heard, Kind, Map, Place, Put, Raw, Session, Sign, What, REGISTERS_FOLLOW};
use std::fs::File;
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

pub const HEAD: &[u8] = b"port tape 1\n";
pub const FOOT: &[u8; 8] = b"tape end";
pub const PAGE_SHIFT: u32 = 6;
pub const LAST_PAGE: u32 = 0x3_FFFF;
const PICTURE_PAGES: u32 = 0x4_0000;
const PORT_PAGES: u32 = 0x8_0000;
const PAGE_WORDS: usize = 0x8_0400 / 64;
const MOST_WORKERS: usize = 12;
const NEVER: &str = "a part of the tape's writer has ended early";

#[derive(Clone, Default)]
pub struct Entry {
    pub which: u64,
    pub from: At,
    pub count: u64,
    pub map: u32,
    pub kinds: u32,
    pub offset: u64,
    pub length: u64,
    pub seen: Vec<u8>,
    pub written: Vec<u8>,
}

struct Job {
    which: u64,
    from: At,
    map: u32,
    block: Block,
}

struct Shared {
    file: File,
    next: AtomicU64,
    entries: Mutex<Vec<Entry>>,
}

struct Filler {
    at: At,
    map: u32,
    maps: Vec<(u64, Arc<Map>)>,
    marks: Vec<Mark>,
    doers: Vec<Doer>,
    scripts: Vec<Place>,
    from: (At, u32),
    first: Option<At>,
    open: Block,
    blocks: u64,
    loaded: bool,
    to: Option<SyncSender<Job>>,
}

pub struct Taking {
    id: usize,
    path: PathBuf,
    what: What,
    filler: Arc<Mutex<Filler>>,
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<Result<(), String>>>,
    start: [(u64, u64); 2],
}

pub fn page(area: Area, at: u32) -> u32 {
    match area {
        Area::Memory | Area::Void => (at >> PAGE_SHIFT).min(LAST_PAGE),
        Area::Picture => PICTURE_PAGES + (at >> PAGE_SHIFT).min(LAST_PAGE),
        Area::Port => PORT_PAGES + (at >> PAGE_SHIFT & 0x3FF),
    }
}

fn listed(pages: &mut [u64]) -> Vec<u8> {
    let (mut to, mut last) = (Vec::new(), 0);
    for (which, word) in pages.iter_mut().enumerate() {
        while *word != 0 {
            let page = which as u32 * 64 + word.trailing_zeros();
            put(&mut to, (page - last) as u64);
            last = page;
            *word &= *word - 1;
        }
    }
    to
}

impl Shared {
    fn append(&self, data: &[u8]) -> Result<(u64, u64), String> {
        let offset = self.next.fetch_add(data.len() as u64, Ordering::Relaxed);
        let mut done = 0;
        while done < data.len() {
            done += self.file.seek_write(&data[done..], offset + done as u64).map_err(|why| format!("the tape cannot be written: {why}"))?;
        }
        Ok((offset, data.len() as u64))
    }

    fn work(&self, jobs: &Mutex<Receiver<Job>>) -> Result<(), String> {
        let mut model = Model::default();
        let mut pages = [vec![0u64; PAGE_WORDS], vec![0u64; PAGE_WORDS]];
        loop {
            let job = jobs.lock().map_err(|_| NEVER)?.recv();
            let Ok(Job { which, from, map, block }) = job else { return Ok(()) };
            let mut kinds = 0;
            for raw in &block.events {
                let kind = kind_of(raw);
                kinds |= 1 << kind as u32;
                if !matches!(kind, Kind::Call | Kind::Back) {
                    let area = area_of(raw);
                    let pages = &mut pages[(kind == Kind::Write) as usize];
                    let last = raw.at.wrapping_add((raw.meta >> 6 & 7).max(1) - 1);
                    for page in [page(area, raw.at), page(area, last)] {
                        pages[page as usize / 64] |= 1 << (page % 64);
                    }
                }
            }
            let [seen, written] = &mut pages;
            let (seen, written) = (listed(seen), listed(written));
            let (offset, length) = self.append(&model.pack(&block))?;
            let entry = Entry { which, from, count: block.events.len() as u64, map, kinds, offset, length, seen, written };
            self.entries.lock().map_err(|_| NEVER)?.push(entry);
        }
    }
}

impl Filler {
    fn sign(&mut self, sign: &Sign) {
        self.at.sign(sign);
        let turn = match sign {
            Sign::Ms(ms) => Turn::Ms(*ms),
            Sign::Frame(frame) => Turn::Frame(*frame),
            Sign::Step(step) => {
                self.marks.push(Mark { step: *step, number: self.at.number, ms: self.at.ms, frame: self.at.frame });
                Turn::Step(*step)
            }
            Sign::Script(script) => Turn::Script(*script),
            Sign::Map(map) => {
                self.map = self.maps.len() as u32;
                self.maps.push((self.at.number, map.clone()));
                Turn::Map(self.map)
            }
            Sign::Loaded => {
                self.loaded = true;
                return;
            }
        };
        self.open.turns.push((self.open.events.len() as u32, turn));
    }

    fn close(&mut self) -> Result<(), String> {
        let block = std::mem::take(&mut self.open);
        let (from, map) = std::mem::replace(&mut self.from, (self.at, self.map));
        let job = Job { which: self.blocks, from, map, block };
        self.blocks += 1;
        self.open.events.reserve(BLOCK);
        self.to.as_ref().and_then(|to| to.send(job).ok()).ok_or(NEVER.to_string())
    }

    fn hear(&mut self, heard: &Heard) -> Result<(), String> {
        self.doers.extend_from_slice(&heard.who.doers[self.doers.len()..]);
        self.scripts.extend_from_slice(&heard.who.scripts[self.scripts.len()..]);
        let (mut signs, mut registers, mut from) = (heard.signs.iter().peekable(), heard.registers, 0);
        loop {
            while let Some((_, sign)) = signs.next_if(|sign| sign.0 as usize <= from) {
                self.sign(sign);
            }
            if self.first.is_none() {
                self.first = Some(self.at);
                self.from = (self.at, self.map);
                self.open.turns.clear();
            }
            if from == heard.events.len() {
                return Ok(());
            }
            let room = BLOCK - self.open.events.len();
            let next = signs.peek().map_or(heard.events.len(), |sign| sign.0 as usize);
            let to = next.min(from + room).min(heard.events.len());
            let some: &[Raw] = &heard.events[from..to];
            if !registers.is_empty() {
                let here = some.iter().filter(|raw| raw.meta & REGISTERS_FOLLOW != 0).count();
                self.open.registers.extend_from_slice(&registers[..here]);
                registers = &registers[here..];
            }
            self.open.events.extend_from_slice(some);
            self.at.number += some.len() as u64;
            from = to;
            if self.open.events.len() == BLOCK {
                self.close()?;
            }
        }
    }
}

impl Taking {
    pub fn start(session: &mut Session, path: &Path, what: &What) -> Result<Taking, String> {
        session.can_listen()?;
        let cannot = |why: std::io::Error| format!("cannot write {}: {why}", path.display());
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(cannot)?;
        }
        let file = File::create(path).map_err(cannot)?;
        let shared = Arc::new(Shared { file, next: AtomicU64::new(0), entries: Mutex::default() });
        shared.append(HEAD)?;
        let workers = std::thread::available_parallelism().map_or(4, |all| all.get()).clamp(2, MOST_WORKERS);
        let (to, jobs) = sync_channel::<Job>(workers);
        let jobs = Arc::new(Mutex::new(jobs));
        let work = |_| {
            let (shared, jobs) = (shared.clone(), jobs.clone());
            std::thread::spawn(move || shared.work(&jobs))
        };
        let workers = (0..workers).map(work).collect();
        let filler = Filler {
            at: At::default(),
            map: 0,
            maps: Vec::new(),
            marks: Vec::new(),
            doers: Vec::new(),
            scripts: Vec::new(),
            from: Default::default(),
            first: None,
            open: Block::default(),
            blocks: 0,
            loaded: false,
            to: Some(to),
        };
        let filler = Arc::new(Mutex::new(filler));
        let hears = filler.clone();
        let id = session.listen(what, Box::new(move |heard| hears.lock().map_err(|_| NEVER)?.hear(heard)))?;
        let start = [RAM, VIDEO].map(|area| shared.append(&squeezed(session.machine.memory(area))));
        let [ram, picture] = start;
        Ok(Taking { id, path: path.to_path_buf(), what: what.clone(), filler, shared, workers, start: [ram?, picture?] })
    }

    pub fn end(self, session: &mut Session) -> Result<Tape, String> {
        let heard = session.unlisten(self.id);
        let mut filler = self.filler.lock().map_err(|_| NEVER)?;
        let last = filler.at;
        let closed = heard.and_then(|()| if filler.open.events.is_empty() { Ok(()) } else { filler.close() });
        filler.to = None;
        let mut done = Ok(());
        for worker in self.workers {
            done = done.and(worker.join().map_err(|_| NEVER.to_string()).and_then(|done| done));
        }
        done.and(closed)?;
        if filler.loaded {
            return Err("a moment was loaded while the tape was taken: a tape is one stretch without a jump".to_string());
        }
        let [ram, picture] = [RAM, VIDEO].map(|area| self.shared.append(&squeezed(session.machine.memory(area))));
        let mut entries = std::mem::take(&mut *self.shared.entries.lock().map_err(|_| NEVER)?);
        entries.sort_by_key(|entry| entry.which);
        let mut to = Put::default();
        let origin = session.origin();
        [&origin.game, &origin.core, &origin.disk, &self.what.kinds.to_string()].into_iter().for_each(|text| to.text(text));
        to.number(self.what.only.len() as u64);
        self.what.only.iter().for_each(|span| to.text(&span.to_string()));
        for at in [filler.first.unwrap_or_default(), last] {
            to.list([at.number, at.ms, at.frame, at.step]);
        }
        for (offset, length) in [self.start[0], self.start[1], ram?, picture?] {
            to.list([offset, length]);
        }
        to.number(entries.len() as u64);
        for entry in &entries {
            let At { number, ms, frame, step, script } = entry.from;
            to.list([number, ms, frame, step, script as u64, entry.count, entry.map as u64, entry.kinds as u64, entry.offset, entry.length]);
            to.bytes(&entry.seen);
            to.bytes(&entry.written);
        }
        to.number(filler.doers.len() as u64);
        for doer in &filler.doers {
            to.text(&doer.place.as_ref().map(Place::to_string).unwrap_or_default());
            to.option(doer.service.map(|service| service.number as u64 | (service.function as u64) << 8 | (service.hardware as u64) << 16));
            to.text(doer.change.as_deref().unwrap_or_default());
            to.number(doer.address);
        }
        to.number(filler.scripts.len() as u64);
        filler.scripts.iter().for_each(|place| to.text(&place.to_string()));
        to.number(filler.maps.len() as u64);
        for (number, map) in &filler.maps {
            to.number(*number);
            to.number(map.0.len() as u64);
            for lies in &map.0 {
                to.text(&lies.part);
                to.list([lies.from, lies.at, lies.bytes].map(u64::from));
            }
        }
        to.list(filler.marks.iter().flat_map(|mark| [mark.step, mark.number, mark.ms, mark.frame]));
        let (offset, length) = self.shared.append(&squeezed(&to.into_bytes()))?;
        self.shared.append(&[&offset.to_le_bytes()[..], &length.to_le_bytes(), FOOT].concat())?;
        drop(filler);
        Tape::open(&self.path)
    }
}
