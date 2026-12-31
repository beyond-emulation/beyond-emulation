use crate::config::{Action, Axis, Key, Levers, Spec, Stick};
use crate::controls::{Said, Shared, SHOWN_MS};
use session::{Canvas, Change, Place, Put, Regs, Take, World};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

const FULL: i32 = 2520;
const STICK_FULL: i32 = 1000;
const GRAIN: i64 = 1 << 20;
const WITH_SETS: u64 = 2;
const WITH_AIM: u64 = 4;
const NEARLY: f64 = 1e-6;
const ROUNDS: f64 = 0.99;
const FINEST: u32 = 8;
const NOTHING: i64 = -1;

#[derive(Clone, Copy, Default)]
struct Lever {
    level: i32,
    ours: bool,
    rest: i32,
    due: i32,
    aimed: i64,
    stays: bool,
}

#[derive(Default)]
struct State {
    fresh: BTreeSet<String>,
    sticks: BTreeMap<String, i32>,
    set: Option<usize>,
    levers: Vec<Lever>,
    shown: u64,
}

pub struct Axes {
    spec: Spec,
    sets: Vec<Levers>,
    stop: Vec<Key>,
    shared: Rc<Shared>,
    state: State,
}

pub fn button_name(button: usize) -> String {
    format!("button {button}")
}

fn each(steps: i32) -> i32 {
    if steps > 1 { (FULL + steps - 1) / steps } else { FULL }
}

fn moved(level: i32, target: i32, up: i32, down: i32) -> i32 {
    if level.signum() * target.signum() < 0 {
        return level.signum() * (level.abs() - (up + down).min(FULL)).max(0);
    }
    let sign = if level == 0 { target.signum() } else { level.signum() };
    let (level, target) = (level.abs(), target.abs());
    sign * if target > level { (level + up).min(target) } else { (level - down).max(target) }
}

impl Lever {
    fn shared(&mut self, axis: &Axis) -> i32 {
        if !axis.share {
            return self.level;
        }
        self.due -= self.level.abs();
        if self.due > 0 {
            return 0;
        }
        self.due += FULL;
        self.level.signum() * FULL
    }

    fn with_aim(&mut self, axis: &Axis, grains: i32) -> i32 {
        let whole = (self.aimed / GRAIN) as i32;
        if whole == 0 {
            return grains;
        }
        let all = (grains + whole).clamp(-axis.furthest(-1), axis.furthest(1));
        let most = axis.furthest(whole.signum()) as i64 * GRAIN;
        self.aimed = (self.aimed - (all - grains) as i64 * GRAIN).clamp(-most, most);
        all
    }
}

impl Axis {
    fn reach(&self, side: i32) -> &[i32] {
        if side < 0 { &self.least } else { &self.most }
    }

    pub fn count(&self, side: i32, furthest: Option<i32>) -> i32 {
        match self.reach(side)[..] {
            [first, full] => {
                let apart = (furthest.map_or(full, |far| far * side) - first).abs() as f64;
                ((apart + if side < 0 { ROUNDS } else { 0. }) / self.grain + NEARLY) as i32
            }
            ref steps => steps.len() as i32,
        }
    }

    fn grains(&self, level: i32) -> i32 {
        level.signum() * ((level.abs() * self.count(level.signum(), None) + FULL - 1) / FULL)
    }

    pub fn value(&self, grains: i32) -> i32 {
        let far = grains.unsigned_abs() as usize;
        match self.reach(grains)[..] {
            _ if far == 0 => 0,
            [first, full] => {
                let by = far as f64 * self.grain;
                first + (full - first).signum() * if grains < 0 { (by + NEARLY).floor() } else { (by - NEARLY).ceil() } as i32
            }
            ref steps => steps.get(far - 1).or(steps.last()).copied().unwrap_or(0),
        }
    }

    fn demand(&self, level: i32) -> i32 {
        self.value(self.grains(level))
    }

    fn furthest(&self, side: i32) -> i32 {
        self.count(side, self.far).max(self.count(side, None))
    }

    fn next(&self, was: Lever, target: i32, by_stick: bool) -> Lever {
        let (up, down) = (each(self.rise), each(self.fall));
        if !self.hold {
            let level = moved(was.level, target, if by_stick && !self.glide { FULL } else { up }, down);
            return Lever { level, rest: 0, due: if was.level == 0 { 0 } else { was.due }, ..was };
        }
        let sign = target.signum();
        if sign == 0 || sign == was.rest {
            return Lever { rest: sign, ..was };
        }
        let by = (if was.level * sign < 0 { down } else { up }) * target.abs() / FULL;
        let level = (was.level + sign * by.max(1)).clamp(if self.least.is_empty() { 0 } else { -FULL }, FULL);
        if was.level * level < 0 || level == 0 {
            return Lever { level: 0, rest: sign, ..was };
        }
        Lever { level, rest: 0, ..was }
    }
}

impl Axes {
    fn said(&self, w: &World) -> Option<Said> {
        let say = self.state.set.and_then(|set| self.sets[set].say.clone()).filter(|_| w.clock < self.state.shown)?;
        Some((3, say))
    }

    pub fn new(mut spec: Spec, shared: Rc<Shared>) -> Self {
        let Action::Axes { axis, sets, stop, .. } = &mut spec.action else { unreachable!() };
        let (axis, mut sets, stop) = (std::mem::take(axis), std::mem::take(sets), std::mem::take(stop));
        if !axis.is_empty() {
            sets.push(Levers { when: Vec::new(), axis, help: None, say: None });
        }
        shared.flags[&spec.name].on.set(spec.on);
        Self { spec, sets, stop, shared, state: State::default() }
    }

    fn found(&self, w: &World) -> Option<usize> {
        let fields = &self.shared.fields;
        if !fields.matches(w, &self.spec.when) || !self.spec.unless.is_empty() && fields.matches(w, &self.spec.unless) {
            return None;
        }
        self.sets.iter().position(|set| fields.matches(w, &set.when))
    }

    fn take(&mut self, w: &mut World, set: Option<usize>) {
        if set == self.state.set {
            return;
        }
        let axes = |set: Option<usize>| set.map_or(&[][..], |set| &self.sets[set].axis[..]);
        let held = |(axis, lever): &(&Axis, &Lever)| axis.again.is_some() && (lever.level != 0 || lever.stays);
        let fired = axes(self.state.set).iter().zip(&self.state.levers).find(held).map_or(NOTHING, |(_, lever)| lever.aimed);
        let rests = Lever { stays: true, aimed: fired, ..Lever::default() };
        let mut levers: Vec<_> = axes(set).iter().map(|axis| if axis.again.is_some() { rests } else { Lever::default() }).collect();
        for (axis, lever) in axes(self.state.set).iter().zip(&self.state.levers) {
            match axes(set).iter().position(|next| next.by.is_some() && next.by == axis.by && next.value == axis.value) {
                Some(next) => levers[next] = *lever,
                None if lever.ours => self.put(w, axis, 0),
                None => {}
            }
        }
        (self.state.set, self.state.levers) = (set, levers);
    }

    fn put(&self, w: &mut World, axis: &Axis, grains: i32) {
        let demand = axis.value(grains) as u32;
        let Some(below) = &axis.below else { return self.shared.fields.set(w, &axis.value, demand) };
        self.shared.fields.set(w, &axis.value, if grains > 0 { demand } else { 0 });
        self.shared.fields.set(w, below, if grains < 0 { demand } else { 0 });
    }

    fn away(&self, w: &World, axis: &Axis) -> Option<i32> {
        let home = axis.home.as_ref()?;
        let rests = !home.unless.is_empty() && self.shared.fields.matches(w, &home.unless);
        if rests || home.with.as_ref().is_some_and(|id| !self.shared.flags[id].on.get()) {
            return None;
        }
        self.shared.fields.get(w, &home.value).map(|now| now as u16 as i16 as i32 - home.to)
    }

    fn homeward(&self, w: &mut World, axis: &Axis) -> i32 {
        let Some((home, off)) = axis.home.as_ref().zip(self.away(w, axis)) else { return 0 };
        if off.abs() > home.near {
            return -off.signum() * FULL;
        }
        if off != 0 {
            self.shared.fields.set(w, &home.value, home.to as u32);
        }
        0
    }

    fn moves(&self, w: &mut World, axis: &Axis, lever: &mut Lever) {
        let (reach, grain) = (axis.home.as_ref().map_or(0, |home| home.reach), axis.grain as i32);
        let aimed = lever.with_aim(axis, 0);
        lever.stays = lever.level == 0 && (lever.stays || aimed != 0);
        let by = aimed * grain + match self.away(w, axis) {
            Some(off) if !lever.stays && (lever.level == 0 || reach != 0) => (lever.level * reach / FULL / grain * grain - off).clamp(axis.demand(-FULL), axis.demand(FULL)),
            _ => axis.demand(lever.level),
        };
        if let Some(now) = self.shared.fields.get(w, &axis.value).filter(|_| by != 0) {
            let next = now.wrapping_add(by as u32);
            let kept = |[least, most]: [i32; 2]| (next as u16 as i16 as i32).clamp(least, most) as u32;
            self.shared.fields.set(w, &axis.value, axis.within.map_or(next, kept));
        }
    }

    fn pulls(&self, w: &mut World, axis: &Axis, was: Lever, target: i32, [first, then]: [i32; 2]) -> Lever {
        let fires = axis.of.as_ref().and_then(|of| self.shared.fields.get(w, of)).map_or(0, i64::from);
        let (fired, held) = (was.rest != 0, was.level != 0 || was.stays);
        if (fired || was.level == 0) && target < if held { FULL / 4 } else { FULL / 2 } {
            return Lever::default();
        }
        let anew = axis.plus.iter().any(|key| self.state.fresh.contains(&key.0));
        let other = was.aimed != fires;
        let was = match (was.stays || fired && other, anew) {
            (false, _) => was,
            (true, true) => Lever::default(),
            (true, false) if other => return Lever { stays: true, aimed: was.aimed, ..Lever::default() },
            (true, false) => Lever { rest: 1, ..was },
        };
        let mut lever = Lever { level: FULL, stays: false, due: (was.due - 1).max(0), aimed: fires, ..was };
        if lever.due == 0 && self.shared.fields.get(w, &axis.value) == Some(0) {
            self.put(w, axis, 1);
            (lever.due, lever.rest) = (if was.rest == 0 { first } else { then }, 1);
        }
        lever
    }

    fn finer(&self, w: &World, axis: &Axis) -> u32 {
        axis.finer.as_ref().and_then(|name| self.shared.fields.get(w, name)).map_or(0, |by| by.min(FINEST))
    }

    fn mouse_of<'a>(&self, axis: &'a Axis) -> Option<(&'a Stick, i64)> {
        let mouse = axis.mouse.as_ref()?;
        let flag = &self.shared.flags[&mouse.with];
        flag.on.get().then(|| (&mouse.way, flag.number.get().max(1) as i64))
    }

    fn pressed(&self, keys: &[Key]) -> bool {
        let down = self.shared.down.borrow();
        keys.iter().any(|key| down.contains(&key.0) || self.state.fresh.contains(&key.0))
    }

    fn wanted(&self, axis: &Axis) -> (i32, bool) {
        let by = |stick: &Stick| stick.sign * self.state.sticks.get(&stick.name).copied().unwrap_or(0);
        match axis.sticks.iter().map(by).sum::<i32>().clamp(-STICK_FULL, STICK_FULL) {
            0 if axis.mute.iter().any(|stick| by(stick) != 0) => (0, false),
            0 => ((self.pressed(&axis.plus) as i32 - self.pressed(&axis.minus) as i32) * FULL, false),
            position => (position * FULL / STICK_FULL, true),
        }
    }

    fn leaned(&self, axis: &Axis) -> i64 {
        let by = |stick: &Stick| (stick.sign * self.state.sticks.get(&stick.name).copied().unwrap_or(0)) as i64;
        let position = axis.aim.iter().map(by).sum::<i64>().clamp(-STICK_FULL as i64, STICK_FULL as i64);
        position * position.abs() * axis.pace as i64 * GRAIN / (STICK_FULL * STICK_FULL) as i64
    }
}

impl Change for Axes {
    fn name(&self) -> &str {
        &self.spec.name
    }

    fn places(&self) -> Vec<Place> {
        self.shared.places(&self.spec)
    }

    fn keep(&self, p: &mut Put) {
        let s = &self.state;
        p.number(WITH_AIM + self.shared.flags[self.name()].on.get() as u64);
        for keys in [&*self.shared.down.borrow(), &s.fresh] {
            p.number(keys.len() as u64);
            keys.iter().for_each(|key| p.text(key));
        }
        p.number(s.sticks.len() as u64);
        for (name, value) in &s.sticks {
            p.text(name);
            p.number(*value as i64 as u64);
        }
        p.number(self.shared.typed.get());
        p.option(s.set.map(|set| set as u64));
        let parts = |lever: &Lever| [lever.level as i64, lever.ours as i64, lever.rest as i64, lever.due as i64, lever.aimed, lever.stays as i64];
        p.list(s.levers.iter().flat_map(parts).map(|part| part as u64));
    }

    fn restore(&mut self, p: &mut Take) -> Result<(), String> {
        let first = p.number()?;
        self.shared.flags[self.name()].on.set(first % WITH_SETS == 1);
        let s = &mut self.state;
        for keys in [&mut *self.shared.down.borrow_mut(), &mut s.fresh] {
            *keys = (0..p.number()?).map(|_| p.text()).collect::<Result<_, _>>()?;
        }
        s.sticks = (0..p.number()?).map(|_| Ok((p.text()?, p.number()? as i32))).collect::<Result<_, String>>()?;
        s.set = None;
        s.levers.clear();
        s.shown = 0;
        if first < WITH_SETS {
            while !p.is_empty() {
                p.number()?;
            }
            self.shared.typed.set(0);
            return Ok(());
        }
        self.shared.typed.set(p.number()?);
        let set = p.option()?.map(|set| set as usize);
        let kept = |part: &[u64]| Lever {
            level: part[0] as i32,
            ours: part[1] != 0,
            rest: part[2] as i32,
            due: part[3] as i32,
            aimed: part.get(4).map_or(0, |aimed| *aimed as i64),
            stays: part.get(5).is_some_and(|stays| *stays != 0),
        };
        let levers: Vec<Lever> = p.list()?.chunks_exact(if first < WITH_AIM { 4 } else { 6 }).map(kept).collect();
        if set.and_then(|set| self.sets.get(set)).is_some_and(|set| set.axis.len() == levers.len()) {
            (s.set, s.levers) = (set, levers);
        }
        Ok(())
    }

    fn switched(&mut self, w: &mut World, on: bool) {
        self.shared.flags[self.name()].on.set(on);
        self.take(w, None);
        self.blur();
        self.shared.say(self.name(), None);
    }

    fn blur(&mut self) {
        self.shared.down.borrow_mut().clear();
        self.state.fresh.clear();
        self.state.sticks.clear();
    }

    fn stick(&mut self, _w: &mut World, name: &str, value: i32) {
        self.state.sticks.insert(name.to_string(), value);
    }

    fn key(&mut self, w: &mut World, name: &str, down: bool, _repeat: bool) -> bool {
        if !down {
            return self.shared.down.borrow_mut().remove(name);
        }
        let Some(set) = self.found(w) else { return false };
        let ours = self.sets[set].axis.iter().flat_map(|axis| axis.minus.iter().chain(&axis.plus)).chain(&self.stop).any(|key| key.0 == name);
        if !ours || self.shared.is_typed(w, name) || self.shared.page_open(self.name()) {
            return false;
        }
        if self.shared.down.borrow_mut().insert(name.to_string()) {
            self.state.fresh.insert(name.to_string());
        }
        true
    }

    fn click(&mut self, w: &mut World, _x: i32, _y: i32, button: usize, down: bool) -> bool {
        self.key(w, &button_name(button), down, false)
    }

    fn mouse(&mut self, w: &mut World, x: i32, y: i32) -> bool {
        if !self.wants_mouse(w) || self.found(w) != self.state.set {
            return false;
        }
        for (which, axis) in self.state.set.iter().flat_map(|set| self.sets[*set].axis.iter().enumerate()) {
            if let Some((way, counts)) = self.mouse_of(axis) {
                let far = (way.sign * if way.name == "y" { y } else { x }) as i64;
                self.state.levers[which].aimed += far * GRAIN / (counts << self.finer(w, axis));
            }
        }
        true
    }

    fn wants_mouse(&self, w: &World) -> bool {
        let aims = |set: usize| self.sets[set].axis.iter().any(|axis| self.mouse_of(axis).is_some());
        !self.shared.page_open(self.name()) && w.now >= self.shared.typed.get() && self.found(w).is_some_and(aims)
    }

    fn tick(&mut self, w: &mut World) {
        if self.found(w).is_none() {
            self.take(w, None);
            self.state.fresh.clear();
        }
        self.shared.say(self.name(), self.said(w));
    }

    fn at(&mut self, which: usize, w: &mut World, _regs: &mut Regs) {
        if self.shared.typing_at(&self.spec, which, w) {
            return;
        }
        let set = self.found(w);
        self.take(w, set);
        let Some(set) = set else { return };
        let stopped = self.pressed(&self.stop);
        for (which, axis) in self.sets[set].axis.iter().enumerate() {
            let (target, by_stick) = self.wanted(axis);
            let was = self.state.levers[which];
            if let Some(again) = axis.again {
                let lever = self.pulls(w, axis, was, target, again);
                if was.level == 0 && lever.level != 0 {
                    self.state.shown = w.clock + SHOWN_MS;
                }
                self.state.levers[which] = lever;
                continue;
            }
            let finer = self.finer(w, axis);
            let mut lever = if stopped { Lever::default() } else { axis.next(was, target.clamp(-FULL >> finer, FULL >> finer), by_stick) };
            lever.aimed += self.leaned(axis) >> finer;
            if axis.add {
                self.moves(w, axis, &mut lever);
                self.state.levers[which] = lever;
                continue;
            }
            let level = if lever.level == 0 { self.homeward(w, axis) } else { lever.shared(axis) };
            let grains = lever.with_aim(axis, axis.grains(level));
            if grains != 0 || was.ours || stopped || axis.own {
                self.put(w, axis, grains);
            }
            lever.ours = grains != 0;
            self.state.levers[which] = lever;
        }
        self.state.fresh.clear();
    }

    fn paint(&self, w: &World, canvas: &mut Canvas) {
        self.shared.note(canvas, self.said(w));
    }

    fn told(&self) -> String {
        let Some(set) = self.state.set else { return String::new() };
        let held = |(axis, lever): (&Axis, &Lever)| format!("{} {}", axis.value, if lever.ours { axis.demand(lever.level).to_string() } else { "free".to_string() });
        self.sets[set].axis.iter().zip(&self.state.levers).map(held).collect::<Vec<_>>().join(", ")
    }
}
