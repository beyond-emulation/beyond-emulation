use crate::pack::Turn;
use crate::plant::{Act, Left, LeftOut, Planter};
use crate::tape::{hits, picked, Memory, Tape};
use session::{area_of, kind_of, Area, Kind, Picks, Raw};
use std::ops::Range;

const WINDOW: usize = 40;
pub const SCREEN: Range<u32> = 0xA_0000..0xC_0000;
const MOST_TOLD: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
    WriteDropped,
    SecondByteDropped,
    RepeatsOnce,
    ServiceWritesDropped,
    StackWriteDropped,
    ReadAfterWrite,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Checked {
    pub events: u64,
    pub reads: u64,
    pub writes: u64,
    pub wrong: Vec<String>,
    pub unlike: u64,
    pub planted: Option<u64>,
    pub left: Option<Left>,
}

struct Replay {
    memory: Memory,
    known: Option<[Vec<bool>; 2]>,
    picks: Picks,
    checked: Checked,
}

impl Fault {
    pub const ALL: [Fault; 6] = [
        Fault::WriteDropped,
        Fault::SecondByteDropped,
        Fault::RepeatsOnce,
        Fault::ServiceWritesDropped,
        Fault::StackWriteDropped,
        Fault::ReadAfterWrite,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Fault::WriteDropped => "one write dropped",
            Fault::SecondByteDropped => "the second byte of a word write dropped",
            Fault::RepeatsOnce => "the repeats of a string instruction recorded once",
            Fault::ServiceWritesDropped => "the writes of a DOS service left out",
            Fault::StackWriteDropped => "a write to the stack left out",
            Fault::ReadAfterWrite => "a read with the value of the write after it",
        }
    }
}

impl Checked {
    pub fn passed(&self) -> bool {
        self.unlike == 0 && self.wrong.is_empty()
    }
}

fn in_words(value: u32, bytes: usize) -> String {
    format!("{value:0width$X}", width = bytes * 2)
}

impl Replay {
    fn see(&mut self, raw: &Raw) -> Option<String> {
        let (kind, area) = (kind_of(raw), area_of(raw));
        let there = match area {
            Area::Memory if !SCREEN.contains(&raw.at) => &mut self.memory.ram,
            Area::Picture => &mut self.memory.picture,
            _ => return None,
        };
        let (at, bytes) = (raw.at as usize, (raw.meta >> 6 & 7) as usize);
        let there = there.get_mut(at..at + bytes)?;
        let value = raw.value.to_le_bytes();
        let known = self.known.as_mut().map(|known| &mut known[(area == Area::Picture) as usize][at..at + bytes]);
        match kind {
            Kind::Write => {
                self.checked.writes += 1;
                there.copy_from_slice(&value[..bytes]);
                known.into_iter().flatten().for_each(|known| *known = true);
                None
            }
            Kind::Read => {
                self.checked.reads += 1;
                if *there == value[..bytes] {
                    return None;
                }
                let is_wrong = known.is_none_or(|known| (0..bytes).any(|byte| known[byte] && there[byte] != value[byte]));
                let held = there.iter().rev().fold(0, |sum, &byte| sum << 8 | byte as u32);
                there.copy_from_slice(&value[..bytes]);
                is_wrong.then(|| format!("read {} where the writes before it left {}", in_words(raw.value, bytes), in_words(held, bytes)))
            }
            _ => None,
        }
    }

    fn new_picks(&mut self, picks: Picks) {
        let old = std::mem::replace(&mut self.picks, picks);
        let Some(known) = &mut self.known else { return };
        let sides = [(&self.picks.memory, &old.memory), (&self.picks.picture, &old.picture)];
        for (known, (new, old)) in known.iter_mut().zip(sides) {
            for at in new.iter().cloned().flatten().filter(|at| !old.iter().any(|range| range.contains(at))) {
                known.get_mut(at as usize).into_iter().for_each(|known| *known = false);
            }
        }
    }
}

fn apart(name: &str, now: &[u8], end: &[u8], counts: &dyn Fn(usize) -> bool) -> (u64, Vec<String>) {
    let (mut unlike, mut told, mut at) = (0, Vec::new(), 0);
    let differs = |at: usize| now[at] != end[at] && counts(at);
    while at < now.len().min(end.len()) {
        if now[at..].len() >= 4096 && now[at..at + 4096] == end[at..at + 4096] {
            at += 4096;
            continue;
        }
        if !differs(at) {
            at += 1;
            continue;
        }
        let from = at;
        while at < now.len() && differs(at) {
            at += 1;
        }
        unlike += 1;
        if told.len() < MOST_TOLD {
            let hex = |bytes: &[u8]| bytes.iter().take(16).map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ");
            told.push(format!("at the end {name}@{from:05X}/{}: the writes left {}, there lies {}", at - from, hex(&now[from..at]), hex(&end[from..at])));
        }
    }
    (unlike, told)
}

impl Tape {
    pub fn check(&self, plant: Option<Fault>) -> Checked {
        self.gone_through(plant.map(|fault| Planter::new(self, fault)), None)
    }

    pub fn left_out(&self, how_many: u64) -> Checked {
        self.gone_through(None, Some(how_many))
    }

    fn gone_through(&self, mut planter: Option<Planter>, how_many: Option<u64>) -> Checked {
        let what = &self.about().what;
        if !what.kinds.has(Kind::Write) || !what.kinds.has(Kind::Read) {
            let wrong = vec!["this tape does not hold both reads and writes: there is nothing to check it by".to_string()];
            return Checked { wrong, unlike: 1, ..Checked::default() };
        }
        let memory = self.start();
        let of_the = |map| picked(&what.only, map);
        let mut replay = Replay {
            known: (!what.only.is_empty()).then(|| [vec![false; memory.ram.len()], vec![false; memory.picture.len()]]),
            memory,
            picks: Picks::default(),
            checked: Checked::default(),
        };
        if let Some(known) = &mut replay.known {
            let picks = of_the(self.map_at(0));
            for (known, ranges) in known.iter_mut().zip([&picks.memory, &picks.picture]) {
                for range in ranges {
                    let end = (range.end as usize).min(known.len());
                    known[(range.start as usize).min(end)..end].fill(true);
                }
            }
            replay.picks = picks;
        }
        let writes = || self.many(&(0..self.entries.len()).collect::<Vec<_>>(), |_, block| block.events.iter().filter(|raw| kind_of(raw) == Kind::Write).count() as u64).into_iter().sum();
        let mut left = how_many.map(|how_many| LeftOut::new(writes(), how_many));
        let blocks: Vec<usize> = (0..self.entries.len()).collect();
        for some in blocks.chunks(WINDOW) {
            if planter.is_some() && replay.checked.unlike > 0 {
                break;
            }
            for (from, block) in self.many(some, |entry, block| (entry.from, block)) {
                let mut turns = block.turns.iter().filter(|turn| replay.known.is_some() && matches!(turn.1, Turn::Map(_))).copied().collect::<Vec<_>>().into_iter().peekable();
                for (which, raw) in block.events.iter().enumerate() {
                    while let Some((_, turn)) = turns.next_if(|turn| turn.0 as usize <= which) {
                        if let Turn::Map(map) = turn {
                            replay.new_picks(of_the(self.map_of(map)));
                        }
                    }
                    if replay.known.is_some() && !hits(&replay.picks, raw) {
                        continue;
                    }
                    if let Some(left) = &mut left {
                        left.see(raw, &replay.memory);
                    }
                    let instead;
                    let raw = match planter.as_mut().map(|planter| planter.act(&block.events, which, from.number + which as u64, &replay.memory)) {
                        Some(Act::Drop) => continue,
                        Some(Act::Instead(other)) => {
                            instead = other;
                            &instead
                        }
                        _ => raw,
                    };
                    if let Some(why) = replay.see(raw) {
                        replay.checked.unlike += 1;
                        if replay.checked.wrong.len() < MOST_TOLD {
                            let event = self.event(from.number + which as u64);
                            let told = event.map_or(String::new(), |event| crate::tell::line(self, &event));
                            replay.checked.wrong.push(format!("{told}: {why}"));
                        }
                    }
                }
            }
        }
        let Replay { memory, known, mut checked, .. } = replay;
        let end = self.end();
        checked.events = self.about().events;
        checked.planted = planter.and_then(|planter| planter.planted);
        checked.left = left.map(|mut left| left.end());
        if checked.planted.is_some() && checked.unlike > 0 {
            return checked;
        }
        for (which, name, now, end) in [(0, "", &memory.ram, &end.ram), (1, "picture", &memory.picture, &end.picture)] {
            let counts = |at: usize| known.as_ref().is_none_or(|known| known[which][at]);
            let (unlike, told) = apart(name, now, end, &counts);
            checked.unlike += unlike;
            checked.wrong.extend(told);
        }
        checked
    }
}
