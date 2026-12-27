use crate::change::World;
use crate::kept::{Put, Take};
use crate::pieces::Index;
use crate::place::Place;
use crate::spot::Spot;
use machine::Regs;

const REACH: usize = 0x10000;
const BELOW_ZERO: u16 = 0x8000;

#[derive(Clone, Debug)]
pub struct List {
    pub name: String,
    pub start: Option<Spot>,
    pub places: Vec<Place>,
    pub cleared: Vec<Place>,
    pub bytes: usize,
    pub old: usize,
    pub lent: Vec<Vec<u8>>,
    pub room: Place,
}

#[derive(Clone, Debug)]
pub struct Shift {
    pub at: Place,
    pub from: u16,
    pub less: u16,
}

#[derive(Clone, Copy, Debug)]
enum Act {
    Index,
    Indexed(usize),
    Cleared(usize),
    Shifted(usize),
}

#[derive(Clone, Default)]
pub struct Lists {
    index: Option<Index>,
    lists: Vec<List>,
    shifts: Vec<Shift>,
    acts: Vec<(Place, Act)>,
    filled: Vec<bool>,
    handed: Vec<u64>,
    shifted: u64,
}

impl Lists {
    pub fn new(index: Index, lists: Vec<List>, shifts: Vec<Shift>) -> Lists {
        let mut acts = Vec::new();
        if lists.iter().any(|list| list.start.is_some()) {
            acts.push((index.at.clone(), Act::Index));
        }
        for (which, list) in lists.iter().enumerate() {
            acts.extend(list.places.iter().map(|place| (place.clone(), Act::Indexed(which))));
            acts.extend(list.cleared.iter().map(|place| (place.clone(), Act::Cleared(which))));
        }
        acts.extend(shifts.iter().enumerate().map(|(which, shift)| (shift.at.clone(), Act::Shifted(which))));
        Lists { filled: vec![false; lists.len()], handed: vec![0; lists.len()], index: Some(index), lists, shifts, acts, shifted: 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.acts.is_empty()
    }

    pub fn places(&self) -> impl Iterator<Item = Place> + '_ {
        self.acts.iter().map(|act| act.0.clone())
    }

    pub fn rooms(&self) -> impl Iterator<Item = (Place, usize)> + '_ {
        self.lists.iter().map(|list| (list.room.clone(), list.lent.len() * list.bytes))
    }

    fn fill(&mut self, which: usize, world: &mut World) -> Option<usize> {
        let list = &self.lists[which];
        let at = world.find(&list.room)?;
        if !self.filled[which] {
            for (entry, first) in list.lent.iter().enumerate() {
                let mut whole = first.clone();
                whole.resize(list.bytes, 0);
                world.lay(&list.room.after((entry * list.bytes) as u32), &whole);
            }
            self.filled[which] = true;
        }
        Some(at)
    }

    pub fn tick(&mut self, world: &mut World) {
        if self.index.as_ref().is_some_and(|index| world.find(&index.at).is_some()) {
            for which in 0..self.lists.len() {
                self.fill(which, world);
            }
        }
    }

    pub fn loaded(&mut self, part: &str) {
        for (list, filled) in self.lists.iter().zip(&mut self.filled) {
            *filled &= list.room.part != part;
        }
    }

    pub fn left(&mut self) {
        self.filled.fill(false);
    }

    fn hand(&mut self, which: usize, index: &Index, world: &mut World, regs: &Regs) {
        let Some(at) = self.fill(which, world) else { return };
        let list = &self.lists[which];
        let entry = index.entry.word(regs, world.ram);
        let segment = index.segment.get(regs) as usize * 16;
        let near = at.checked_sub(segment).filter(|offset| *offset < REACH);
        if let Some(offset) = near.filter(|_| (list.old..list.old + list.lent.len()).contains(&entry)) {
            world.set_word(index.table.linear(regs, world.ram), offset.wrapping_sub(list.old * list.bytes) as u16);
            self.handed[which] += 1;
        }
    }

    pub fn at(&mut self, which: usize, world: &mut World, regs: &Regs) {
        let Some(index) = self.index.clone() else { return };
        match self.acts[which].1 {
            Act::Index => {
                let table = index.segment.get(regs) as usize * 16 + index.table.word(regs, world.ram);
                let bytes = index.size.as_ref().map(|size| world.byte(size.linear(regs, world.ram)) as usize * index.unit);
                let meant = |list: &List| {
                    let start = list.start.as_ref().map(|start| start.linear(regs, world.ram));
                    start == Some(table) && bytes.is_none_or(|bytes| bytes == list.bytes)
                };
                if let Some(which) = self.lists.iter().position(meant) {
                    self.hand(which, &index, world, regs);
                }
            }
            Act::Indexed(which) => self.hand(which, &index, world, regs),
            Act::Cleared(which) => {
                self.filled[which] = false;
                self.fill(which, world);
            }
            Act::Shifted(which) => {
                let at = index.entry.linear(regs, world.ram);
                let (shift, value) = (&self.shifts[which], world.word(at));
                if (shift.from..BELOW_ZERO).contains(&value) {
                    world.set_word(at, value - shift.less);
                    self.shifted += 1;
                }
            }
        }
    }

    pub fn told(&self) -> String {
        let lists = self.lists.iter().zip(&self.handed).map(|(list, handed)| format!("{} {handed}", list.name));
        let shifts = (!self.shifts.is_empty()).then(|| format!("jumps {}", self.shifted));
        format!("lent by the script machine: {}", lists.chain(shifts).collect::<Vec<_>>().join(", "))
    }

    pub fn keep(&self, to: &mut Put) {
        to.list(self.filled.iter().map(|filled| *filled as u64));
        to.list(self.handed.iter().copied().chain([self.shifted]));
    }

    pub fn restore(&mut self, from: &mut Take) -> Result<(), String> {
        let (filled, handed) = (from.list()?, from.list()?);
        if filled.len() != self.lists.len() || handed.len() != self.lists.len() + 1 {
            return Err("it was saved with other lists".to_string());
        }
        self.filled = filled.into_iter().map(|filled| filled != 0).collect();
        self.shifted = handed[self.lists.len()];
        self.handed = handed[..self.lists.len()].to_vec();
        Ok(())
    }
}
