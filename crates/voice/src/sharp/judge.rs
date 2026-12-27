use super::art::quick;
use super::looks::{Lean, What, ART, FLAT, SMOOTH};
use super::{parts_of, Seen, Sharp, REPAINT, ROW, ROWS};
use crate::words::DOTS;
use session::{Put, Take};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

const SIDE: usize = 8;
const EACH: usize = SIDE * SIDE;
const ACROSS: usize = ROW / SIDE;
const TILES: usize = DOTS / EACH;
const AROUND: usize = 4;
const WINDOW: usize = SIDE + AROUND * 2;
const MOST_DOTS: usize = 64;
const MOST_WAYS: usize = 6;
const LINK: u32 = 1;
const SOFTLY: u32 = 0;
const FLATLY: u32 = 2;
const EVERY: u64 = 10;
const LEANS: u32 = 1 << 31;
const LEVELS: [u8; 4] = [4, 24, 44, 60];

pub const PLANTS: [&str; 3] = ["look", "letter", "dot"];

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
struct Dot {
    print: u32,
    chain: u32,
}

#[derive(Default)]
pub struct Known {
    chains: Vec<Vec<u32>>,
    names: HashMap<Vec<u32>, u32>,
    tiles: Vec<Vec<Dot>>,
    places: HashMap<Vec<Dot>, u32>,
    whole: HashMap<u64, Vec<Vec<u32>>>,
    near: HashMap<u64, Vec<u32>>,
    pointers: HashMap<u64, u64>,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Verdict {
    pub now: u64,
    pub since: u64,
    pub equal: usize,
    pub less: usize,
    pub finer: usize,
    pub under: usize,
    pub other: usize,
    pub strange: usize,
    pub stale: usize,
    pub is_known: bool,
    pub pointer: Pointed,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Pointed {
    #[default]
    Equal,
    Missed,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Equal,
    Less,
    Finer,
    Under,
    Other,
    Strange,
}

#[derive(Default)]
pub struct Judge {
    known: Known,
    pub learns: bool,
    pub now: u64,
    pub since: u64,
    pub plant: Option<String>,
    pub planted: Vec<(u64, usize, bool)>,
    pub all: Vec<Verdict>,
    pub kinds: Vec<Kind>,
    dots: Vec<Dot>,
    seen: u64,
    fresh: bool,
}

fn small(one: &impl Hash) -> u32 {
    let mut sum = DefaultHasher::new();
    one.hash(&mut sum);
    sum.finish() as u32
}

fn plain_colours() -> Vec<u8> {
    (0..256usize).flat_map(|n| [LEVELS[n & 3], LEVELS[n >> 2 & 3], LEVELS[(n ^ n >> 4) & 3]]).collect()
}

fn shades(colours: &[u8]) -> Vec<u32> {
    let full = |part: u8| ((part & 63) << 2 | (part & 63) >> 4) as u32;
    colours.chunks_exact(3).map(|c| 0xFF00_0000 | full(c[0]) << 16 | full(c[1]) << 8 | full(c[2])).collect()
}

fn window(dots: &[u8], tile: usize) -> u64 {
    let (left, top) = ((tile % ACROSS * SIDE) as i32 - AROUND as i32, (tile / ACROSS * SIDE) as i32 - AROUND as i32);
    let mut around = [255u8; WINDOW * WINDOW];
    for (row, line) in around.chunks_exact_mut(WINDOW).enumerate() {
        let y = top + row as i32;
        if (0..ROWS as i32).contains(&y) {
            let (from, to) = (left.max(0) as usize, (left as usize).wrapping_add(WINDOW).min(ROW));
            let first = (from as i32 - left) as usize;
            line[first..first + to - from].copy_from_slice(&dots[y as usize * ROW + from..y as usize * ROW + to]);
        }
    }
    quick(WINDOW, tile, &around)
}

fn dots_of(tile: usize) -> impl Iterator<Item = usize> {
    let first = tile / ACROSS * SIDE * ROW + tile % ACROSS * SIDE;
    (0..EACH).map(move |n| first + n / SIDE * ROW + n % SIDE)
}

fn less(own: &[u32], learned: &[u32]) -> bool {
    let mut rest = learned.iter();
    for link in own {
        if link & LINK == 0 {
            return true;
        }
        loop {
            match rest.next() {
                Some(other) if other == link => break,
                Some(other) if other & LEANS != 0 => {}
                _ => return false,
            }
        }
    }
    own.len() < learned.len()
}

impl Known {
    fn chain(&mut self, links: Vec<u32>) -> u32 {
        if let Some(&id) = self.names.get(&links) {
            return id;
        }
        self.chains.push(links.clone());
        self.names.insert(links, self.chains.len() as u32 - 1);
        self.chains.len() as u32 - 1
    }

    fn tile(&mut self, dots: Vec<Dot>) -> u32 {
        if let Some(&id) = self.places.get(&dots) {
            return id;
        }
        self.tiles.push(dots.clone());
        self.places.insert(dots, self.tiles.len() as u32 - 1);
        self.tiles.len() as u32 - 1
    }

    pub fn into_bytes(self) -> Vec<u8> {
        let mut to = Put::default();
        let words = |all: &mut dyn Iterator<Item = u32>| all.flat_map(u32::to_le_bytes).collect::<Vec<u8>>();
        to.number(self.chains.len() as u64);
        self.chains.iter().for_each(|chain| to.bytes(&words(&mut chain.iter().copied())));
        to.bytes(&words(&mut self.tiles.iter().flatten().flat_map(|dot| [dot.print, dot.chain])));
        to.number(self.whole.len() as u64);
        for (sum, ways) in &self.whole {
            to.number(*sum);
            to.bytes(&words(&mut ways.iter().flatten().copied()));
        }
        to.number(self.near.len() as u64);
        for (sum, ways) in &self.near {
            to.number(*sum);
            to.bytes(&words(&mut ways.iter().copied()));
        }
        to.list(self.pointers.iter().flat_map(|(&dots, &place)| [dots, place]));
        to.into_bytes()
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Known, String> {
        let mut from = Take::new(bytes);
        let words = |bytes: &[u8]| bytes.chunks_exact(4).map(|four| u32::from_le_bytes([four[0], four[1], four[2], four[3]])).collect::<Vec<u32>>();
        let chains: Vec<Vec<u32>> = (0..from.number()?).map(|_| Ok(words(from.bytes()?))).collect::<Result<_, String>>()?;
        let dots: Vec<Dot> = words(from.bytes()?).chunks_exact(2).map(|two| Dot { print: two[0], chain: two[1] }).collect();
        let whole = (0..from.number()?).map(|_| Ok((from.number()?, words(from.bytes()?).chunks_exact(TILES).map(<[u32]>::to_vec).collect()))).collect::<Result<_, String>>()?;
        let near = (0..from.number()?).map(|_| Ok((from.number()?, words(from.bytes()?)))).collect::<Result<_, String>>()?;
        let pointers = from.list()?.chunks_exact(2).map(|two| (two[0], two[1])).collect();
        Ok(Known { chains, tiles: dots.chunks_exact(EACH).map(<[Dot]>::to_vec).collect(), whole, near, pointers, ..Known::default() })
    }

    pub fn sizes(&self) -> (usize, usize, usize) {
        (self.whole.len(), self.tiles.len(), self.chains.len())
    }
}

impl Judge {
    pub fn learner() -> Judge {
        Judge { learns: true, fresh: true, ..Judge::default() }
    }

    pub fn of(known: Known) -> Judge {
        Judge { known, fresh: true, ..Judge::default() }
    }

    pub fn known(self) -> Known {
        self.known
    }

    pub fn anew(&mut self) {
        self.fresh = true;
    }

    fn links(sharp: &Sharp, mut look: u32, uses: &mut HashMap<u16, u32>) -> Vec<u32> {
        let mut links = Vec::new();
        let mut art = |look: u32, value: u8, lean: Option<Lean>| {
            let (using, dot) = parts_of(look);
            let own = *uses.entry(using).or_insert_with(|| small(&sharp.arts.identity(using)));
            small(&(own, dot, value, lean)) & !LEANS | LINK
        };
        while let Some(node) = sharp.nodes.get(look) {
            let print = match node.what {
                What::Art(look) => art(look, node.value, node.lean),
                What::Ink(cover) => small(&(sharp.letters.covers.get(cover), node.value, node.base, node.lean)) & !LEANS | LINK,
            };
            links.push(print | if node.lean.is_some() { LEANS } else { 0 });
            look = node.under;
        }
        links.push(match look {
            SMOOTH => SOFTLY,
            FLAT => FLATLY,
            _ => art(look, 0, None),
        });
        links
    }

    fn print(&mut self, sharp: &mut Sharp) {
        let colours = plain_colours();
        let under = std::mem::take(&mut sharp.shown.under);
        let table = std::mem::replace(&mut sharp.shown.table, shades(&colours));
        let own = sharp.colours.clone();
        sharp.arts.follow(&colours);
        self.dots.resize(DOTS, Dot::default());
        let mut block = [0u32; MOST_DOTS];
        let (mut chains, mut uses): (HashMap<u32, u32>, HashMap<u16, u32>) = Default::default();
        for at in 0..DOTS {
            if !self.fresh && sharp.shown.flags[at] & REPAINT == 0 {
                continue;
            }
            let look = sharp.shown.look[at];
            sharp.ready(look);
            paint(sharp, &mut block, at, sharp.shown.look[at], sharp.shown.value[at], &under);
            let chain = *chains.entry(look).or_insert_with(|| self.known.chain(Judge::links(sharp, look, &mut uses)));
            self.dots[at] = Dot { print: small(&&block[..sharp.zoom * sharp.zoom]), chain };
        }
        sharp.arts.follow(&own);
        sharp.shown.table = table;
        sharp.shown.under = under;
        self.fresh = false;
    }

    fn stale(sharp: &mut Sharp) -> usize {
        let under = std::mem::take(&mut sharp.shown.under);
        let (zoom, wide) = (sharp.zoom, ROW * sharp.zoom);
        let pointed = sharp.shown.pointer;
        let mut block = [0u32; MOST_DOTS];
        let mut many = 0;
        let covered = |at: usize| pointed.is_some_and(|(pointer, x, y)| (x..x + pointer.w).contains(&((at % ROW) as i32)) && (y..y + pointer.h).contains(&((at / ROW) as i32)));
        for at in 0..DOTS {
            if covered(at) {
                continue;
            }
            sharp.ready(sharp.shown.look[at]);
            paint(sharp, &mut block, at, sharp.shown.look[at], sharp.shown.value[at], &under);
            let first = (at / ROW * wide + at % ROW) * zoom;
            many += (0..zoom).any(|row| sharp.picture.pixels[first + row * wide..][..zoom] != block[row * zoom..][..zoom]) as usize;
        }
        sharp.shown.under = under;
        many
    }

    fn pointed(sharp: &Sharp) -> u64 {
        sharp.shown.pointer.map_or(0, |(pointer, x, y)| small(&(sharp.arts.dots(&pointer), x, y)) as u64 | 1 << 32)
    }

    pub fn beside(&mut self, sharp: &mut Sharp, seen: &Seen) -> Option<()> {
        let planted = self.plant(sharp, seen);
        sharp.picture(seen)?;
        self.look(sharp, seen.dots);
        planted.into_iter().for_each(|planted| self.planted(sharp, planted));
        Some(())
    }

    fn look(&mut self, sharp: &mut Sharp, raw: &[u8]) {
        self.seen += 1;
        self.print(sharp);
        let stale = if self.seen % EVERY == 1 { Judge::stale(sharp) } else { 0 };
        let whole = quick(ROW, ROWS, &sharp.shown.under);
        let shown = quick(ROW, ROWS, raw);
        let near: Vec<u64> = (0..TILES).map(|tile| window(&sharp.shown.under, tile)).collect();
        if self.learns {
            return self.learn(whole, shown, &near, Judge::pointed(sharp));
        }
        let mut verdict = Verdict { now: self.now, since: self.since, stale, ..Verdict::default() };
        verdict.pointer = match (self.known.pointers.get(&shown), Judge::pointed(sharp)) {
            (Some(learned), own) if *learned == own || *learned == 0 => Pointed::Equal,
            (Some(_), 0) => Pointed::Missed,
            (Some(_), _) => Pointed::Other,
            _ => Pointed::Equal,
        };
        self.kinds.clear();
        self.kinds.resize(DOTS, Kind::Strange);
        let ways = self.known.whole.get(&whole);
        verdict.is_known = ways.is_some();
        for tile in 0..TILES {
            let learned: Vec<u32> = match ways {
                Some(ways) => ways.iter().map(|way| way[tile]).collect(),
                None => self.known.near.get(&near[tile]).cloned().unwrap_or_default(),
            };
            for (n, at) in dots_of(tile).enumerate() {
                self.kinds[at] = self.kind(&learned, ways.is_some(), n, at);
            }
            if ways.is_none() && dots_of(tile).any(|at| self.kinds[at] == Kind::Under) {
                for (n, at) in dots_of(tile).enumerate().filter(|one| self.is_bare(&learned, one.0, one.1)).collect::<Vec<_>>() {
                    if self.kinds[at] == Kind::Other {
                        self.kinds[at] = Kind::Under;
                    }
                }
            }
        }
        for kind in &self.kinds {
            *match kind {
                Kind::Equal => &mut verdict.equal,
                Kind::Less => &mut verdict.less,
                Kind::Finer => &mut verdict.finer,
                Kind::Under => &mut verdict.under,
                Kind::Other => &mut verdict.other,
                Kind::Strange => &mut verdict.strange,
            } += 1;
        }
        self.all.push(verdict);
    }

    fn is_bare(&self, learned: &[u32], n: usize, at: usize) -> bool {
        let is_one_picture = |dot: &Dot| matches!(self.known.chains[dot.chain as usize][..], [link] if link & LINK != 0);
        is_one_picture(&self.dots[at]) && learned.iter().any(|&tile| is_one_picture(&self.known.tiles[tile as usize][n]))
    }

    fn kind(&self, learned: &[u32], is_whole: bool, n: usize, at: usize) -> Kind {
        let own = self.dots[at];
        let chain = &self.known.chains[own.chain as usize];
        if learned.is_empty() {
            return if chain[0] & LINK == 0 { Kind::Less } else { Kind::Strange };
        }
        let tiles = || learned.iter().map(|&tile| &self.known.tiles[tile as usize][n]);
        if tiles().any(|dot| dot.print == own.print) {
            return Kind::Equal;
        }
        let chains = || tiles().map(|dot| &self.known.chains[dot.chain as usize]);
        if chains().any(|other| less(chain, other)) {
            Kind::Less
        } else if chains().any(|other| other[0] == SOFTLY) {
            Kind::Finer
        } else if chain.len() > 1 && chain[0] & LINK != 0 && (chain[0] & LEANS == 0 || !is_whole) && chains().any(|other| other[0] == chain[0]) {
            Kind::Under
        } else {
            Kind::Other
        }
    }

    fn learn(&mut self, whole: u64, shown: u64, near: &[u64], pointed: u64) {
        let tiles: Vec<u32> = (0..TILES).map(|tile| self.known.tile(dots_of(tile).map(|at| self.dots[at]).collect())).collect();
        for (&near, &tile) in near.iter().zip(&tiles) {
            let ways = self.known.near.entry(near).or_default();
            if !ways.contains(&tile) && ways.len() < MOST_WAYS {
                ways.push(tile);
            }
        }
        let ways = self.known.whole.entry(whole).or_default();
        if !ways.contains(&tiles) && ways.len() < MOST_WAYS {
            ways.push(tiles);
        }
        self.known.pointers.insert(shown, pointed);
    }

    pub fn told(&self, sharp: &Sharp, at: usize) -> String {
        let mut look = sharp.shown.look[at];
        let mut told = Vec::new();
        let art = |look: u32| sharp.arts.name(parts_of(look).0).to_string();
        while let Some(node) = sharp.nodes.get(look) {
            told.push(match node.what {
                What::Art(look) => art(look),
                What::Ink(_) => format!("ink {}", node.value),
            });
            look = node.under;
        }
        told.push(match look {
            SMOOTH => "smooth".to_string(),
            FLAT => "flat".to_string(),
            _ => art(look),
        });
        format!("{},{} value {}: {}", at % ROW, at / ROW, sharp.shown.value[at], told.join(" over "))
    }

    fn plant(&mut self, sharp: &mut Sharp, seen: &Seen) -> Option<(usize, u32)> {
        let kind = self.plant.clone()?;
        let first = sharp.page_of(seen)?;
        if self.learns || self.seen % EVERY != EVERY / 2 {
            return None;
        }
        let looks = |sharp: &Sharp, at: usize| sharp.there(first + at, seen.dots[at]);
        let turn = |n: usize| (self.seen as usize * 7919 + n * 101) % DOTS;
        let fits = |sharp: &Sharp, look: u32| match (kind == PLANTS[1], sharp.nodes.get(look)) {
            (true, Some(node)) => matches!(node.what, What::Ink(_)) && node.lean.is_none(),
            (false, None) => look & ART != 0,
            _ => false,
        };
        let known = |at: usize| self.kinds.get(at).is_none_or(|kind| *kind == Kind::Equal);
        let place = (0..DOTS).map(turn).find(|&at| known(at) && !sharp.is_pointed(at) && fits(sharp, looks(sharp, at)))?;
        let old = looks(sharp, place);
        if kind == PLANTS[2] {
            return Some((place, old));
        }
        let painted = |sharp: &mut Sharp, look: u32| {
            let mut block = [0u32; MOST_DOTS];
            sharp.ready(look);
            paint(sharp, &mut block, place, look, seen.dots[place], seen.dots);
            block
        };
        let own = painted(sharp, old);
        let others: Vec<usize> = (0..DOTS).map(|n| turn(n + 7)).filter(|&at| seen.dots[at] == seen.dots[place]).collect();
        let other = others.into_iter().find_map(|at| {
            let look = looks(sharp, at);
            (fits(sharp, look) && look != old && painted(sharp, look) != own).then_some(look)
        })?;
        sharp.put(first + place, seen.dots[place], other);
        Some((place, old))
    }

    fn planted(&mut self, sharp: &mut Sharp, (place, old): (usize, u32)) {
        if self.plant.as_deref() == Some(PLANTS[2]) {
            let zoom = sharp.zoom;
            let first = (place / ROW * ROW * zoom + place % ROW) * zoom;
            sharp.picture.pixels[first] ^= 0x40_4040;
            let caught = Judge::stale(sharp) > 0;
            sharp.picture.pixels[first] ^= 0x40_4040;
            return self.planted.push((self.now, place, caught));
        }
        let caught = matches!(self.kinds.get(place), Some(Kind::Other));
        self.planted.push((self.now, place, caught));
        let first = sharp.visible;
        sharp.put(first + place, sharp.guard[first + place], old);
    }
}

fn paint(sharp: &Sharp, block: &mut [u32], at: usize, look: u32, value: u8, dots: &[u8]) {
    match sharp.zoom {
        2 => sharp.paint::<2>(block, 2, at, look, value, dots),
        4 => sharp.paint::<4>(block, 4, at, look, value, dots),
        _ => sharp.paint::<8>(block, 8, at, look, value, dots),
    }
}
