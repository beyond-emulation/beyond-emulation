use crate::book::{heading, whereabouts, Book, Here};
use crate::config::{Action, Key, Spec, Spot, Typing};
use crate::fields::{Fields, Test};
use crate::paint::{Art, Font};
use crate::way::Chart;
use crate::{times, Held};
use session::{typed_key, Ask, Canvas, Change, Number, Place, Put, Regs, Room, Take, World, EIP, FRAME_MS};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

pub const SHOWN_MS: u64 = 1500;
const TWICE_MS: u64 = 500;
const TWICE_DOTS: u32 = 6;
const NEXT: [&str; 8] = ["right", "d", "space", "tab", "rightbracket", "pagedown", "down", "s"];
const BACK: [&str; 7] = ["left", "a", "backspace", "leftbracket", "pageup", "up", "w"];
const CLOSE: [&str; 4] = ["escape", "x", "enter", "e"];
const GONE: usize = 1;
const RESTS: usize = 2;
const HERE: usize = 3;
const TAP_MS: u64 = 150;

#[derive(Default)]
pub struct Flags {
    pub on: Cell<bool>,
    pub held: Cell<bool>,
    pub number: Cell<u32>,
}

pub struct Line {
    pub change: String,
    pub when: Vec<Test>,
    pub text: String,
}

pub struct Shared {
    pub fields: Fields,
    pub here: Vec<Here>,
    pub charts: Vec<Chart>,
    pub flags: BTreeMap<String, Flags>,
    pub down: RefCell<BTreeSet<String>>,
    pub help: Vec<Line>,
    pub pages: Vec<String>,
    pub font: Option<Font>,
    pub typing: Option<Typing>,
    pub typed: Cell<u64>,
    pub menus: Vec<(String, Vec<Test>)>,
    pub aside: Cell<bool>,
    pub said: RefCell<BTreeMap<String, Said>>,
}

pub type Said = (u8, String);

impl Shared {
    pub fn note(&self, canvas: &mut Canvas, said: Option<Said>) -> Option<[[i32; 2]; 2]> {
        let (font, (_, text)) = self.font.as_ref().filter(|_| !self.aside.get()).zip(said)?;
        font.note(canvas, &text.to_uppercase())
    }

    pub fn say(&self, name: &str, said: Option<Said>) {
        let all = &mut *self.said.borrow_mut();
        match said.filter(|_| self.aside.get()) {
            Some(said) => all.insert(name.to_string(), said),
            None => all.remove(name),
        };
    }

    pub fn words(&self) -> Option<String> {
        self.said.borrow().values().min_by_key(|said| said.0).map(|said| said.1.clone())
    }

    fn told(&self, w: &World, text: &str) -> String {
        let here = whereabouts(&self.here, &self.fields, w).map(|(here, _)| here).unwrap_or_default();
        text.lines().map(|line| self.fields.expand(w, &line.replace("{here}", &here))).collect::<Vec<_>>().join("\n")
    }

    fn meant(&self, w: &World, x: i32, y: i32) -> (i32, i32) {
        let shown = self.charts.iter().filter(|chart| self.flags[&chart.change].on.get());
        shown.filter_map(|chart| chart.meant(&self.fields, w, (x, y))).next().unwrap_or((x, y))
    }

    fn is_menu(&self, w: &World) -> bool {
        self.menus.iter().any(|(id, when)| self.flags[id].on.get() && self.fields.matches(w, when))
    }

    pub fn page_open(&self, but: &str) -> bool {
        self.pages.iter().any(|id| id != but && self.flags[id].held.get())
    }

    pub fn places(&self, spec: &Spec) -> Vec<Place> {
        let typing = self.typing.iter().flat_map(|typing| [typing.from.0.clone(), typing.to.0.clone()]);
        spec.places().into_iter().chain(typing).collect()
    }

    pub fn typing_at(&self, spec: &Spec, which: usize, w: &World) -> bool {
        let Some((typing, end)) = self.typing.as_ref().zip(which.checked_sub(spec.places().len())) else { return false };
        self.typed.set(if end == 0 { u64::MAX } else { w.now + typing.rest });
        true
    }

    pub fn is_typed(&self, w: &World, name: &str) -> bool {
        let function = name.strip_prefix('f').is_some_and(|number| number.parse::<u8>().is_ok());
        w.now < self.typed.get() && !function && typed_key(name).is_none_or(|key| key as u8 != 0)
    }
}

#[derive(Default)]
struct State {
    inside: bool,
    pending: bool,
    suspended: bool,
    down: BTreeSet<String>,
    bound: BTreeMap<String, String>,
    due: Option<usize>,
    clicked: Option<(u32, u32)>,
    last: Option<(u32, u32)>,
    act: Option<usize>,
    again: u64,
    waits: Option<Waits>,
    next: u64,
    resume: usize,
    rate: Option<usize>,
    queue: VecDeque<u16>,
    leaf: usize,
    shown: u64,
}

struct Waits {
    key: String,
    to: String,
    more: usize,
    until: u64,
}

pub struct Control {
    pub spec: Spec,
    pub shared: Rc<Shared>,
    pub art: Option<Art>,
    pub book: Option<Book>,
    state: State,
    issue_rate: bool,
    chooses: bool,
}

impl Control {
    pub fn new(spec: Spec, shared: Rc<Shared>, art: Option<Art>, book: Option<Book>) -> Self {
        let state = State { inside: spec.enter.is_empty(), ..State::default() };
        shared.flags[&spec.name].on.set(spec.on);
        let control = Self { spec, shared, art, book, state, issue_rate: false, chooses: false };
        control.tell_choice();
        control
    }

    fn tell_choice(&self) {
        if let Action::Flag { numbers, first, .. } = &self.spec.action {
            let number = numbers.get(self.state.rate.unwrap_or(*first)).copied().unwrap_or(1);
            self.shared.flags[&self.spec.name].number.set(number);
        }
    }

    pub fn active(&self, w: &World) -> bool {
        self.state.inside
            && self.matches(w)
    }

    fn matches(&self, w: &World) -> bool {
        self.shared.fields.matches(w, &self.spec.when)
            && (self.spec.unless.is_empty() || !self.shared.fields.matches(w, &self.spec.unless))
    }

    fn panel_room(&mut self, w: &World) {
        if matches!(self.spec.action, Action::Panel { .. }) && self.spec.enter.is_empty() && self.spec.leave.is_empty() {
            self.state.inside = self.matches(w);
        }
    }

    pub fn inside(&self) -> bool {
        self.state.inside
    }

    fn pointed(&self, w: &World, x: i32, y: i32) -> Option<(u32, u32)> {
        let Action::Point { click: Some(_), within, .. } = &self.spec.action else { return None };
        if x < 0 || y < 0 || self.shared.page_open(self.name()) || w.now < self.shared.typed.get() || !self.active(w) {
            return None;
        }
        let [across, along] = within.unwrap_or([[0, u32::MAX]; 2]);
        Some(((x as u32).clamp(across[0], across[1]), (y as u32).clamp(along[0], along[1])))
    }

    pub fn held(&self) -> bool {
        self.shared.flags[&self.spec.name].held.get()
    }

    fn said(&self, w: &World) -> Option<Said> {
        if !matches!(self.spec.action, Action::Away { .. } | Action::Keys { .. } | Action::Point { .. }) || self.shared.page_open(self.name()) || !self.active(w) {
            return None;
        }
        match &self.spec.action {
            Action::Away { say, back } if self.held() => Some((0, self.shared.told(w, if self.state.leaf == RESTS { back } else { say }))),
            Action::Keys { also, .. } => {
                let hold = self.state.waits.as_ref().and_then(|waits| also.get(waits.more)?.hold.as_ref())?;
                Some((1, hold.say.clone()))
            }
            Action::Point { acts, .. } if w.clock < self.state.shown => Some((1, acts.get(self.state.act?)?.say.clone()?)),
            _ => None,
        }
    }

    pub fn tell(&self, on: bool, to: &mut Held) {
        match &self.spec.action {
            Action::Pause { .. } => to.pause |= self.held(),
            Action::Away { .. } => to.note |= self.held(),
            Action::Point { click: Some(_), .. } => to.menu |= on && self.chooses,
            Action::Speed { rates, .. } => {
                let rate = self.state.rate.filter(|_| on).and_then(|i| rates.get(i));
                to.steps.push(Some(times(rate.map_or(1., |&rate| rate as f64))));
            }
            _ => {}
        }
    }

    fn is_open(&self) -> bool {
        self.held() && matches!(self.spec.action, Action::Help { .. } | Action::Away { .. })
    }

    fn turn(&mut self, w: &World, by: isize) {
        let leaves = self.book.as_ref().map_or(1, |book| book.leaves(&self.shared.fields, w));
        self.state.leaf = (self.state.leaf.min(leaves - 1) as isize + by).rem_euclid(leaves as isize) as usize;
    }

    fn release(&mut self, w: &mut World) {
        if let Action::Key { key, to } = &self.spec.action {
            if self.state.down.remove(&key.0) {
                let number = session::key_number(&to.0);
                w.presses.retain(|p| Some(p.key) != number || p.until != w.now + FRAME_MS);
            }
        }
    }
}

fn has(keys: &[Key], name: &str) -> bool {
    keys.iter().any(|k| k.0 == name)
}

fn type_more(w: &mut World, q: &mut VecDeque<u16>) {
    while let Some(&word) = q.front() {
        if !w.type_key(word) {
            break;
        }
        q.pop_front();
    }
}

impl Change for Control {
    fn name(&self) -> &str {
        &self.spec.name
    }
    fn places(&self) -> Vec<Place> {
        self.shared.places(&self.spec)
    }
    fn numbers(&self) -> Vec<Number> {
        match &self.spec.action {
            Action::Number { place, old, new } => vec![Number { place: place.0.clone(), old: old.clone(), new: new.clone() }],
            _ => Vec::new(),
        }
    }

    fn keep(&self, p: &mut Put) {
        let s = &self.state;
        p.number(self.shared.flags[self.name()].on.get());
        p.number(self.held());
        p.number(s.inside);
        p.number(s.pending);
        p.number(s.suspended);
        p.number(s.down.len() as u64);
        for name in &s.down {
            p.text(name);
        }
        p.option(s.due.map(|i| i as u64));
        p.number(s.next);
        p.number(s.resume as u64);
        p.option(s.rate.map(|i| i as u64));
        p.list(s.queue.iter().map(|&k| k as u64));
        p.number(s.bound.len() as u64);
        for (from, to) in &s.bound {
            p.text(from);
            p.text(to);
        }
        p.number(self.shared.typed.get());
        for at in [s.clicked, s.last] {
            p.option(at.map(|(x, y)| (x as u64) << 32 | y as u64));
        }
        p.number(s.again);
        p.option(s.act.map(|act| act as u64));
        p.option(s.waits.as_ref().map(|waits| waits.more as u64));
        if let Some(waits) = &s.waits {
            p.text(&waits.key);
            p.text(&waits.to);
            p.number(waits.until);
        }
        p.number(s.leaf as u64);
    }

    fn restore(&mut self, p: &mut Take) -> Result<(), String> {
        let flag = &self.shared.flags[self.name()];
        flag.on.set(p.flag()?);
        flag.held.set(p.flag()?);
        let s = &mut self.state;
        s.inside = p.flag()?;
        s.pending = p.flag()?;
        s.suspended = p.flag()?;
        s.down = (0..p.number()?).map(|_| p.text()).collect::<Result<_, _>>()?;
        s.due = p.option()?.map(|i| i as usize);
        s.next = p.number()?;
        s.resume = p.small()?;
        let many = match &self.spec.action {
            Action::Flag { choices, .. } => choices.len(),
            Action::Speed { rates, .. } => rates.len(),
            _ => usize::MAX,
        };
        s.rate = p.option()?.map(|i| i as usize).filter(|&i| i < many);
        s.queue = p.list()?.into_iter().map(|k| k as u16).collect();
        let bound = if p.is_empty() { 0 } else { p.number()? };
        s.bound = (0..bound).map(|_| Ok((p.text()?, p.text()?))).collect::<Result<_, String>>()?;
        self.shared.typed.set(if p.is_empty() { 0 } else { p.number()? });
        for at in [&mut self.state.clicked, &mut self.state.last] {
            *at = if p.is_empty() { None } else { p.option()?.map(|at| ((at >> 32) as u32, at as u32)) };
        }
        self.state.again = if p.is_empty() { 0 } else { p.number()? };
        (self.state.act, self.state.waits) = (None, None);
        if !p.is_empty() {
            self.state.act = p.option()?.map(|act| act as usize);
            if let Some(more) = p.option()? {
                self.state.waits = Some(Waits { key: p.text()?, to: p.text()?, more: more as usize, until: p.number()? });
            }
        }
        self.state.leaf = if p.is_empty() { 0 } else { p.small()? };
        self.issue_rate = matches!(self.spec.action, Action::Speed { .. });
        self.tell_choice();
        Ok(())
    }

    fn switched(&mut self, w: &mut World, on: bool) {
        self.release(w);
        let flag = &self.shared.flags[self.name()];
        flag.on.set(on);
        flag.held.set(false);
        self.shared.say(self.name(), None);
        if !on && self.state.rate.is_some() {
            w.asks.push(Ask::Speed(1.));
        }
        let rate = self.state.rate.filter(|_| matches!(self.spec.action, Action::Flag { .. }));
        self.state = State { inside: self.spec.enter.is_empty(), rate, ..State::default() };
        if on { self.panel_room(w); }
        self.issue_rate = false;
    }

    fn blur(&mut self) {
        self.state.down.clear();
        self.state.bound.clear();
        self.state.due = None;
        self.state.clicked = None;
        self.state.waits = None;
    }

    fn choices(&self) -> (Vec<String>, usize) {
        match &self.spec.action {
            Action::Flag { choices, first, .. } => (choices.clone(), self.state.rate.unwrap_or(*first)),
            _ => (Vec::new(), 0),
        }
    }

    fn choose(&mut self, _w: &mut World, which: usize) {
        let held = &self.shared.flags[&self.spec.name].held;
        match self.spec.action {
            Action::Help { .. } => {
                self.shared.pages.iter().for_each(|id| self.shared.flags[id].held.set(false));
                held.set(true);
                self.state.leaf = which;
                return;
            }
            Action::Away { .. } => {
                let is_covered = which == RESTS && self.shared.page_open(self.name());
                if is_covered || which == 0 && self.state.leaf == GONE || which == HERE && self.state.leaf == RESTS {
                    held.set(false);
                    self.state.leaf = 0;
                } else if which == RESTS || which == GONE && !held.get() {
                    held.set(self.shared.flags[&self.spec.name].on.get());
                    self.state.leaf = which;
                }
                return;
            }
            _ => {}
        }
        if which < self.choices().0.len() {
            self.state.rate = Some(which);
            self.tell_choice();
        }
    }

    fn stands(&self) -> bool {
        matches!(self.spec.action, Action::Pause { .. } | Action::Help { .. } | Action::Away { .. }) && self.held()
    }

    fn key(&mut self, w: &mut World, name: &str, down: bool, repeat: bool) -> bool {
        let once = down && !repeat;
        if !down {
            self.state.down.remove(name);
            self.state.bound.remove(name);
            self.state.waits.take_if(|waits| waits.key == name);
        }
        if down && !matches!(self.spec.action, Action::Slots { .. }) && self.shared.page_open(self.name()) {
            return false;
        }
        if down && !self.is_open() && self.shared.is_typed(w, name) {
            return false;
        }
        let active = self.active(w);
        let held = &self.shared.flags[&self.spec.name].held;
        let fields = &self.shared.fields;
        let s = &mut self.state;
        if !active && !held.get() && !s.pending {
            return false;
        }
        match &self.spec.action {
            Action::Away { .. } => {
                if !once || !held.replace(false) {
                    return held.get();
                }
                let is_ours = name.strip_prefix('f').is_none_or(|number| number.parse::<u8>().is_err());
                if std::mem::take(&mut s.leaf) == RESTS && is_ours {
                    s.waits = Some(Waits { key: name.to_string(), to: String::new(), more: 0, until: w.now + TAP_MS });
                }
                return is_ours;
            }
            Action::Keys { bindings, also, tap } => {
                if down && also.iter().any(|more| has(&more.quiet, name) && fields.matches(w, &more.when)) {
                    return true;
                }
                let named = |all: &[[Key; 2]]| all.iter().find(|[from, _]| from.0 == name).map(|[_, to]| to.0.clone());
                let mut more = also.iter().enumerate().filter(|(_, more)| fields.matches(w, &more.when));
                let found = more.find_map(|(at, more)| named(&more.bindings).map(|to| (to, more.once, more.hold.as_ref().map(|hold| (at, hold.ms)))));
                let Some((to, tapped, hold)) = found.or_else(|| named(bindings).map(|to| (to, false, None))) else { return false };
                if let Some((more, ms)) = hold {
                    if once {
                        s.waits = Some(Waits { key: name.to_string(), to, more, until: w.now + ms });
                    }
                } else if once {
                    w.press(&to, (*tap).max(FRAME_MS));
                    if !tapped {
                        s.bound.insert(name.to_string(), to);
                    }
                }
            }
            Action::Key { key, to } if key.0 == name => {
                if once {
                    s.down.insert(name.to_string());
                    w.press(&to.0, FRAME_MS);
                }
            }
            Action::Pause { key, safe } if key.0 == name => {
                if once {
                    if held.get() || s.pending {
                        held.set(false);
                        s.pending = false;
                    } else if safe.is_empty() {
                        held.set(true);
                    } else {
                        s.pending = true;
                    }
                }
            }
            Action::Help { key, .. } if key.0 == name => {
                if once {
                    held.set(!held.get());
                    s.leaf = 0;
                }
            }
            Action::Point { spots, wait, .. } => {
                let here = |spot: &Spot| has(&spot.keys, name) && fields.matches(w, &spot.when);
                let Some(i) = spots.iter().position(here) else { return false };
                if once {
                    (s.due, s.next) = (Some(i), w.now + wait);
                }
            }
            Action::Help { .. } if held.get() => {
                if down && NEXT.contains(&name) {
                    self.turn(w, 1);
                } else if down && BACK.contains(&name) {
                    self.turn(w, -1);
                } else if once && CLOSE.contains(&name) {
                    held.set(false);
                }
            }
            Action::Speed { key, rates } if key.0 == name => {
                if once {
                    let i = s.rate.map_or(0, |i| (i % rates.len() + 1) % rates.len());
                    s.rate = Some(i);
                    self.issue_rate = false;
                    w.asks.push(Ask::Speed(rates[i]));
                }
            }
            Action::Slots { save, load, slot, .. } if save.0 == name || load.0 == name => {
                if once && save.0 == name {
                    w.asks.push(Ask::Save(slot.clone()));
                } else if once {
                    w.asks.push(Ask::Load(slot.clone()));
                }
            }
            Action::Hold { key, block, throttle, available, .. } => {
                if !fields.matches(w, available) {
                    return false;
                }
                if key.0 != name {
                    return held.get() && has(block, name);
                }
                if once {
                    held.set(!held.get());
                    if held.get() {
                        if let Some(t) = throttle {
                            s.resume = fields.get(w, &t.value).unwrap_or(0) as usize;
                        }
                    }
                }
            }
            Action::Steer { directions, .. } => {
                let Some(i) = directions.iter().position(|keys| has(keys, name)) else { return false };
                if down {
                    s.down.insert(name.to_string());
                }
                if once {
                    s.due = Some(i);
                }
            }
            Action::Type { bindings } => {
                if down && bindings.iter().any(|b| has(&b.modifiers, name)) {
                    s.down.insert(name.to_string());
                }
                let Some(b) = bindings.iter().find(|b| {
                    b.key.0 == name
                        && (b.modifiers.is_empty() || b.modifiers.iter().any(|m| s.down.contains(&m.0)))
                        && fields.matches(w, &b.when)
                }) else {
                    return false;
                };
                if once {
                    s.queue.extend(&b.words);
                    type_more(w, &mut s.queue);
                }
            }
            _ => return false,
        }
        true
    }

    fn click(&mut self, w: &mut World, x: i32, y: i32, button: usize, down: bool) -> bool {
        if self.is_open() {
            if down {
                match button {
                    0 | 4 if self.book.is_some() => self.turn(w, 1),
                    3 if self.book.is_some() => self.turn(w, -1),
                    _ => {
                        self.shared.flags[&self.spec.name].held.set(false);
                        self.state.leaf = 0;
                        let waited = matches!(self.spec.action, Action::Away { .. });
                        return !(waited && button == 0 && self.shared.is_menu(w));
                    }
                }
            }
            return true;
        }
        let Action::Point { acts, wait, .. } = &self.spec.action else { return false };
        let (x, y) = if down { self.shared.meant(w, x, y) } else { (x, y) };
        let Some(at) = self.pointed(w, x, y).filter(|_| down) else { return false };
        let act = acts.iter().position(|act| act.button == button && act.holds(at) && self.shared.fields.matches(w, &act.when));
        if act.is_none() && button != 0 {
            return false;
        }
        let near = |last: (u32, u32)| last.0.abs_diff(at.0).max(last.1.abs_diff(at.1)) <= TWICE_DOTS;
        if w.now < self.state.again && self.state.last.is_some_and(near) {
            return true;
        }
        (self.state.due, self.state.next, self.state.shown) = (None, w.now + wait, w.clock + 3 * SHOWN_MS);
        let aim = act.and_then(|act| acts[act].to).map_or(at, |[x, y]| (x, y));
        (self.state.clicked, self.state.last, self.state.act, self.state.again) = (Some(aim), Some(at), act, w.now + TWICE_MS);
        true
    }

    fn pointer(&mut self, w: &mut World, x: i32, y: i32) {
        if matches!(self.spec.action, Action::Away { .. }) {
            if self.held() && self.state.leaf == RESTS && self.shared.is_menu(w) {
                let at = (x.max(0) as u32, y.max(0) as u32);
                let from = *self.state.last.get_or_insert(at);
                if from.0.abs_diff(at.0).max(from.1.abs_diff(at.1)) >= TWICE_DOTS {
                    self.shared.flags[&self.spec.name].held.set(false);
                    (self.state.leaf, self.state.last) = (0, None);
                }
            }
            return;
        }
        let Action::Point { click: Some([across, along]), follow: Some(follow), acts, ready, .. } = &self.spec.action else { return };
        let fields = &self.shared.fields;
        let taken = w.now < self.state.again && self.state.act.and_then(|act| acts.get(act)?.to).is_some();
        if taken || self.state.clicked.is_some() || self.state.due.is_some() || !fields.matches(w, ready) {
            return;
        }
        let Some(at) = self.pointed(w, x, y) else { return };
        if acts.iter().any(|act| act.press.is_none() && act.say.is_none() && act.holds(at) && fields.matches(w, &act.when)) {
            return;
        }
        fields.set(w, across, at.0);
        fields.set(w, along, at.1);
        follow.set.iter().for_each(|(name, value)| fields.set(w, name, *value));
    }

    fn tick(&mut self, w: &mut World) {
        self.panel_room(w);
        self.shared.say(self.name(), self.said(w));
        let active = self.active(w);
        self.chooses = active && matches!(self.spec.action, Action::Point { click: Some(_), .. });
        let fields = &self.shared.fields;
        let held = &self.shared.flags[&self.spec.name].held;
        let s = &mut self.state;
        s.bound.values().for_each(|to| {
            w.press(to, FRAME_MS);
        });
        if !active {
            let suspend =
                matches!(&self.spec.action,Action::Hold{suspend,..} if !suspend.is_empty() && fields.matches(w,suspend));
            s.suspended = suspend && (held.get() || s.suspended);
            held.set(false);
            s.resume = 0;
            s.next = 0;
            s.pending = false;
            s.down.clear();
            s.due = None;
            s.clicked = None;
            s.waits = None;
            s.queue.clear();
            return;
        }
        if std::mem::take(&mut s.suspended) {
            held.set(true);
        }
        type_more(w, &mut s.queue);
        match &self.spec.action {
            Action::Keys { tap, .. } => {
                if let Some(waits) = s.waits.take_if(|waits| w.now >= waits.until) {
                    w.press(&waits.to, (*tap).max(FRAME_MS));
                }
            }
            Action::Away { .. } => {
                if let Some(waits) = s.waits.take_if(|waits| w.now >= waits.until) {
                    self.shared.down.borrow_mut().insert(waits.key);
                }
            }
            Action::Speed { rates, .. } if std::mem::take(&mut self.issue_rate) => {
                w.asks.push(Ask::Speed(s.rate.and_then(|i| rates.get(i).copied()).unwrap_or(1.)));
            }
            Action::Key { key, to } if s.down.contains(&key.0) => {
                w.press(&to.0, FRAME_MS);
            }
            Action::Point { click: Some([x, y]), ready, wait, press, tap, acts, .. } if s.clicked.is_some() => {
                if !fields.matches(w, ready) {
                    s.next = w.now + wait;
                    return;
                }
                let at = s.clicked.unwrap_or_default();
                fields.set(w, x, at.0);
                fields.set(w, y, at.1);
                if w.now >= s.next {
                    let press = s.act.and_then(|act| acts.get(act)).map_or(Some(press), |act| act.press.as_ref());
                    if let Some(press) = press {
                        w.press(&press.0, *tap);
                    }
                    s.clicked = None;
                }
            }
            Action::Point { spots, ready, wait, press, tap, .. } => {
                let Some(spot) = s.due.and_then(|i| spots.get(i)).filter(|spot| fields.matches(w, &spot.when)) else {
                    s.due = None;
                    return;
                };
                if !fields.matches(w, ready) {
                    s.next = w.now + wait;
                    return;
                }
                spot.set.iter().for_each(|(name, value)| fields.set(w, name, *value));
                if w.now >= s.next {
                    w.press(&press.0, *tap);
                    s.due = None;
                }
            }
            Action::Steer { directions, facing, unit, forward, left, right, delay, ready, stopped_by } => {
                if stopped_by.as_ref().is_some_and(|id| self.shared.flags[id].held.get()) {
                    s.due = None;
                    return;
                }
                if w.keys_waiting() != 0 || w.now < s.next {
                    return;
                }
                let Some(goal) =
                    s.due.or_else(|| directions.iter().position(|keys| keys.iter().any(|k| s.down.contains(&k.0))))
                else {
                    return;
                };
                let Some(face) = fields.get(w, facing) else { return };
                let count = directions.len();
                let turn = (goal % count + count - (face as usize / unit) % count) % count;
                let word = if turn == 0 {
                    if !fields.matches(w, ready) {
                        return;
                    }
                    s.due = None;
                    *forward
                } else if turn > count / 2 {
                    *left
                } else {
                    *right
                };
                if w.type_key(word) {
                    s.next = w.now.saturating_add(*delay);
                }
            }
            Action::Hold { throttle: Some(t), .. }
                if w.now >= s.next && w.keys_waiting() == 0 && fields.matches(w, &t.ready) =>
            {
                let word = if held.get() {
                    if fields.get(w, &t.value).unwrap_or(0) == 0 {
                        return;
                    }
                    t.words[0]
                } else if s.resume != 0 {
                    t.words[std::mem::take(&mut s.resume) % t.words.len()]
                } else {
                    return;
                };
                if w.type_key(word) {
                    s.next = w.now.saturating_add(t.delay);
                }
            }
            _ => {}
        }
    }

    fn at(&mut self, which: usize, w: &mut World, regs: &mut Regs) {
        if self.shared.typing_at(&self.spec, which, w) {
            return;
        }
        let offset = self.spec.enter.len() + self.spec.leave.len();
        if which < offset {
            self.state.inside = which < self.spec.enter.len();
            return;
        }
        let held = &self.shared.flags[&self.spec.name].held;
        let fields = &self.shared.fields;
        match &self.spec.action {
            Action::Pause { .. } if self.state.pending && self.active(w) => {
                held.set(true);
                self.state.pending = false;
            }
            Action::Marks(_) => {
                if let Some(chart) = self.shared.charts.iter().find(|chart| chart.change == self.spec.name) {
                    if which == offset { chart.settle(fields, w, regs) } else { chart.finish(fields, w) }
                }
            }
            Action::Hold { rules, .. } if held.get() => {
                let rule = &rules[which - offset];
                if !fields.matches(w, &rule.when) || !rule.unless.is_empty() && fields.matches(w, &rule.unless) {
                    return;
                }
                if let Some((name, value)) = &rule.set {
                    fields.set(w, name, *value);
                }
                if let Some(words) = &rule.typed {
                    self.state.queue.extend(words);
                    type_more(w, &mut self.state.queue);
                }
                if let Some(to) = &rule.jump {
                    regs[EIP] = regs[EIP].wrapping_add(to.0.at).wrapping_sub(rule.at.0.at);
                }
            }
            _ => {}
        }
    }

    fn room(&self) -> Room {
        match self.spec.action {
            Action::Panel { width, .. } if self.state.inside => Room { right: width, ..Room::default() },
            _ => Room::default(),
        }
    }

    fn paint(&self, w: &World, canvas: &mut Canvas) {
        if !self.active(w) {
            return;
        }
        self.shared.note(canvas, self.said(w));
        match &self.spec.action {
            Action::Picture { .. } => {
                if let Some(a) = &self.art {
                    a.draw(canvas);
                }
            }
            Action::Panel { width, title, lines } => {
                let layout = canvas.layout;
                let x = layout.left + layout.game.0 + layout.taken.right;
                if let Some(font) = &self.shared.font {
                    font.page(canvas, x, *width, title, lines.iter().map(|l| self.shared.fields.expand(w, l)));
                }
            }
            Action::Marks(_) => {
                let chart = self.shared.charts.iter().find(|chart| chart.change == self.spec.name);
                if let Some((chart, font)) = chart.zip(self.shared.font.as_ref()) {
                    chart.draw(&self.shared.fields, w, font, canvas);
                }
            }
            Action::Help { title, .. } if self.held() => {
                if let Some(font) = &self.shared.font {
                    let wide = canvas.layout.game.0;
                    let mut title = title.clone();
                    if let Some(book) = &self.book {
                        if let Some((title, lines)) = book.leaf(&self.shared.fields, w, self.state.leaf, font.letters(wide)) {
                            font.page(canvas, canvas.layout.left, wide, &title, lines.into_iter());
                            return;
                        }
                        if book.leaves(&self.shared.fields, w) > 1 {
                            title = heading(&title, "D: NEXT PAGE", font.letters(wide));
                        }
                    }
                    let lines = self
                        .shared
                        .help
                        .iter()
                        .filter(|line| self.shared.flags[&line.change].on.get() && self.shared.fields.matches(w, &line.when))
                        .flat_map(|line| line.text.to_uppercase().lines().map(str::to_string).collect::<Vec<_>>());
                    font.page(canvas, canvas.layout.left, wide, &title, lines);
                }
            }
            _ => {}
        }
    }
}
