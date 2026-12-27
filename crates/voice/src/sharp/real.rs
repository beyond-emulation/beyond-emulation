use super::judge::{Judge, Kind, Known, Verdict};
use super::seek::Told;
use super::show::beside;
use super::NAME;
use crate::live::clear::{Clear, Switch};
use crate::live::{Live, NAME as VOICE};
use crate::plays::{Driver, Play};
use crate::stated::Statement;
use game::{keep_picture, Game};
use session::{Picture, Session};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

const USUAL_SPEED: u64 = 3000;
const MOST_FAULTS: usize = 6;
const FRAME: Duration = Duration::from_millis(10);
const TIMED: u64 = 2000;
#[cfg(windows)]
const TIME_CRITICAL: i32 = 15;
const MARK: u32 = 0xFF_00FF;
const PALE: u32 = 0xFF_8000;
const STRANGE: u32 = 0x00_FF00;

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThread() -> isize;
    fn SetThreadPriority(thread: isize, priority: i32) -> i32;
}

#[cfg(windows)]
fn as_the_player() {
    unsafe { SetThreadPriority(GetCurrentThread(), TIME_CRITICAL) };
}

#[cfg(not(windows))]
fn as_the_player() {}

#[derive(Default)]
pub struct Course {
    pub late: Option<u64>,
    pub click: Option<u64>,
    pub saves: Option<u64>,
    pub anew: Option<u64>,
    pub turns: Option<u64>,
    pub flips: Option<u64>,
    pub at: Vec<u64>,
    pub learn: Option<PathBuf>,
    pub judged: Option<PathBuf>,
    pub plant: Option<String>,
    pub bare: bool,
    pub paced: bool,
    pub free: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Timed {
    pub after: u64,
    pub whole: f64,
    pub parts: [f64; 4],
}

#[derive(Default)]
pub struct Real {
    pub frames: u64,
    pub played: Vec<f64>,
    pub drawn: Vec<f64>,
    pub laid: Vec<f64>,
    pub kept: Vec<PathBuf>,
    pub told: String,
    pub switched: Vec<(u64, f64)>,
    pub found: Vec<Told>,
    pub saves: u64,
    pub moves: u64,
    pub changed: Vec<(u64, bool)>,
    pub verdicts: Vec<Verdict>,
    pub faults: Vec<String>,
    pub planted: Vec<(u64, usize, bool)>,
    pub learned: Option<(usize, usize, usize)>,
    pub timed: Vec<Timed>,
    pub looked: Vec<f64>,
}

struct Stand {
    session: Session,
    clear: Rc<Clear>,
    laid: Picture,
}

impl Stand {
    fn new(game: &Game, play: &Play, statements: &Rc<Vec<Statement>>, on: bool, waits: bool) -> Result<Stand, String> {
        let mut session = play.open(game, true)?;
        let speed = session.machine.cycles().map_or(USUAL_SPEED, u64::from);
        let live = Live::of(game, statements.clone(), speed)?;
        let clear = live.clear().ok_or("the game has no sharp picture")?;
        clear.waits.set(waits);
        session.add(Box::new(live), on)?;
        session.add(Box::new(Switch(clear.clone())), false)?;
        Ok(Stand { session, clear, laid: Picture::default() })
    }

    fn turn(&mut self, on: bool) -> Result<(), String> {
        for name in if on { [VOICE, NAME] } else { [NAME, VOICE] } {
            self.session.switch(name, on)?;
        }
        Ok(())
    }

    fn is_on(&self, name: &str) -> bool {
        self.session.switches().iter().any(|switch| switch.0 == name && switch.1)
    }

    fn judge(&self, see: impl FnOnce(&mut Judge)) {
        if let Some(judge) = &mut *self.clear.judge.borrow_mut() {
            see(judge);
        }
    }

    fn since(&self, now: u64) {
        self.judge(|judge| judge.since = now);
    }

    fn picture(&mut self, scale: usize) -> Picture {
        let mut picture = Picture::default();
        self.session.picture((scale, scale), &mut picture);
        picture
    }
}

fn ms(clock: Instant) -> f64 {
    clock.elapsed().as_secs_f64() * 1000.0
}

fn marked(plain: &Picture, sharp: &Picture, kinds: &[Kind]) -> Picture {
    let mut both = beside(plain, sharp);
    let (zoom, wide) = (sharp.width / plain.width.max(1), both.width);
    for (at, kind) in kinds.iter().enumerate() {
        let colour = match kind {
            Kind::Other => MARK,
            Kind::Less => PALE,
            Kind::Strange => STRANGE,
            _ => continue,
        };
        let first = at / plain.width * zoom * wide + at % plain.width * zoom;
        (0..zoom).for_each(|row| both.pixels[first + row * wide..][..zoom].fill(colour));
    }
    both
}

pub fn real(game: &Game, play: &Play, statements: &Rc<Vec<Statement>>, course: &Course, out: &Path) -> Result<Real, String> {
    let waits = !course.free && !course.paced;
    if course.paced {
        as_the_player();
    }
    let mut stand = Stand::new(game, play, statements, course.click.is_none(), waits)?;
    let (mut driver, mut real, began) = (Driver::new(play)?, Real::default(), stand.session.now());
    let mut judge = match (&course.learn, &course.judged) {
        (Some(_), _) => Some(Judge::learner()),
        (None, Some(path)) => Some(Judge::of(Known::from_bytes(&game::read(path)?)?)),
        _ => None,
    };
    judge.iter_mut().for_each(|judge| judge.plant = course.plant.clone());
    stand.clear.judge.replace(judge);
    stand.since(began);
    let (mut is_begun, mut clicked) = (false, (Instant::now(), 0));
    while driver.drive(&mut stand.session)? {
        let now = stand.session.now() - began;
        if course.paced && is_begun {
            let due = clicked.0 + FRAME * (real.frames - clicked.1) as u32;
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
        }
        let (frame, mut parts) = (Instant::now(), [0.0; 4]);
        stand.judge(|judge| judge.now = now + began);
        if !is_begun && course.click.or(course.late).is_none_or(|at| now >= at) {
            (is_begun, clicked) = (true, (frame, real.frames));
            let clock = Instant::now();
            stand.turn(true)?;
            parts[0] = ms(clock);
            real.switched.push((now + began, parts[0]));
            if course.click.is_some() {
                stand.since(now + began);
            }
        }
        let was_looking = stand.clear.is_looking() || real.switched.len() == 1 && real.looked.is_empty();
        let clock = Instant::now();
        stand.session.advance()?;
        parts[1] = ms(clock);
        real.played.push(parts[1]);
        real.frames += 1;
        let clock = Instant::now();
        let before = real.verdicts.len();
        let finer = stand.session.finer();
        if finer > 1 {
            parts[2] = ms(clock);
            real.drawn.push(parts[2]);
            if !course.bare {
                let clock = Instant::now();
                stand.session.picture((finer, finer), &mut stand.laid);
                parts[3] = ms(clock);
                real.laid.push(parts[3]);
            }
        }
        if course.paced && is_begun && now <= real.switched[0].0 - began + TIMED {
            real.timed.push(Timed { after: now + began - real.switched[0].0, whole: ms(frame), parts });
        }
        if is_begun && was_looking && !stand.clear.is_looking() {
            real.looked.push(ms(clicked.0));
        }
        real.found.append(&mut stand.clear.found());
        let now = stand.session.now() - began;
        stand.judge(|judge| real.verdicts.append(&mut judge.all));
        if course.at.contains(&now) {
            let (sharp, plain) = (stand.picture(finer), stand.session.dots());
            let path = PathBuf::from(format!("{}-live-{:06}.png", out.display(), now + began));
            keep_picture(&path, &beside(&plain, &sharp))?;
            real.kept.push(path);
            if let Some(judge) = stand.clear.judge.borrow().as_ref().filter(|judge| !judge.learns) {
                let path = PathBuf::from(format!("{}-judged-{:06}.png", out.display(), now + began));
                keep_picture(&path, &marked(&plain, &sharp, &judge.kinds))?;
                real.kept.push(path);
            }
        }
        if real.verdicts[before..].iter().any(|one| one.other > 0) && real.faults.len() < MOST_FAULTS && course.plant.is_none() {
            let (sharp, plain) = (stand.picture(finer), stand.session.dots());
            let path = PathBuf::from(format!("{}-fault-{:06}.png", out.display(), now + began));
            let judge = stand.clear.judge.borrow();
            let kinds = judge.as_ref().map_or(&[][..], |judge| &judge.kinds);
            keep_picture(&path, &marked(&plain, &sharp, kinds))?;
            let told = kinds.iter().position(|kind| *kind == Kind::Other).and_then(|at| stand.clear.told_dot(at)).unwrap_or_default();
            real.faults.push(format!("at {} ms: {told}", now + began));
        }
        let every = |every: Option<u64>| every.is_some_and(|every| real.frames % every.max(1) == 0);
        if every(course.saves) {
            let moment = stand.session.save()?;
            real.saves += 1;
            let is_new = course.anew.is_some_and(|which| real.saves % which.max(1) == 0);
            if is_new {
                let judge = stand.clear.judge.take();
                stand.session.park()?;
                stand = Stand::new(game, play, statements, true, waits)?;
                stand.clear.judge.replace(judge);
                real.moves += 1;
            }
            stand.session.load(&moment)?;
            if stand.session.save()?.session != moment.session {
                real.changed.push((now + began, is_new));
            }
            stand.judge(Judge::anew);
            stand.since(now + began);
        }
        if is_begun && every(course.turns) {
            let on = !stand.is_on(VOICE);
            let clock = Instant::now();
            stand.turn(on)?;
            if on {
                real.switched.push((now + began, ms(clock)));
                stand.since(now + began);
            }
        }
        if is_begun && every(course.flips) && stand.is_on(VOICE) {
            let on = !stand.is_on(NAME);
            stand.session.switch(NAME, on)?;
            if on {
                stand.since(now + began);
            }
        }
    }
    let passed: u64 = stand.session.passed().iter().map(|one| one.1).sum();
    real.told = format!("{VOICE}: {}; {passed} calls of old routines watched", stand.session.told().join("; "));
    if let Some(judge) = stand.clear.judge.take() {
        real.planted.clone_from(&judge.planted);
        let known = judge.known();
        real.learned = Some(known.sizes());
        if let Some(path) = &course.learn {
            std::fs::write(path, known.into_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(real)
}
