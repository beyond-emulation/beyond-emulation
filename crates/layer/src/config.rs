use crate::fields::{At, Fields, Test};
use crate::guide::Guide;
use crate::paint::Theme;
use crate::way::Marks;
use serde::Deserialize;
use session::{key_name, key_number, Place};
use std::collections::BTreeMap;

#[derive(Clone, Deserialize)]
#[serde(try_from = "String")]
pub struct Key(pub String);

impl TryFrom<String> for Key {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        key_number(&s).and_then(key_name).map(|k| Self(k.to_string())).ok_or_else(|| format!("unknown key {s}"))
    }
}

#[derive(Clone, Deserialize)]
#[serde(try_from = "String")]
pub struct Stick {
    pub sign: i32,
    pub name: String,
}

impl TryFrom<String> for Stick {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let (sign, name) = s.strip_prefix('-').map_or((1, s.trim_start_matches('+')), |name| (-1, name));
        Ok(Self { sign, name: name.to_string() })
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mouse {
    pub way: Stick,
    pub with: String,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub fields: BTreeMap<String, String>,
    pub change: Vec<Spec>,
    pub typing: Option<Typing>,
    pub theme: Option<Theme>,
    pub bench: Option<crate::bench::Format>,
    pub hands: BTreeMap<String, Hands>,
    pub chart: Option<crate::trail::Spec>,
}

#[derive(Clone, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Hands {
    pub minus: Vec<Key>,
    pub plus: Vec<Key>,
    pub sticks: Vec<Stick>,
    pub mute: Vec<Stick>,
    pub buttons: Vec<usize>,
    pub aim: Vec<Stick>,
    pub mouse: Option<Mouse>,
    pub of: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Typing {
    pub from: At,
    pub to: At,
    pub rest: u64,
}

#[derive(Deserialize)]
pub struct Spec {
    pub name: String,
    #[serde(default = "yes")]
    pub on: bool,
    #[serde(default)]
    pub when: Vec<Test>,
    #[serde(default)]
    pub unless: Vec<Test>,
    #[serde(default)]
    pub enter: Vec<At>,
    #[serde(default)]
    pub leave: Vec<At>,
    pub help: Option<String>,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Action {
    Key {
        key: Key,
        to: Key,
    },
    Keys {
        bindings: Vec<[Key; 2]>,
        #[serde(default)]
        also: Vec<Also>,
        #[serde(default)]
        tap: u64,
    },
    Type {
        bindings: Vec<Binding>,
    },
    Point {
        #[serde(default)]
        spots: Vec<Spot>,
        #[serde(default)]
        click: Option<[String; 2]>,
        #[serde(default)]
        within: Option<[[u32; 2]; 2]>,
        follow: Option<Follow>,
        #[serde(default)]
        acts: Vec<Act>,
        #[serde(default)]
        ready: Vec<Test>,
        wait: u64,
        press: Key,
        tap: u64,
    },
    Pause {
        key: Key,
        #[serde(default)]
        safe: Vec<At>,
    },
    Speed {
        key: Key,
        rates: Vec<f32>,
    },
    Slots {
        save: Key,
        load: Key,
        slot: String,
    },
    Number {
        place: At,
        old: Vec<u8>,
        new: Vec<u8>,
    },
    Pace {
        at: At,
        rates: Vec<f64>,
        first: usize,
        slower: Key,
        faster: Key,
        cycles: u32,
        #[serde(default)]
        say: String,
        each: Option<String>,
        #[serde(default)]
        long: Vec<At>,
        #[serde(default = "same")]
        hurry: u32,
    },
    Axes {
        at: At,
        #[serde(default)]
        axis: Vec<Axis>,
        #[serde(default)]
        sets: Vec<Levers>,
        #[serde(default)]
        stop: Vec<Key>,
    },
    Reticle {
        center: [usize; 2],
    },
    Flag {
        #[serde(default)]
        choices: Vec<String>,
        #[serde(default)]
        numbers: Vec<u32>,
        #[serde(default)]
        first: usize,
    },
    Steer {
        directions: Vec<Vec<Key>>,
        facing: String,
        unit: usize,
        forward: u16,
        left: u16,
        right: u16,
        delay: u64,
        #[serde(default)]
        ready: Vec<Test>,
        stopped_by: Option<String>,
    },
    Hold {
        key: Key,
        #[serde(default)]
        available: Vec<Test>,
        #[serde(default)]
        block: Vec<Key>,
        #[serde(default)]
        suspend: Vec<Test>,
        #[serde(default)]
        rules: Vec<Rule>,
        throttle: Option<Throttle>,
    },
    Picture {
        original: String,
        replacement: String,
        #[serde(default)]
        tolerance: u8,
        #[serde(default)]
        misses: usize,
    },
    Panel {
        width: usize,
        title: String,
        lines: Vec<String>,
    },
    Marks(Marks),
    Guide(Guide),
    Notes {
        notes: Vec<Note>,
    },
    Help {
        key: Key,
        title: String,
        #[serde(default)]
        book: Vec<String>,
    },
    Away {
        say: String,
        back: String,
    },
}

fn one() -> f64 {
    1.
}

fn same() -> u32 {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Levers {
    #[serde(default)]
    pub when: Vec<Test>,
    pub axis: Vec<Axis>,
    pub help: Option<String>,
    pub say: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Axis {
    pub value: String,
    pub by: Option<String>,
    #[serde(default)]
    pub minus: Vec<Key>,
    #[serde(default)]
    pub plus: Vec<Key>,
    #[serde(default)]
    pub sticks: Vec<Stick>,
    #[serde(default)]
    pub mute: Vec<Stick>,
    #[serde(default)]
    pub least: Vec<i32>,
    #[serde(default)]
    pub most: Vec<i32>,
    #[serde(default = "one")]
    pub grain: f64,
    #[serde(default)]
    pub rise: i32,
    #[serde(default)]
    pub fall: i32,
    #[serde(default)]
    pub own: bool,
    #[serde(default)]
    pub glide: bool,
    #[serde(default)]
    pub hold: bool,
    #[serde(default)]
    pub share: bool,
    #[serde(default)]
    pub add: bool,
    pub below: Option<String>,
    pub home: Option<Home>,
    pub again: Option<[i32; 2]>,
    pub of: Option<String>,
    pub mouse: Option<Mouse>,
    #[serde(default)]
    pub aim: Vec<Stick>,
    #[serde(default)]
    pub pace: i32,
    pub far: Option<i32>,
    pub finer: Option<String>,
    pub within: Option<[i32; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Home {
    pub value: String,
    #[serde(default)]
    pub to: i32,
    #[serde(default)]
    pub near: i32,
    #[serde(default)]
    pub reach: i32,
    pub with: Option<String>,
    /// While this holds it stays where he left it.
    #[serde(default)]
    pub unless: Vec<Test>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Also {
    pub when: Vec<Test>,
    #[serde(default)]
    pub bindings: Vec<[Key; 2]>,
    #[serde(default)]
    pub quiet: Vec<Key>,
    #[serde(default)]
    pub once: bool,
    pub help: Option<String>,
    pub hold: Option<Hold>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub at: Option<At>,
    pub end: Option<At>,
    #[serde(default)]
    pub when: Vec<Test>,
    #[serde(default, rename = "while")]
    pub keep: Vec<Test>,
    #[serde(default)]
    pub ms: u64,
    pub say: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hold {
    pub ms: u64,
    pub say: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    #[serde(default)]
    pub set: BTreeMap<String, u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Act {
    pub button: usize,
    #[serde(default)]
    pub when: Vec<Test>,
    pub within: Option<[[u32; 2]; 2]>,
    pub to: Option<[u32; 2]>,
    pub press: Option<Key>,
    pub say: Option<String>,
    pub help: Option<String>,
}

impl Act {
    pub fn holds(&self, at: (u32, u32)) -> bool {
        self.within.is_none_or(|[across, along]| (across[0]..=across[1]).contains(&at.0) && (along[0]..=along[1]).contains(&at.1))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spot {
    pub keys: Vec<Key>,
    #[serde(default)]
    pub when: Vec<Test>,
    pub set: BTreeMap<String, u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub at: At,
    #[serde(default)]
    pub when: Vec<Test>,
    #[serde(default)]
    pub unless: Vec<Test>,
    pub set: Option<(String, u32)>,
    pub jump: Option<At>,
    pub typed: Option<Vec<u16>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Throttle {
    pub value: String,
    pub words: Vec<u16>,
    pub delay: u64,
    #[serde(default)]
    pub ready: Vec<Test>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub key: Key,
    #[serde(default)]
    pub modifiers: Vec<Key>,
    #[serde(default)]
    pub when: Vec<Test>,
    pub words: Vec<u16>,
}

impl Axis {
    fn whole(&self) -> bool {
        let apart = |reach: &[i32], side: i32| matches!(reach[..], [first, full] if full != first && self.value(self.count(side, None) * side) != full);
        !apart(&self.least, -1) && !apart(&self.most, 1)
    }
}

impl Spec {
    pub fn places(&self) -> Vec<Place> {
        let mut p: Vec<_> = self.enter.iter().chain(&self.leave).map(|a| a.0.clone()).collect();
        match &self.action {
            Action::Pause { safe, .. } => p.extend(safe.iter().map(|a| a.0.clone())),
            Action::Hold { rules, .. } => p.extend(rules.iter().map(|r| r.at.0.clone())),
            Action::Pace { at, long, .. } => p.extend(std::iter::once(at).chain(long).map(|a| a.0.clone())),
            Action::Axes { at, .. } => p.push(at.0.clone()),
            Action::Notes { notes } => p.extend(notes.iter().flat_map(|note| note.at.iter().chain(&note.end)).map(|a| a.0.clone())),
            Action::Marks(marks) => p.extend(marks.exact.iter().flat_map(|exact| std::iter::once(&exact.at).chain(exact.end.iter().map(|end| &end.at))).map(|a| a.0.clone())),
            _ => {}
        }
        p
    }

    pub fn validate(&self, fields: &Fields) -> Result<(), String> {
        let check = |tests: &[Test]| tests.iter().try_for_each(|test| fields.require(&test.name));
        check(&self.when)?;
        check(&self.unless)?;
        match &self.action {
            Action::Reticle { .. } | Action::Notes { .. } | Action::Guide(_) if !self.enter.is_empty() || !self.leave.is_empty() => {
                return Err("use field conditions for a reticle and for notes".into())
            }
            Action::Notes { notes } => {
                if notes.is_empty() || notes.iter().any(|note| note.at.is_some() != (note.ms > 0) || note.at.is_none() && (note.end.is_some() || !note.keep.is_empty())) {
                    return Err("a note with a place needs its time, one without a place stands as long as its tests hold".into());
                }
                notes.iter().try_for_each(|note| check(&note.when).and_then(|()| check(&note.keep)))?;
            }
            Action::Guide(guide) => guide.validate(fields)?,
            Action::Number { old, new, .. } if old.len() != new.len() || old.is_empty() => {
                return Err("the byte lists must be the same nonzero length".into())
            }
            Action::Pace { rates, first, cycles, long, hurry, .. } => {
                if *hurry == 0 || long.is_empty() != (*hurry == 1) {
                    return Err("long jobs need places and how many times faster the machine runs through them".into());
                }
                if *first >= rates.len() || *cycles == 0 || rates.iter().any(|r| !r.is_finite() || *r < 1.) {
                    return Err("supply rates of at least one a second, the first of them, and the cycles".into());
                }
            }
            Action::Axes { axis, sets, .. } => {
                sets.iter().try_for_each(|set| check(&set.when))?;
                for a in axis.iter().chain(sets.iter().flat_map(|set| &set.axis)) {
                    fields.require(&a.value)?;
                    a.below.iter().try_for_each(|name| fields.require(name))?;
                    a.home.iter().flat_map(|home| home.unless.iter().map(|test| &test.name).chain([&home.value])).try_for_each(|name| fields.require(name))?;
                    a.finer.iter().chain(&a.of).try_for_each(|name| fields.require(name))?;
                    if a.grain < 1. || a.add && a.grain.fract() != 0. || !a.whole() {
                        return Err(format!("the values of {} must be whole grains apart", a.value));
                    }
                    if a.again.map_or(a.of.is_some(), |[first, then]| first < 1 || then < 1 || a.most.len() != 1 || !a.least.is_empty()) {
                        return Err(format!("a trigger puts one number into {}, again after so many steps, then every so many", a.value));
                    }
                    if a.mouse.as_ref().is_some_and(|mouse| !matches!(mouse.way.name.as_str(), "x" | "y")) || a.aim.is_empty() != (a.pace == 0) {
                        return Err(format!("{}: a mouse goes x or y, a stick that aims needs its pace", a.value));
                    }
                }
            }
            Action::Flag { choices, numbers, first } if choices.len() != numbers.len() || *first >= choices.len().max(1) || numbers.contains(&0) => {
                return Err("supply a number for each choice, and the first of them".into())
            }
            Action::Keys { also, .. } => also.iter().try_for_each(|more| check(&more.when))?,
            Action::Point { spots, ready, click, within, follow, acts, .. } => {
                if spots.is_empty() && click.is_none() {
                    return Err("supply spots or the pointer a click sets".into());
                }
                if click.is_none() && (follow.is_some() || !acts.is_empty()) {
                    return Err("supply the pointer that follows the mouse".into());
                }
                follow.iter().flat_map(|follow| follow.set.keys()).try_for_each(|name| fields.require(name))?;
                acts.iter().try_for_each(|act| check(&act.when))?;
                if within.is_some_and(|within| click.is_none() || within.iter().any(|[least, most]| least > most)) {
                    return Err("supply the least and the most across and down for the pointer a click sets".into());
                }
                check(ready)?;
                click.iter().flatten().try_for_each(|name| fields.require(name))?;
                for spot in spots {
                    check(&spot.when)?;
                    spot.set.keys().try_for_each(|name| fields.require(name))?;
                }
            }
            Action::Speed { rates, .. } if rates.is_empty() || rates.iter().any(|r| !r.is_finite() || *r <= 0.) => {
                return Err("supply positive speeds".into())
            }
            Action::Slots { slot, save, load, .. } if slot.is_empty() || save.0 == load.0 => {
                return Err("supply a slot and distinct keys".into())
            }
            Action::Steer { directions, unit, facing, ready, .. } => {
                if directions.is_empty() || directions.iter().any(Vec::is_empty) || *unit == 0 {
                    return Err("supply directions and a nonzero facing unit".into());
                }
                fields.require(facing)?;
                check(ready)?;
            }
            Action::Type { bindings } => {
                for b in bindings {
                    check(&b.when)?;
                    if b.words.is_empty() {
                        return Err("no words for binding".into());
                    }
                }
            }
            Action::Hold { suspend, rules, throttle, available, .. } => {
                check(suspend)?;
                check(available)?;
                for r in rules {
                    check(&r.when)?;
                    check(&r.unless)?;
                    if let Some((field, _)) = &r.set {
                        fields.require(field)?;
                    }
                    if let Some(to) = &r.jump {
                        if to.0.part != r.at.0.part {
                            return Err("a jump must stay in its program part".into());
                        }
                    }
                }
                if let Some(t) = throttle {
                    fields.require(&t.value)?;
                    check(&t.ready)?;
                    if t.words.is_empty() {
                        return Err("supply a stop word and speeds".into());
                    }
                }
            }
            Action::Panel { width, .. } if *width == 0 => return Err("supply a panel width".into()),
            Action::Marks(marks) => marks.validate(fields)?,
            _ => {}
        }
        Ok(())
    }

    pub fn help_lines(&self) -> Vec<(Vec<Test>, String)> {
        let more = match &self.action {
            Action::Keys { also, .. } => also.iter().filter_map(|more| Some((more.when.clone(), more.help.clone()?))).collect(),
            Action::Axes { sets, .. } => sets.iter().filter_map(|set| Some(([&self.when[..], &set.when].concat(), set.help.clone()?))).collect(),
            Action::Point { acts, .. } if !acts.is_empty() => acts.iter().filter_map(|act| Some(([&self.when[..], &act.when].concat(), act.help.clone()?))).collect(),
            Action::Point { spots, ready, .. } if !spots.is_empty() => {
                return spots.iter().filter_map(|spot| Some(([&self.when[..], ready, &spot.when].concat(), self.help.clone()?))).collect();
            }
            _ => Vec::new(),
        };
        self.help_line().map(|line| (self.when.clone(), line)).into_iter().chain(more).collect()
    }

    pub fn page_lines(&self) -> Vec<(Vec<Test>, String)> {
        match (&self.action, self.help.as_deref().and_then(|help| help.split_once(", "))) {
            (Action::Slots { save, load, .. }, Some((saves, loads))) => [(save, saves), (load, loads)].map(|(key, text)| (self.when.clone(), format!("{}  {text}", told(&key.0)))).into(),
            _ => self.help_lines(),
        }
    }

    pub fn help_line(&self) -> Option<String> {
        let label = match &self.action {
            Action::Keys { .. } | Action::Point { .. } | Action::Axes { .. } | Action::Pace { .. } | Action::Flag { .. } | Action::Marks(_) => return self.help.clone(),
            Action::Key { key, to } => return Some(format!("{}  {}", told(&key.0), self.help.clone().unwrap_or_else(|| told(&to.0)))),
            Action::Type { bindings } => {
                let mut groups: Vec<(String, Vec<&str>)> = Vec::new();
                for b in bindings {
                    let held = listed(b.modifiers.iter().map(|key| ["ctrl", "alt", "shift"].into_iter().find(|either| key.0.ends_with(either)).unwrap_or(&key.0)), "/");
                    match groups.iter_mut().find(|group| group.0 == held) {
                        Some((_, keys)) => keys.push(&b.key.0),
                        None => groups.push((held, vec![&b.key.0])),
                    }
                }
                let group = |(held, keys): (String, Vec<&str>)| if held.is_empty() { listed(keys, ", ") } else { format!("{held}+{}", listed(keys, ", ")) };
                groups.into_iter().map(group).collect::<Vec<_>>().join(" or ")
            }
            Action::Slots { save, load, .. } => format!("{} / {}", told(&save.0), told(&load.0)),
            Action::Help { key, .. } | Action::Hold { key, .. } | Action::Pause { key, .. } | Action::Speed { key, .. } => told(&key.0),
            Action::Steer { directions, .. } => listed(directions.iter().flatten().map(|key| key.0.as_str()), ", "),
            _ => return None,
        };
        Some(format!("{}  {}", label, self.help.as_ref().unwrap_or(&self.name)))
    }
}

const ARROWS: [&str; 4] = ["up", "right", "down", "left"];
const ON_THE_PAD: [(&str, &str); 4] = [("kp8", "up"), ("kp6", "right"), ("kp2", "down"), ("kp4", "left")];
const HALVES: [(&str, &str); 4] = [("kp", "Keypad"), ("page", "Page"), ("left", "Left"), ("right", "Right")];

fn told(key: &str) -> String {
    let risen = |word: &str| word[..1].to_uppercase() + &word[1..];
    let halves = HALVES.iter().find_map(|(half, word)| Some((word, key.strip_prefix(half).filter(|rest| !rest.is_empty())?)));
    match halves {
        Some((word, rest)) => format!("{word} {}", risen(rest)),
        None if key == "escape" => "Esc".into(),
        None => risen(key),
    }
}

fn listed<'a>(keys: impl IntoIterator<Item = &'a str>, between: &str) -> String {
    let all: Vec<_> = keys.into_iter().collect();
    let has = |key: &str| all.contains(&key);
    let mut names: Vec<String> = Vec::new();
    for key in &all {
        if ON_THE_PAD.iter().any(|(pad, arrow)| pad == key && has(arrow)) {
            continue;
        }
        let name = if ARROWS.contains(key) && ARROWS.iter().all(|arrow| has(arrow)) { "Arrows".into() } else { told(key) };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.join(between)
}
