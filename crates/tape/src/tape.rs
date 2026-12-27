use crate::pack::{widened, Block, Model, Turn};
use crate::taking::{page, Entry, Taking, FOOT, HEAD};
use session::{area_of, kind_of, picks, Area, At, Doer, Event, Kind, Kinds, Lies, Map, Picks, Place, Raw, Regs, Script, Service, Session, Sign, Span, Take, What, REGISTERS_FOLLOW};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::ops::Range;
use std::os::windows::fs::FileExt;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const FOOT_BYTES: u64 = 24;
const FIRST_WINDOW: usize = 1;
const LARGEST_WINDOW: usize = 40;
const LARGEST_READY: usize = 12;
const NO_END: &str = "it has no end: the recording was cut off, take it again";

#[derive(Clone, PartialEq, Debug)]
pub struct About {
    pub game: String,
    pub core: String,
    pub disk: String,
    pub what: What,
    pub events: u64,
    pub ms: (u64, u64),
    pub frames: (u64, u64),
    pub steps: (u64, u64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Mark {
    pub step: u64,
    pub number: u64,
    pub ms: u64,
    pub frame: u64,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Touch {
    pub who: Doer,
    pub by: u32,
    pub kind: Kind,
    pub count: u64,
    pub widest: u32,
    pub first: u64,
    pub last: u64,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Ran {
    pub place: Place,
    pub steps: u64,
    pub first: u64,
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct Memory {
    pub ram: Vec<u8>,
    pub picture: Vec<u8>,
}

#[derive(Default)]
pub struct LastWrites {
    last: HashMap<(Area, u32), u64>,
}

pub struct Tape {
    file: File,
    about: About,
    pub(crate) entries: Vec<Entry>,
    doers: Vec<Doer>,
    scripts: Vec<Place>,
    maps: Vec<(u64, Arc<Map>)>,
    marks: Vec<Mark>,
    memories: [(u64, u64); 4],
    models: Mutex<Vec<Model>>,
    at_hand: Mutex<Option<(usize, Arc<Block>)>>,
}

pub struct Events<'a> {
    tape: &'a Tape,
    spans: Vec<Span>,
    by: Option<Vec<bool>>,
    kinds: Kinds,
    numbers: Range<u64>,
    back: bool,
    blocks: Option<std::vec::IntoIter<usize>>,
    window: usize,
    ready: std::iter::Flatten<std::vec::IntoIter<Vec<Event>>>,
}

pub(crate) struct Sought {
    pub spans: Vec<Span>,
    pub by: Option<Vec<bool>>,
    pub kinds: Kinds,
    pub numbers: Range<u64>,
}

impl Memory {
    pub fn follow(&mut self, event: &Event) {
        let area = match event.area {
            Area::Memory => &mut self.ram,
            Area::Picture => &mut self.picture,
            Area::Port | Area::Void => return,
        };
        let bytes = event.value.to_le_bytes();
        if event.kind == Kind::Write {
            if let Some(there) = area.get_mut(event.at as usize..event.at as usize + event.bytes as usize) {
                there.copy_from_slice(&bytes[..event.bytes as usize]);
            }
        }
    }
}

impl LastWrites {
    pub fn new() -> LastWrites {
        LastWrites::default()
    }

    pub fn see(&mut self, event: &Event) {
        if event.kind == Kind::Write {
            (0..event.bytes).for_each(|byte| {
                self.last.insert((event.area, event.at + byte), event.number);
            });
        }
    }

    pub fn of(&self, area: Area, at: u32) -> Option<u64> {
        self.last.get(&(area, at)).copied()
    }
}

pub fn record(session: &mut Session, script: &mut Script, ms: Option<u64>, file: &Path, what: &What) -> Result<Tape, String> {
    let taking = Taking::start(session, file, what)?;
    let end = ms.map(|ms| session.clock() + ms);
    let played = loop {
        let left = end.map(|end| end.saturating_sub(session.clock()));
        match session.play(script, None, left) {
            Ok(session::Halt::Mark(_)) => {}
            other => break other,
        }
    };
    let tape = taking.end(session)?;
    played?;
    Ok(tape)
}

fn unlisted(from: &[u8]) -> impl Iterator<Item = u32> + '_ {
    let (mut at, mut page) = (0, 0);
    std::iter::from_fn(move || {
        if at >= from.len() {
            return None;
        }
        page += crate::pack::take(from, &mut at).ok()? as u32;
        Some(page)
    })
}

fn has_pages(listed: &[u8], pages: &[Range<u32>]) -> bool {
    unlisted(listed).any(|page| pages.iter().any(|range| range.contains(&page)))
}

pub(crate) fn hits(picks: &Picks, raw: &Raw) -> bool {
    let ranges = match (area_of(raw), kind_of(raw)) {
        (_, Kind::Call | Kind::Back) => return false,
        (Area::Memory | Area::Void, _) => &picks.memory,
        (Area::Picture, _) => &picks.picture,
        (Area::Port, _) => &picks.port,
    };
    let bytes = (raw.meta >> 6 & 7).max(1);
    ranges.iter().any(|range| raw.at < range.end && raw.at.saturating_add(bytes) > range.start)
}

impl Tape {
    pub fn open(path: &Path) -> Result<Tape, String> {
        let wrong = |why: &str| format!("{}: {why}", path.display());
        let cannot = |why: std::io::Error| wrong(&why.to_string());
        let file = File::open(path).map_err(cannot)?;
        let size = file.metadata().map_err(cannot)?.len();
        let head = piece(&file, 0, (HEAD.len() as u64).min(size))?;
        if head != HEAD {
            return Err(wrong("this is no tape"));
        }
        let foot = piece(&file, size.checked_sub(FOOT_BYTES).ok_or(wrong(NO_END))?, FOOT_BYTES)?;
        if &foot[16..] != FOOT {
            return Err(wrong(NO_END));
        }
        let number = |at: usize| foot[at..at + 8].iter().rev().fold(0u64, |sum, &byte| sum << 8 | byte as u64);
        let told = widened(&piece(&file, number(0), number(8))?)?;
        let mut from = Take::new(&told);
        let short = |_| wrong("its end does not fit");
        let (game, core, disk, kinds) = (from.text()?, from.text()?, from.text()?, from.text()?);
        let kinds = if kinds.is_empty() { Kinds::NONE } else { kinds.parse()? };
        let only = (0..from.number()?).map(|_| from.text()?.parse()).collect::<Result<_, String>>()?;
        let [first, last]: [[u64; 4]; 2] = [from.list()?.try_into().map_err(short)?, from.list()?.try_into().map_err(short)?];
        let mut memories = [(0, 0); 4];
        for memory in &mut memories {
            let [offset, length] = from.list()?.try_into().map_err(short)?;
            *memory = (offset, length);
        }
        let mut entries = Vec::new();
        for which in 0..from.number()? {
            let [number, ms, frame, step, script, count, map, kinds, offset, length] = from.list()?.try_into().map_err(short)?;
            let at = At { number, ms, frame, step, script: script as u32 };
            entries.push(Entry { which, from: at, count, map: map as u32, kinds: kinds as u32, offset, length, seen: from.bytes()?.to_vec(), written: from.bytes()?.to_vec() });
        }
        let mut doers = Vec::new();
        for _ in 0..from.number()? {
            let place = Some(from.text()?).filter(|place| !place.is_empty()).map(|place| place.parse()).transpose()?;
            let service = from.option()?.map(|told| Service { number: told as u8, function: (told >> 8) as u8, hardware: told >> 16 != 0 });
            let change = Some(from.text()?).filter(|change| !change.is_empty());
            doers.push(Doer { place, service, change, address: from.small()? });
        }
        let scripts = (0..from.number()?).map(|_| from.text()?.parse()).collect::<Result<_, String>>()?;
        let mut maps = Vec::new();
        for _ in 0..from.number()? {
            let number = from.number()?;
            let mut lies = Vec::new();
            for _ in 0..from.number()? {
                let part = from.text()?;
                let [own, at, bytes] = from.list()?.try_into().map_err(short)?;
                lies.push(Lies { part, from: own as u32, at: at as u32, bytes: bytes as u32 });
            }
            maps.push((number, Arc::new(Map(lies))));
        }
        let marks = from.list()?.chunks_exact(4).map(|mark| Mark { step: mark[0], number: mark[1], ms: mark[2], frame: mark[3] }).collect();
        let about = About {
            game,
            core,
            disk,
            what: What { kinds, only },
            events: last[0],
            ms: (first[1], last[1]),
            frames: (first[2], last[2]),
            steps: (first[3], last[3]),
        };
        Ok(Tape { file, about, entries, doers, scripts, maps, marks, memories, models: Mutex::default(), at_hand: Mutex::default() })
    }

    pub fn about(&self) -> &About {
        &self.about
    }

    pub fn events(&self) -> Events<'_> {
        let ready = Vec::new().into_iter().flatten();
        Events { tape: self, spans: Vec::new(), by: None, kinds: Kinds::ALL, numbers: 0..self.about.events, back: false, blocks: None, window: FIRST_WINDOW, ready }
    }

    pub fn event(&self, number: u64) -> Option<Event> {
        self.events().numbers(number..number + 1).next()
    }

    pub fn who(&self, event: &Event) -> &Doer {
        &self.doers[event.by as usize]
    }

    pub fn doers(&self) -> &[Doer] {
        &self.doers
    }

    pub fn script(&self, event: &Event) -> Option<&Place> {
        self.scripts.get((event.script as usize).checked_sub(1)?)
    }

    pub(crate) fn map_at(&self, number: u64) -> &Map {
        &self.maps[self.maps.partition_point(|map| map.0 <= number).max(1) - 1].1
    }

    pub(crate) fn map_of(&self, which: u32) -> &Map {
        &self.maps[which as usize].1
    }

    pub fn place_of(&self, event: &Event) -> Option<Place> {
        let is_address = matches!(event.area, Area::Memory | Area::Void) && !matches!(event.kind, Kind::Call | Kind::Back);
        self.map_at(event.number).place_of(event.at).filter(|_| is_address)
    }

    pub fn linear(&self, place: &Place, number: u64) -> Option<u32> {
        self.map_at(number).all(place).next()
    }

    pub fn registers(&self, event: &Event) -> Option<Regs> {
        let which = self.block_of(event.number)?;
        let entry = &self.entries[which];
        let at_hand = self.at_hand.lock().unwrap().clone();
        let block = match at_hand.filter(|at_hand| at_hand.0 == which) {
            Some((_, block)) => block,
            None => {
                let block = Arc::new(self.block(which));
                *self.at_hand.lock().unwrap() = Some((which, block.clone()));
                block
            }
        };
        let at = (event.number - entry.from.number) as usize;
        let has = |raw: &Raw| raw.meta & REGISTERS_FOLLOW != 0;
        let before = block.events.get(..at)?.iter().filter(|raw| has(raw)).count();
        block.events.get(at).filter(|raw| has(raw)).and_then(|_| block.registers.get(before).copied())
    }

    fn block_of(&self, number: u64) -> Option<usize> {
        let which = self.entries.partition_point(|entry| entry.from.number <= number).checked_sub(1)?;
        (number < self.about.events).then_some(which)
    }

    fn read(&self, which: usize) -> Result<Block, String> {
        let entry = &self.entries[which];
        let packed = piece(&self.file, entry.offset, entry.length)?;
        let model = self.models.lock().unwrap().pop();
        let mut model = model.unwrap_or_default();
        let block = model.unpack(&packed);
        self.models.lock().unwrap().push(model);
        block
    }

    pub(crate) fn block(&self, which: usize) -> Block {
        self.read(which).unwrap_or_else(|why| panic!("block {which} of the tape cannot be read: {why}"))
    }

    pub(crate) fn many<T: Send>(&self, blocks: &[usize], work: impl Fn(&Entry, Block) -> T + Sync) -> Vec<T> {
        let one = |which: usize| work(&self.entries[which], self.block(which));
        let workers = std::thread::available_parallelism().map_or(4, |all| all.get()).min(blocks.len());
        if workers < 2 {
            return blocks.iter().map(|&which| one(which)).collect();
        }
        let (next, done) = (AtomicUsize::new(0), Mutex::new(Vec::with_capacity(blocks.len())));
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    while let Some(&which) = blocks.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let made = one(which);
                        done.lock().unwrap().push((which, made));
                    }
                });
            }
        });
        let mut order: HashMap<usize, T> = done.into_inner().unwrap().into_iter().collect();
        blocks.iter().filter_map(|which| order.remove(which)).collect()
    }

    pub(crate) fn blocks(&self, sought: &Sought, back: bool) -> Vec<usize> {
        let mut found = Vec::new();
        let only_writes = !sought.kinds.any(Kinds::ALL.without(Kind::Write));
        for (which, entry) in self.entries.iter().enumerate() {
            let numbers = entry.from.number..entry.from.number + entry.count;
            let is_inside = numbers.start < sought.numbers.end && sought.numbers.start < numbers.end;
            let has_kind = Kind::ALL.into_iter().any(|kind| sought.kinds.has(kind) && entry.kinds & 1 << kind as u32 != 0);
            if !is_inside || !has_kind {
                continue;
            }
            if !sought.spans.is_empty() {
                let maps = &self.maps[entry.map as usize..self.maps.partition_point(|map| map.0 < numbers.end).max(entry.map as usize + 1)];
                let pages: Vec<Range<u32>> = maps.iter().flat_map(|(_, map)| pages(&picked(&sought.spans, map))).collect();
                if !(has_pages(&entry.written, &pages) || !only_writes && has_pages(&entry.seen, &pages)) {
                    continue;
                }
            }
            found.push(which);
        }
        if back {
            found.reverse();
        }
        found
    }

    pub(crate) fn walk(&self, entry: &Entry, block: &Block, sought: &Sought, mut see: impl FnMut(&At, &Raw, &Map)) {
        let mut at = entry.from;
        let mut map = &*self.maps[entry.map as usize].1;
        let mut picks = picked(&sought.spans, map);
        let mut turns = block.turns.iter().peekable();
        let from = sought.numbers.start.saturating_sub(entry.from.number) as usize;
        let to = (sought.numbers.end.saturating_sub(entry.from.number) as usize).min(block.events.len());
        let all_kinds = sought.kinds == Kinds::ALL;
        for (which, raw) in block.events[..to].iter().enumerate() {
            while let Some((_, turn)) = turns.next_if(|turn| turn.0 as usize <= which) {
                match turn {
                    Turn::Ms(ms) => at.sign(&Sign::Ms(*ms)),
                    Turn::Frame(frame) => at.sign(&Sign::Frame(*frame)),
                    Turn::Step(step) => at.sign(&Sign::Step(*step)),
                    Turn::Script(script) => at.sign(&Sign::Script(*script)),
                    Turn::Map(which) => {
                        map = &self.maps[*which as usize].1;
                        picks = picked(&sought.spans, map);
                    }
                }
            }
            let is_by = || sought.by.as_ref().is_none_or(|by| by[raw.by as usize]);
            if which >= from && (all_kinds || sought.kinds.has(kind_of(raw))) && (sought.spans.is_empty() || hits(&picks, raw)) && is_by() {
                see(&at, raw, map);
            }
            at.number += 1;
        }
    }

    pub fn touched(&self, span: &Span, kinds: impl Into<Kinds>) -> Vec<Touch> {
        let sought = Sought { spans: vec![span.clone()], by: None, kinds: kinds.into(), numbers: 0..self.about.events };
        let mut all: BTreeMap<(u32, Kind), Touch> = BTreeMap::new();
        let blocks = self.blocks(&sought, false);
        for some in blocks.chunks(LARGEST_WINDOW) {
            let found = self.many(some, |entry, block| {
                let mut found: BTreeMap<(u32, Kind), Touch> = BTreeMap::new();
                self.walk(entry, &block, &sought, |at, raw, _| {
                    let event = at.event(raw);
                    let new = || Touch { who: self.who(&event).clone(), by: event.by, kind: event.kind, count: 0, widest: 0, first: event.number, last: 0 };
                    let touch = found.entry((event.by, event.kind)).or_insert_with(new);
                    (touch.count, touch.widest, touch.last) = (touch.count + 1, touch.widest.max(event.bytes), event.number);
                });
                found
            });
            for (key, new) in found.into_iter().flatten() {
                match all.get_mut(&key) {
                    Some(old) => (old.count, old.widest, old.last) = (old.count + new.count, old.widest.max(new.widest), new.last),
                    None => drop(all.insert(key, new)),
                }
            }
        }
        let mut all: Vec<Touch> = all.into_values().collect();
        all.sort_by_key(|touch| touch.first);
        all
    }

    pub fn last_write(&self, span: &Span, before: u64) -> Option<Event> {
        self.events().within(std::slice::from_ref(span)).kinds(Kind::Write).numbers(0..before).back().next()
    }

    pub fn steps(&self) -> &[Mark] {
        &self.marks
    }

    pub fn step_of(&self, number: u64) -> u64 {
        let after = self.marks.partition_point(|mark| mark.number <= number);
        after.checked_sub(1).map_or(self.about.steps.0, |last| self.marks[last].step)
    }

    fn numbers_of(&self, steps: &Range<u64>) -> Range<u64> {
        let first = |step: u64| self.marks.iter().find(|mark| mark.step >= step).map_or(self.about.events, |mark| mark.number);
        first(steps.start)..first(steps.end)
    }

    fn ran_within(&self, numbers: Range<u64>) -> Vec<Ran> {
        let sought = Sought { spans: Vec::new(), by: None, kinds: Kind::Run.into(), numbers };
        let mut all: HashMap<u32, (u64, u64)> = HashMap::new();
        for some in self.blocks(&sought, false).chunks(LARGEST_WINDOW) {
            let found = self.many(some, |entry, block| {
                let mut found = Vec::new();
                self.walk(entry, &block, &sought, |at, raw, _| found.push((raw.by, at.number)));
                found
            });
            for (by, number) in found.into_iter().flatten() {
                all.entry(by).or_insert((0, number)).0 += 1;
            }
        }
        let mut ran: Vec<Ran> = all.into_iter().filter_map(|(by, (steps, first))| Some(Ran { place: self.doers[by as usize].place.clone()?, steps, first })).collect();
        ran.sort_by(|a, b| a.place.cmp(&b.place));
        ran
    }

    pub fn ran(&self) -> Vec<Ran> {
        self.ran_within(0..self.about.events)
    }

    pub fn ran_in(&self, step: u64) -> Vec<Ran> {
        self.ran_within(self.numbers_of(&(step..step + 1)))
    }

    fn memory(&self, first: usize) -> Memory {
        let [ram, picture] = [first, first + 1].map(|which| {
            let (offset, length) = self.memories[which];
            piece(&self.file, offset, length).and_then(|packed| widened(&packed)).unwrap_or_else(|why| panic!("the memory in the tape cannot be read: {why}"))
        });
        Memory { ram, picture }
    }

    pub fn start(&self) -> Memory {
        self.memory(0)
    }

    pub fn end(&self) -> Memory {
        self.memory(2)
    }

    pub fn memory_at(&self, number: u64) -> Memory {
        let mut memory = self.start();
        self.events().kinds(Kind::Write).numbers(0..number).for_each(|event| memory.follow(&event));
        memory
    }
}

fn piece(file: &File, offset: u64, length: u64) -> Result<Vec<u8>, String> {
    let mut data = vec![0; length as usize];
    let mut done = 0;
    while done < data.len() {
        match file.seek_read(&mut data[done..], offset + done as u64) {
            Ok(0) => return Err("the tape is cut short".to_string()),
            Ok(some) => done += some,
            Err(why) => return Err(format!("the tape cannot be read: {why}")),
        }
    }
    Ok(data)
}

pub(crate) fn picked(spans: &[Span], map: &Map) -> Picks {
    if spans.is_empty() {
        return Picks::default();
    }
    picks(&What { kinds: Kinds::ALL, only: spans.to_vec() }, &|place| map.all(place).collect())
}

fn pages(picks: &Picks) -> Vec<Range<u32>> {
    let of = |area: Area, range: &Range<u32>| page(area, range.start)..page(area, range.end.max(1) - 1).max(page(area, range.start)) + 1;
    let memory = picks.memory.iter().map(|range| of(Area::Memory, range));
    let picture = picks.picture.iter().map(|range| of(Area::Picture, range));
    memory.chain(picture).chain(picks.port.iter().map(|range| of(Area::Port, range))).collect()
}

impl Events<'_> {
    pub fn within(mut self, spans: &[Span]) -> Self {
        self.spans.extend_from_slice(spans);
        self
    }

    pub fn kinds(mut self, kinds: impl Into<Kinds>) -> Self {
        self.kinds = kinds.into();
        self
    }

    pub fn places(mut self, places: &[Place]) -> Self {
        self.by = Some(self.tape.doers.iter().map(|doer| doer.place.as_ref().is_some_and(|place| places.contains(place))).collect());
        self
    }

    pub fn steps(mut self, steps: Range<u64>) -> Self {
        let numbers = self.tape.numbers_of(&steps);
        self.numbers = self.numbers.start.max(numbers.start)..self.numbers.end.min(numbers.end);
        self
    }

    pub fn numbers(mut self, numbers: Range<u64>) -> Self {
        self.numbers = self.numbers.start.max(numbers.start)..self.numbers.end.min(numbers.end);
        self
    }

    pub fn back(mut self) -> Self {
        self.back = true;
        self
    }
}

impl Iterator for Events<'_> {
    type Item = Event;

    fn next(&mut self) -> Option<Event> {
        loop {
            if let Some(event) = self.ready.next() {
                return Some(event);
            }
            let sought = Sought { spans: self.spans.clone(), by: self.by.clone(), kinds: self.kinds, numbers: self.numbers.clone() };
            let (tape, back) = (self.tape, self.back);
            let blocks = self.blocks.get_or_insert_with(|| tape.blocks(&sought, back).into_iter());
            let some: Vec<usize> = blocks.by_ref().take(self.window).collect();
            if some.is_empty() {
                return None;
            }
            self.window = (self.window * 2).min(LARGEST_READY);
            let found = tape.many(&some, |entry, block| {
                let mut found = Vec::new();
                tape.walk(entry, &block, &sought, |at, raw, _| found.push(at.event(raw)));
                if back {
                    found.reverse();
                }
                found
            });
            self.ready = found.into_iter().flatten();
        }
    }
}
