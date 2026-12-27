use crate::body::{comes_back, Body};
use crate::calls::{leg, Bank, Call, Leg, Reply};
use crate::cpu::{Border, Code, Ears, Jump, Pair, Read, Walk, ARITHMETIC, VIDEO};
use crate::judge::{dead, unlike, Bench};
use iced_x86::OpKind;
use session::{Regs, EAX, EBP, EBX, ECX, EDI, EDX, EIP, ESI, FLAGS, SS};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;

const MOST_LEGS: usize = 400;
const MOST_STEPS: u64 = 3_000_000;
const MOST_CHANGES: usize = 70_000;
const MOST_SILENT: usize = 3000;
const MOST_BESIDE: usize = 600;
const MOST_TWINS: usize = 60;
const FREE_FROM: u32 = 0x600;
const GENERAL: [usize; 7] = [EAX, EBX, ECX, EDX, ESI, EDI, EBP];
const EDGES: [u32; 12] = [0, 1, 2, 3, 0x7F, 0x80, 0xFF, 0x100, 0x7FFF, 0x8000, 0xFFFE, 0xFFFF];

pub struct Rolls(u64);

impl Rolls {
    pub fn new(seed: u64) -> Rolls {
        Rolls(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.0;
        value = (value ^ value >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ value >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ value >> 31
    }

    pub fn below(&mut self, most: usize) -> usize {
        (self.next() % most.max(1) as u64) as usize
    }

    pub fn one<'a, T>(&mut self, all: &'a [T]) -> Option<&'a T> {
        all.get(self.below(all.len()))
    }
}

pub struct Finder {
    pub code: Code,
    pub rolls: Rolls,
    pub ears: Ears,
    pub reached: BTreeSet<(u32, u8)>,
    pub passed: BTreeSet<u32>,
    pub body: Option<Body>,
    hints: Vec<u32>,
    pool: BTreeMap<u32, Vec<Reply>>,
    bytes: HashSet<u32>,
    inside: Vec<bool>,
    fixed: Vec<Range<u32>>,
    open: Vec<Heard>,
}

#[derive(Default)]
struct Heard {
    call: Call,
    reads: Vec<Read>,
    pairs: Vec<Pair>,
    silent: Vec<(u32, u8, u16)>,
    passed: HashSet<u32>,
}

fn beyond(walks: &[Walk]) -> Vec<(u32, u8)> {
    let mut walks = walks.to_vec();
    walks.sort_unstable();
    let mut all = Vec::new();
    for row in walks.chunk_by(|a, b| a.way == b.way) {
        let mut row: Vec<u32> = row.iter().map(|one| one.at).collect();
        let bytes = walks.iter().find(|one| one.at == row[0]).map_or(1, |one| one.bytes);
        for _ in 0..2 {
            let ([first, second, ..], [.., before, last]) = (&row[..], &row[..]) else { break };
            let (first, second, before, last) = (*first, *second, *before, *last);
            all.push((last.wrapping_add(last.wrapping_sub(before)), bytes));
            all.push((first.wrapping_sub(second.wrapping_sub(first)), bytes));
            let step = second.wrapping_sub(first);
            row = (0..row.len()).filter(|&which| which == 0 || row[which].wrapping_sub(row[which - 1]) != step).map(|which| row[which]).collect();
        }
    }
    all.sort_unstable();
    all.dedup();
    all
}

fn write(call: &mut Call, at: u32, leg: u16, value: u8) {
    let given = call.replies.iter_mut().take(leg as usize).rev().find_map(|reply| reply.memory.iter_mut().find(|one| one.0 == at));
    match given.or_else(|| call.patches.iter_mut().find(|one| one.0 == at)) {
        Some(one) => one.1 = value,
        None => call.patches.push((at, value)),
    }
}

impl Finder {
    pub fn new(bank: &Bank, code: Code, seed: u64) -> Finder {
        let mut pool: BTreeMap<u32, Vec<Reply>> = BTreeMap::new();
        for call in &bank.captured {
            for (leg, reply) in call.legs.iter().zip(&call.replies) {
                let known = pool.entry(leg.site).or_default();
                if known.len() < 24 {
                    known.push(reply.clone());
                }
            }
        }
        Finder {
            code,
            rolls: Rolls::new(seed),
            ears: Ears::default(),
            reached: BTreeSet::new(),
            passed: BTreeSet::new(),
            body: None,
            hints: Vec::new(),
            pool,
            bytes: HashSet::new(),
            inside: Vec::new(),
            fixed: Vec::new(),
            open: Vec::new(),
        }
    }

    pub fn settle(&mut self, bank: &mut Bank) {
        self.inside.clear();
        self.measure(bank);
        let Some(call) = bank.captured.first() else { return };
        let bench = &mut Bench::new();
        let first = call.regs[EIP] & 0xFFFF;
        let learned = self.passed.iter().map(|ip| ip.wrapping_sub(first).wrapping_add(bank.place.at)).collect();
        let body = Body::read(&mut self.code, bench.field(bank, call).ram, &call.regs, bank.place.at, &bank.sites, &learned);
        bank.body = body.lines.keys().copied().collect();
        self.inside = vec![false; 0x1_0000];
        bank.body.iter().for_each(|at| self.inside[(at.wrapping_sub(bank.place.at).wrapping_add(first) & 0xFFFF) as usize] = true);
        let base = call.base(&bank.place);
        self.fixed = body.tables.iter().map(|table| table.lies.wrapping_sub(base)..table.lies.wrapping_sub(base) + table.row.len() as u32 * 2).collect();
        self.body = Some(body);
        self.learn(bank, bench);
    }

    pub fn reached_at(&self, bank: &Bank, at: u32) -> bool {
        let first = bank.captured.first().map_or(0, |call| call.regs[EIP] & 0xFFFF);
        self.passed.contains(&(at.wrapping_sub(bank.place.at).wrapping_add(first) & 0xFFFF))
    }

    fn learn(&mut self, bank: &Bank, bench: &mut Bench) {
        let Some(call) = bank.captured.first() else { return };
        self.hints.clear();
        let field = bench.field(bank, call);
        for &at in &bank.body {
            let mut regs = call.regs;
            regs[EIP] = regs[EIP].wrapping_add(at.wrapping_sub(bank.place.at)) & 0xFFFF;
            let Ok(which) = self.code.at(field.ram, &regs) else { continue };
            let ins = self.code.known(which).ins;
            (0..ins.len() as u32).for_each(|one| {
                self.bytes.insert(at + one);
            });
            for which in 0..ins.op_count() {
                if matches!(ins.op_kind(which), OpKind::Immediate8 | OpKind::Immediate16 | OpKind::Immediate8to16 | OpKind::Immediate32 | OpKind::Immediate8to32) {
                    self.hints.push(ins.immediate(which) as u32);
                }
            }
        }
        let mut field = field;
        field.undo(0);
        self.hints.sort_unstable();
        self.hints.dedup();
        self.hints.retain(|&hint| hint > 1);
    }

    fn by_the_tables(&self, bank: &Bank, base: u32, entry: &Regs, jumps: &[Jump]) -> bool {
        let Some(body) = &self.body else { return true };
        let to_part = |ip: u32| ip.wrapping_sub(entry[EIP] & 0xFFFF).wrapping_add(bank.place.at) & 0xFFFF;
        jumps.iter().all(|jump| {
            let Some(which) = body.tables.iter().position(|table| table.from & 0xFFFF == to_part(jump.from)) else { return true };
            let (row, lies) = (&body.tables[which].row, &self.fixed[which]);
            match jump.word.map(|word| word.wrapping_sub(base)) {
                Some(word) => lies.contains(&word) && word.wrapping_sub(lies.start) % 2 == 0,
                None => row.iter().any(|to| to & 0xFFFF == to_part(jump.to)),
            }
        })
    }

    fn follow(&mut self, bank: &Bank, bench: &mut Bench, call: &Call) -> Result<Heard, String> {
        let base = call.base(&bank.place);
        let mut field = bench.field(bank, call);
        let mut ears = std::mem::take(&mut self.ears);
        ears.clear();
        field.ears = Some(ears);
        let mut now = Call { legs: Vec::new(), replies: Vec::new(), ..call.clone() };
        let mut regs = call.regs;
        let (mut silent, mut heard) = (Vec::new(), 0);
        let result = loop {
            let next: Leg = match leg(&mut self.code, base, &mut regs, &mut field, MOST_STEPS) {
                Ok(leg) => leg,
                Err(why) => break Err(why),
            };
            if let Some(ears) = &field.ears {
                let skip = dead(&next.regs, next.lowest);
                let unseen = |at: u32| !VIDEO.contains(&(at as usize)) && !skip.contains(&at) && next.changes.binary_search_by_key(&at, |one| one.0).is_err();
                silent.extend(ears.written[heard..].iter().filter(|one| unseen(one.0)).map(|&(at, which)| (at, field.ram[at as usize], which)));
                heard = ears.written.len();
            }
            let (site, border) = (next.site, next.border);
            let spoils = next.changes.iter().any(|change| self.bytes.contains(&change.0.wrapping_sub(base)));
            let strays = self.fixed.iter().any(|table| now.patches.iter().any(|patch| table.contains(&patch.0.wrapping_sub(base))))
                || !self.inside.is_empty() && field.ears.as_ref().is_some_and(|ears| ears.passed.iter().any(|&ip| !self.inside[ip as usize]));
            now.legs.push(next);
            if spoils || now.legs.iter().map(|leg| leg.changes.len()).sum::<usize>() > MOST_CHANGES {
                break Err("it writes over its own code or too much".to_string());
            }
            if strays || field.ears.as_ref().is_some_and(|ears| !self.by_the_tables(bank, base, &call.regs, &ears.jumps)) {
                break Err("it leaves the routine".to_string());
            }
            if matches!(border, Border::Return | Border::Away) {
                break Ok(());
            }
            let which = now.replies.len();
            let kept = call.legs.get(which).filter(|leg| leg.site == site).and_then(|_| call.replies.get(which));
            let reply = match (kept, self.pool.get(&site)) {
                (Some(reply), _) => reply.clone(),
                (None, Some(known)) => self.rolls.one(known).cloned().unwrap_or_default(),
                (None, None) => {
                    let ins = self.code.at(field.ram, &regs).map(|which| self.code.known(which).ins);
                    let after = ins.ok().and_then(|ins| comes_back(&bank.sites, site, &ins));
                    let Some(after) = after else { break Ok(()) };
                    Reply { after, flags: regs[FLAGS], ..Reply::default() }
                }
            };
            let mut ears = field.ears.take().unwrap_or_default();
            reply.give(site, &mut regs, &mut field);
            reply.memory.iter().for_each(|one| ears.forget(one.0));
            ears.leg += 1;
            field.ears = Some(ears);
            now.replies.push(reply);
            if now.legs.len() >= MOST_LEGS {
                break Ok(());
            }
        };
        let ears = field.ears.take().unwrap_or_default();
        field.undo(0);
        let held = |read: &&Read| !self.fixed.iter().any(|table| table.contains(&read.at.wrapping_sub(base)));
        let (reads, passed) = (ears.reads.iter().filter(held).copied().collect(), ears.passed.iter().copied().collect());
        let pairs = ears.pairs.clone();
        self.ears = ears;
        result.map(|()| Heard { call: now, reads, pairs, silent, passed })
    }

    fn thin<T>(&mut self, all: &mut Vec<T>, most: usize) {
        for which in 0..most.min(all.len()) {
            let other = which + self.rolls.below(all.len() - which);
            all.swap(which, other);
        }
        all.truncate(most);
    }

    fn stir(&mut self, bank: &Bank, heard: &mut Heard) {
        let mut silent = std::mem::take(&mut heard.silent);
        self.thin(&mut silent, MOST_SILENT);
        let call = &mut heard.call;
        let base = call.base(&bank.place);
        let mut start: BTreeMap<u32, u8> = std::mem::take(&mut call.patches).into_iter().collect();
        for (at, value, leg) in silent {
            let other = value ^ (1 + self.rolls.below(255) as u8);
            let given = call.replies.iter_mut().take(leg as usize).rev().find_map(|reply| reply.memory.binary_search_by_key(&at, |one| one.0).ok().map(|which| &mut reply.memory[which].1));
            match given {
                Some(byte) => *byte = other,
                None => {
                    start.insert(at, other);
                }
            }
            call.legs[leg as usize].changes.push((at, value));
        }
        call.legs.iter_mut().for_each(|leg| leg.changes.sort_unstable());
        let floor = call.legs.iter().map(|leg| leg.regs[SS] * 16 + leg.lowest).min().unwrap_or(0);
        let free = |at: u32| {
            let inside = at.wrapping_sub(base);
            (FREE_FROM..VIDEO.start as u32).contains(&at) && !(floor.saturating_sub(2)..floor).contains(&at) && !self.bytes.contains(&inside) && !self.fixed.iter().any(|table| table.contains(&inside)) && !self.ears.is_touched(at)
        };
        let mut beside = self.ears.beside();
        beside.retain(|&at| free(at) && !start.contains_key(&at));
        let mut next = beyond(&self.ears.walks);
        next.retain(|&(at, bytes)| (0..bytes as u32).all(|one| free(at + one)));
        self.thin(&mut beside, MOST_BESIDE);
        self.thin(&mut next, MOST_BESIDE);
        let met: Vec<u32> = heard.pairs.iter().flat_map(|pair| [pair.a, pair.b]).chain(heard.reads.iter().take(200).map(|read| read.value)).collect();
        let mut fresh: Vec<(u32, u8)> = beside.into_iter().map(|at| (at, self.rolls.next() as u8)).collect();
        for (at, bytes) in next {
            let value = match self.rolls.one(&met) {
                Some(&met) if self.rolls.below(4) > 0 => met,
                _ => self.rolls.next() as u32,
            };
            fresh.extend((0..bytes as u32).map(|one| (at + one, (value >> (one * 8)) as u8)));
        }
        for (at, value) in fresh {
            start.insert(at, value);
            for reply in &mut call.replies {
                if let Ok(which) = reply.memory.binary_search_by_key(&at, |one| one.0) {
                    reply.memory[which].1 = value;
                }
            }
        }
        call.patches = start.into_iter().collect();
    }

    fn meet(&mut self, from: &Heard, call: &mut Call) {
        let mut ways: Vec<u32> = from.pairs.iter().map(|pair| pair.from).collect();
        ways.sort_unstable();
        ways.dedup();
        let Some(&way) = self.rolls.one(&ways) else { return };
        let these: Vec<Pair> = from.pairs.iter().filter(|pair| pair.from == way).copied().collect();
        let Some(&pair) = self.rolls.one(&these) else { return };
        let (have, want) = if self.rolls.below(4) == 0 { (pair.b, pair.a) } else { (pair.a, pair.b) };
        let want = want.wrapping_add([0, 0, 1, u32::MAX][self.rolls.below(4)]);
        let same = |value: u32, bytes: u8| value == have || bytes == 1 && value as u8 as i8 as u32 & 0xFFFF == have & 0xFFFF;
        let reads: Vec<Read> = from.reads.iter().filter(|read| same(read.value, read.bytes)).copied().collect();
        let entry: Vec<usize> = GENERAL.into_iter().filter(|&which| call.regs[which] & 0xFFFF == have & 0xFFFF).collect();
        let given: Vec<(usize, usize)> = call.replies.iter().enumerate().flat_map(|(number, reply)| reply.regs.iter().enumerate().filter(|(_, one)| GENERAL.contains(&one.0) && one.1 & 0xFFFF == have & 0xFFFF).map(move |(which, _)| (number, which))).collect();
        let which = self.rolls.below((reads.len() + entry.len() + given.len()) * 4 / 3 + 1);
        let read = match which.checked_sub(reads.len()) {
            None => reads[which],
            Some(which) if which < entry.len() => {
                call.regs[entry[which]] = call.regs[entry[which]] & 0xFFFF_0000 | want & 0xFFFF;
                return;
            }
            Some(which) if which < entry.len() + given.len() => {
                let (number, which) = given[which - entry.len()];
                let value = &mut call.replies[number].regs[which].1;
                *value = *value & 0xFFFF_0000 | want & 0xFFFF;
                return;
            }
            _ => match self.rolls.one(&from.reads) {
                Some(read) => *read,
                None => return,
            },
        };
        let value = if same(read.value, read.bytes) { want } else { read.value.wrapping_add(want.wrapping_sub(have)) };
        (0..read.bytes as u32).for_each(|one| write(call, read.at + one, read.leg, (value >> (one * 8)) as u8));
    }

    fn value(&mut self, old: u32, bytes: u8, others: &[u32]) -> u32 {
        let near = |value: u32, roll: u64| value.wrapping_add([0, 1, u32::MAX][roll as usize % 3]);
        let roll = self.rolls.next();
        let value = match self.rolls.below(10) {
            0..=3 if !self.hints.is_empty() => near(self.hints[roll as usize / 3 % self.hints.len()], roll),
            4 => EDGES[roll as usize % EDGES.len()],
            5 => near(old, roll % 2 + 1),
            6 if !others.is_empty() => near(others[roll as usize / 3 % others.len()], roll),
            7 => old ^ 1 << (roll % (bytes as u64 * 8)),
            8 => (roll % 24) as u32,
            _ => (roll >> 7) as u32,
        };
        value & u32::MAX >> (32 - bytes as u32 * 8)
    }

    fn change(&mut self, from: &Heard) -> Call {
        let mut call = from.call.clone();
        let others: Vec<u32> = from.reads.iter().take(200).map(|read| read.value).collect();
        let times = [1, 1, 1, 2, 2, 3, 5][self.rolls.below(7)];
        for _ in 0..times {
            if !from.pairs.is_empty() && self.rolls.below(10) < 3 {
                self.meet(from, &mut call);
                continue;
            }
            let roll = self.rolls.below(10);
            if roll < 6 && !from.reads.is_empty() {
                let which = self.rolls.below(from.reads.len().min(4000));
                let read = from.reads[which];
                let value = self.value(read.value, read.bytes, &others);
                (0..read.bytes as u32).for_each(|one| write(&mut call, read.at + one, read.leg, (value >> (one * 8)) as u8));
            } else if roll < 8 || call.replies.is_empty() {
                let which = GENERAL[self.rolls.below(GENERAL.len())];
                let value = self.value(call.regs[which] & 0xFFFF, 2, &others);
                call.regs[which] = call.regs[which] & 0xFFFF_0000 | value;
            } else {
                let which = self.rolls.below(call.replies.len());
                let (asked, site) = (call.legs[which].regs, call.legs[which].site);
                if self.rolls.below(4) == 0 {
                    if let Some(other) = self.pool.get(&site).and_then(|known| known.get(self.rolls.0 as usize % known.len().max(1))) {
                        call.replies[which] = other.clone();
                        continue;
                    }
                }
                let given: Vec<usize> = call.replies[which].regs.iter().map(|one| one.0).filter(|one| GENERAL.contains(one)).collect();
                let register = if given.is_empty() || self.rolls.below(4) == 0 { GENERAL[self.rolls.below(4)] } else { given[self.rolls.below(given.len())] };
                let before = call.replies[which].regs.iter().find(|one| one.0 == register).map_or(asked[register], |one| one.1);
                let value = before & 0xFFFF_0000 | self.value(before & 0xFFFF, 2, &others);
                let flags = if self.rolls.below(2) == 0 { self.rolls.next() as u32 & ARITHMETIC } else { 0 };
                let reply = &mut call.replies[which];
                reply.flags ^= flags;
                match reply.regs.iter_mut().find(|one| one.0 == register) {
                    Some(one) => one.1 = value,
                    None => reply.regs.push((register, value)),
                }
            }
        }
        call.patches.sort_unstable();
        call.replies.iter_mut().for_each(|reply| reply.memory.sort_unstable());
        call
    }

    pub fn open(&mut self, bank: &Bank) {
        let bench = &mut Bench::new();
        self.open.clear();
        for call in bank.captured.iter().chain(&bank.altered) {
            if let Ok(heard) = self.follow(bank, bench, call) {
                self.reached.extend(self.ears.branches.iter().copied());
                self.open.push(heard);
            }
        }
    }

    fn another(&mut self, bank: &Bank, bench: &mut Bench, which: usize, number: u64) -> Option<Heard> {
        let from = std::mem::take(&mut self.open[which]);
        let mut call = self.change(&from);
        let root = call.from.split(", altered").next().unwrap_or_default().to_string();
        call.from = format!("{root}, altered {number}");
        self.open[which] = from;
        let mut heard = self.follow(bank, bench, &call).ok()?;
        self.stir(bank, &mut heard);
        Some(heard)
    }

    fn twins(&mut self, bank: &Bank, bench: &mut Bench) {
        let step = bank.captured.len().div_ceil(MOST_TWINS).max(1);
        for call in bank.captured.iter().step_by(step) {
            if let Ok(mut heard) = self.follow(bank, bench, call) {
                heard.call.from = format!("{}, altered 0", call.from);
                self.stir(bank, &mut heard);
                self.open.push(heard);
            }
        }
    }

    pub fn find(&mut self, bank: &Bank, seconds: f64, most: usize) -> Vec<Call> {
        let bench = &mut Bench::new();
        let clock = std::time::Instant::now();
        self.open(bank);
        if self.open.is_empty() {
            return Vec::new();
        }
        let first = self.open.len();
        self.twins(bank, bench);
        let mut plain = Vec::new();
        let (mut tries, mut kept) = (0u64, self.open.len() - first);
        while clock.elapsed().as_secs_f64() < seconds && kept < most {
            tries += 1;
            let count = self.open.len();
            let which = if tries % 3 != 0 && count > first { first + self.rolls.below(count - first) } else { self.rolls.below(count) };
            let Some(heard) = self.another(bank, bench, which, tries) else { continue };
            let new = self.ears.branches.iter().filter(|one| !self.reached.contains(one)).count();
            self.reached.extend(self.ears.branches.iter().copied());
            if new > 0 {
                kept += 1;
                self.open.push(heard);
            } else if tries % 7 == 0 && plain.len() < most / 2 {
                plain.push(heard.call);
            }
        }
        let mut all: Vec<Call> = self.open.drain(first..).map(|heard| heard.call).collect();
        let room = most.saturating_sub(all.len());
        all.extend(plain.into_iter().take(room));
        all
    }

    pub fn hunt(&mut self, bank: &Bank, seconds: f64, near: &dyn Fn(&Call, &HashSet<u32>) -> bool, tells: &mut dyn FnMut(&Bank, &Call) -> bool) -> Option<Call> {
        let bench = &mut Bench::new();
        let clock = std::time::Instant::now();
        let good: Vec<usize> = (0..self.open.len()).filter(|&which| near(&self.open[which].call, &self.open[which].passed)).collect();
        let mut tries = 0;
        while clock.elapsed().as_secs_f64() < seconds && !self.open.is_empty() {
            tries += 1;
            let which = match good.is_empty() || tries % 8 == 0 {
                true => self.rolls.below(self.open.len()),
                false => good[self.rolls.below(good.len())],
            };
            let number = 1_000_000 + self.rolls.below(9_000_000) as u64;
            let Some(heard) = self.another(bank, bench, which, number) else { continue };
            if tells(bank, &heard.call) {
                let call = heard.call.clone();
                self.open.push(heard);
                return Some(call);
            }
        }
        None
    }

    pub fn measure(&mut self, bank: &Bank) {
        let bench = &mut Bench::new();
        (self.reached, self.passed) = (BTreeSet::new(), BTreeSet::new());
        for call in bank.captured.iter().chain(&bank.altered) {
            if self.follow(bank, bench, call).is_ok() {
                self.reached.extend(self.ears.branches.iter().copied());
                self.passed.extend(self.ears.passed.iter().copied());
            }
        }
    }

    fn planted(&mut self, bank: &Bank) -> Vec<Planted> {
        let bench = &mut Bench::new();
        let Some(first) = bank.captured.first() else { return Vec::new() };
        let mut faults = Vec::new();
        let field = bench.field(bank, first);
        for &at in &bank.body {
            let mut regs = first.regs;
            regs[EIP] = regs[EIP].wrapping_add(at.wrapping_sub(bank.place.at)) & 0xFFFF;
            if !self.passed.contains(&regs[EIP]) {
                continue;
            }
            let Ok(which) = self.code.at(field.ram, &regs) else { continue };
            let (ins, border) = (self.code.known(which).ins, self.code.known(which).border);
            let linear = first.base(&bank.place) + at;
            let opcode = field.ram[linear as usize];
            if ins.is_jcc_short_or_near() {
                let place = if opcode == 0x0F { linear + 1 } else { linear };
                faults.push(Planted { ip: regs[EIP], place: place - linear + at, byte: field.ram[place as usize] ^ 1, what: format!("{at:04X} a turned condition") });
            } else if border.is_none() {
                if let Some((place, _)) = self.code.constant(field.ram, &regs) {
                    faults.push(Planted { ip: regs[EIP], place: place as u32 - linear + at, byte: field.ram[place].wrapping_add(1), what: format!("{at:04X} a wrong constant") });
                }
            }
        }
        faults
    }

    pub fn strength(&mut self, bank: &Bank) -> (usize, Vec<Planted>) {
        let bench = &mut Bench::new();
        let faults = self.planted(bank);
        let count = faults.len();
        let code = &mut self.code;
        let missed = faults.into_iter().filter(|fault| !bank.captured.iter().chain(&bank.altered).any(|call| told_apart(code, bench, bank, call, fault))).collect();
        (count, missed)
    }

    pub fn sharpen(&mut self, bank: &Bank, missed: &[Planted], seconds: f64) -> Vec<Call> {
        self.open(bank);
        let (mut code, mut bench) = (Code::new(Vec::new()), Bench::new());
        let mut found: Vec<Call> = Vec::new();
        for fault in missed {
            if found.iter().any(|call| told_apart(&mut code, &mut bench, bank, call, fault)) {
                continue;
            }
            found.extend(self.hunt(bank, seconds, &|_, passed| passed.contains(&fault.ip), &mut |bank, call| told_apart(&mut code, &mut bench, bank, call, fault)));
        }
        found
    }
}

pub struct Planted {
    ip: u32,
    place: u32,
    byte: u8,
    pub what: String,
}

fn told_apart(code: &mut Code, bench: &mut Bench, bank: &Bank, call: &Call, fault: &Planted) -> bool {
    let base = call.base(&bank.place);
    let mut field = bench.field(bank, call);
    field.put((base + fault.place) as usize, 1, fault.byte as u32);
    let mut regs = call.regs;
    let mut apart = false;
    for (number, theirs) in call.legs.iter().enumerate() {
        let mask = bank.flags.get(&theirs.site).copied().unwrap_or(0);
        apart = match leg(code, base, &mut regs, &mut field, MOST_STEPS) {
            Ok(ours) => ours.site != theirs.site || unlike((&ours.regs, &ours.changes), (&theirs.regs, &theirs.changes), theirs.lowest, mask).is_some(),
            Err(_) => true,
        };
        if apart {
            break;
        }
        if let Some(reply) = call.replies.get(number) {
            reply.give(theirs.site, &mut regs, &mut field);
        }
    }
    field.undo(0);
    apart
}
