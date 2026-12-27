use crate::between::Between;
use crate::fine::Point;
use crate::plan::Plan;
use crate::scene::{Eye, Linear, Scene, TOP, WORLD};
use crate::smooth::Shape;
use machine::Regs;
use std::collections::VecDeque;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

const SNAP: f64 = 45.0;
const PULL: f64 = 0.03;
const FADES: f64 = 0.998;
const LONGEST: f64 = 250.0;
const SPARE: f64 = 1.5;
const SLOWER: f64 = 2.0;
const QUICKER: f64 = 0.25;
const FAR: f64 = 8.0;
const KEPT: usize = 6;

pub struct Step {
    pub number: u64,
    pub time: f64,
    pub took: f64,
    pub joined: bool,
    pub ram: Vec<u8>,
    pub regs: Regs,
    pub places: Linear,
    pub between: Option<Between>,
    pub top: OnceLock<Arc<Top>>,
}

#[derive(Clone, PartialEq)]
pub struct Inner {
    pub rows: Range<usize>,
    pub shape: Shape,
    pub points: Vec<Point>,
}

#[derive(Clone, PartialEq)]
pub struct Top {
    pub dots: Vec<u8>,
    pub marks: Vec<u8>,
    pub inner: Option<Inner>,
}

impl Top {
    pub fn is_flat(&self, row: usize) -> bool {
        self.inner.as_ref().is_none_or(|inner| !inner.rows.contains(&row))
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Clock {
    ahead: f64,
    real: f64,
    last: f64,
    set: bool,
    still: bool,
    pub late: f64,
}

impl Clock {
    pub fn tell(&mut self, real: f64, game: f64) {
        self.still = self.set && game == self.last;
        if self.still {
            self.ahead += real - self.real;
            self.real = real;
            return;
        }
        (self.real, self.last) = (real, game);
        let off = real - game - self.ahead;
        if !self.set || off.abs() > SNAP {
            (self.ahead, self.set, self.late) = (real - game, true, 0.0);
            return;
        }
        self.late = (self.late * FADES).max(off);
        self.ahead += off * PULL;
    }

    pub fn game(&self, real: f64) -> f64 {
        if self.still { self.real - self.ahead } else { real - self.ahead }
    }
}

#[derive(Default, Clone)]
pub struct Count {
    pub made: u64,
    pub failed: u64,
    pub why: String,
    pub frames: u64,
    pub other: u64,
}

impl Count {
    pub fn told(&self) -> String {
        let why = if self.failed > 0 { format!(" ({} not: {})", self.failed, self.why) } else { String::new() };
        format!("{} pictures of the world taken apart{why}; {} of {} frames showed something else", self.made, self.other, self.frames)
    }
}

#[derive(Default)]
pub struct State {
    pub count: Count,
    pub steps: VecDeque<Arc<Step>>,
    pub delay: f64,
    pub top: Option<Arc<Top>>,
    pub over: Option<Arc<Top>>,
    pub colours: Arc<Vec<[u8; 3]>>,
    pub clock: Clock,
    pub looks: u64,
    pub seen: u64,
    pub busy: bool,
    pub age: u64,
    pub drawn: Option<Vec<u32>>,
    pub shown: bool,
    pub sharp: bool,
    pub smooth: bool,
    pub closed: bool,
    pub job: Option<Job>,
}

impl State {
    pub fn settled(&self) -> bool {
        self.job.is_none() && !self.busy && (!self.sharp || self.top.is_none() || self.seen == self.looks)
    }

    pub fn forget(&mut self) {
        *self = State {
            count: std::mem::take(&mut self.count),
            clock: self.clock,
            looks: self.looks + 1,
            age: self.age + 1,
            busy: self.busy,
            sharp: self.sharp,
            smooth: self.smooth,
            closed: self.closed,
            ..State::default()
        };
    }

    pub fn push(&mut self, step: Arc<Step>) -> Option<Arc<Step>> {
        self.steps.push_back(step);
        let longest = self.steps.iter().filter(|step| step.joined).map(|step| step.took).fold(0.0, f64::max);
        let wanted = longest + self.clock.late + SPARE;
        self.delay = if wanted > self.delay + FAR { wanted } else { self.delay + (wanted - self.delay).clamp(-QUICKER, SLOWER) };
        if self.steps.len() > KEPT { self.steps.pop_front() } else { None }
    }
}

pub struct Job {
    pub step: Arc<Step>,
    pub world: Vec<u8>,
    pub done: Vec<u8>,
}

pub struct Stage {
    pub plan: Plan,
    pub born: Instant,
    state: Mutex<State>,
    woken: Condvar,
    asked: AtomicBool,
}

#[derive(Clone)]
pub struct Moment {
    pub before: Option<Arc<Step>>,
    pub last: Arc<Step>,
    pub share: f64,
    pub top: Option<Arc<Top>>,
    pub late: f64,
    pub settled: bool,
}

impl Stage {
    pub fn new(plan: Plan) -> Stage {
        Stage { plan, born: Instant::now(), state: Mutex::default(), woken: Condvar::new(), asked: AtomicBool::new(false) }
    }

    pub fn ask(&self) {
        self.asked.store(true, Ordering::Relaxed);
    }

    pub fn was_asked(&self) -> bool {
        self.asked.swap(false, Ordering::Relaxed)
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    pub fn wake(&self) {
        self.woken.notify_all();
    }

    pub fn wait<'a>(&self, state: MutexGuard<'a, State>, most: Duration) -> MutexGuard<'a, State> {
        match self.woken.wait_timeout(state, most) {
            Ok((state, _)) => state,
            Err(broken) => broken.into_inner().0,
        }
    }

    pub fn real(&self, at: Instant) -> f64 {
        at.saturating_duration_since(self.born).as_secs_f64() * 1000.0
    }

    pub fn moment(&self, state: &State, when: f64) -> Option<Moment> {
        let top = |to: usize| state.steps.iter().take(to + 1).rev().find_map(|step| step.top.get().cloned()).or(state.top.clone());
        let whole = |at: usize, late: f64| Moment { before: None, last: state.steps[at].clone(), share: 1.0, top: top(at), late, settled: state.smooth };
        if !state.smooth {
            return state.steps.iter().rposition(|step| step.top.get().is_some()).map(|at| whole(at, 0.0));
        }
        let newest = state.steps.back()?;
        let now = state.clock.game(when) - state.delay;
        let Some(next) = state.steps.iter().position(|step| step.time > now) else {
            return Some(whole(state.steps.len() - 1, now - newest.time));
        };
        let last = &state.steps[next];
        if next == 0 || !last.joined {
            return Some(whole(next.saturating_sub(1), 0.0));
        }
        let share = (now - state.steps[next - 1].time) / last.took;
        Some(Moment { before: Some(state.steps[next - 1].clone()), last: last.clone(), share, top: top(next - 1), late: 0.0, settled: true })
    }
}

pub fn is_joined(before: &Step, ram: &[u8], took: f64, between: &Option<Between>) -> bool {
    took < LONGEST && between.as_ref().is_some_and(|between| between.fits(&before.ram, ram))
}

#[derive(Default)]
pub struct Maker {
    pub eye: Eye,
}

impl Maker {
    pub fn scene(&mut self, stage: &Stage, moment: &Moment, scene: &mut Scene) -> Result<(), String> {
        let last = &moment.last;
        self.eye.side.tables.clear();
        self.eye.take(&last.ram, &last.regs, &last.places);
        self.eye.side.settled = moment.settled;
        if let (Some(before), Some(between)) = (&moment.before, &last.between) {
            if moment.share < 1.0 {
                between.set(&mut self.eye.side, &before.ram, &last.ram, moment.share);
            }
        }
        self.eye.world(&stage.plan, scene)
    }

    pub fn top(&mut self, stage: &Stage, job: &Job, colours: Option<&[[u8; 3]]>, scene: &mut Scene) -> Result<Top, String> {
        self.eye.side.tables.clear();
        self.eye.take(&job.step.ram, &job.step.regs, &job.step.places);
        self.eye.look(&stage.plan, scene, false, None)?;
        let (width, _) = stage.plan.dots;
        let [first, last] = stage.plan.ground_rows;
        let inside = first * width..(last + 1) * width;
        let mut marks = std::mem::take(&mut scene.marks);
        for (at, mark) in marks.iter_mut().enumerate() {
            let laid = *mark == TOP || !inside.contains(&at) || job.world.get(at) != job.done.get(at);
            *mark = if laid { TOP } else { WORLD };
        }
        let inner = colours.map(|colours| {
            let shape = Shape::of(&job.done[inside.clone()], &marks[inside], (width, last + 1 - first), colours);
            let mut points = Vec::new();
            shape.spread(first as f32, &mut points);
            Inner { rows: first..last + 1, shape, points }
        });
        Ok(Top { dots: job.done.clone(), marks, inner })
    }
}
