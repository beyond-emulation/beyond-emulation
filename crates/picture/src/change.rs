use crate::between::Between;
use crate::fine::{Brush, Shapes, Size};
use crate::laid::{colour, full, Laid};
use crate::live::View;
use crate::plan::{Plan, FILE};
use crate::scene::{Linear, Scene, TOP};
use crate::side::REACH;
use crate::stage::{is_joined, Job, Maker, Stage, Step, Top};
use game::{Game, Offered};
use machine::Regs;
use session::{Change, Picture, Place, Put, Session, Take, World};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const SHARP: &str = "Sharp picture";
pub const SMOOTH: &str = "Smooth motion";
pub const TIMES: usize = 4;
const LINES: usize = 4;
const HANDS: usize = 4;
const COLOURS: usize = 256;
const PATIENT: u64 = 100;

pub struct Watcher {
    pub stage: Arc<Stage>,
    pub view: Arc<View>,
    worker: Option<JoinHandle<()>>,
    on: [bool; 2],
    heard: [bool; 2],
    ticks: u64,
    asked: Option<u64>,
    number: u64,
    step: Option<Arc<Step>>,
    world: Vec<u8>,
    done: Vec<u8>,
    was: Vec<u8>,
    spare: Vec<Vec<u8>>,
    plain: Picture,
    fine: Picture,
    shows: bool,
}

type Both = Arc<Mutex<Watcher>>;

fn in_planes(at: usize) -> usize {
    ((at & !3) << 2) + (at & 3)
}

struct Switch {
    both: Both,
    which: usize,
    plain: Picture,
    fine: Picture,
    shows: bool,
}

#[derive(Default)]
pub struct Table {
    shapes: Shapes,
    brushes: Vec<Brush>,
    laid: Laid,
}

impl Table {
    pub fn paint(&mut self, plan: &Plan, scene: &Scene, colours: &[[u8; 3]], tops: &[&Top], times: usize, pixels: &mut Vec<u32>) {
        let size = Size { width: plan.dots.0 * times, height: plan.dots.1 * times, lines: LINES };
        let colours: Vec<[u8; 3]> = colours.iter().map(|one| full(*one)).collect();
        self.brushes.resize_with(HANDS, Brush::default);
        pixels.clear();
        pixels.resize(size.width * size.height, 0);
        self.shapes.take(scene, plan, size);
        for inner in tops.iter().filter_map(|top| top.inner.as_ref()) {
            self.shapes.lay(inner, plan, size);
        }
        let rows = plan.ground_rows[0] * times..(plan.ground_rows[1] + 1) * times;
        let part = rows.len().div_ceil(HANDS);
        let (shapes, whole) = (&self.shapes, &colours);
        std::thread::scope(|scope| {
            let bands = pixels[rows.start * size.width..rows.end * size.width].chunks_mut(part * size.width);
            for ((which, into), brush) in bands.enumerate().zip(&mut self.brushes) {
                let from = rows.start + which * part;
                scope.spawn(move || brush.draw(shapes, size, whole, plan.ground_colour, from..from + into.len() / size.width, into));
            }
        });
        self.laid.plain(tops, &colours, plan.dots, times);
        self.laid.over(pixels);
    }
}

fn work(stage: Arc<Stage>) {
    let (mut maker, mut scene, mut table) = (Maker::default(), Scene::default(), Table::default());
    let mut state = stage.state();
    while !state.closed {
        let job = state.job.take();
        if job.is_none() && (state.seen == state.looks || !state.sharp || state.top.is_none()) {
            state = stage.wait(state, Duration::from_millis(200));
            continue;
        }
        state.busy = true;
        let age = state.age;
        if let Some(job) = job {
            let colours = Some(state.colours.clone()).filter(|colours| state.sharp && colours.len() == COLOURS);
            drop(state);
            let made = maker.top(&stage, &job, colours.as_deref().map(|colours| &**colours), &mut scene);
            state = stage.state();
            state.count.made += 1;
            let top = match made {
                Ok(top) => Some(Arc::new(top)),
                Err(why) => {
                    state.count.failed += 1;
                    state.count.why = why;
                    None
                }
            };
            if state.age == age {
                if let Some(top) = &top {
                    let _ = job.step.top.set(top.clone());
                }
                state.top = top;
                state.looks += 1;
                stage.wake();
            }
        }
        let looks = state.looks;
        let (colours, top, over, sharp) = (state.colours.clone(), state.top.clone(), state.over.clone(), state.sharp);
        if let Some(top) = top.filter(|_| sharp && colours.len() == COLOURS) {
            drop(state);
            let tops: Vec<&Top> = [Some(&top), over.as_ref()].into_iter().flatten().map(|top| &**top).collect();
            let mut pixels = Vec::new();
            table.paint(&stage.plan, &scene, &colours, &tops, TIMES, &mut pixels);
            state = stage.state();
            if state.age == age {
                state.drawn = Some(pixels);
            }
        }
        state.seen = looks;
        state.busy = false;
        stage.wake();
    }
}

impl Watcher {
    fn new(plan: Plan) -> Watcher {
        let stage = Arc::new(Stage::new(plan));
        Watcher {
            view: Arc::new(View::new(stage.clone())),
            stage,
            worker: None,
            on: [false; 2],
            heard: [false; 2],
            ticks: 0,
            asked: None,
            number: 0,
            step: None,
            world: Vec::new(),
            done: Vec::new(),
            was: Vec::new(),
            spare: Vec::new(),
            plain: Picture::default(),
            fine: Picture::default(),
            shows: false,
        }
    }

    fn duty(&self) -> usize {
        if self.on[0] { 0 } else { 1 }
    }

    fn turn(&mut self, which: usize, on: bool) {
        let mut both = self.on;
        both[which] = on;
        self.heard = [false; 2];
        self.set(both);
    }

    fn hear(&mut self, which: usize) {
        if self.heard[which] {
            let both = std::mem::take(&mut self.heard);
            if both != self.on {
                self.set(both);
            }
        }
        self.heard[which] = true;
    }

    fn is_wanted(&self) -> bool {
        self.on.contains(&true) && self.asked.is_some_and(|asked| self.ticks < asked + PATIENT)
    }

    fn set(&mut self, on: [bool; 2]) {
        self.on = on;
        let mut state = self.stage.state();
        (state.sharp, state.smooth) = (self.on[0], self.on[1]);
        state.looks += 1;
        drop(state);
        self.stage.wake();
        if self.on.contains(&true) && self.worker.is_none() {
            let stage = self.stage.clone();
            let work = move || while catch_unwind(AssertUnwindSafe(|| work(stage.clone()))).is_err() {
                let mut state = stage.state();
                (state.busy, state.seen) = (false, state.looks);
                state.count.failed += 1;
                stage.wake();
            };
            self.worker = std::thread::Builder::new().name("picture".into()).spawn(work).ok();
        }
        if !self.on.contains(&true) {
            self.forget();
        }
    }

    fn forget(&mut self) {
        let mut state = self.stage.state();
        state.forget();
        drop(state);
        self.step = None;
        self.shows = false;
        for buffer in [&mut self.world, &mut self.done, &mut self.was] {
            buffer.clear();
        }
        self.fine.pixels.clear();
    }

    fn time(world: &World) -> f64 {
        let part = world.cycles.filter(|&cycles| cycles > 0).map_or(0.0, |cycles| world.pulse.1 as f64 / cycles as f64);
        world.pulse.0 as f64 + part.clamp(0.0, 1.0)
    }

    fn buffer(&self, world: &World) -> Option<Vec<u8>> {
        let plan = &self.stage.plan;
        let at = (world.word(world.find(&plan.picture)?) as usize) << 4;
        world.ram.get(at..at + plan.dots.0 * plan.dots.1).map(<[u8]>::to_vec)
    }

    fn begins(&mut self, world: &World, regs: &Regs) {
        let plan = &self.stage.plan;
        let Some(places) = Linear::new(plan, |place| world.find(place)) else { return };
        let between = if self.on[1] { Between::new(plan, |place| world.find(place)) } else { None };
        let time = Self::time(world);
        let took = self.step.as_ref().map_or(f64::MAX, |step| time - step.time);
        let mut ram = self.spare.pop().unwrap_or_default();
        ram.clear();
        ram.extend_from_slice(&world.ram[..REACH.min(world.ram.len())]);
        self.number += 1;
        let joined = self.step.as_ref().is_some_and(|before| is_joined(before, &ram, took, &between));
        let step = Arc::new(Step { number: self.number, time, took, joined, ram, regs: *regs, places, between, top: Default::default() });
        self.step = Some(step.clone());
        let old = self.stage.state().push(step);
        self.stage.wake();
        if let Some(step) = old.and_then(|step| Arc::try_unwrap(step).ok()) {
            self.spare.push(step.ram);
        }
    }

    fn at(&mut self, which: usize, world: &World, regs: &Regs) {
        match which {
            0 => self.begins(world, regs),
            1 => self.world = self.buffer(world).unwrap_or_default(),
            _ => {
                let Some(done) = self.buffer(world) else { return };
                let Some(step) = self.step.clone().filter(|_| self.world.len() == done.len()) else { return };
                self.was = std::mem::replace(&mut self.done, done.clone());
                let job = Job { step, world: std::mem::take(&mut self.world), done };
                self.stage.state().job = Some(job);
                self.stage.wake();
            }
        }
    }

    fn over(&self, screen: &[u8]) -> (bool, Option<Arc<Top>>) {
        let plan = &self.stage.plan;
        let size = plan.dots.0 * plan.dots.1;
        if self.done.len() != size || screen.len() != size {
            return (false, None);
        }
        let old: &[u8] = if self.was.len() == size { &self.was } else { &self.done };
        if screen == self.done || screen == old {
            return (true, None);
        }
        let marks: Vec<u8> = (0..size).map(|at| if screen[at] == self.done[at] || screen[at] == old[at] { 0 } else { TOP }).collect();
        let count = marks.iter().filter(|mark| **mark == TOP).count();
        let shown = count * 100 < size * plan.other;
        (shown, (shown && count > 0).then(|| Arc::new(Top { dots: screen.to_vec(), marks, inner: None })))
    }

    fn tick(&mut self, world: &World) {
        let plan = &self.stage.plan;
        let size = plan.dots.0 * plan.dots.1;
        let (time, real) = (Self::time(world), self.stage.real(Instant::now()));
        let colours = world.colours().unwrap_or_default();
        let memory = world.picture_memory();
        let screen: Vec<u8> = if memory.len() > in_planes(size) { (0..size).map(|at| memory[in_planes(at)]).collect() } else { Vec::new() };
        let (shown, over) = self.over(&screen);
        let mut state = self.stage.state();
        state.clock.tell(real, time);
        state.count.frames += 1;
        state.count.other += !shown as u64;
        if state.over != over || state.shown != shown || *state.colours != colours {
            (state.over, state.shown) = (over, shown);
            if *state.colours != colours {
                state.colours = Arc::new(colours);
            }
            state.looks += 1;
            self.stage.wake();
        }
        let drawn = state.drawn.take();
        self.shows = self.on[0] && shown && (drawn.is_some() || self.shows);
        if let Some(pixels) = drawn {
            self.fine = Picture { width: plan.dots.0 * TIMES, height: plan.dots.1 * TIMES, pixels };
        }
        if self.shows {
            let colours: Vec<u32> = state.colours.iter().map(|one| colour(full(*one))).collect();
            drop(state);
            (self.plain.width, self.plain.height) = plan.dots;
            self.plain.pixels.clear();
            self.plain.pixels.extend(screen.iter().map(|dot| colours.get(*dot as usize).copied().unwrap_or(0)));
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.view.close();
        self.stage.state().closed = true;
        self.stage.wake();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Switch {
    fn both(&self) -> std::sync::MutexGuard<'_, Watcher> {
        self.both.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn ask(&self) {
        self.both().stage.ask();
    }
}

impl Change for Switch {
    fn name(&self) -> &str {
        [SHARP, SMOOTH][self.which]
    }

    fn keep(&self, _: &mut Put) {}

    fn restore(&mut self, _: &mut Take) -> Result<(), String> {
        self.both().forget();
        self.shows = false;
        Ok(())
    }

    fn places(&self) -> Vec<Place> {
        let both = self.both();
        let plan = &both.stage.plan;
        [&plan.from, &plan.world, &plan.done].map(Clone::clone).to_vec()
    }

    fn at(&mut self, which: usize, world: &mut World, regs: &mut Regs) {
        let mut both = self.both();
        if both.duty() == self.which && both.is_wanted() {
            both.at(which, world, regs);
        }
    }

    fn tick(&mut self, world: &mut World) {
        let both = self.both.clone();
        let mut both = both.lock().unwrap_or_else(|broken| broken.into_inner());
        both.hear(self.which);
        if both.duty() != self.which {
            return;
        }
        both.ticks += 1;
        if both.stage.was_asked() {
            both.asked = Some(both.ticks);
        }
        if !both.is_wanted() {
            if both.step.is_some() {
                both.forget();
            }
            self.shows = false;
            return;
        }
        both.tick(world);
        self.shows = both.shows;
        std::mem::swap(&mut self.plain, &mut both.plain);
        if !both.fine.pixels.is_empty() {
            std::mem::swap(&mut self.fine, &mut both.fine);
            both.fine.pixels.clear();
        }
    }

    fn picture(&self) -> Option<&Picture> {
        Some(&self.plain).filter(|_| self.shows)
    }

    fn finer(&self) -> Option<&Picture> {
        self.ask();
        Some(&self.fine).filter(|_| self.shows)
    }

    fn switched(&mut self, _: &mut World, on: bool) {
        self.both().turn(self.which, on);
        self.shows = false;
    }

    fn loaded(&mut self, _: &mut World, _: &str) {
        self.both().forget();
        self.shows = false;
    }

    fn told(&self) -> String {
        let both = self.both();
        let count = both.stage.state().count.told();
        format!("{count}; {}", both.view.told())
    }

    #[cfg(feature = "live")]
    fn live(&self) -> Option<Arc<dyn session::Live>> {
        self.ask();
        let both = self.both();
        let state = both.stage.state();
        (both.duty() == self.which && state.shown && state.top.is_some()).then(|| both.view.clone() as Arc<dyn session::Live>)
    }
}

pub fn watched(plan: Plan) -> (Vec<Box<dyn Change>>, Arc<View>) {
    let both = Watcher::new(plan);
    let view = both.view.clone();
    let both: Both = Arc::new(Mutex::new(both));
    let switch = |which: usize| Box::new(Switch { both: both.clone(), which, plain: Picture::default(), fine: Picture::default(), shows: false }) as Box<dyn Change>;
    (vec![switch(0), switch(1)], view)
}

pub fn found(session: &Session) -> Option<Arc<View>> {
    session.change::<Switch>(SHARP).map(|switch| switch.both().view.clone())
}

pub fn placed(session: &mut Session, game: &Game) -> Result<Arc<View>, String> {
    if let Some(view) = found(session) {
        return Ok(view);
    }
    let plan = Plan::read(game)?.ok_or_else(|| format!("{} has no {FILE}", game.name))?;
    let (changes, view) = watched(plan);
    for change in changes {
        session.add(change, false)?;
    }
    Ok(view)
}

pub fn changes(game: &Game) -> Result<Offered, String> {
    let Some(plan) = Plan::read(game)? else { return Ok(Vec::new()) };
    let on = plan.on;
    Ok(watched(plan).0.into_iter().map(|change| (change, on)).collect())
}
