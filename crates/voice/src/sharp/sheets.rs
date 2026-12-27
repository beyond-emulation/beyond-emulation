use super::art::{seed, step, Arts, Listed};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

const WORKERS: usize = 6;
const PARTS: usize = 32;
const CALL: &str = "planes(";
const KEY: &str = "key:";
const USUAL_PLANES: usize = 4;
pub const REACH: usize = 0x11_0000;
const TRIED: usize = 12;
const NONE: u8 = 255;

type Size = (usize, usize);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Layout {
    size: (Option<usize>, Option<usize>),
    row: usize,
    plane: usize,
    planes: usize,
    bits: usize,
    keep: u8,
}

#[derive(Clone, Default)]
pub struct Ways {
    layouts: Vec<Layout>,
    keys: Vec<u8>,
}

pub struct Orders {
    slots: [u16; 256],
    wide: usize,
    next: Vec<u16>,
}

pub struct Labels {
    seen: [u8; 256],
    order: Vec<u8>,
}

#[derive(Clone)]
pub struct Ground {
    pub size: Size,
    pub px: Vec<u8>,
}

#[derive(Clone)]
pub struct Figure {
    pub size: Size,
    pub px: Vec<u8>,
    pub key: u8,
    pub shade: Vec<bool>,
    pub dots: Vec<(u16, u8)>,
    pub rim: Vec<u16>,
}

impl Figure {
    pub fn around(&self, open: &[bool]) -> Vec<bool> {
        open.iter().enumerate().map(|(n, &open)| open && !self.shade[n] && self.px[n] == self.key).collect()
    }
}

#[derive(Default)]
pub struct Sheets {
    pub grounds: Vec<Ground>,
    pub figures: Vec<Figure>,
    met: HashSet<(Size, u64)>,
}

struct Met {
    at: usize,
    sum: u64,
    order: Vec<u8>,
    px: Vec<u8>,
}

struct Memory<'a> {
    ram: &'a [u8],
    runs: Vec<u32>,
    spread: Vec<[u64; 256]>,
}

fn number(text: &str) -> Option<usize> {
    let text = text.trim();
    text.strip_prefix("0x").map_or_else(|| text.parse().ok(), |hex| usize::from_str_radix(hex, 16).ok())
}

impl Ways {
    pub fn of<'a>(texts: impl Iterator<Item = &'a str>) -> Ways {
        let mut ways = Ways::default();
        for text in texts {
            for (at, _) in text.match_indices(CALL) {
                let Some(told) = text[at..].split_once('{').and_then(|rest| rest.1.split_once('}')) else { continue };
                let told: HashMap<&str, Option<usize>> = told.0.split(',').map(|one| one.split_once(':').map_or((one.trim(), None), |(name, value)| (name.trim(), number(value)))).collect();
                let get = |name: &str| told.get(name).copied().flatten();
                let (planes, bits) = (get("planes").unwrap_or(USUAL_PLANES), get("bits").unwrap_or(1));
                let (Some(row), Some(plane)) = (get("row"), get("plane").or((planes == 1).then_some(0))) else { continue };
                let layout = Layout { size: (get("w"), get("h")), row, plane, planes, bits, keep: get("keep").unwrap_or(255) as u8 };
                if matches!(bits, 1 | 2 | 4) && planes * bits <= 8 && planes * bits > 1 && !ways.layouts.contains(&layout) {
                    ways.layouts.push(layout);
                }
            }
            for (at, _) in text.match_indices(KEY) {
                let digits: String = text[at + KEY.len()..].trim_start().chars().take_while(char::is_ascii_alphanumeric).collect();
                if let Some(key) = number(&digits).and_then(|key| u8::try_from(key).ok()).filter(|key| !ways.keys.contains(key)) {
                    ways.keys.push(key);
                }
            }
        }
        ways
    }
}

impl Default for Labels {
    fn default() -> Labels {
        Labels { seen: [NONE; 256], order: Vec::new() }
    }
}

impl Labels {
    pub fn clear(&mut self) {
        self.order.drain(..).for_each(|value| self.seen[value as usize] = NONE);
    }

    pub fn label(&mut self, value: u8) -> (u16, bool) {
        let label = self.seen[value as usize];
        if label != NONE {
            return (label as u16, false);
        }
        let label = self.order.len();
        self.seen[value as usize] = label as u8;
        self.order.push(value);
        (label as u16, true)
    }

    pub fn order(&self) -> &[u8] {
        &self.order
    }
}

impl Orders {
    pub fn of(all: &[Vec<u8>]) -> Orders {
        let mut orders = Orders { slots: [0; 256], wide: 1, next: Vec::new() };
        for &value in all.iter().flatten() {
            if orders.slots[value as usize] == 0 {
                orders.slots[value as usize] = orders.wide as u16;
                orders.wide += 1;
            }
        }
        orders.next.resize(orders.wide, 0);
        for order in all {
            let mut node = 0;
            for &value in order {
                let at = node * orders.wide + orders.slots[value as usize] as usize;
                if orders.next[at] == 0 {
                    let new = orders.next.len() / orders.wide;
                    if new > u16::MAX as usize {
                        return orders;
                    }
                    orders.next[at] = new as u16;
                    orders.next.resize((new + 1) * orders.wide, 0);
                }
                node = orders.next[at] as usize;
            }
        }
        orders
    }

    pub fn go(&self, node: usize, value: u8) -> Option<usize> {
        let slot = self.slots[value as usize] as usize;
        Some(self.next[node * self.wide + slot] as usize).filter(|&next| slot != 0 && next != 0)
    }
}

fn spread(bits: usize) -> [u64; 256] {
    std::array::from_fn(|byte| (0..8 / bits).map(|dot| (byte as u64 >> (8 - bits - bits * dot) & ((1 << bits) - 1)) << (dot * 8)).sum())
}

impl Memory<'_> {
    fn new(ram: &[u8]) -> Memory<'_> {
        let ram = &ram[..ram.len().min(REACH)];
        let mut runs = vec![0u32; ram.len() + 1];
        for at in (0..ram.len()).rev() {
            let same = ram.get(at + 1) == Some(&ram[at]);
            runs[at] = if ram[at] != 0 && ram[at] != 255 { 0 } else if same { runs[at + 1] + 1 } else { 1 };
        }
        Memory { ram, runs, spread: (0..=4).map(|bits| if matches!(bits, 1 | 2 | 4) { spread(bits) } else { [0; 256] }).collect() }
    }

    fn empty(&self, at: usize, layout: &Layout, span: usize) -> usize {
        if self.runs[at] == 0 {
            return 0;
        }
        (0..layout.planes).map(|which| self.runs[at + which * layout.plane] as usize).min().unwrap_or(0).saturating_sub(span - 1)
    }

    fn some(&self, at: usize, layout: &Layout) -> u64 {
        let table = &self.spread[layout.bits];
        (0..layout.planes).map(|which| table[(self.ram[at + which * layout.plane] & layout.keep) as usize] << (which * layout.bits)).sum()
    }

    fn window(&self, at: usize, layout: &Layout, (w, h): Size, orders: Option<&Orders>, labels: &mut Labels) -> Option<u64> {
        labels.clear();
        let (mut node, mut sum, each) = (0, seed(w, h), 8 / layout.bits);
        for y in 0..h {
            for n in 0..w / each {
                let mut some = self.some(at + y * layout.row + n, layout);
                for _ in 0..each {
                    let value = some as u8;
                    some >>= 8;
                    let (label, is_new) = labels.label(value);
                    if is_new {
                        match orders {
                            Some(orders) => node = orders.go(node, value)?,
                            None if label > 1 => return None,
                            None => {}
                        }
                    }
                    sum = step(sum, label);
                }
            }
        }
        (labels.order().len() > 1).then_some(sum)
    }

    fn whole(&self, at: usize, layout: &Layout, (w, h): Size) -> Vec<u8> {
        let each = 8 / layout.bits;
        (0..h).flat_map(|y| (0..w / each).flat_map(move |n| self.some(at + y * layout.row + n, layout).to_le_bytes().into_iter().take(each))).collect()
    }

    fn met(&self, at: usize, layout: &Layout, size: Size, orders: Option<&Orders>, labels: &mut Labels) -> Option<Met> {
        let sum = self.window(at, layout, size, orders, labels)?;
        Some(Met { at, sum, order: labels.order().to_vec(), px: Vec::new() })
    }

    fn room(&self, layout: &Layout, (w, h): Size) -> Option<(usize, usize)> {
        let span = (h - 1) * layout.row + w * layout.bits / 8;
        let whole = span + (layout.planes - 1) * layout.plane;
        (w * layout.bits % 8 == 0 && self.ram.len() >= whole).then(|| (span, self.ram.len() - whole + 1))
    }

    fn at(&self, layout: &Layout, size: Size, places: &BTreeSet<usize>) -> Vec<Met> {
        let Some((_, last)) = self.room(layout, size) else { return Vec::new() };
        let mut labels = Labels::default();
        let met = places.range(..last).filter_map(|&at| self.met(at, layout, size, None, &mut labels));
        met.map(|met| Met { px: self.whole(met.at, layout, size), ..met }).collect()
    }

    fn scan(&self, layout: &Layout, size: Size, orders: &Orders, wanted: &(dyn Fn(u64) -> bool + Sync)) -> Vec<Met> {
        let Some((span, last)) = self.room(layout, size) else { return Vec::new() };
        let part = |from: usize, until: usize| {
            let (mut found, mut labels, mut at) = (Vec::new(), Labels::default(), from);
            while at < until {
                let skip = self.empty(at, layout, span);
                if skip > 0 {
                    at += skip;
                    continue;
                }
                if let Some(met) = self.met(at, layout, size, Some(orders), &mut labels).filter(|met| wanted(met.sum)) {
                    found.push(Met { px: self.whole(at, layout, size), ..met });
                }
                at += 1;
            }
            found
        };
        let each = last.div_ceil(PARTS);
        let next = AtomicUsize::new(0);
        let work = || {
            let mut all = Vec::new();
            loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                if n >= PARTS {
                    return all;
                }
                all.push((n, part(n * each, ((n + 1) * each).min(last))));
            }
        };
        let mut parts: Vec<(usize, Vec<Met>)> = std::thread::scope(|scope| {
            let all: Vec<_> = (0..WORKERS).map(|_| scope.spawn(work)).collect();
            all.into_iter().filter_map(|one| one.join().ok()).flatten().collect()
        });
        parts.sort_by_key(|one| one.0);
        parts.into_iter().flat_map(|one| one.1).collect()
    }
}

fn sum_of((w, h): Size, px: impl Iterator<Item = u8>) -> u64 {
    let mut labels = Labels::default();
    px.fold(seed(w, h), |sum, value| step(sum, labels.label(value).0))
}

fn sum_of_bits((w, h): Size, mut bits: impl Iterator<Item = bool>) -> u64 {
    let first = bits.next().unwrap_or_default();
    bits.fold(step(seed(w, h), 0), |sum, bit| step(sum, (bit != first) as u16))
}

impl Sheets {
    pub fn read(&mut self, ram: &[u8], ways: &Ways, arts: &Arts) {
        let mut listed: HashMap<(Size, u64), Vec<Listed>> = HashMap::new();
        arts.listed().for_each(|one| listed.entry((one.size, one.print)).or_default().push(one));
        let sizes: BTreeSet<Size> = arts.listed().filter(|one| !one.is_shade).map(|one| one.size).collect();
        let memory = Memory::new(ram);
        for size in sizes {
            let mut all: Vec<Vec<u8>> = Vec::new();
            for one in arts.listed().filter(|one| one.size == size && !one.is_cut && !one.is_shade) {
                if one.numbers.contains(&None) {
                    all.extend(ways.keys.iter().filter(|key| !one.numbers.contains(&Some(**key))).map(|key| one.numbers.iter().map(|number| number.unwrap_or(*key)).collect::<Vec<u8>>()));
                } else {
                    all.push(one.numbers.iter().flatten().copied().collect());
                }
            }
            let orders = Orders::of(&all);
            let mut met: Vec<Layout> = Vec::new();
            for layout in ways.layouts.iter().filter(|layout| layout.size.0.is_none_or(|w| w == size.0) && layout.size.1.is_none_or(|h| h == size.1)) {
                let layout = Layout { size: (None, None), ..*layout };
                if met.contains(&layout) {
                    continue;
                }
                met.push(layout);
                let is_bare = |sum: u64| listed.get(&(size, sum)).is_some_and(|all| all.iter().any(|one| !one.is_cut && !one.is_shade));
                let found = memory.scan(&layout, size, &orders, &is_bare);
                let has_shades = arts.listed().any(|one| one.is_shade && one.size == size);
                let (pace, step) = (layout.row * size.1, size.0 * layout.bits / 8);
                let across = layout.row / step;
                let mut cells: BTreeSet<usize> = BTreeSet::new();
                for at in found.iter().filter(|_| has_shades).map(|met| met.at) {
                    for at in (0..=across * 2).filter_map(|n| (at + n * step).checked_sub(across * step)) {
                        cells.extend([at.checked_sub(pace), Some(at), Some(at + pace)].into_iter().flatten());
                    }
                }
                let pale = memory.at(&layout, size, &cells);
                self.learn(arts, ways, &listed, size, &found, &pale);
            }
        }
    }

    fn learn(&mut self, arts: &Arts, ways: &Ways, listed: &HashMap<(Size, u64), Vec<Listed>>, size: Size, found: &[Met], pale: &[Met]) {
        let of = |sum: u64| listed.get(&(size, sum)).map_or(&[][..], |all| &all[..]);
        let mut bare: Vec<(&Met, u8, u64)> = Vec::new();
        for met in found {
            for one in of(met.sum).iter().filter(|one| !one.is_cut && !one.is_shade) {
                if !one.numbers.iter().zip(&met.order).all(|(number, value)| number.map_or(ways.keys.contains(value), |number| number == *value)) {
                    continue;
                }
                match (one.numbers.iter().position(Option::is_none), one.over) {
                    (Some(hole), Some(over)) => bare.push((met, met.order[hole], over)),
                    (None, _) if self.met.insert((size, met.sum)) => self.grounds.push(Ground { size, px: met.px.clone() }),
                    _ => {}
                }
            }
        }
        let mut shades: HashMap<u64, (&str, Vec<bool>)> = HashMap::new();
        for met in pale.iter().filter(|met| !shades.contains_key(&met.sum)).collect::<Vec<_>>() {
            if let Some(one) = of(met.sum).iter().find(|one| one.is_shade && !one.is_cut) {
                let inked = arts.is_inked(one.which, |n| met.px[n] == met.order[0]);
                shades.entry(met.sum).or_insert_with(|| (one.name, met.px.iter().map(|&value| (value == met.order[0]) == inked).collect()));
            }
        }
        let left = |shade: &[bool], front: &[bool]| shade.iter().zip(front).map(|(&shade, &front)| shade && !front).collect::<Vec<bool>>();
        let sum = |bits: &[bool]| sum_of_bits(size, bits.iter().copied());
        let is_cut = |sum: u64, is_shade: bool| of(sum).iter().any(|one| one.is_cut && one.is_shade == is_shade);
        let cut_names: HashSet<&str> = listed.values().flatten().filter(|one| one.is_cut && one.is_shade && one.size == size).map(|one| one.name).collect();
        let mut tried: Vec<(&u64, &Vec<bool>)> = shades.iter().filter(|one| cut_names.contains(one.1.0)).map(|(sum, one)| (sum, &one.1)).collect();
        tried.sort_unstable();
        tried.truncate(TRIED);
        let is_front = |front: &[bool]| tried.iter().any(|(_, shade)| is_cut(sum_of_bits(size, shade.iter().zip(front).map(|(&shade, &front)| shade && !front)), true));
        let (mut fronts, mut met): (Vec<Vec<bool>>, HashSet<Vec<bool>>) = Default::default();
        for front in pale.iter().flat_map(|met| [0, 1].map(|which| met.px.iter().map(|one| *one == met.order[which]).collect::<Vec<bool>>())) {
            if met.insert(front.clone()) && is_front(&front) {
                fronts.push(front);
            }
        }
        for one in 0..fronts.len() {
            for other in one + 1..fronts.len() {
                let both: Vec<bool> = fronts[one].iter().zip(&fronts[other]).map(|(one, other)| *one || *other).collect();
                if met.insert(both.clone()) && is_front(&both) {
                    fronts.push(both);
                }
            }
        }
        for (met, key, over) in bare {
            let Some((_, shade)) = shades.get(&over) else { continue };
            self.figure(size, met.px.clone(), key, shade.clone(), over);
            for front in &fronts {
                let bits = left(shade, front);
                let over = sum(&bits);
                let px: Vec<u8> = met.px.iter().zip(front).map(|(&value, &front)| if front { key } else { value }).collect();
                if of(over).iter().any(|one| one.is_shade) && is_cut(sum_of(size, px.iter().copied()), false) {
                    self.figure(size, px, key, bits, over);
                }
            }
        }
    }

    fn figure(&mut self, size: Size, px: Vec<u8>, key: u8, shade: Vec<bool>, over: u64) {
        let own = sum_of(size, px.iter().copied());
        if self.met.insert((size, own ^ over.rotate_left(17))) {
            let dots = px.iter().enumerate().filter(|one| *one.1 != key).map(|(n, &value)| (n as u16, value)).collect();
            let rim = (0..px.len()).filter(|&n| shade[n] && px[n] == key).map(|n| n as u16).collect();
            self.figures.push(Figure { size, px, key, shade, dots, rim });
        }
    }
}
