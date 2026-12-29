use crate::config::{Action, Spec};
use crate::controls::{Said, Shared, SHOWN_MS};
use crate::times;
use session::{Ask, Canvas, Change, Place, Put, Regs, Take, World, CS, EIP, FRAME_MS};
use std::rc::Rc;

const FINE: u64 = 1000;
const SHORT: u64 = 20;
const LAST_PART: u64 = 1000;
const FRAME: u64 = FRAME_MS * FINE;
const GONE_MS: u64 = 500;
const ROOM: usize = 26;
const EXACT: usize = 8;
const TURNING: [(usize, usize); 2] = [(0, 2), (EXACT + 8, 3)];
const NOTHING: u8 = 0x90;

#[derive(Clone, Copy, Default, PartialEq)]
enum Wait {
    #[default]
    No,
    Idle,
    Exact,
}

#[derive(Default)]
struct State {
    which: usize,
    due: Option<u64>,
    began: u64,
    wait: Wait,
    room: Option<usize>,
    cycles: Option<u32>,
    ends: u64,
    passed: u64,
    shown: u64,
    steps: u64,
    late: u64,
    longest: u64,
}

pub struct Pace {
    spec: Spec,
    shared: Rc<Shared>,
    state: State,
}

fn loops(turns: u32, back: (u32, u32)) -> [u8; ROOM] {
    let mut code = [0xEB, 0xFE, 0xEA, 0, 0, 0, 0, NOTHING, 0x66, 0x51, 0x66, 0xB9, 0, 0, 0, 0, 0x67, 0xE2, 0xFD, 0x66, 0x59, 0xEA, 0, 0, 0, 0];
    code[EXACT + 4..EXACT + 8].copy_from_slice(&turns.to_le_bytes());
    for at in [3, EXACT + 14] {
        code[at..at + 2].copy_from_slice(&(back.1 as u16).to_le_bytes());
        code[at + 2..at + 4].copy_from_slice(&(back.0 as u16).to_le_bytes());
    }
    code
}

fn fine(w: &World, cycles: u32) -> u64 {
    w.pulse.0 as u64 * FINE + w.pulse.1 as u64 * FINE / cycles as u64
}

impl Pace {
    fn said(&self, w: &World) -> Option<Said> {
        (self.step().is_none() && w.clock < self.state.shown).then(|| (4, self.label()))
    }

    pub fn new(spec: Spec, shared: Rc<Shared>) -> Self {
        let Action::Pace { first, .. } = &spec.action else { unreachable!() };
        let state = State { which: *first, ..State::default() };
        shared.flags[&spec.name].on.set(spec.on);
        Self { spec, shared, state }
    }

    fn rates(&self) -> &[f64] {
        let Action::Pace { rates, .. } = &self.spec.action else { unreachable!() };
        rates
    }

    fn fast(&self) -> u32 {
        let Action::Pace { cycles, .. } = &self.spec.action else { unreachable!() };
        *cycles
    }

    fn hurried(&self) -> u32 {
        let Action::Pace { cycles, hurry, .. } = &self.spec.action else { unreachable!() };
        cycles.saturating_mul(*hurry)
    }

    fn period(&self) -> u64 {
        (1000. * FINE as f64 / self.rates()[self.state.which]).round() as u64
    }

    fn set(&mut self, w: &World, which: usize) {
        let s = &mut self.state;
        (s.which, s.shown) = (which, w.clock + SHOWN_MS);
        (s.steps, s.late, s.longest) = (0, 0, 0);
    }

    fn slow_again(&mut self, w: &mut World) {
        if let Some(cycles) = self.state.cycles.take() {
            w.asks.push(Ask::Cycles(cycles));
        }
        self.state.due = None;
    }

    fn release(&self, w: &mut World) {
        if let Some(room) = self.state.room {
            for (at, bytes) in TURNING {
                w.put(room + at, &[NOTHING; 3][..bytes]);
            }
        }
    }

    fn label(&self) -> String {
        let Action::Pace { say, .. } = &self.spec.action else { unreachable!() };
        say.replace("{}", &format!("{:.1}", self.rates()[self.state.which]))
    }

    pub fn step(&self) -> Option<String> {
        let Action::Pace { rates, first, say, .. } = &self.spec.action else { return None };
        say.is_empty().then(|| times(rates[self.state.which] / rates[*first]))
    }
}

impl Change for Pace {
    fn name(&self) -> &str {
        &self.spec.name
    }

    fn places(&self) -> Vec<Place> {
        self.shared.places(&self.spec)
    }

    fn keep(&self, p: &mut Put) {
        let s = &self.state;
        p.number(self.shared.flags[self.name()].on.get());
        p.number(s.which as u64);
        p.option(s.due);
        p.number(s.began);
        p.number(s.wait as u64);
        p.option(s.room.map(|at| at as u64));
        p.option(s.cycles.map(u64::from));
        p.list([s.passed, s.shown, s.steps, s.late, s.longest]);
        p.number(self.shared.typed.get());
    }

    fn restore(&mut self, p: &mut Take) -> Result<(), String> {
        self.shared.flags[self.name()].on.set(p.flag()?);
        let which: usize = p.small()?;
        let mut s = State {
            which: which.min(self.rates().len() - 1),
            due: p.option()?,
            began: p.number()?,
            wait: [Wait::No, Wait::Idle, Wait::Exact][p.small::<usize>()?.min(2)],
            room: p.option()?.map(|at| at as usize),
            cycles: p.option()?.map(|n| n as u32),
            ..State::default()
        };
        if let [passed, shown, steps, late, longest] = p.list()?[..] {
            (s.passed, s.shown, s.steps, s.late, s.longest) = (passed, shown, steps, late, longest);
        }
        self.shared.typed.set(if p.is_empty() { 0 } else { p.number()? });
        self.state = s;
        Ok(())
    }

    fn switched(&mut self, w: &mut World, on: bool) {
        self.shared.flags[self.name()].on.set(on);
        if !on {
            self.slow_again(w);
            self.release(w);
        }
        self.state.shown = 0;
        self.shared.say(self.name(), None);
    }

    fn key(&mut self, w: &mut World, name: &str, down: bool, repeat: bool) -> bool {
        let Action::Pace { slower, faster, .. } = &self.spec.action else { return false };
        let up = faster.0 == name;
        if !down || !up && slower.0 != name || self.shared.is_typed(w, name) || self.shared.page_open(self.name()) || !self.shared.fields.matches(w, &self.spec.when) {
            return false;
        }
        if !repeat {
            let which = if up { (self.state.which + 1).min(self.rates().len() - 1) } else { self.state.which.saturating_sub(1) };
            self.set(w, which);
        }
        true
    }

    fn choices(&self) -> (Vec<String>, usize) {
        let Action::Pace { each, first, .. } = &self.spec.action else { unreachable!() };
        let label = |(which, rate): (usize, &f64)| {
            let text = each.as_deref().unwrap_or("{}").replace("{}", &format!("{rate:.1}"));
            if which == *first { format!("{text}  (default)") } else { text }
        };
        (self.rates().iter().enumerate().map(label).collect(), self.state.which)
    }

    fn choose(&mut self, w: &mut World, which: usize) {
        if which < self.rates().len() {
            self.set(w, which);
        }
    }

    fn tick(&mut self, w: &mut World) {
        self.shared.say(self.name(), self.said(w));
        let Some((slow, cycles)) = self.state.cycles.zip(w.cycles) else { return };
        self.state.ends = fine(w, cycles) + FRAME;
        if self.state.wait == Wait::Idle {
            let last = self.state.due.is_none_or(|due| due < fine(w, cycles) + FRAME);
            w.asks.push(Ask::Cycles(if last { self.fast() } else { slow }));
            if last {
                self.release(w);
            }
        } else if self.state.wait == Wait::No && w.now > self.state.passed + GONE_MS {
            self.slow_again(w);
        }
    }

    fn at(&mut self, which: usize, w: &mut World, regs: &mut Regs) {
        if self.shared.typing_at(&self.spec, which, w) {
            return;
        }
        if which > 0 {
            if self.state.cycles.is_some() && w.cycles == Some(self.fast()) {
                w.asks.push(Ask::Cycles(self.hurried()));
            }
            return;
        }
        let back = std::mem::take(&mut self.state.wait) != Wait::No;
        if w.leaving() {
            return;
        }
        let Some(cycles) = w.cycles else { return };
        let (now, period) = (fine(w, cycles), self.period());
        self.state.passed = w.now;
        let hurried = cycles != self.fast() && cycles == self.hurried() && self.state.cycles.is_some();
        if hurried {
            w.asks.push(Ask::Cycles(self.fast()));
        } else if cycles != self.fast() {
            if self.state.cycles.is_none() {
                self.state.cycles = Some(cycles);
            }
            w.asks.push(Ask::Cycles(self.fast()));
            self.state.due = None;
            return;
        }
        if !back && self.state.due.is_some() {
            self.state.steps += 1;
            self.state.longest = self.state.longest.max(now.saturating_sub(self.state.began));
        }
        let left = self.state.due.map_or(0, |due| due.min(now + period).saturating_sub(now));
        if left > SHORT {
            self.state.room = self.state.room.or_else(|| w.own_room(ROOM));
            if let Some(room) = self.state.room {
                let part = if left > 2 * LAST_PART { left - LAST_PART } else { left };
                w.put(room, &loops((part * cycles as u64 / FINE) as u32, (regs[CS], regs[EIP])));
                let idle = left > FRAME || hurried && now + left > self.state.ends;
                let (wait, at) = if idle { (Wait::Idle, room) } else { (Wait::Exact, room + EXACT) };
                (regs[CS], regs[EIP]) = ((at / 16) as u32, (at % 16) as u32);
                self.state.wait = wait;
                return;
            }
        }
        if !back && self.state.due.is_some() {
            self.state.late += 1;
        }
        self.state.began = now;
        self.state.due = Some(self.state.due.filter(|due| now < due + period).unwrap_or(now) + period);
    }

    fn inside(&self) -> bool {
        self.state.wait != Wait::No
    }

    fn left(&mut self) {
        self.state.room = None;
    }

    fn paint(&self, w: &World, canvas: &mut Canvas) {
        self.shared.note(canvas, self.said(w));
    }

    fn told(&self) -> String {
        let s = &self.state;
        format!("{}, {} steps, {} late, the longest {:.1} ms of {:.1}", self.step().unwrap_or_else(|| self.label()), s.steps, s.late, s.longest as f64 / FINE as f64, self.period() as f64 / FINE as f64)
    }
}
