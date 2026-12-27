use crate::ledger::{Tracker, AREAS, CUTS, MINS, NO_MIN};
use game::Game;
use session::{Place, Session};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::path::Path;
use toml::Table;

const FIRST_LINE: &str = "port exam ledger 1";
const MOST_WRITERS: usize = 6;

#[derive(Clone, Default)]
pub struct Total {
    pub carries: u64,
    pub changes: u64,
    pub most: u32,
    pub plays: u32,
    pub flags: u8,
    pub mins: [u32; MINS],
    pub writers: Vec<u32>,
    pub place: u32,
    pub name: u32,
}

#[derive(Clone, Default)]
pub struct Line {
    pub name: String,
    pub ms: u64,
    pub looks: u64,
    pub steps: [u64; 2],
    pub events: u64,
    pub accesses: u64,
    pub carried: [u64; 2],
    pub reached: String,
}

#[derive(Clone, Default)]
pub struct Looked {
    pub looks: u64,
    pub cuts: u64,
}

pub struct Named {
    pub name: String,
    pub place: Place,
    pub bytes: u32,
    pub proved: bool,
}

#[derive(Default)]
pub struct Union {
    pub sides: Vec<[BTreeMap<u32, Total>; 2]>,
    pub words: Vec<String>,
    index: HashMap<String, u32>,
    pub plays: Vec<Line>,
    pub chains: BTreeMap<String, Looked>,
}

pub fn names(game: &Game) -> Result<Vec<Named>, String> {
    let mut found = None;
    for file in ["names.toml", "values.toml"] {
        if found.is_none() {
            found = game.data(file)?;
        }
    }
    let Some(told): Option<Table> = found else { return Ok(Vec::new()) };
    let mut all = Vec::new();
    let place = |of: &Table, key: &str| of.get(key).and_then(|one| one.as_str()).and_then(|one| one.parse::<Place>().ok());
    let count = |of: &Table, key: &str| of.get(key).and_then(|one| one.as_integer()).map(|one| one as u32);
    if let Some(fields) = told.get("fields").and_then(|fields| fields.as_table()) {
        for (name, field) in fields {
            let Some(field) = field.as_table() else { continue };
            if let (Some(place), Some(bytes)) = (place(field, "place"), count(field, "width")) {
                all.push(Named { name: name.clone(), place, bytes, proved: true });
            }
        }
    }
    if let Some(lists) = told.get("lists").and_then(|lists| lists.as_table()) {
        for (name, list) in lists {
            let Some(list) = list.as_table() else { continue };
            if let (Some(first), Some(bytes), Some(count)) = (place(list, "first"), count(list, "bytes"), count(list, "count")) {
                for entry in 0..count {
                    all.push(Named { name: format!("{name}[{entry}]"), place: first.after(entry * bytes), bytes, proved: true });
                }
            }
        }
    }
    for (name, one) in &told {
        let Some(one) = one.as_table() else { continue };
        if let (Some(first), Some(apart), Some(count)) = (place(one, "first"), count(one, "apart"), count(one, "count")) {
            for entry in 0..count {
                all.push(Named { name: format!("{name}[{entry}]"), place: first.after(entry * apart), bytes: apart, proved: false });
            }
        }
    }
    all.sort_by_key(|named| named.proved);
    Ok(all)
}

impl Union {
    pub fn new() -> Union {
        Union { sides: CUTS.iter().map(|_| Default::default()).collect(), ..Union::default() }
    }

    pub fn word(&mut self, word: &str) -> u32 {
        if let Some(&known) = self.index.get(word) {
            return known;
        }
        self.words.push(word.to_string());
        self.index.insert(word.to_string(), self.words.len() as u32);
        self.words.len() as u32
    }

    pub fn told(&self, word: u32) -> &str {
        word.checked_sub(1).and_then(|at| self.words.get(at as usize)).map_or("", String::as_str)
    }

    pub fn fold(&mut self, tracker: &Tracker, session: &Session, named: &[Named], mut line: Line) {
        let mut doers: HashMap<u32, u32> = HashMap::new();
        for (cut, ledger) in tracker.ledgers.iter().enumerate() {
            line.steps[cut] = ledger.step as u64 + 1;
            for area in 0..AREAS.len() {
                for (at, cell) in ledger.carried(area) {
                    line.carried[cut] += 1;
                    let writers: Vec<u32> = cell.writers.iter().filter(|&&by| by != u32::MAX).map(|&by| *doers.entry(by).or_insert_with(|| self.word(&tracker.doer(by)))).collect();
                    let place = if area == 0 { session.parts().place_of(at as u32).map(|place| place.to_string()) } else { None };
                    let place = place.map_or(0, |place| self.word(&place));
                    let total = self.sides[cut][area].entry(at as u32).or_insert_with(|| Total { mins: [NO_MIN; MINS], ..Total::default() });
                    total.carries += cell.carries as u64;
                    total.changes += cell.changes as u64;
                    total.most = total.most.max(cell.changes);
                    total.plays += 1;
                    total.flags |= cell.flags;
                    for (mine, other) in total.mins.iter_mut().zip(cell.mins) {
                        *mine = (*mine).min(other);
                    }
                    for writer in writers {
                        if !total.writers.contains(&writer) && total.writers.len() < MOST_WRITERS {
                            total.writers.push(writer);
                        }
                    }
                    if place != 0 {
                        total.place = place;
                    }
                }
            }
        }
        for one in named {
            let Some(first) = session.parts().linear(&one.place) else { continue };
            let word = self.word(&format!("{}{}", if one.proved { "" } else { "~" }, one.name));
            for side in &mut self.sides {
                for (_, total) in side[0].range_mut(first..first + one.bytes) {
                    total.name = word;
                }
            }
        }
        for chain in tracker.chains.values() {
            let top = session.parts().place_of(chain.top).map_or_else(|| format!("@{:05X}", chain.top), |place| place.to_string());
            let what = match chain.what {
                1 => "a look for a key".to_string(),
                2 => format!("port {:X}", chain.at),
                _ => format!("memory the clock or the keyboard wrote, {}", session.parts().place_of(chain.at).map_or_else(|| format!("@{:05X}", chain.at), |place| place.to_string())),
            };
            let looked = self.chains.entry(format!("{what}, innermost routine {top}, depth {}", chain.depth)).or_default();
            looked.looks += chain.looks;
            looked.cuts += chain.cuts;
        }
        self.plays.push(line);
    }

    pub fn merge(&mut self, other: &Union) {
        let words: Vec<u32> = other.words.iter().map(|word| self.word(word)).collect();
        let moved = |word: u32| word.checked_sub(1).map_or(0, |at| words[at as usize]);
        for (cut, side) in other.sides.iter().enumerate() {
            for (area, bytes) in side.iter().enumerate() {
                for (at, theirs) in bytes {
                    let total = self.sides[cut][area].entry(*at).or_insert_with(|| Total { mins: [NO_MIN; MINS], ..Total::default() });
                    total.carries += theirs.carries;
                    total.changes += theirs.changes;
                    total.most = total.most.max(theirs.most);
                    total.plays += theirs.plays;
                    total.flags |= theirs.flags;
                    for (mine, other) in total.mins.iter_mut().zip(theirs.mins) {
                        *mine = (*mine).min(other);
                    }
                    for writer in theirs.writers.iter().map(|&writer| moved(writer)) {
                        if !total.writers.contains(&writer) && total.writers.len() < MOST_WRITERS {
                            total.writers.push(writer);
                        }
                    }
                    if theirs.place != 0 {
                        total.place = moved(theirs.place);
                    }
                    if theirs.name != 0 && (total.name == 0 || !other.told(theirs.name).starts_with('~')) {
                        total.name = moved(theirs.name);
                    }
                }
            }
        }
        self.plays.extend(other.plays.iter().cloned());
        for (chain, theirs) in &other.chains {
            let looked = self.chains.entry(chain.clone()).or_default();
            looked.looks += theirs.looks;
            looked.cuts += theirs.cuts;
        }
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        let mut text = format!("{FIRST_LINE}\n");
        for word in &self.words {
            writeln!(text, "word {}", word.replace(' ', "\u{1}")).unwrap();
        }
        for line in &self.plays {
            writeln!(text, "play {} {} {} {} {} {} {} {} {} {}", line.name, line.ms, line.looks, line.steps[0], line.steps[1], line.events, line.accesses, line.carried[0], line.carried[1], line.reached).unwrap();
        }
        for (chain, looked) in &self.chains {
            writeln!(text, "chain {} {} {}", looked.looks, looked.cuts, chain).unwrap();
        }
        for (cut, side) in self.sides.iter().enumerate() {
            for (area, bytes) in side.iter().enumerate() {
                for (at, total) in bytes {
                    let writers: Vec<String> = total.writers.iter().map(u32::to_string).collect();
                    writeln!(text, "byte {cut} {area} {at:X} {} {} {} {} {:X} {:X} {:X} {:X} {:X} {} {} {}", total.carries, total.changes, total.most, total.plays, total.flags, total.mins[0], total.mins[1], total.mins[2], total.mins[3], total.place, total.name, if writers.is_empty() { "-".to_string() } else { writers.join(",") }).unwrap();
                }
            }
        }
        game::write(path, text.as_bytes())
    }

    pub fn read(path: &Path) -> Result<Union, String> {
        let text = String::from_utf8(game::read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut lines = text.lines();
        if lines.next() != Some(FIRST_LINE) {
            return Err(format!("{} is no ledger", path.display()));
        }
        let mut union = Union::new();
        let odd = |line: &str| format!("{}: {line}", path.display());
        for line in lines {
            let (kind, rest) = line.split_once(' ').ok_or_else(|| odd(line))?;
            let number = |text: &str| text.parse::<u64>().map_err(|_| odd(line));
            let hex = |text: &str| u32::from_str_radix(text, 16).map_err(|_| odd(line));
            match kind {
                "word" => {
                    union.word(&rest.replace('\u{1}', " "));
                }
                "play" => {
                    let told: Vec<&str> = rest.split(' ').collect();
                    if told.len() != 10 {
                        return Err(odd(line));
                    }
                    union.plays.push(Line { name: told[0].to_string(), ms: number(told[1])?, looks: number(told[2])?, steps: [number(told[3])?, number(told[4])?], events: number(told[5])?, accesses: number(told[6])?, carried: [number(told[7])?, number(told[8])?], reached: told[9].to_string() });
                }
                "chain" => {
                    let told: Vec<&str> = rest.splitn(3, ' ').collect();
                    if told.len() != 3 {
                        return Err(odd(line));
                    }
                    union.chains.insert(told[2].to_string(), Looked { looks: number(told[0])?, cuts: number(told[1])? });
                }
                "byte" => {
                    let told: Vec<&str> = rest.split(' ').collect();
                    if told.len() != 15 {
                        return Err(odd(line));
                    }
                    let writers = if told[14] == "-" { Vec::new() } else { told[14].split(',').map(|one| number(one).map(|one| one as u32)).collect::<Result<_, _>>()? };
                    let total = Total { carries: number(told[3])?, changes: number(told[4])?, most: number(told[5])? as u32, plays: number(told[6])? as u32, flags: hex(told[7])? as u8, mins: [hex(told[8])?, hex(told[9])?, hex(told[10])?, hex(told[11])?], place: number(told[12])? as u32, name: number(told[13])? as u32, writers };
                    let (cut, area) = (number(told[0])? as usize, number(told[1])? as usize);
                    union.sides.get_mut(cut).and_then(|side| side.get_mut(area)).ok_or_else(|| odd(line))?.insert(hex(told[2])?, total);
                }
                _ => return Err(odd(line)),
            }
        }
        Ok(union)
    }
}
