use super::judge::{Pointed, Verdict, PLANTS};
use super::real::{real, Course, Real};
use super::reel::{Item, Memory, Reel};
use super::seek::There;
use super::sheets::Ways;
use super::{inked, Seen, Sharp, Tally, NAME};
use crate::mind::Host;
use crate::plays::{chain, scripted, Play};
use crate::shadow::shadow;
use crate::screen::{Inks, Kind, Screen, LAST_ROW, MODE, PAGE};
use crate::stage::{colours, in_planes, View};
use crate::stated::statements;
use crate::words::{Area, Ground, Word, DOTS, WIDE};
use game::{keep_picture, Args, Game};
use machine::{RAM, VIDEO};
use session::{Picture, Put, Session, Take};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

const VALUED: [&str; 21] = ["chain", "kept", "stretch", "keys", "ms", "from", "every", "at", "saves", "keep", "reel", "until", "late", "plain", "click", "anew", "turns", "flips", "learn", "judge", "plant"];
const FLAGS: [&str; 4] = ["live", "bare", "paced", "free"];
const HOW: &str = "write: port voice GAME sharp [--chain NAME --kept FOLDER [--stretch 2,5]] [--keys FILE [--ms N] [--from MOMENT]] [--every MS] [--at MS,MS] [--saves CHANGES] [--keep FOLDER] [--plain FOLDER] [--until MS] [--live [--late MS] [--click MS] [--saves FRAMES [--anew EACH]] [--turns FRAMES] [--flips FRAMES] [--learn FILE] [--judge FILE [--plant look|letter|dot]] [--bare] [--free] [--paced]] | port voice GAME sharp --reel FILE,FILE [--click MS,MS]";
const GAP: usize = 16;
const CLEARLY: i32 = 40;
const SLOW: f64 = 4.0;
const STILL: u32 = 5;
const MIX: u64 = 0x9E37_79B9_7F4A_7C15;
const LATER: [u64; 8] = [0, 100, 500, 1000, 2000, 5000, 10_000, 30_000];
const MOST_TOLD: usize = 12;

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThread() -> isize;
    fn QueryThreadCycleTime(thread: isize, cycles: *mut u64) -> i32;
}

#[cfg(windows)]
fn cycles() -> u64 {
    let mut cycles = 0;
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) };
    cycles
}

#[cfg(not(windows))]
fn cycles() -> u64 {
    use std::sync::OnceLock;
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    BEGAN.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

fn a_second() -> f64 {
    (0..8)
        .map(|_| {
            let (clock, from) = (Instant::now(), cycles());
            while clock.elapsed() < Duration::from_millis(10) {}
            (cycles() - from) as f64 / clock.elapsed().as_secs_f64()
        })
        .fold(0.0, f64::max)
}

thread_local! {
    static EAR: RefCell<Option<Ear>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct Proof {
    pointed: u64,
    unsaid: Vec<(u64, usize)>,
    frames: u64,
    dots: [u64; 4],
    unlike: u64,
    strange: u64,
    far: u64,
    words: BTreeMap<&'static str, u64>,
    said: Vec<f64>,
    drawn: Vec<f64>,
    changed: Vec<bool>,
    first: Option<String>,
    still: u32,
    stills: u64,
    changes: u64,
    saves: u64,
    saved: usize,
    parted: u64,
    keeping: Vec<f64>,
    restoring: Vec<f64>,
    sum: u64,
    passed: u64,
}

struct Ear {
    sharp: Sharp,
    plain: Vec<u8>,
    last: (Vec<u8>, Vec<u8>),
    screen: Screen,
    page: usize,
    pending: u64,
    second: f64,
    from: u64,
    every: Option<u64>,
    at: Vec<u64>,
    next: u64,
    out: PathBuf,
    proof: Proof,
    kept: Vec<PathBuf>,
    saves: Option<u64>,
    folder: PathBuf,
    reel: Option<Reel>,
}

pub struct Heard<'a, 'b> {
    pub view: &'a mut View<'b>,
    pub seen: bool,
}

fn heard(see: impl FnOnce(&mut Ear)) {
    EAR.with(|ear| {
        if let Some(ear) = ear.borrow_mut().as_mut() {
            see(ear);
        }
    });
}

impl Host for Heard<'_, '_> {
    fn read(&mut self, segment: u16, offset: u16) -> Result<u8, String> {
        self.view.read(segment, offset)
    }

    fn write(&mut self, segment: u16, offset: u16, value: u8) -> Result<(), String> {
        self.view.write(segment, offset, value)
    }

    fn screen(&mut self) -> Screen {
        Host::screen(self.view)
    }

    fn say(&mut self, word: Word) -> Result<(), String> {
        if self.seen {
            heard(|ear| {
                ear.reel.iter_mut().for_each(|reel| reel.word(&word, self.view));
                ear.said(&word, self.view);
            });
        }
        self.view.say(word)
    }

    fn grab(&mut self, area: Area) -> Result<Vec<u8>, String> {
        let px = self.view.grab(area)?;
        if self.seen {
            heard(|ear| {
                ear.reel.iter_mut().for_each(|reel| reel.grab(&area, &px));
                ear.grabbed(&area, &px);
            });
        }
        Ok(px)
    }

    fn colours(&mut self, first: usize, count: usize) -> Result<Vec<u8>, String> {
        self.view.colours(first, count)
    }
}

pub fn frame(session: &mut Session) {
    heard(|ear| {
        let ram = session.machine.memory(RAM);
        (ear.screen, ear.page) = (Screen::of(ram[MODE], ram[LAST_ROW]), u16::from_le_bytes([ram[PAGE], ram[PAGE + 1]]) as usize);
        if ear.screen.is_text() || (ear.screen.wide * ear.screen.high) as usize != DOTS {
            (ear.pending, ear.proof.passed) = (0, ear.proof.passed + 1);
            return;
        }
        let (now, video, mut colours) = (session.now() - ear.from, session.machine.memory(VIDEO), colours(session));
        let plain = if ear.screen.kind == Kind::Bytes {
            (0..DOTS).map(|at| video[in_planes(at)]).collect()
        } else {
            colours = inked(&colours, &session.machine.inks().unwrap_or(Inks::default().table()));
            ear.screen.page_dots(video, ear.page)
        };
        let (screen, page) = (ear.screen, ear.page);
        ear.reel.iter_mut().for_each(|reel| reel.frame(now, &plain, &colours, screen, page));
        ear.frame(plain, colours, now, Some(session.machine.picture().2));
    });
}

fn shades(colours: &[u8]) -> Vec<u32> {
    colours.chunks_exact(3).map(|c| c.iter().fold(0, |sum, &part| sum << 8 | ((part & 63) << 2 | (part & 63) >> 4) as u32)).collect()
}

fn parts(colour: u32) -> [i32; 3] {
    [16, 8, 0].map(|shift| (colour >> shift & 255) as i32)
}

impl Ear {
    fn said(&mut self, word: &Word, ground: &mut dyn Ground) {
        let clock = cycles();
        self.sharp.said(word, ground);
        self.pending += cycles() - clock;
        *self.proof.words.entry(word.name()).or_default() += 1;
    }

    fn grabbed(&mut self, area: &Area, px: &[u8]) {
        let clock = cycles();
        self.sharp.grabbed(area, px);
        self.pending += cycles() - clock;
    }

    fn frame(&mut self, plain: Vec<u8>, colours: Vec<u8>, now: u64, dots: Option<&[u32]>) {
        self.plain = plain;
        let changed = self.last.0 != self.plain || self.last.1 != colours;
        let clock = cycles();
        self.sharp.picture(&Seen { dots: &self.plain, colours: &colours, screen: self.screen, page: self.page });
        let took = cycles() - clock;
        let ms = |cycles: u64| cycles as f64 * 1000.0 / self.second;
        self.proof.said.push(ms(self.pending));
        self.proof.drawn.push(ms(took));
        self.pending = 0;
        self.proof.changed.push(changed);
        self.proof.frames += 1;
        if changed {
            self.proof.sum = self.sharp.picture.pixels.iter().fold(self.proof.sum, |sum, &dot| (sum.rotate_left(5) ^ dot as u64).wrapping_mul(MIX));
        }
        let wanted = self.at.contains(&now) || self.every.is_some_and(|every| now >= self.next && every > 0);
        self.proof.changes += changed as u64;
        if changed && self.saves.is_some_and(|every| self.proof.changes % every.max(1) == 0) {
            self.save(&colours);
        }
        if changed || wanted {
            self.compare(&colours, now);
        }
        self.proof.still = if changed { 0 } else { self.proof.still + 1 };
        if let Some(dots) = dots.filter(|_| self.proof.still == STILL) {
            let strange = self.other(dots, &colours);
            self.proof.stills += 1;
            self.proof.strange += strange;
        }
        if wanted {
            self.next = now + self.every.unwrap_or(u64::MAX / 2);
            self.keep(now);
        }
        self.last = (std::mem::take(&mut self.plain), colours);
    }

    fn save(&mut self, colours: &[u8]) {
        let mut put = Put::default();
        let clock = cycles();
        self.sharp.keep(&mut put);
        self.proof.keeping.push((cycles() - clock) as f64 * 1000.0 / self.second);
        let bytes = put.into_bytes();
        self.proof.saves += 1;
        self.proof.saved = self.proof.saved.max(bytes.len());
        let Ok(mut other) = Sharp::new(&self.folder) else { return self.proof.parted += 1 };
        let clock = cycles();
        let whole = other.restore(&mut Take::new(&bytes)).is_ok();
        self.proof.restoring.push((cycles() - clock) as f64 * 1000.0 / self.second);
        other.picture(&Seen { dots: &self.plain, colours, screen: self.screen, page: self.page });
        self.proof.parted += (!whole || other.picture.pixels != self.sharp.picture.pixels) as u64;
        other.tally = self.sharp.tally.take();
        self.sharp = other;
    }

    fn other(&self, dots: &[u32], colours: &[u8]) -> u64 {
        let table = shades(colours);
        let (down, across) = match dots.len() / DOTS {
            1 => (1, 1),
            2 => (2, 1),
            4 => (2, 2),
            _ => return DOTS as u64,
        };
        let wide = WIDE as usize * across;
        (0..DOTS).filter(|&at| (dots[at / WIDE as usize * down * wide + at % WIDE as usize * across] ^ table[self.plain[at] as usize]) & 0xFF_FFFF != 0).count() as u64
    }

    fn compare(&mut self, colours: &[u8], now: u64) {
        let kinds = self.sharp.kinds();
        self.proof.dots.iter_mut().zip(kinds).for_each(|(sum, many)| *sum += many as u64);
        let unlike = self.sharp.sharp_dots().filter(|&(at, value)| self.plain[at] != value).count() as u64;
        self.proof.unlike += unlike;
        self.proof.pointed += self.sharp.shown.pointer.is_some() as u64;
        let said = &self.sharp.guard[self.sharp.visible..][..DOTS];
        let unsaid = self.sharp.shown.under.iter().zip(said).filter(|(there, said)| there != said).count();
        if unsaid > 0 {
            self.proof.unsaid.push((now, unsaid));
        }
        if unlike > 0 && self.proof.first.is_none() {
            self.proof.first = Some(format!("{unlike} dots at {now} ms"));
        }
        let (table, zoom) = (shades(colours), self.sharp.zoom);
        let wide = WIDE as usize * zoom;
        for at in 0..DOTS {
            let first = at / WIDE as usize * zoom * wide + at % WIDE as usize * zoom;
            let mut sums = [0i32; 3];
            for row in 0..zoom {
                for one in &self.sharp.picture.pixels[first + row * wide..][..zoom] {
                    sums.iter_mut().zip(parts(*one)).for_each(|(sum, part)| *sum += part);
                }
            }
            let own = parts(table[self.plain[at] as usize]);
            let away: i32 = sums.iter().zip(own).map(|(sum, own)| (sum / (zoom * zoom) as i32 - own).abs()).sum();
            self.proof.far += (away > 240) as u64;
        }
    }

    fn keep(&mut self, now: u64) {
        let table = &self.sharp.shown.table;
        let plain = Picture { width: WIDE as usize, height: DOTS / WIDE as usize, pixels: self.plain.iter().map(|&value| table[value as usize]).collect() };
        let path = PathBuf::from(format!("{}-{now:06}.png", self.out.display()));
        if keep_picture(&path, &beside(&plain, &self.sharp.picture)).is_ok() {
            self.kept.push(path);
        }
    }
}

fn clicked(ear: &Ear, ground: &Memory, now: u64) -> Result<(), String> {
    let (plain, colours) = &ear.last;
    let mut picture = vec![0; in_planes(DOTS)];
    plain.iter().enumerate().for_each(|(at, &dot)| picture[in_planes(at)] = dot);
    let mut sharp = Sharp::new(&ear.folder)?;
    let clock = Instant::now();
    sharp.look_over(&There { ram: ground.low(), picture: &picture, screen: ear.screen, page: ear.page, colours, is_first: true }, &Ways::of([].into_iter()));
    let told = sharp.take_over(true).unwrap_or_default();
    let took = clock.elapsed().as_secs_f64() * 1000.0;
    sharp.picture(&Seen { dots: plain, colours, screen: ear.screen, page: ear.page });
    let (along, anew, zoom) = (&ear.sharp.picture, &sharp.picture, sharp.zoom);
    let unlike = (0..DOTS).filter(|at| {
        let first = at / WIDE as usize * zoom * along.width + at % WIDE as usize * zoom;
        (0..zoom * zoom).any(|n| {
            let place = first + n / zoom * along.width + n % zoom;
            parts(along.pixels[place]).iter().zip(parts(anew.pixels[place])).map(|(one, other)| (one - other).abs()).sum::<i32>() > CLEARLY
        })
    });
    println!("  a click at {now} ms: {} dots clearly unlike, {} parts of sheets, {} letters, {took:.0} ms; along {}; anew {}", unlike.count(), told.parts, told.letters, ear.sharp.shown_arts(), sharp.shown_arts());
    let path = PathBuf::from(format!("{}-{now:06}-click.png", ear.out.display()));
    keep_picture(&path, &beside(along, anew))
}

pub fn beside(plain: &Picture, sharp: &Picture) -> Picture {
    let width = sharp.width * 2 + GAP;
    let mut both = Picture { width, height: sharp.height, pixels: vec![0x60_60_60; width * sharp.height] };
    for (y, row) in both.pixels.chunks_exact_mut(width).enumerate() {
        let from = &plain.pixels[y * plain.height / sharp.height * plain.width..][..plain.width];
        row[..sharp.width].iter_mut().enumerate().for_each(|(x, dot)| *dot = from[x * plain.width / sharp.width]);
        row[sharp.width + GAP..].copy_from_slice(&sharp.pixels[y * sharp.width..][..sharp.width]);
    }
    both
}

fn numbers(text: Option<&str>) -> Result<Vec<u64>, String> {
    text.into_iter().flat_map(|text| text.split(',')).map(|one| one.trim().parse().map_err(|_| format!("{one} is no number"))).collect()
}

fn plays(game: &Game, args: &Args) -> Result<Vec<Play>, String> {
    let mut plays = Vec::new();
    if let Some(name) = args.after("chain") {
        let only = numbers(args.after("stretch"))?;
        let all = chain(game, name, Path::new(args.after("kept").ok_or(HOW)?))?;
        plays.extend(all.into_iter().enumerate().filter(|(which, _)| only.is_empty() || only.contains(&(*which as u64 + 1))).map(|one| one.1));
    }
    if let Some(path) = args.after("keys") {
        plays.push(scripted(path, Path::new(path), args.number("ms")?, args.after("from").map(PathBuf::from))?);
    }
    if let Some(until) = args.number("until")? {
        plays.iter_mut().for_each(|play| (play.end, play.leaves) = (Some(play.end.map_or(until, |end| end.min(until))), None));
    }
    if plays.is_empty() { Err(HOW.to_string()) } else { Ok(plays) }
}

fn ordinary(all: &[f64]) -> String {
    let mut sorted = all.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = |part: f64| sorted.get((sorted.len() as f64 * part) as usize).or(sorted.last()).copied().unwrap_or(0.0);
    let mean = all.iter().sum::<f64>() / all.len().max(1) as f64;
    format!("mean {mean:.3} ms, middle {:.3}, 99 of 100 under {:.3}, worst {:.3}", at(0.5), at(0.99), at(1.0))
}

fn tell(name: &str, ear: &Ear, seconds: f64) {
    let proof = &ear.proof;
    println!("{name}: {} frames, {seconds:.1} s, sum of all sharp pictures {:016X}", proof.frames, proof.sum);
    if proof.passed > 0 {
        println!("  frames of other kinds of screen, not shown sharp: {}", proof.passed);
    }
    if proof.saves > 0 {
        println!("  saved and restored {} times, the picture after it another one: {} times; the largest save {} KB", proof.saves, proof.parted, proof.saved / 1000);
        let mean = |all: &[f64]| all.iter().sum::<f64>() / all.len().max(1) as f64;
        println!("  a save takes {:.2} ms, a restore {:.2} ms", mean(&proof.keeping), mean(&proof.restoring));
    }
    let words: Vec<String> = proof.words.iter().map(|(name, many)| format!("{name} x{many}")).collect();
    println!("  words: {}", words.join(", "));
    println!("  dots shown sharp over another plain dot: {} {}", proof.unlike, proof.first.as_deref().unwrap_or(""));
    let most = proof.unsaid.iter().copied().max_by_key(|one| one.1).unwrap_or_default();
    println!("  changed frames with the mouse pointer found: {} of {}; with other dots nobody said: {}, at most {} dots at {} ms", proof.pointed, proof.changes, proof.unsaid.len(), most.1, most.0);
    println!("    these: {}", stretches(&proof.unsaid));
    println!("  pictures that stood still, held against the machine's own output: {}, dots unlike: {}", proof.stills, proof.strange);
    let all = proof.dots.iter().sum::<u64>().max(1);
    let share = |which: usize| proof.dots[which] as f64 * 100.0 / all as f64;
    println!("  of all dots in changed frames: smoothed {:.1}%, flat {:.1}%, redone art {:.1}%, letters and edges {:.1}%; far from the plain colour {:.3}%", share(0), share(1), share(2), share(3), proof.far as f64 * 100.0 / all as f64);
    let both: Vec<f64> = proof.said.iter().zip(&proof.drawn).map(|(a, b)| a + b).collect();
    let mut slow: Vec<(f64, usize)> = both.iter().copied().zip(0..).filter(|one| one.0 > SLOW).collect();
    slow.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("  slowest frames: {}", slow.iter().take(12).map(|(ms, frame)| format!("{ms:.1} ms at {}", frame * 10)).collect::<Vec<_>>().join(", "));
    let busy: Vec<f64> = both.iter().zip(&proof.changed).filter(|one| *one.1).map(|one| *one.0).collect();
    println!("  computing time a frame, words and picture: {}", ordinary(&both));
    println!("  time a frame that changes the picture ({}): {}; {} over {SLOW} ms", busy.len(), ordinary(&busy), busy.iter().filter(|one| **one > SLOW).count());
    println!("  the words alone: {}; the picture alone: {}", ordinary(&proof.said), ordinary(&proof.drawn));
    if let Some(tally) = &ear.sharp.tally {
        let sum = |list: &BTreeMap<String, u64>| list.values().sum::<u64>();
        println!("  characters in the new typeface: {}; shapes only smoothed: {}: {}", sum(&tally.letters), sum(&tally.shapes), told(tally.shapes.iter().map(|(name, many)| (name.clone(), *many)).collect(), 12));
        let count = |list: &std::collections::HashMap<u64, (String, u64)>| (list.len(), list.values().map(|one| one.1).sum::<u64>());
        let ((new, drawn), (old, times)) = (count(&tally.redone), count(&tally.plain));
        println!("  pictures with redone art: {new} different, drawn {drawn} times; without: {old} different, drawn {times} times; put back sharp from a kept piece: {}", tally.returned);
        println!("    redone: {}", told(tally.redone.values().cloned().collect(), 30));
        println!("    not: {}", told(tally.plain.values().cloned().collect(), 16));
    }
    let (looks, grabs, pieces) = ear.sharp.sizes();
    println!("  looks in store {looks}, kept pieces {grabs}, redone pictures known {pieces}; pictures written: {}", ear.kept.len());
}

fn tell_real(name: &str, real: &Real, seconds: f64) {
    println!("{name}, statements in place of the old routines: {} frames, {seconds:.1} s, {} of them with a sharp picture; {}", real.frames, real.drawn.len(), real.told);
    println!("  the game's own step: {}", ordinary(&real.played));
    println!("  the sharp picture: {}", ordinary(&real.drawn));
    println!("  laid into the window's picture: {}", ordinary(&real.laid));
    println!("  pictures written: {}", real.kept.len());
    if !real.switched.is_empty() {
        let mut all: Vec<f64> = real.switched.iter().map(|one| one.1).collect();
        all.sort_by(f64::total_cmp);
        println!("  switched on at {}; that took {}", real.switched.iter().take(MOST_TOLD).map(|one| one.0.to_string()).collect::<Vec<_>>().join(", "), ordinary(&all));
    }
    for told in real.found.iter().filter(|told| told.times[1] > 0.0).take(1) {
        let [read, sought, laid] = told.times;
        println!("  the first look over the picture: {} places with a known picture, {} figures on them, {} letters; read from memory: {} grounds and {} figures; {read:.1} ms for the memory, {sought:.1} for the search, {laid:.1} for the looks and {} words said meanwhile", told.spots, told.figures, told.letters, told.grounds, told.known_figures, told.late);
    }
    if !real.timed.is_empty() {
        let mut slow: Vec<&super::real::Timed> = real.timed.iter().collect();
        slow.sort_by(|a, b| b.whole.total_cmp(&a.whole));
        println!("  at true speed after the click: the shown page is whole after {} ms; the longest frames: {}", real.looked.iter().map(|ms| format!("{ms:.0}")).collect::<Vec<_>>().join(", again after "), slow.iter().take(4).map(|one| format!("{:.1} ms at +{} (switching {:.1}, the game's step {:.1}, the sharp picture {:.1}, laid into the window {:.1})", one.whole, one.after, one.parts[0], one.parts[1], one.parts[2], one.parts[3])).collect::<Vec<_>>().join("; "));
    }
    if real.saves > 0 {
        let moved = real.changed.iter().filter(|one| one.1).count();
        println!("  saved and loaded {} times, {} of them into a new session; another state right after it: {} times, {moved} of them in a new session", real.saves, real.moves, real.changed.len());
        real.changed.iter().take(MOST_TOLD).for_each(|(now, is_new)| println!("    another state after loading at {now} ms{}", if *is_new { ", in a new session" } else { "" }));
    }
    if let Some((pictures, tiles, chains)) = real.learned {
        println!("  known to the judge: {pictures} different plain pictures, {tiles} different pieces of 8 x 8 dots, {chains} different looks of a dot");
    }
    if !real.verdicts.is_empty() {
        tell_verdicts(&real.verdicts);
    }
    real.faults.iter().for_each(|fault| println!("    other: {fault}"));
    if !real.planted.is_empty() {
        let caught = real.planted.iter().filter(|one| one.2).count();
        println!("  planted faults: {}, caught {caught}", real.planted.len());
    }
}

fn tell_verdicts(all: &[Verdict]) {
    let sum = |of: &dyn Fn(&Verdict) -> usize| all.iter().map(of).sum::<usize>();
    let many = |of: &dyn Fn(&Verdict) -> bool| all.iter().filter(|one| of(one)).count();
    let share = |part: usize| part as f64 * 100.0 / (all.len() * DOTS) as f64;
    println!("  judged: {} pictures, {} of them as whole pictures known from the undisturbed run", all.len(), many(&|one| one.is_known));
    println!("    of all dots: equal {:.3}%, less sharp {:.3}%, sharper {:.3}%, the right picture over another ground {} dots in {} pictures, OTHER {} dots in {} pictures, not to be judged {:.3}%", share(sum(&|one| one.equal)), share(sum(&|one| one.less)), share(sum(&|one| one.finer)), sum(&|one| one.under), many(&|one| one.under > 0), sum(&|one| one.other), many(&|one| one.other > 0), share(sum(&|one| one.strange)));
    println!("    painted wrongly: {} dots; the mouse pointer not found in {} pictures, another one in {}", sum(&|one| one.stale), many(&|one| one.pointer == Pointed::Missed), many(&|one| one.pointer == Pointed::Other));
    let off = |one: &Verdict| one.less + one.under + one.other + one.strange;
    let mut worst: Vec<&Verdict> = all.iter().filter(|one| off(one) > 0).collect();
    worst.sort_by_key(|one| std::cmp::Reverse(off(one)));
    if !worst.is_empty() {
        println!("    least sharp: {}", worst.iter().take(MOST_TOLD).map(|one| format!("{} ms {} dots", one.now, off(one))).collect::<Vec<_>>().join(", "));
    }
    let mut later = Vec::new();
    let mut ends: Vec<u64> = all.iter().map(|one| one.since).collect();
    ends.dedup();
    for after in LATER {
        let shown = |since: u64, next: u64| all.iter().rfind(|one| one.since == since && one.now <= since + after).filter(|_| since + after < next);
        let some: Vec<&Verdict> = ends.iter().enumerate().filter_map(|(n, &since)| shown(since, ends.get(n + 1).copied().unwrap_or(u64::MAX))).collect();
        if !some.is_empty() {
            let mean = some.iter().map(|one| off(one)).sum::<usize>() as f64 * 100.0 / (some.len() * DOTS) as f64;
            let worst = some.iter().map(|one| off(one)).max().unwrap_or(0) as f64 * 100.0 / DOTS as f64;
            later.push(format!("{after} ms: {mean:.2}% (worst {worst:.2}%, {} times)", some.len()));
        }
    }
    println!("    not as sharp as undisturbed, after the last disturbance: {}", later.join(", "));
}

fn stretches(unsaid: &[(u64, usize)]) -> String {
    let mut all: Vec<(u64, u64, usize)> = Vec::new();
    for &(now, dots) in unsaid {
        match all.last_mut() {
            Some(last) if last.2 == dots => last.1 = now,
            _ => all.push((now, now, dots)),
        }
    }
    all.iter().take(24).map(|(from, to, dots)| format!("{dots} at {from} to {to}")).collect::<Vec<_>>().join(", ")
}

fn told(all: Vec<(String, u64)>, most: usize) -> String {
    let mut sums: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for (name, many) in all {
        let sum = sums.entry(name).or_default();
        (sum.0, sum.1) = (sum.0 + 1, sum.1 + many);
    }
    let mut sums: Vec<(String, (u64, u64))> = sums.into_iter().collect();
    sums.sort_by_key(|one| std::cmp::Reverse(one.1 .1));
    let more = if sums.len() > most { format!(" and {} more", sums.len() - most) } else { String::new() };
    sums.iter().take(most).map(|(name, (kinds, many))| if *kinds > 1 { format!("{name} ({kinds} different) x{many}") } else { format!("{name} x{many}") }).collect::<Vec<_>>().join(", ") + &more
}

fn place(game: &Game, name: &str) -> Result<PathBuf, String> {
    let folder = game.out.join("sharp");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    Ok(folder.join(name.replace(|c: char| !c.is_alphanumeric(), "_")))
}

fn ear(game: &Game, args: &Args, name: &str) -> Result<Ear, String> {
    let clock = Instant::now();
    let mut sharp = Sharp::new(&game.path(""))?;
    println!("{NAME}: ready in {:.0} ms", clock.elapsed().as_secs_f64() * 1000.0);
    sharp.tally = Some(Tally::default());
    Ok(Ear {
        sharp,
        plain: Vec::new(),
        last: Default::default(),
        screen: Screen::of(0x13, 0),
        page: 0,
        pending: 0,
        second: a_second(),
        from: 0,
        every: args.number("every")?,
        at: numbers(args.after("at"))?,
        next: args.number("every")?.unwrap_or(u64::MAX / 2),
        out: place(game, name)?,
        proof: Proof::default(),
        kept: Vec::new(),
        saves: args.number("saves")?,
        folder: game.path(""),
        reel: args.after("keep").map(|_| Reel::default()),
    })
}

fn course(args: &Args) -> Result<Course, String> {
    let plant = args.after("plant").map(str::to_string);
    if plant.as_deref().is_some_and(|name| !PLANTS.contains(&name)) {
        return Err(format!("--plant: one of {}", PLANTS.join(", ")));
    }
    let [late, click, saves, anew, turns, flips] = ["late", "click", "saves", "anew", "turns", "flips"].map(|name| args.number(name));
    let file = |name: &str| args.after(name).map(PathBuf::from);
    Ok(Course { late: late?, click: click?, saves: saves?, anew: anew?, turns: turns?, flips: flips?, at: numbers(args.after("at"))?, learn: file("learn"), judged: file("judge"), plant, bare: args.has("bare"), paced: args.has("paced"), free: args.has("free") })
}

fn again(path: &str, ear: &mut Ear, clicks: &[u64]) -> Result<(), String> {
    let mut reel = Reel::open(std::fs::read(path).map_err(|e| format!("{path}: {e}"))?);
    let last = ear.at.iter().chain(clicks).max().copied().filter(|_| ear.every.is_none());
    while let Some((item, ground)) = reel.next() {
        match item {
            Item::Word(word) => {
                ear.said(&word, ground);
                word.draw(ground);
            }
            Item::Grab(area, px) => ear.grabbed(&area, &px),
            Item::Frame { now, plain, colours, screen, page } => {
                (ear.screen, ear.page) = (screen, page);
                ear.frame(plain, colours, now, None);
                if clicks.contains(&now) && screen.kind == Kind::Bytes {
                    clicked(ear, ground, now)?;
                }
                if last.is_some_and(|last| now >= last) {
                    break;
                }
            }
        }
    }
    Ok(())
}

pub fn show(args: &[String]) -> Result<bool, String> {
    let args = Args::read(args.get(1..).unwrap_or_default(), &VALUED, &FLAGS)?;
    let game = Game::open(args.need(0, HOW)?)?;
    let mut good = true;
    for path in args.after("reel").into_iter().flat_map(|all| all.split(',')) {
        let name = Path::new(path).file_stem().map_or_else(String::new, |name| name.to_string_lossy().to_string());
        let mut ear = ear(&game, &args, &name)?;
        let clock = Instant::now();
        again(path, &mut ear, &numbers(args.after("click"))?)?;
        tell(&name, &ear, clock.elapsed().as_secs_f64());
        good &= ear.proof.unlike == 0 && ear.proof.parted == 0;
    }
    if args.after("reel").is_some() {
        return Ok(good);
    }
    let statements = statements(&game)?;
    for play in plays(&game, &args)? {
        if args.has("live") {
            let clock = Instant::now();
            let made = real(&game, &play, &Rc::new(crate::stated::statements(&game)?), &course(&args)?, &place(&game, &play.name)?)?;
            tell_real(&play.name, &made, clock.elapsed().as_secs_f64());
            good &= made.verdicts.iter().all(|one| one.other + one.stale == 0 && one.pointer != Pointed::Other) || !made.planted.is_empty();
            good &= made.planted.iter().all(|one| one.2);
            continue;
        }
        let ear = ear(&game, &args, &play.name)?;
        EAR.with(|place| *place.borrow_mut() = Some(ear));
        let clock = Instant::now();
        let trace = shadow(&game, &play, &statements, None, None);
        let mut ear = EAR.with(|place| place.borrow_mut().take()).ok_or("the listener is gone")?;
        let trace = trace?;
        tell(&play.name, &ear, clock.elapsed().as_secs_f64());
        let wrong: u64 = trace.tally.iter().map(|tally| tally.wrong).sum();
        println!("  the statements beside it: {} calls, {wrong} unlike", trace.calls.len());
        if let (Some(reel), Some(folder)) = (ear.reel.take(), args.after("keep")) {
            let path = Path::new(folder).join(format!("{}.reel", play.name.replace(|c: char| !c.is_alphanumeric(), "_")));
            std::fs::write(&path, reel.into_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        good &= ear.proof.unlike == 0 && ear.proof.strange == 0 && ear.proof.parted == 0;
    }
    Ok(good)
}
