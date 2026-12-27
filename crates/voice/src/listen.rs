use crate::shadow::{print_of, Trace};
use crate::sound::{Player, Write};
use crate::tick::{plain, symbol};
use machine::FRAME_MS;
use session::{Event, Kind};
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

const SPEAKER: &str = "_ZL4spkr";
const COUNTERS: &str = "_ZL3pit";
const SPEAKER_SIZE: usize = 262_400;
const COUNTERS_SIZE: usize = 336;
const LONG: usize = 10;
const BEGINS: [u32; 16] = [0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
const FEW: usize = 3;
const DEEP: usize = 2;
const MOST_OVER: u32 = 64;
const NEAR: f64 = 1e-7;
pub const LOOK: u16 = 0x8000;
const CHIP: [RangeInclusive<u16>; 3] = [0x220..=0x223, 0x228..=0x229, 0x388..=0x38B];
const SPEAKER_PORTS: [u16; 3] = [0x42, 0x43, 0x61];
const PORT_READ: u64 = 1020;
const CHIP_READ: u64 = 2048;
const SILENT: [u16; 7] = [0x220, 0x222, 0x228, 0x388, 0x38A, LOOK | 0x42, LOOK | 0x61];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inside {
    pub mode: u8,
    pub counting: bool,
    pub level: bool,
    pub heard: bool,
    pub waiting: u64,
    pub woken: u64,
    pub at: f64,
    pub last: f64,
    pub half: f64,
    pub next_half: f64,
    pub wish: f64,
    pub loud: f64,
    pub start: f64,
    pub now: f64,
    pub delay: f64,
    pub count: u64,
    pub update: bool,
}

impl Inside {
    fn agrees(&self, there: &Inside) -> bool {
        let same = |one: f64, two: f64| (one - two).abs() < NEAR;
        (self.mode, self.counting, self.level, self.heard, self.waiting) == (there.mode, there.counting, there.level, there.heard, there.waiting)
            && same(self.at, there.at)
            && same(self.last, there.last)
            && same(self.half, there.half)
            && same(self.next_half, there.next_half)
            && same(self.loud, there.loud)
    }
}

#[derive(Clone, Copy)]
pub struct Ear {
    speaker: usize,
    counter: usize,
}

impl Ear {
    pub fn of(core: &Path) -> Option<Ear> {
        let core = std::fs::read(core).ok()?;
        let (speaker, size) = symbol(&core, SPEAKER)?;
        let (counters, all) = symbol(&core, COUNTERS)?;
        (size == SPEAKER_SIZE && all == COUNTERS_SIZE).then_some(Ear { speaker, counter: counters + COUNTERS_SIZE / 3 * 2 })
    }

    pub fn inside(self) -> Inside {
        let byte = |at: usize| unsafe { std::ptr::read_volatile(at as *const u8) };
        let number = |at: usize| unsafe { std::ptr::read_volatile(at as *const u64) };
        let long = |at: usize| plain(&unsafe { std::ptr::read_volatile(at as *const [u8; LONG]) });
        let (s, c) = (self.speaker, self.counter);
        Inside {
            mode: number(s + 8) as u8,
            counting: byte(s + 144) != 0,
            level: byte(s + 26) != 0,
            heard: byte(s + 24) != 0,
            waiting: number(s + 262_384),
            woken: number(s + 192),
            at: long(s + 96),
            last: long(s + 208),
            half: long(s + 80),
            next_half: long(s + 48),
            wish: long(s + 160),
            loud: long(s + 176),
            start: long(c + 48),
            now: long(c + 64),
            delay: long(c + 32),
            count: number(c + 16),
            update: byte(c + 93) != 0,
        }
    }
}

#[derive(Default)]
pub struct Looked {
    before: Option<(u32, u64)>,
    usual: HashMap<(u32, u32), (u64, u32)>,
}

impl Looked {
    pub fn hear(&mut self, event: &Event, speed: u64) -> Option<Write> {
        let port = event.at as u16;
        let look = |early: u8| (event.kind == Kind::In).then_some(Write { ms: event.ms, cycle: event.cycle, port: port | LOOK, value: early });
        if ![Kind::In, Kind::Out].contains(&event.kind) {
            return None;
        }
        if SPEAKER_PORTS.contains(&port) {
            return look(0);
        }
        if !CHIP.iter().any(|ports| ports.contains(&port)) {
            return None;
        }
        let time = event.ms * speed + event.cycle as u64;
        let gap = self.before.replace((event.by, time)).map(|(by, before)| ((by, event.by), time.saturating_sub(before)));
        let early = speed / CHIP_READ;
        let cut = gap.map_or(0, |(way, gap)| {
            let usual = self.usual.entry(way).or_insert((gap, 0));
            match (usual.0 == gap, usual.1) {
                (true, _) => usual.1 += 1,
                (false, 0) => *usual = (gap, 1),
                _ => usual.1 -= 1,
            }
            usual.0.saturating_sub(gap)
        });
        let cut = if cut > early + speed * PORT_READ / 1_000_000 { 0 } else { cut };
        look((early as i64 - cut as i64).clamp(i8::MIN as i64, i8::MAX as i64) as i8 as u8)
    }
}

pub struct Listener {
    pub player: Player,
    speed: u64,
    next: Option<u32>,
}

pub struct Heard {
    pub samples: Vec<i16>,
    pub begins: Vec<(u64, u32)>,
    pub searched: bool,
    pub equal: bool,
    pub settled: bool,
}

pub fn play_on(player: &mut Player, writes: &[Write], begins: &[(u64, u32)], until: u64) -> Vec<i16> {
    let mut begins = begins.iter().peekable();
    for write in writes {
        while let Some(&(ms, cycle)) = begins.next_if(|start| start.0 <= write.ms) {
            player.begin(ms, cycle);
        }
        match write.port & LOOK {
            0 => player.write(write),
            _ => player.read(&Write { port: write.port & !LOOK, ..*write }),
        }
    }
    begins.for_each(|&(ms, cycle)| player.begin(ms, cycle));
    player.until(until)
}

fn choices(within: &[u64]) -> Vec<Vec<(u64, u32)>> {
    let of = |ms: u64, cycles: &'static [u32]| cycles.iter().map(move |&cycle| (ms, cycle));
    let one = within.iter().flat_map(|&ms| of(ms, &BEGINS)).map(|one| vec![one]);
    let mut all: Vec<Vec<(u64, u32)>> = one.collect();
    let mut last: Vec<Vec<(u64, u32)>> = within.iter().flat_map(|&ms| of(ms, &BEGINS[..FEW])).map(|one| vec![one]).collect();
    for _ in 1..DEEP {
        last = last.iter().flat_map(|some| within.iter().filter(|&&ms| ms > some[some.len() - 1].0).flat_map(|&ms| of(ms, &BEGINS[..FEW])).map(|one| some.iter().copied().chain([one]).collect())).collect();
        all.extend(last.iter().cloned());
    }
    all
}

impl Listener {
    pub fn new(player: Player, speed: u64, next: Option<u32>) -> Listener {
        Listener { player, speed, next }
    }

    fn usual(&self, writes: &[Write], ms: u64) -> (u64, u32) {
        let before = writes.iter().rev().find(|write| write.ms + 1 == ms).map_or(0, |write| write.cycle);
        (ms, (before + 1).saturating_sub(self.speed as u32).max(1))
    }

    pub fn frame(&mut self, writes: &[Write], now: u64, end: u64, print: u64, inside: Option<&Inside>) -> Heard {
        let first = (now + 1).saturating_sub(FRAME_MS);
        let touched = writes.iter().any(|write| write.ms == now && !SILENT.contains(&write.port));
        let last = inside.filter(|there| there.woken > 0 && !touched).map(|there| (there.last * self.speed as f64).round() as u32);
        let mut usual: Vec<(u64, u32)> = (first..=now).map(|ms| self.usual(writes, ms)).collect();
        usual[0].1 = self.next.unwrap_or(usual[0].1);
        let told = last.filter(|&cycle| cycle != usual[usual.len() - 1].1).map(|cycle| usual[..usual.len() - 1].iter().copied().chain([(now, cycle)]).collect());
        let bases: Vec<Vec<(u64, u32)>> = [usual].into_iter().chain(told).collect();
        let within: Vec<u64> = (first + self.next.is_some() as u64..=now).collect();
        self.next = Some((end % self.speed) as u32).filter(|&over| over <= MOST_OVER);
        let before = self.player.clone();
        let attempt = |begins: Vec<(u64, u32)>| {
            let mut player = before.clone();
            let samples = play_on(&mut player, writes, &begins, now);
            let equal = print_of(&samples) == print;
            let settled = inside.is_none_or(|there| there.woken == 0 || player.inside().agrees(there));
            (player, Heard { samples, begins, searched: false, equal, settled })
        };
        let good = |one: &(Player, Heard)| (one.1.equal, one.1.settled);
        let mut best = attempt(bases[0].clone());
        let others = bases[1..].iter().cloned();
        let searched = bases.iter().flat_map(|base| {
            choices(&within).into_iter().map(|some| {
                let mut begins = base.clone();
                some.into_iter().for_each(|(ms, cycle)| begins[(ms - first) as usize].1 = cycle);
                begins
            })
        });
        for (which, begins) in others.chain(searched).enumerate() {
            if good(&best) == (true, true) {
                break;
            }
            let found = attempt(begins);
            let better = good(&found) > good(&best);
            let long = best.1.searched || which + 1 >= bases.len();
            if better {
                best = found;
            }
            best.1.searched = long;
        }
        self.player = best.0;
        best.1
    }
}

pub fn reel_wanted() -> Option<PathBuf> {
    std::env::var_os("VOICE_SOUND").map(PathBuf::from)
}

impl Trace {
    pub fn loud_until(&self, from: &mut (usize, usize), now: u64) -> Vec<Write> {
        let ports = self.loud[from.0..].iter().take_while(|port| port.ms <= now).map(|port| Write { ms: port.ms, cycle: port.cycle, port: port.port, value: port.value });
        let mut all: Vec<Write> = ports.collect();
        from.0 += all.len();
        let looks = self.asked[from.1..].iter().take_while(|look| look.ms <= now).count();
        all.extend(&self.asked[from.1..from.1 + looks]);
        from.1 += looks;
        all.sort_by_key(|one| (one.ms, one.cycle));
        all
    }
}

pub fn write_reel(trace: &Trace, to: &Path) -> Result<(), String> {
    let mut out: Vec<u8> = Vec::new();
    let mut number = |value: u64| out.extend(value.to_le_bytes());
    number(trace.speed);
    number(trace.from);
    number(trace.frames.len() as u64);
    let writes = trace.loud.iter().map(|port| Write { ms: port.ms, cycle: port.cycle, port: port.port, value: port.value });
    for list in [writes.collect::<Vec<_>>(), trace.asked.clone()] {
        number(list.len() as u64);
        for one in list {
            number(one.ms);
            number((one.cycle as u64) << 32 | (one.port as u64) << 8 | one.value as u64);
        }
    }
    for frame in &trace.frames {
        number(frame.time);
        let inside = frame.inside.unwrap_or_default();
        for value in [inside.at, inside.last, inside.half, inside.next_half, inside.wish, inside.loud, inside.start, inside.now, inside.delay] {
            number(value.to_bits());
        }
        number(inside.mode as u64 | (inside.counting as u64) << 8 | (inside.level as u64) << 9 | (inside.heard as u64) << 10 | (inside.update as u64) << 11);
        number(inside.waiting);
        number(inside.woken);
        number(inside.count);
        number(frame.samples.len() as u64);
        frame.samples.iter().for_each(|&one| number(one as u16 as u64));
    }
    std::fs::write(to, out).map_err(|e| format!("{}: {e}", to.display()))
}

pub fn hear_reel(from: &Path, most: usize) -> Result<(), String> {
    let bytes = std::fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
    let mut numbers = bytes.chunks_exact(8).map(|eight| u64::from_le_bytes(eight.try_into().unwrap_or_default()));
    let mut number = || numbers.next().ok_or("the reel ends early");
    let (speed, start, frames) = (number()?, number()?, number()?);
    let mut lists = Vec::new();
    for which in 0..2 {
        let many = number()?;
        let mut list = Vec::new();
        for _ in 0..many {
            let (ms, rest) = (number()?, number()?);
            list.push(Write { ms, cycle: (rest >> 32) as u32, port: (rest >> 8) as u16 | if which == 1 { LOOK } else { 0 }, value: rest as u8 });
        }
        lists.push(list);
    }
    let mut writes: Vec<Write> = lists.concat();
    writes.sort_by_key(|one| (one.ms, one.cycle));
    let mut listener = Listener::new(Player::new(speed as u32), speed, Some(1));
    let (mut next, mut told, mut unlike, mut unsure, mut searched, mut begun) = (0, 0, 0u64, 0u64, 0u64, 0u64);
    for frame in 0..frames {
        let now = start + (frame + 1) * FRAME_MS;
        let end = number()?;
        let mut values = [0f64; 9];
        for value in &mut values {
            *value = f64::from_bits(number()?);
        }
        let [at, last, half, next_half, wish, loud, begins, then, delay] = values;
        let flags = number()?;
        let (waiting, woken, count, samples) = (number()?, number()?, number()?, number()?);
        let theirs = Inside { mode: flags as u8, counting: flags >> 8 & 1 != 0, level: flags >> 9 & 1 != 0, heard: flags >> 10 & 1 != 0, update: flags >> 11 & 1 != 0, waiting, woken, at, last, half, next_half, wish, loud, start: begins, now: then, delay, count };
        let there: Vec<i16> = (0..samples).map(|_| number().map(|one| one as u16 as i16)).collect::<Result<_, _>>()?;
        let first = next;
        next += writes[first..].iter().take_while(|write| write.ms <= now).count();
        let heard = listener.frame(&writes[first..next], now, end, print_of(&there), Some(&theirs));
        unlike += !heard.equal as u64;
        unsure += !heard.settled as u64;
        searched += heard.searched as u64;
        begun += heard.begins.iter().filter(|one| one.1 != 1).count() as u64;
        if !(heard.equal && heard.settled) && told < most {
            told += 1;
            let inside = listener.player.inside();
            let wrote: Vec<String> = writes[first..next].iter().filter(|one| [0x42, 0x43, 0x61].contains(&one.port)).map(|one| format!("{:02X}={:02X} {}:{}", one.port, one.value, one.ms as i64 - now as i64, one.cycle)).collect();
            println!("at {now} ms, end {:+}, sound {}, begins {:?}\n   ours   {inside:?}\n   theirs {theirs:?}\n   {}", end as i64 - (now * speed) as i64, if heard.equal { "equal" } else { "UNLIKE" }, heard.begins, wrote.join(", "));
        }
    }
    println!("{frames} frames, {unlike} of them sound otherwise, {unsure} equal in sound but not inside, {searched} searched, {begun} milliseconds that began at another cycle");
    Ok(())
}
