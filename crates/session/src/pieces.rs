use crate::place::Place;
use crate::register::{Pointer, Register};
use crate::spot::Spot;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

const WINDOW: usize = 16;
const WINDOWS: usize = 12;
const DIFFERENT: usize = 6;
const ENOUGH: f32 = 0.75;
const LOWEST: usize = 0x500;
const CONVENTIONAL: usize = 0xA0000;
const AROUND: usize = 8;
const ALIKE: usize = 11;

#[derive(Clone, Debug)]
pub struct Index {
    pub at: Place,
    pub entry: Spot,
    pub table: Spot,
    pub segment: Register,
    pub size: Option<Spot>,
    pub unit: usize,
}

#[derive(Clone, Debug)]
pub struct Interpreter {
    pub file: String,
    pub data: Vec<u8>,
    pub code: Vec<Range<u32>>,
    pub routines: Vec<Range<u32>>,
    pub within: Option<(Place, u32)>,
    pub fetch: Place,
    pub position: Pointer,
    pub loaded: Vec<Place>,
    pub index: Option<Index>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Lying {
    pub at: u32,
    pub piece: usize,
}

pub struct Pieces {
    told: Interpreter,
    spans: Vec<Range<u32>>,
    windows: Vec<Vec<usize>>,
    heads: HashMap<u32, Vec<(usize, usize)>>,
    starts: Vec<bool>,
    lying: Vec<Lying>,
}

fn head(four: &[u8]) -> u32 {
    u32::from_le_bytes([four[0], four[1], four[2], four[3]])
}

impl Pieces {
    pub fn new(told: Interpreter) -> Result<Pieces, String> {
        let spans: Vec<Range<u32>> = told.code.iter().chain(&told.routines).cloned().collect();
        let mut pieces = Pieces { spans, windows: Vec::new(), heads: HashMap::new(), starts: vec![false; 1 << 16], lying: Vec::new(), told };
        for (piece, span) in pieces.spans.iter().enumerate() {
            let data = pieces.told.data.get(span.start as usize..span.end as usize).ok_or_else(|| format!("{} is shorter than its piece {:05X}", pieces.told.file, span.start))?;
            let varied = |at: &usize| {
                let mut different = data[*at..*at + WINDOW].to_vec();
                different.sort_unstable();
                different.dedup();
                different.len() >= DIFFERENT
            };
            let usable: Vec<usize> = (0..data.len().saturating_sub(WINDOW - 1)).step_by(WINDOW).filter(varied).collect();
            let few = WINDOWS.min(usable.len());
            if few == 0 {
                return Err(format!("the piece {}+{:05X} is too short or too plain to be found in memory", pieces.told.file, span.start));
            }
            let windows: Vec<usize> = (0..few).map(|which| usable[which * usable.len() / few]).collect();
            for &at in &windows {
                let four = head(&data[at..]);
                pieces.heads.entry(four).or_default().push((piece, at));
                pieces.starts[four as usize & 0xFFFF] = true;
            }
            pieces.windows.push(windows);
        }
        Ok(pieces)
    }

    pub fn told(&self) -> &Interpreter {
        &self.told
    }

    pub fn lying(&self) -> &[Lying] {
        &self.lying
    }

    pub fn is_whole(&self) -> bool {
        (0..self.told.code.len()).all(|piece| self.lying.iter().any(|lying| lying.piece == piece))
    }

    pub(crate) fn set_lying(&mut self, lying: Vec<Lying>) {
        self.lying = lying.into_iter().filter(|lying| lying.piece < self.spans.len()).collect();
    }

    fn redundant_blanks(&self, within: Range<usize>) -> Range<usize> {
        let mut safe = within.clone();
        for &(piece, inside) in self.heads.get(&0).into_iter().flatten() {
            let windows = &self.windows[piece];
            let misses = windows.len() - (windows.len() as f32 * ENOUGH).ceil() as usize;
            let first = windows.partition_point(|&offset| offset < inside).min(windows.len() - 1 - misses);
            safe.start = safe.start.max(within.start + (inside - windows[first]));
            safe.end = safe.end.min(within.end.saturating_sub(windows[first + misses] - inside));
        }
        safe
    }

    fn windows_in<'a>(&'a self, ram: &'a [u8], within: Range<usize>, scanning: bool) -> impl Iterator<Item = (usize, usize)> + 'a {
        let end = within.end.min(ram.len().saturating_sub(WINDOW));
        let skip_blank = if scanning { self.redundant_blanks(within.start..end) } else { 0..0 };
        (within.start.min(end)..end)
            .filter(|&at| self.starts[ram[at] as usize | (ram[at + 1] as usize) << 8])
            .filter(move |&at| !skip_blank.contains(&at) || ram[at..at + WINDOW] != [0; WINDOW])
            .flat_map(|at| self.heads.get(&head(&ram[at..])).into_iter().flatten().map(move |&(piece, inside)| (piece, at, inside)))
            .filter_map(|(piece, at, inside)| Some((piece, at.checked_sub(inside)?)))
    }

    pub fn touched(&self, ram: &[u8], read: Range<usize>, within: Range<usize>) -> bool {
        let codes = self.told.code.len();
        let missing = !self.is_whole();
        self.windows_in(ram, read.clone(), false).any(|(piece, at)| if piece < codes { missing } else { within.contains(&at) })
    }

    fn share(&self, ram: &[u8], piece: usize, at: usize) -> f32 {
        let from = self.spans[piece].start as usize;
        let alike = |inside: &&usize| ram.get(at + **inside..at + **inside + WINDOW) == self.told.data.get(from + **inside..from + **inside + WINDOW);
        let windows = &self.windows[piece];
        windows.iter().filter(alike).count() as f32 / windows.len() as f32
    }

    pub fn find(&mut self, ram: &[u8], within: Range<usize>) -> bool {
        let codes = self.told.code.len();
        let there: Vec<Lying> = self.lying.iter().filter(|lying| lying.piece < codes && self.share(ram, lying.piece, lying.at as usize) >= ENOUGH).copied().collect();
        let codes_lie = there.len() >= codes;
        let anywhere = self.windows_in(ram, if codes_lie { 0..0 } else { LOWEST..CONVENTIONAL }, true).filter(|found| found.0 < codes);
        let scripts = self.windows_in(ram, within, true).filter(|found| found.0 >= codes);
        let seen: BTreeMap<(usize, usize), ()> = anywhere.chain(scripts).chain(there.iter().map(|lying| (lying.piece, lying.at as usize))).map(|found| (found, ())).collect();
        let mut found: Vec<(f32, Lying)> = seen
            .into_keys()
            .map(|(piece, at)| (self.share(ram, piece, at), Lying { at: at as u32, piece }))
            .filter(|found| found.0 >= ENOUGH)
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut lying: Vec<Lying> = Vec::new();
        for (_, new) in found {
            if lying.iter().all(|old| self.shared(old, &new).is_empty() || self.alike(ram, &new, old) > self.alike(ram, old, &new)) {
                lying.retain(|old| self.shared(old, &new).is_empty());
                lying.push(new);
            }
        }
        lying.sort_unstable();
        let changed = lying != self.lying;
        self.lying = lying;
        changed
    }

    pub fn range(&self, lying: &Lying) -> Range<u32> {
        let span = &self.spans[lying.piece];
        lying.at..lying.at + (span.end - span.start)
    }

    fn shared(&self, one: &Lying, other: &Lying) -> Range<usize> {
        let (one, other) = (self.range(one), self.range(other));
        one.start.max(other.start) as usize..one.end.min(other.end) as usize
    }

    fn alike(&self, ram: &[u8], lying: &Lying, other: &Lying) -> usize {
        let from = self.spans[lying.piece].start as usize;
        self.shared(lying, other).filter(|&at| ram.get(at) == self.told.data.get(from + at - lying.at as usize)).count()
    }

    pub fn is_script(&self, lying: &Lying) -> bool {
        lying.piece >= self.told.code.len()
    }

    pub fn holds(&self, place: &Place) -> bool {
        place.part == self.told.file
    }

    pub fn spots<'a>(&'a self, place: &'a Place) -> impl Iterator<Item = (u32, bool)> + 'a {
        let inside = move |lying: &&Lying| self.holds(place) && self.spans[lying.piece].contains(&place.at);
        self.lying.iter().filter(inside).map(move |lying| (lying.at + place.at - self.spans[lying.piece].start, self.is_script(lying)))
    }

    pub fn place_of(&self, linear: u32) -> Option<Place> {
        let lying = self.lying.iter().find(|lying| self.range(lying).contains(&linear))?;
        Some(Place::new(&self.told.file, self.spans[lying.piece].start + linear - lying.at))
    }

    pub fn is_intact(&self, ram: &[u8], linear: u32, bytes: usize) -> bool {
        let Some(lying) = self.lying.iter().find(|lying| self.range(lying).contains(&linear)) else { return true };
        let (range, from) = (self.range(lying), self.spans[lying.piece].start as usize);
        let near = (linear as usize).saturating_sub(AROUND).max(range.start as usize)..(linear as usize + bytes + AROUND).min(range.end as usize);
        let own = linear as usize..linear as usize + bytes;
        let around = near.filter(|at| !own.contains(at));
        let (mut all, mut alike) = (0, 0);
        for at in around {
            all += 1;
            alike += (ram.get(at) == self.told.data.get(from + at - lying.at as usize)) as usize;
        }
        alike >= ALIKE.min(all)
    }
}

#[test]
fn the_piece_that_stands_in_the_shared_bytes_wins() {
    let byte = |at: usize| (at * 7 + at / 251 * 13 + at / 16) as u8;
    let data: Vec<u8> = (0..0x2800).map(byte).collect();
    let place = |at| Place::new("DISK", at);
    let told = Interpreter {
        file: "DISK".into(),
        data: data.clone(),
        code: Vec::new(),
        routines: vec![0..0x1000, 0x1800..0x2800],
        within: None,
        fetch: place(0),
        position: "ds:si".parse().unwrap(),
        loaded: Vec::new(),
        index: None,
    };
    let mut pieces = Pieces::new(told).unwrap();
    let mut ram = vec![0; 0x9000];
    ram[0x2000..0x3000].copy_from_slice(&data[..0x1000]);
    ram[0x2FC0..0x3FC0].copy_from_slice(&data[0x1800..]);
    pieces.find(&ram, 0x500..0x9000);
    assert_eq!(pieces.lying(), [Lying { at: 0x2FC0, piece: 1 }]);
    ram[0x2000..0x3000].copy_from_slice(&data[..0x1000]);
    pieces.find(&ram, 0x500..0x9000);
    assert_eq!(pieces.lying(), [Lying { at: 0x2000, piece: 0 }]);
}
