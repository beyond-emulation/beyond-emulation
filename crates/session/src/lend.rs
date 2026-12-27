use crate::change::{Change, Number, World};
use crate::kept::{Put, Take};
use crate::lists::Lists;
use crate::place::Place;
use crate::register::{Pointer, Register};
use machine::Regs;

const PARAGRAPH: i64 = 16;
const REACH: usize = 0x10000;

#[derive(Clone, Debug)]
pub struct Rule {
    pub at: Place,
    pub address: Pointer,
    pub back: Option<Place>,
    pub entry: Option<Register>,
}

#[derive(Clone, Debug)]
pub struct Table {
    pub first: Place,
    pub bytes: usize,
    pub old: usize,
    pub lent: Vec<Vec<u8>>,
    pub room: Option<Place>,
    pub rules: Vec<Rule>,
    pub records: usize,
    pub apart: usize,
    pub saved: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Lies {
    at: Option<usize>,
    filled: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Moved {
    segment: (u32, u32),
    offset: u32,
    less: u32,
}

impl Table {
    pub fn size(&self) -> usize {
        self.lent.iter().map(|entry| self.bytes.max(entry.len())).sum()
    }

    pub fn is_text(&self) -> bool {
        self.bytes == 0
    }

    fn step(&self) -> usize {
        if self.room.is_some() { self.apart } else { self.size() }
    }

    fn past(&self, asked: usize) -> Option<usize> {
        let (record, inside) = if self.records > 1 { (asked / self.apart, asked % self.apart) } else { (0, asked) };
        let past = inside.checked_sub(self.old * self.bytes).filter(|past| *past < self.size())?;
        (record < self.records).then_some(record * self.step() + past)
    }

    fn whole(&self) -> Vec<u8> {
        let entry = |first: &Vec<u8>| {
            let mut whole = first.clone();
            whole.resize(self.bytes.max(first.len()), 0);
            whole
        };
        self.lent.iter().flat_map(entry).collect()
    }
}

pub struct Bed {
    pub place: Place,
    pub bytes: usize,
    pub saved: bool,
}

pub struct Lend {
    name: String,
    numbers: Vec<Number>,
    tables: Vec<Table>,
    stops: Vec<(usize, usize, bool)>,
    lies: Vec<Lies>,
    moved: Vec<Option<Moved>>,
    handed: u64,
    lists: Lists,
}

impl Lend {
    pub fn new(name: &str, numbers: Vec<Number>, tables: Vec<Table>) -> Lend {
        let mut stops = Vec::new();
        for (table, told) in tables.iter().enumerate() {
            for (rule, told) in told.rules.iter().enumerate() {
                stops.push((table, rule, false));
                if told.back.is_some() {
                    stops.push((table, rule, true));
                }
            }
        }
        Lend { name: name.to_string(), numbers, lies: vec![Lies::default(); tables.len()], moved: vec![None; stops.len()], stops, tables, handed: 0, lists: Lists::default() }
    }

    pub fn tables(&self) -> &[Table] {
        &self.tables
    }

    pub fn rooms(&self) -> Vec<Bed> {
        let tables = self.tables.iter().filter_map(|table| Some((table, table.room.as_ref()?)));
        let bed = |(table, room): (&Table, &Place), record: usize| Bed { place: room.after((record * table.apart) as u32), bytes: table.size(), saved: table.saved };
        let beds = tables.flat_map(|told| (0..told.0.records).map(move |record| bed(told, record)));
        beds.chain(self.lists.rooms().map(|(place, bytes)| Bed { place, bytes, saved: false })).collect()
    }

    pub fn with_lists(mut self, lists: Lists) -> Lend {
        self.lists = lists;
        self
    }

    fn ready(&mut self, which: usize, world: &mut World) -> Option<(usize, usize)> {
        let told = &self.tables[which];
        let first = world.find(&told.first)?;
        let end = first + told.old * told.bytes;
        let lies = &mut self.lies[which];
        let at = match (lies.at, &told.room) {
            (_, Some(room)) => world.find(room)?,
            (Some(at), None) => at,
            (None, None) => {
                let own = world.own_room(told.size() * told.records + PARAGRAPH as usize)?;
                own + (end as i64 - own as i64).rem_euclid(PARAGRAPH) as usize
            }
        };
        if !lies.filled && !told.saved {
            let whole = told.whole();
            for by in (0..told.records).map(|record| record * told.step()) {
                match &told.room {
                    Some(room) => drop(world.lay(&room.after(by as u32), &whole)),
                    None => world.put(at + by, &whole),
                }
            }
        }
        *lies = Lies { at: Some(at), filled: true };
        Some((first, at))
    }

    fn hand(&mut self, which: usize, world: &mut World, regs: &mut Regs) {
        self.moved[which] = None;
        let (table, rule, _) = self.stops[which];
        let Some((first, lies)) = self.ready(table, world) else { return };
        let table = &self.tables[table];
        let Rule { address, entry, .. } = &table.rules[rule];
        let asked = address.linear(regs);
        let past = match entry.map(|entry| entry.get(regs) as usize) {
            Some(number) => (asked == first && (table.old..table.old + table.lent.len()).contains(&number)).then_some(0),
            None => asked.checked_sub(first).and_then(|asked| table.past(asked)),
        };
        let Some(goal) = past.map(|past| lies + past) else { return };
        let by = goal as i64 - asked as i64;
        let near = goal.checked_sub(address.start(regs)).is_some_and(|offset| offset < REACH);
        let (paragraphs, bytes) = if near { (0, by) } else { (by.div_euclid(PARAGRAPH), by.rem_euclid(PARAGRAPH)) };
        let mut moved = Moved { segment: (0, 0), offset: bytes as u32, less: 0 };
        if let Some(entry) = entry {
            moved.less = table.old as u32;
            entry.set(regs, entry.get(regs) - moved.less);
        }
        if let Some(segment) = address.segment() {
            let old = segment.get(regs);
            segment.set(regs, old.wrapping_add(paragraphs as u32) & 0xFFFF);
            moved.segment = (old, segment.get(regs));
        }
        if let Some(offset) = address.register() {
            offset.set(regs, offset.get(regs).wrapping_add(bytes as u32));
        }
        self.moved[which] = Some(moved);
        self.handed += 1;
    }

    fn take_back(&mut self, which: usize, regs: &mut Regs) {
        let Some(Moved { segment: (old, new), offset, less }) = self.moved[which - 1].take() else { return };
        let (table, rule, _) = self.stops[which];
        let Rule { address, entry, .. } = &self.tables[table].rules[rule];
        if let Some(entry) = entry {
            entry.set(regs, entry.get(regs).wrapping_add(less));
        }
        if let Some(segment) = address.segment().filter(|segment| segment.get(regs) == new) {
            segment.set(regs, old);
        }
        if let Some(register) = address.register() {
            register.set(regs, register.get(regs).wrapping_sub(offset));
        }
    }
}

impl Change for Lend {
    fn name(&self) -> &str {
        &self.name
    }

    fn places(&self) -> Vec<Place> {
        let place = |&(table, rule, back): &(usize, usize, bool)| {
            let rule: &Rule = &self.tables[table].rules[rule];
            rule.back.as_ref().filter(|_| back).unwrap_or(&rule.at).clone()
        };
        self.stops.iter().map(place).chain(self.lists.places()).collect()
    }

    fn at(&mut self, which: usize, world: &mut World, regs: &mut Regs) {
        if which >= self.stops.len() {
            if !world.leaving() {
                self.lists.at(which - self.stops.len(), world, regs);
            }
        } else if self.stops[which].2 {
            self.take_back(which, regs);
        } else if world.leaving() {
            self.moved[which] = None;
        } else {
            self.hand(which, world, regs);
        }
    }

    fn numbers(&self) -> Vec<Number> {
        self.numbers.clone()
    }

    fn tick(&mut self, world: &mut World) {
        for which in 0..self.tables.len() {
            self.ready(which, world);
        }
        self.lists.tick(world);
    }

    fn loaded(&mut self, _world: &mut World, part: &str) {
        for (table, lies) in self.tables.iter().zip(&mut self.lies).filter(|(table, _)| table.first.part == part) {
            *lies = Lies { at: lies.at.filter(|_| table.room.is_none()), filled: false };
        }
        self.lists.loaded(part);
    }

    fn inside(&self) -> bool {
        self.stops.iter().skip(1).zip(&self.moved).any(|(next, moved)| next.2 && moved.is_some())
    }

    fn left(&mut self) {
        self.lies.fill(Lies::default());
        self.moved.fill(None);
        self.lists.left();
    }

    fn told(&self) -> String {
        let tables: Vec<String> = self
            .tables
            .iter()
            .zip(&self.lies)
            .map(|(table, lies)| match lies.at.filter(|_| lies.filled) {
                Some(at) => format!("{} entries lent to {} at @{at:05X}", table.lent.len(), table.first),
                None => format!("{} has no lent entries yet", table.first),
            })
            .collect();
        let tables = (!tables.is_empty()).then(|| format!("{}, handed out {} times", tables.join(", "), self.handed));
        let lists = (!self.lists.is_empty()).then(|| self.lists.told());
        [tables, lists].into_iter().flatten().collect::<Vec<_>>().join("; ")
    }

    fn keep(&self, to: &mut Put) {
        to.number(self.lies.len() as u64);
        for lies in &self.lies {
            to.option(lies.at.map(|at| at as u64));
            to.number(lies.filled);
        }
        to.number(self.moved.len() as u64);
        for moved in &self.moved {
            to.list(moved.iter().flat_map(|moved| [moved.segment.0, moved.segment.1, moved.offset, moved.less].map(u64::from)));
        }
        to.number(self.handed);
        if !self.lists.is_empty() {
            self.lists.keep(to);
        }
    }

    fn restore(&mut self, from: &mut Take) -> Result<(), String> {
        let odd = "it was saved with other tables or rules";
        if from.number()? != self.lies.len() as u64 {
            return Err(odd.to_string());
        }
        for lies in &mut self.lies {
            *lies = Lies { at: from.option()?.map(|at| at as usize), filled: from.flag()? };
        }
        if from.number()? != self.moved.len() as u64 {
            return Err(odd.to_string());
        }
        for moved in &mut self.moved {
            *moved = match from.list()?[..] {
                [old, new, offset, less] => Some(Moved { segment: (old as u32, new as u32), offset: offset as u32, less: less as u32 }),
                _ => None,
            };
        }
        self.handed = from.number()?;
        if self.lists.is_empty() { Ok(()) } else { self.lists.restore(from) }
    }
}
