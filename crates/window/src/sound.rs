use crate::clock::{ASLEEP, GAME, GAMES, LAYING};
use machine::{FRAME_MS, SOUND_RATE};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::System::Threading::*;

mod device;
#[cfg(test)]
mod tests;

const PERIOD: Duration = Duration::from_millis(FRAME_MS);
const PAIRS: usize = SOUND_RATE * FRAME_MS as usize / 1000;
const SAMPLES: usize = PAIRS * 2;
const BLOCKS: usize = 10;
type Block = [i16; SAMPLES];
const BYTES: u32 = size_of::<Block>() as u32;
const CORE_TIMES: i32 = 8;
const QUEUE: usize = 8;
const LOOK: Duration = Duration::from_millis(1);
const PATIENCE: Duration = Duration::from_millis(100);
const CLOSING: Duration = Duration::from_millis(200);
const AGAIN: Duration = Duration::from_millis(500);
const STANDING: Duration = Duration::from_secs(1);
const SLOWEST: Duration = Duration::from_secs(8);
const OPENING: Duration = Duration::from_secs(1);
const OPENING_CHECKED: Duration = Duration::from_secs(20);
const STANDS: i32 = -1;
const RAMP: usize = PAIRS / 2;
const NEW: u8 = 0;
const HERE: u8 = 1;
const AWAY: u8 = 2;

pub struct Timer;

impl Timer {
    pub fn start() -> Result<Self, String> {
        if unsafe { timeBeginPeriod(1) } != 0 {
            return Err("cannot start the millisecond timer".into());
        }
        Ok(Self)
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        unsafe { timeEndPeriod(1) };
    }
}

fn class(name: &str) -> HANDLE {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        AvSetMmThreadCharacteristicsW(name.as_ptr(), &mut 0)
    }
}

pub fn priority() {
    class("Games");
}

trait Ear {
    fn pass(&self) -> usize;
    fn queued(&mut self) -> Result<usize, i32>;
    fn give(&mut self, block: Option<&Block>) -> Result<(), i32>;
    fn behind(&mut self) -> Result<f64, i32>;
}

#[derive(Default)]
struct Line {
    wanted: AtomicUsize,
    state: AtomicU8,
    why: AtomicI32,
    opened: AtomicUsize,
    quit: AtomicBool,
}

struct Told {
    at: Instant,
    block: Block,
    empty: bool,
    lost: bool,
    delay: f64,
    trace: Option<(Instant, usize, [f64; 2])>,
}

#[derive(Default)]
struct History(VecDeque<(Instant, Instant, usize)>);

impl History {
    fn add(&mut self, part: usize, since: Instant) {
        self.0.push_back((since, Instant::now(), part));
    }

    fn trim(&mut self, at: Instant) {
        while self.0.front().is_some_and(|&(_, end, _)| at.saturating_duration_since(end) >= Duration::from_millis(50)) {
            self.0.pop_front();
        }
    }

    fn before<const N: usize>(&self, at: Instant) -> [f64; N] {
        let mut ms = [0.; N];
        for &(start, end, part) in &self.0 {
            ms[part] += end.min(at).saturating_duration_since(start.max(at - Duration::from_millis(50))).as_secs_f64() * 1000.;
        }
        ms
    }
}

struct Mouth {
    line: Arc<Line>,
    next: Receiver<(Instant, Block)>,
    told: Option<Sender<Told>>,
    mute: bool,
    taken: usize,
    standing: Duration,
    cut: bool,
    last: [i16; 2],
}

fn rise(block: &mut Block) {
    for (i, pair) in block.chunks_exact_mut(2).take(RAMP).enumerate() {
        pair.iter_mut().for_each(|v| *v = (*v as i32 * i as i32 / RAMP as i32) as i16);
    }
}

fn fall(last: [i16; 2]) -> Block {
    std::array::from_fn(|i| (last[i % 2] as i32 * RAMP.saturating_sub(i / 2 + 1) as i32 / RAMP as i32) as i16)
}

impl Mouth {
    fn goes_on(&self, seen: usize) -> bool {
        !self.line.quit.load(Ordering::Acquire) && device::CHANGES.load(Ordering::Acquire) == seen
    }

    fn tell(&self, told: Told) {
        if let Some(to) = &self.told {
            let _ = to.send(told);
        }
    }

    fn speak<E: Ear>(mut self, mut open: impl FnMut() -> Result<E, i32>) {
        while !self.line.quit.load(Ordering::Acquire) {
            let (seen, began) = (device::CHANGES.load(Ordering::Acquire), Instant::now());
            let why = open().and_then(|mut ear| {
                while let Ok((at, block)) = self.next.try_recv() {
                    self.taken += 1;
                    self.tell(Told { at, block, empty: false, lost: true, delay: 0.0, trace: None });
                }
                self.line.wanted.store(self.taken, Ordering::Release);
                self.line.opened.fetch_add(1, Ordering::Release);
                self.line.state.store(HERE, Ordering::Release);
                let why = self.feed(&mut ear, seen);
                self.line.state.store(AWAY, Ordering::Release);
                self.cut = true;
                why
            });
            if let Err(why) = why {
                self.line.why.store(why, Ordering::Release);
                self.line.state.store(AWAY, Ordering::Release);
                while began.elapsed() < AGAIN && self.goes_on(seen) {
                    thread::sleep(LOOK);
                }
            }
        }
    }

    fn feed(&mut self, ear: &mut impl Ear, seen: usize) -> Result<(), i32> {
        let (mut left, mut moved, mut looked) = (0, Instant::now(), Instant::now());
        let mut history = History::default();
        let mut low = None;
        let mut last = looked;
        while self.goes_on(seen) {
            let mut queued = ear.queued()?;
            if self.told.is_some() && queued == 0 && !self.cut {
                low = Some((Instant::now(), queued));
            }
            self.cut |= queued == 0 && looked.elapsed() > PERIOD;
            looked = Instant::now();
            if queued < left || queued == 0 {
                moved = looked;
                self.standing = STANDING;
            } else if moved.elapsed() > self.standing {
                self.standing = (self.standing * 2).min(SLOWEST);
                return Err(STANDS);
            }
            while let Ok((made, block)) = self.next.try_recv() {
                let at = Instant::now();
                let delay = if self.told.is_some() { ear.behind().unwrap_or_default() + (at - made).as_secs_f64() * 1000.0 } else { 0.0 };
                let empty = queued == 0 || self.cut && self.taken > 0;
                let trace = self.told.as_ref().and_then(|_| {
                    let (when, pairs) = low.take().or_else(|| {
                        (empty || self.taken == BLOCKS + 1 || at - last > PERIOD * BLOCKS as u32).then_some((at, queued))
                    })?;
                    Some((when, pairs, history.before(when)))
                });
                last = at;
                let given = self.say(ear, block);
                if self.told.is_some() { history.add(1, at); }
                self.taken += 1;
                self.tell(Told { at, block, empty, lost: given.is_err(), delay, trace });
                given?;
                queued += PAIRS;
            }
            if queued < ear.pass() && !self.cut {
                if self.told.is_some() { low.get_or_insert_with(|| (Instant::now(), queued)); }
                self.say(ear, fall(self.last))?;
                self.cut = true;
                queued += PAIRS;
            }
            left = queued;
            self.line.wanted.store(self.taken + QUEUE.saturating_sub(queued.div_ceil(PAIRS)), Ordering::Release);
            if self.told.is_some() {
                if low.is_none() { history.trim(looked); }
                let since = Instant::now();
                thread::sleep(LOOK);
                history.add(0, since);
            } else {
                thread::sleep(LOOK);
            }
        }
        Ok(())
    }

    fn say(&mut self, ear: &mut impl Ear, mut block: Block) -> Result<(), i32> {
        if std::mem::take(&mut self.cut) {
            rise(&mut block);
        }
        self.last = [block[SAMPLES - 2], block[SAMPLES - 1]];
        ear.give((!self.mute).then_some(&block))
    }
}

struct Speaker {
    line: Arc<Line>,
    send: Sender<(Instant, Block)>,
    over: Receiver<()>,
    given: usize,
    written: usize,
    beat: Instant,
    alone: bool,
    told: Receiver<Told>,
    heard: usize,
    meter: Option<Meter>,
    made: VecDeque<i16>,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Core {
    idle: i64,
    kernel: i64,
    user: i64,
    reserved: [i64; 2],
    interrupts: u32,
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: i32, to: *mut Core, bytes: u32, got: *mut u32) -> i32;
}

fn cores() -> Result<Vec<Core>, String> {
    let (mut all, mut got) = ([Core::default(); 64], 0);
    if unsafe { NtQuerySystemInformation(CORE_TIMES, all.as_mut_ptr(), size_of_val(&all) as u32, &mut got) } < 0 {
        return Err("cannot measure processor load".into());
    }
    Ok(all[..got as usize / size_of::<Core>()].to_vec())
}

pub fn allowed() -> Result<usize, String> {
    let (mut mine, mut all) = (0, 0);
    if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut mine, &mut all) } == 0 {
        return Err("cannot tell which cores this program may use".into());
    }
    Ok(mine)
}

fn load(before: &[Core], now: &[Core], mask: usize) -> (f64, Vec<usize>) {
    let ours: Vec<usize> = (0..now.len().min(before.len())).filter(|core| mask >> core & 1 != 0).collect();
    let (idle, total) = ours.iter().fold((0, 0), |(idle, total), &core| {
        let (was, is) = (before[core], now[core]);
        (idle + is.idle - was.idle, total + is.kernel + is.user - was.kernel - was.user)
    });
    (100.0 * (1.0 - idle as f64 / total.max(1) as f64), ours)
}

struct Meter {
    start: Instant,
    last: Instant,
    load: Vec<Core>,
    caught: bool,
    empty: usize,
    ours: usize,
    longest: Duration,
    nonzero: usize,
    source_nonzero: usize,
    different: usize,
    queued: VecDeque<(usize, usize, usize)>,
    blocks: usize,
    lost: usize,
    delays: Vec<f64>,
    game: History,
    traces: Vec<String>,
    first_draw: Option<(usize, Duration, Duration)>,
    seconds: usize,
}

impl Meter {
    fn new(seconds: usize) -> Result<Self, String> {
        Ok(Self {
            seconds,
            start: Instant::now(),
            last: Instant::now(),
            load: cores()?,
            caught: false,
            empty: 0,
            ours: 0,
            longest: Duration::ZERO,
            nonzero: 0,
            source_nonzero: 0,
            different: 0,
            queued: VecDeque::new(),
            blocks: 0,
            lost: 0,
            delays: Vec::new(),
            game: History::default(),
            traces: Vec::new(),
            first_draw: None,
        })
    }

    fn hear(&mut self, told: &Told, source: &[i16]) -> Result<(), String> {
        let span = told.at.saturating_duration_since(self.last);
        if let Some((at, pairs, [asleep, writing])) = told.trace.filter(|_| self.caught) {
            let times = self.game.before::<{ GAMES.len() }>(at);
            let (game, laying, waiting) = (times[GAME], times[LAYING], times[ASLEEP]);
            let what = if told.empty || span > PERIOD * BLOCKS as u32 { "gap" } else { "refill" };
            self.traces.push(format!("sound {what} at {:.3} ms, {pairs} pairs queued, next write {:.3} ms later, previous 50 ms: sound asleep {asleep:.3}, writing {writing:.3}, game emulating {game:.3}, laying {laying:.3}, waiting {waiting:.3}",
                at.saturating_duration_since(self.start).as_secs_f64() * 1000., (told.at - at).as_secs_f64() * 1000.));
        }
        self.game.trim(told.at);
        self.last = told.at;
        self.longest = self.longest.max(span);
        self.empty += usize::from(told.empty || span > PERIOD * BLOCKS as u32);
        self.ours += usize::from(told.empty);
        self.lost += usize::from(told.lost);
        self.delays.push(told.delay);
        self.blocks += 1;
        let mut bytes = [0u8; SAMPLES * 2];
        for (pair, value) in bytes.chunks_exact_mut(2).zip(&told.block) {
            pair.copy_from_slice(&value.to_le_bytes());
        }
        let nonzero = |samples: &[i16]| samples.chunks_exact(2).filter(|p| p[0] != 0 || p[1] != 0).count();
        self.queued.push_back((nonzero(source), nonzero(&told.block), different(source, &bytes)));
        if self.queued.len() > BLOCKS {
            let (made, sent, changed) = self.queued.pop_front().unwrap();
            self.source_nonzero += made;
            self.nonzero += sent;
            self.different += changed;
        }
        match self.queued.back() {
            Some((_, _, changed)) if *changed != 0 => Err(format!("{changed} stereo pairs differ from machine audio before mute")),
            _ => Ok(()),
        }
    }

    fn report(&mut self) -> Result<(), String> {
        let (busy, ours) = load(&self.load, &cores()?, allowed()?);
        let elapsed = self.start.elapsed().as_secs_f64();
        let pairs = self.blocks.saturating_sub(BLOCKS) * PAIRS;
        let pass = self.caught
            && self.empty == 0
            && self.lost == 0
            && self.nonzero > 0
            && self.nonzero == self.source_nonzero
            && self.different == 0
            && elapsed >= self.seconds as f64
            && pairs >= SOUND_RATE * self.seconds
            && busy >= 95.0;
        println!("{} sound {:.3} s, {} stereo pairs drained, {} nonzero pairs before mute, {} gaps, longest write interval {:.1} ms, CPU {:.2}% over the {} cores this program may use {:?}, zero output gain",
            if pass { "PASS" } else { "FAIL" }, elapsed, pairs, self.nonzero, self.empty, self.longest.as_secs_f64()*1000., busy, ours.len(), ours);
        println!("The device stood still for {:.0} ms in all; at {} of the {} gaps our own queue was empty",
            (elapsed - pairs as f64 / SOUND_RATE as f64) * 1000., self.ours, self.empty);
        for trace in &self.traces { println!("{trace}"); }
        if let Some((blocks, at, took)) = self.first_draw {
            println!("After starvation, first picture at {:.3} ms after {blocks} blocks of {PAIRS} pairs, took {:.3} ms", at.as_secs_f64() * 1000., took.as_secs_f64() * 1000.);
        }
        println!("Compared {pairs} drained stereo pairs, {} nonzero from machine, {} different at playback before mute, {} blocks never reached the device, no nonzero device samples",
            self.source_nonzero, self.different, self.lost);
        self.delays.sort_by(f64::total_cmp);
        let at = |part: usize| self.delays.get((self.delays.len() * part / 100).min(self.delays.len().max(1) - 1)).copied().unwrap_or_default();
        println!("From the game to the ear, as Windows tells it: middle {:.1} ms, 1 of 100 under {:.1}, 99 of 100 under {:.1}", at(50), at(1), at(99));
        if pass {
            Ok(())
        } else {
            Err("live sound check failed".into())
        }
    }
}

impl Speaker {
    fn open<E: Ear>(measure: Option<usize>, mute: bool, open: impl FnMut() -> Result<E, i32> + Send + 'static) -> Result<Self, String> {
        let meter = measure.map(Meter::new).transpose()?;
        if meter.is_some() {
            if different(&[1, 0], &[0; 4]) != 1 || different(&[1, 0], &[]) != 1 || different(&[1, 0], &[1, 0, 0, 0]) != 0 {
                return Err("planted live sound change or omission missed".into());
            }
            println!("CAUGHT changed and omitted stereo pair, one difference each");
        }
        let line = Arc::new(Line::default());
        let ((send, next), (tell, told), (done, over)) = (channel(), channel(), channel::<()>());
        let mouth = Mouth { line: line.clone(), next, told: meter.is_some().then_some(tell), mute: mute || meter.is_some(), taken: 0, standing: STANDING, cut: true, last: [0; 2] };
        let speaks = move || {
            let class = class("Pro Audio");
            let apartment = device::Apartment::enter();
            mouth.speak(open);
            drop(apartment);
            unsafe { AvRevertMmThreadCharacteristics(class) };
            drop(done);
        };
        thread::Builder::new().name("sound".into()).spawn(speaks).map_err(|e| format!("cannot start the sound thread: {e}"))?;
        let mut speaker = Self { line, send, over, given: 0, written: 0, beat: Instant::now(), alone: false, told, heard: 0, meter, made: VecDeque::new() };
        let patience = if speaker.meter.is_some() { OPENING_CHECKED } else { OPENING };
        while speaker.state() == NEW && speaker.beat.elapsed() < patience {
            thread::sleep(LOOK);
        }
        if speaker.state() != HERE {
            let why = format!("cannot open the sound device ({:#x})", speaker.line.why.load(Ordering::Acquire));
            if speaker.meter.is_some() {
                return Err(why);
            }
            println!("{why}, the game goes on silent until there is one");
        }
        speaker.beat = Instant::now();
        Ok(speaker)
    }

    fn state(&self) -> u8 {
        self.line.state.load(Ordering::Acquire)
    }

    fn is_asked(&self) -> bool {
        self.given < self.line.wanted.load(Ordering::Acquire)
    }

    fn ready(&self) -> bool {
        let is_alone = self.alone || self.state() != HERE;
        self.is_asked() || self.beat.elapsed() >= if is_alone { PERIOD } else { PATIENCE }
    }

    fn play(&mut self, block: Block) -> Result<(), String> {
        let plant = self.meter.is_some() && self.written == BLOCKS;
        if plant {
            let since = Instant::now();
            thread::sleep(PERIOD * (BLOCKS as u32 + 40));
            self.meter.as_mut().unwrap().game.add(ASLEEP, since);
        }
        let now = Instant::now();
        let is_asked = self.is_asked() && self.send.send((now, block)).is_ok();
        self.given += usize::from(is_asked);
        self.beat = if is_asked || !self.alone { now } else { (self.beat + PERIOD).max(now - PATIENCE) };
        self.alone = !is_asked;
        self.written += 1;
        if let Some(m) = self.meter.as_mut().filter(|_| !is_asked) {
            m.lost += 1;
            let at = (self.given - self.heard) * SAMPLES;
            self.made.drain(at..at + SAMPLES);
        }
        if plant {
            self.hear(true)?;
            self.meter.as_mut().unwrap().game.add(ASLEEP, now);
            Ok(())
        } else {
            self.hear(false)
        }
    }

    fn hear(&mut self, all: bool) -> Result<(), String> {
        let Some(m) = &mut self.meter else { return Ok(()) };
        while self.heard < self.given {
            let told = match self.told.recv_timeout(if all { STANDING } else { Duration::ZERO }) {
                Ok(told) => told,
                Err(RecvTimeoutError::Timeout) if !all => break,
                Err(_) => return Err("the sound thread does not answer".into()),
            };
            if self.made.len() < SAMPLES {
                return Err("playback outran machine samples".into());
            }
            let source = &self.made.make_contiguous()[..SAMPLES];
            m.hear(&told, source)?;
            if self.heard == BLOCKS {
                if m.empty == 0 || !told.empty {
                    return Err("planted sound starvation missed".into());
                }
                println!("CAUGHT sound starvation, the queue ran empty, {:.1} ms between two blocks", m.longest.as_secs_f64() * 1000.0);
                let game = std::mem::take(&mut m.game);
                *m = Meter::new(m.seconds)?;
                m.game = game;
                (m.caught, m.last) = (true, told.at);
                m.hear(&Told { empty: false, trace: None, ..told }, source)?;
            }
            self.made.drain(..SAMPLES);
            self.heard += 1;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<(), String> {
        self.hear(true)?;
        self.meter.as_mut().map_or(Ok(()), Meter::report)
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.line.quit.store(true, Ordering::Release);
        let _ = self.over.recv_timeout(CLOSING);
    }
}

struct Card {
    heard: Vec<i16>,
    gaps: usize,
    late: usize,
    empty: usize,
    elapsed: Duration,
}

struct Capture {
    made: Vec<i16>,
    send: Sender<(Instant, Block)>,
    taken: std::sync::mpsc::Receiver<()>,
    device: JoinHandle<Card>,
    queued: usize,
    limit: usize,
    sent: usize,
}

fn late(delivered: Option<Instant>, due: Instant) -> bool {
    delivered.is_none_or(|at| at > due)
}

fn different(made: &[i16], heard: &[u8]) -> usize {
    let pairs = heard.chunks_exact(4);
    made.chunks_exact(2).len().abs_diff(pairs.len())
        + made
            .chunks_exact(2)
            .zip(pairs)
            .filter(|(a, b)| a[0].to_le_bytes() != b[..2] || a[1].to_le_bytes() != b[2..])
            .count()
}

impl Capture {
    fn new(seconds: usize) -> Result<Self, String> {
        let now = Instant::now();
        if !late(None, now)
            || !late(Some(now + PERIOD), now)
            || late(Some(now), now)
            || different(&[0, 1], &[0, 0, 0, 0]) != 1
            || different(&[0, 1], &[0, 0, 1, 0]) != 0
        {
            return Err("the gap or sample check missed a planted fault".into());
        }
        let limit = seconds * 1000 / FRAME_MS as usize;
        let (send, next) = channel::<(Instant, Block)>();
        let (took, taken) = channel();
        let device = thread::spawn(move || {
            priority();
            let mut card = Card {
                heard: Vec::with_capacity(limit * SAMPLES),
                gaps: 0,
                late: 0,
                empty: 0,
                elapsed: Duration::ZERO,
            };
            let mut prime = VecDeque::new();
            for _ in 0..BLOCKS {
                let Ok(item) = next.recv() else { return card };
                prime.push_back(item);
            }
            let start = Instant::now();
            let mut gap = false;
            for i in 1..=limit {
                let due = start + PERIOD * i as u32;
                thread::sleep(due.saturating_duration_since(Instant::now()));
                let entry = match prime.pop_front().map(Ok).unwrap_or_else(|| next.try_recv()) {
                    Ok(block) => Some(block),
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                };
                let missed = late(entry.as_ref().map(|v| v.0), due);
                card.gaps += usize::from(missed && !gap);
                card.late += usize::from(missed);
                gap = missed;
                if let Some((_, block)) = entry {
                    card.heard.extend_from_slice(&block);
                    if took.send(()).is_err() {
                        break;
                    }
                } else {
                    card.empty += 1;
                    card.heard.extend_from_slice(&[0; SAMPLES]);
                }
            }
            card.elapsed = start.elapsed();
            card
        });
        Ok(Self {
            made: Vec::with_capacity(limit * SAMPLES),
            send,
            taken,
            device,
            queued: 0,
            sent: 0,
            limit,
        })
    }

    fn ready(&mut self) -> bool {
        self.queued -= self.taken.try_iter().count();
        self.sent < self.limit && self.queued < BLOCKS
    }

    fn finish(self, out: &Path) -> Result<(), String> {
        drop(self.send);
        let card = self.device.join().map_err(|_| "file device panicked")?;
        let bytes = (card.heard.len() * 2) as u32;
        let mut wav = Vec::with_capacity(44 + bytes as usize);
        wav.extend(b"RIFF");
        wav.extend((bytes + 36).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend((SOUND_RATE as u32).to_le_bytes());
        wav.extend((SOUND_RATE as u32 * 4).to_le_bytes());
        wav.extend(4u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend(bytes.to_le_bytes());
        wav.extend(card.heard.iter().flat_map(|v| v.to_le_bytes()));
        let path = out.join("device.wav");
        game::write(&path, &wav)?;
        drop(wav);
        let file = game::read(&path)?;
        let different = different(&self.made, file.get(44..).ok_or("missing WAV data")?);
        let nonzero = self.made.chunks_exact(2).filter(|p| p != &[0, 0]).count();
        println!(
            "device {:.3} s, {} stereo pairs, {nonzero} nonzero, {different} different, {} gaps, {} late periods, {} empty periods",
            card.elapsed.as_secs_f64(),
            card.heard.len() / 2,
            card.gaps,
            card.late,
            card.empty
        );
        if card.gaps != 0 || different != 0 || file.len() != 44 + self.limit * BYTES as usize || self.sent != self.limit {
            return Err("incomplete, late or unequal sound".into());
        }
        Ok(())
    }
}

enum Device {
    Live(Speaker),
    File(Capture),
}

pub struct Sound {
    device: Device,
    pending: VecDeque<i16>,
    phase: f64,
}

impl Sound {
    pub fn open(seconds: Option<usize>, measure: bool, mute: bool) -> Result<Self, String> {
        let device = match seconds {
            Some(n) if !measure => Device::File(Capture::new(n)?),
            _ => Device::Live(Speaker::open(seconds.filter(|_| measure), mute || measure || crate::view::hidden(), device::Voice::open)?),
        };
        Ok(Self {
            device,
            pending: VecDeque::with_capacity(SAMPLES * 2),
            phase: 0.0,
        })
    }

    pub fn ended(&self) -> bool {
        matches!(&self.device, Device::File(c) if c.device.is_finished() || c.sent == c.limit)
    }

    pub fn written(&self) -> usize {
        match &self.device {
            Device::Live(s) => s.written.saturating_sub(BLOCKS + 1),
            Device::File(c) => c.sent.saturating_sub(BLOCKS),
        }
    }

    pub fn measured(&self) -> bool {
        matches!(&self.device, Device::Live(s) if s.meter.as_ref().is_some_and(|m|
            s.written >= 2 * BLOCKS + m.seconds * 1000 / FRAME_MS as usize && m.start.elapsed().as_secs() >= m.seconds as u64))
    }

    pub fn activity(&mut self, part: usize, since: Instant) {
        if let Device::Live(s) = &mut self.device {
            if let Some(m) = &mut s.meter {
                m.game.add(part, since);
                if part == LAYING && m.caught && m.first_draw.is_none() {
                    m.first_draw = Some((s.written - BLOCKS, since - m.start, since.elapsed()));
                }
            }
        }
    }

    pub fn refilling(&self) -> bool {
        matches!(&self.device, Device::Live(s) if s.line.wanted.load(Ordering::Acquire).saturating_sub(s.given) > QUEUE / 2)
    }

    pub fn wants_frame(&mut self) -> Result<bool, String> {
        loop {
            let ready = match &mut self.device {
                Device::Live(s) => s.ready(),
                Device::File(c) => c.ready(),
            };
            if !ready {
                return Ok(false);
            }
            if self.pending.len() < SAMPLES {
                return Ok(true);
            }
            let mut block = [0; SAMPLES];
            for (v, value) in block.iter_mut().zip(self.pending.drain(..SAMPLES)) {
                *v = value;
            }
            match &mut self.device {
                Device::Live(s) => s.play(block)?,
                Device::File(c) => {
                    c.send.send((Instant::now(), block)).map_err(|_| "device stopped")?;
                    c.queued += 1;
                    c.sent += 1;
                }
            }
        }
    }

    pub fn add(&mut self, samples: &[i16], speed: f32) {
        if let Device::Live(s) = &mut self.device {
            if s.meter.is_some() {
                s.made.extend(samples);
            }
        }
        if let Device::File(c) = &mut self.device {
            let left = c.limit * SAMPLES - c.made.len();
            c.made.extend_from_slice(&samples[..left.min(samples.len())]);
        }
        let fitted = (samples.len() as f32 * speed - SAMPLES as f32).abs() < SAMPLES as f32 / 4.0;
        if speed == 1.0 || fitted {
            self.pending.extend(samples);
        } else {
            for pair in samples.chunks_exact(2) {
                while self.phase < 1.0 {
                    self.pending.extend(pair);
                    self.phase += speed as f64;
                }
                self.phase -= 1.0;
            }
        }
    }

    pub fn finish(self, out: &Path) -> Result<(), String> {
        match self.device {
            Device::File(c) => c.finish(out)?,
            Device::Live(s) => s.finish()?,
        }
        Ok(())
    }
}
