use crate::listen::Ear;
use crate::screen::Screen;
use crate::tick::Tick;
use game::{read, Game, With};
use machine::{disk, sha256, typed_key, DISK, FRAME_MS, RAM, VIDEO};
use session::{Put, Script, Session, Take};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use toml::Table;

const TAIL: usize = 0x41C;
const RING: std::ops::Range<usize> = 0x41E..0x43E;
const FIELD: &str = "mouse";
const REACH: &str = "reach.toml";
const SIDE: &str = "side";
const MODE: usize = 0x449;
const ROWS: usize = 0x484;

#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    Type(u16),
    Down(String),
    Up(String),
    Point([i32; 4]),
    Look,
    Move([i32; 2]),
    Press([i32; 2], usize, bool),
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Pointer {
    seen: (i32, i32),
    at: Option<(i32, i32)>,
    pressed: i32,
}

#[derive(Clone, Default)]
pub struct Play {
    pub name: String,
    pub how: String,
    pub changed: Vec<(String, Vec<u8>)>,
    pub from: Option<PathBuf>,
    pub script: String,
    pub acts: Vec<(u64, Act)>,
    pub end: Option<u64>,
    pub leaves: Option<(String, Vec<u8>)>,
    pub leave: Option<PathBuf>,
    pub pointer: Pointer,
    pub player: Option<Vec<u8>>,
    pub under: Vec<(u32, u8)>,
    pub ending: Option<(u64, String)>,
}

pub struct Driver {
    script: Script,
    acts: Vec<(u64, Act)>,
    at: usize,
    begun: bool,
    end: Option<u64>,
    pub done: Vec<(u64, Act)>,
    pub pointer: Pointer,
}

fn text(path: &Path) -> Result<String, String> {
    String::from_utf8(read(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

fn number(text: &str) -> Result<u64, String> {
    text.parse().map_err(|_| format!("{text} is no number"))
}

fn place(session: &mut Session, [x, y]: [i32; 2], (wide, high): (i32, i32)) -> (i32, i32) {
    let (across, down) = session.layout().game;
    let (across, down) = (across as i32, down as i32);
    let ram = session.machine.memory(RAM);
    let screen = Screen::of(ram[MODE], ram[ROWS]);
    let on_grid = |at: i32, of: i32, room: i32, dots: i32| {
        if screen.is_text() || room % dots != 0 { at * room / of.max(1) } else { at * dots / of.max(1) * (room / dots) }
    };
    (on_grid(x, wide, across, screen.wide), on_grid(y, high, down, screen.high))
}

impl Act {
    pub fn on(&self, session: &mut Session) {
        match self {
            Act::Type(key) => drop(session.type_key(*key)),
            Act::Down(name) => drop(session.key(name, true, false)),
            Act::Up(name) => drop(session.key(name, false, false)),
            Act::Point([x, y, wide, high]) => {
                let (x, y) = place(session, [*x, *y], (*wide, *high));
                session.mouse(x, y, 0, 0);
            }
            Act::Look | Act::Move(_) | Act::Press(..) => {}
        }
    }
}

impl Pointer {
    fn on(&mut self, act: &Act, session: &mut Session) {
        let (across, down) = session.layout().game;
        match act {
            Act::Look => {
                let (wide, high, _) = session.machine.picture();
                self.seen = (wide as i32, high as i32);
            }
            Act::Move(at) => {
                let (x, y) = place(session, *at, self.seen);
                let (from_x, from_y) = self.at.unwrap_or((across as i32 / 2, down as i32 / 2));
                session.mouse(x, y, x - from_x, y - from_y);
                self.at = Some((x, y));
            }
            Act::Press(at, button, pressed) => {
                let (x, y) = self.at.unwrap_or(place(session, *at, self.seen));
                session.click(x, y, *button, *pressed);
                self.pressed += if *pressed { 1 } else { -1 };
            }
            other => other.on(session),
        }
    }

    fn put(&self, to: &mut Put) {
        let (x, y) = self.at.unwrap_or_default();
        to.list([self.seen.0, self.seen.1, self.at.is_some() as i32, x, y].map(|one| one as u32 as u64));
    }

    fn take(from: &mut Take) -> Result<Pointer, String> {
        let [wide, high, there, x, y] = from.list()?.try_into().map_err(|_| "the pointer beside the moment does not fit")?;
        Ok(Pointer { seen: (wide as u32 as i32, high as u32 as i32), at: (there != 0).then_some((x as u32 as i32, y as u32 as i32)), pressed: 0 })
    }
}

impl Driver {
    pub fn new(play: &Play) -> Result<Driver, String> {
        Ok(Driver { script: Script::new(&play.script)?, acts: play.acts.clone(), at: 0, begun: false, end: play.end, done: Vec::new(), pointer: play.pointer })
    }

    pub fn again(done: &[(u64, Act)], end: u64, pointer: Pointer) -> Driver {
        Driver { script: Script::default(), acts: done.to_vec(), at: 0, begun: false, end: Some(end), done: Vec::new(), pointer }
    }

    pub fn rests(&self, session: &Session) -> bool {
        self.pointer.pressed == 0 && session.held().is_empty()
    }

    pub fn longer(&mut self) {
        self.end = self.end.map(|end| end + FRAME_MS);
    }

    pub fn drive(&mut self, session: &mut Session) -> Result<bool, String> {
        let now = session.clock();
        if !self.begun {
            self.begun = true;
            self.at = self.acts.partition_point(|act| act.0 < now);
        }
        if self.end.is_some_and(|end| now >= end) || self.end.is_none() && self.at == self.acts.len() && self.script.done(session) {
            return Ok(false);
        }
        let word = |session: &mut Session, at: usize| session.world().word(at);
        let (tail, held) = (word(session, TAIL) as usize + 0x400, session.held());
        self.script.step(session)?;
        let (new, down) = (word(session, TAIL) as usize + 0x400, session.held());
        let mut at = tail;
        while at != new {
            self.done.push((now, Act::Type(word(session, at))));
            at = if at + 2 >= RING.end { RING.start } else { at + 2 };
        }
        self.done.extend(held.iter().filter(|key| !down.contains(key)).map(|key| (now, Act::Up(key.to_string()))));
        self.done.extend(down.iter().filter(|key| !held.contains(key)).map(|key| (now, Act::Down(key.to_string()))));
        while let Some((_, act)) = self.acts.get(self.at).filter(|act| act.0 <= now) {
            self.pointer.on(act, session);
            self.done.push((now, act.clone()));
            self.at += 1;
        }
        Ok(true)
    }
}

impl Play {
    pub fn open(&self, game: &Game, bare: bool) -> Result<Session, String> {
        let core = Some(game::recording_core());
        match &self.from {
            Some(path) => game.load_with(&game.moment(&path.to_string_lossy())?, &With { bare, ..With::default() }),
            None => game.start_with(&With { how: &self.how, changed: self.changed.clone(), bare, core, ..With::default() }),
        }
    }

    pub fn ended(&self, session: &Session, whole: bool) -> Option<bool> {
        let (_, prints) = self.ending.as_ref().filter(|one| one.0 == session.clock())?;
        let areas: &[&str] = if whole { &[RAM, VIDEO, DISK] } else { &[DISK] };
        let own: Vec<String> = areas.iter().map(|area| sha256::hex(session.machine.memory(area))).collect();
        Some(prints.ends_with(&own.join("/")))
    }

    pub fn ear(&self) -> Option<Ear> {
        Ear::of(&game::recording_core())
    }

    pub fn tick(&self) -> Option<Tick> {
        Tick::of(&game::recording_core())
    }

    pub fn reached(&self, session: &Session) -> Option<bool> {
        let (name, wanted) = self.leaves.as_ref()?;
        let image = session.machine.memory(DISK);
        let there: Vec<u8> = disk::spans_of(image, name)?.into_iter().flat_map(|span| image[span].iter().copied()).collect();
        Some(there == *wanted)
    }
}

pub fn beside(moment: &Path, pointer: &Pointer, under: &[(u32, u8)], player: &[u8]) -> Result<(), String> {
    let mut to = Put::default();
    pointer.put(&mut to);
    to.bytes(player);
    to.list(under.iter().flat_map(|one| [one.0 as u64, one.1 as u64]));
    let path = moment.with_extension(SIDE);
    std::fs::write(&path, to.into_bytes()).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn scripted(name: &str, path: &Path, ms: Option<u64>, from: Option<PathBuf>) -> Result<Play, String> {
    let mut play = if path.to_string_lossy().ends_with(REACH) { reach(path)? } else { Play { script: text(path)?, ..Play::default() } };
    play.name = name.to_string();
    play.end = ms.or(play.end);
    if let Some(side) = from.as_ref().map(|from| from.with_extension(SIDE)).filter(|side| side.is_file()) {
        let kept = read(&side)?;
        let mut kept = Take::new(&kept);
        play.pointer = Pointer::take(&mut kept)?;
        play.player = Some(kept.bytes()?.to_vec());
        if !kept.is_empty() {
            play.under = kept.list()?.chunks_exact(2).map(|one| (one[0] as u32, one[1] as u8)).collect();
        }
    }
    play.from = from;
    Ok(play)
}

fn strokes(word: &str, at: &mut u64, to: &mut Vec<(u64, Act)>) -> Result<(), String> {
    let bits: Vec<&str> = word.split('/').collect();
    let time = |n: usize, usual: u64| bits.get(n).map_or(Ok(usual), |text| number(text));
    let mut stroke = |keys: &[&str], hold: u64, rest: u64| {
        to.extend(keys.iter().map(|key| (*at, Act::Down(key.to_string()))));
        to.extend(keys.iter().map(|key| (*at + hold, Act::Up(key.to_string()))));
        *at += hold + rest;
    };
    match bits[..] {
        ["wait", ms] => *at += number(ms)?,
        ["text", text] => (0..text.len()).for_each(|n| stroke(&[&text[n..n + 1]], 60, 70)),
        ["repeat", count, key, hold, rest] => {
            for _ in 0..number(count)? {
                stroke(&key.split('+').collect::<Vec<_>>(), number(hold)?, number(rest)?);
            }
        }
        [kind @ ("click" | "rightclick" | "move"), x, y, ..] => {
            let place = [number(x)? as i32, number(y)? as i32];
            let (hold, rest) = (time(3, 100)?.max(FRAME_MS), time(4, 180)?);
            to.push((*at, Act::Move(place)));
            if kind != "move" {
                let button = (kind == "rightclick") as usize;
                to.extend([(*at, Act::Press(place, button, true)), (*at + hold, Act::Press(place, button, false))]);
            }
            *at += hold + rest;
        }
        [key, ..] => stroke(&key.split('+').collect::<Vec<_>>(), time(1, 80)?, time(2, 150)?),
        [] => {}
    }
    Ok(())
}

fn reach(path: &Path) -> Result<Play, String> {
    let odd = |what: &str| format!("{}: {what}", path.display());
    let told: Table = text(path)?.parse().map_err(|e| format!("{}: {e}", path.display()))?;
    let count = |of: &Table, name: &str| of.get(name).and_then(|one| one.as_integer()).map(|one| one as u64).ok_or_else(|| odd(&format!("{name} is missing")));
    let mut at = count(&told, "start")?;
    let end = at + count(&told, "ms")?;
    let mut acts = Vec::new();
    for step in told.get("steps").and_then(|steps| steps.as_array()).ok_or_else(|| odd("steps are missing"))? {
        let step = step.as_table().ok_or_else(|| odd("a step is no table"))?;
        let words = step.get("play").and_then(|words| words.as_str()).ok_or_else(|| odd("a step says nothing"))?;
        acts.push((at, Act::Look));
        for word in words.to_ascii_lowercase().split_whitespace() {
            strokes(word, &mut at, &mut acts)?;
        }
        if at != count(step, "at")? {
            return Err(odd(&format!("{words} ends at {at}")));
        }
    }
    let prints = told.get("terminal").and_then(|prints| prints.as_str()).unwrap_or_default().to_string();
    Ok(Play { acts, end: Some(end), ending: (!prints.is_empty()).then_some((end, prints)), ..Play::default() })
}

fn typed(words: &BTreeMap<String, u16>, name: &str) -> Result<u16, String> {
    let hex = || name.strip_prefix("0x").and_then(|digits| u16::from_str_radix(digits, 16).ok());
    words.get(name).copied().or_else(hex).or_else(|| typed_key(name)).ok_or_else(|| format!("{name} cannot be typed"))
}

pub fn chain(game: &Game, name: &str, kept: &Path) -> Result<Vec<Play>, String> {
    let told: Table = text(&game.path(&format!("play/{name}.toml")))?.parse().map_err(|e| format!("{name}: {e}"))?;
    let odd = |what: &str| format!("the play {name}: {what}");
    let clock = told.get("clock").and_then(|clock| clock.as_table()).ok_or_else(|| odd("clock is missing"))?;
    let save = told.get("save").and_then(|save| save.as_str()).ok_or_else(|| odd("save is missing"))?;
    let a_second = clock.get("ticks_per_second").and_then(|ticks| ticks.as_integer()).ok_or_else(|| odd("ticks_per_second is missing"))? as u64;
    let size: Vec<i32> = clock.get(FIELD).and_then(|size| size.as_array()).map(|size| size.iter().filter_map(|one| Some(one.as_integer()? as i32)).collect()).unwrap_or_default();
    let words = clock.get("words").and_then(|words| words.as_table()).map(|words| words.iter().filter_map(|(key, word)| Some((key.clone(), word.as_integer()? as u16))).collect()).unwrap_or_default();
    let ms = |ticks: u64| (ticks * 1000 + a_second * FRAME_MS / 2) / (a_second * FRAME_MS) * FRAME_MS;
    let mut plays = Vec::new();
    for (row, line) in text(&game.path(&format!("play/{name}.ticks")))?.lines().enumerate() {
        let [_, stop, _, events] = line.splitn(4, ' ').collect::<Vec<_>>()[..] else { return Err(odd(&format!("row {} is cut short", row + 1))) };
        let (mut script, mut after) = (String::new(), Vec::new());
        for event in events.split(';') {
            let (when, what) = event.split_once(' ').ok_or_else(|| odd(event))?;
            match (when.strip_prefix('@'), what.strip_prefix("key ")) {
                (Some(tick), _) => after.push((number(tick)?, what)),
                (None, Some(key)) => script += &format!("{} type {key}\n", when.trim_end_matches("ms")),
                _ => {}
            }
        }
        let file = |which: usize, ending: &str| kept.join(format!("{which}.{ending}"));
        let changed = if row == 0 { Vec::new() } else { vec![(save.to_string(), read(&file(row, "save"))?)] };
        let (mut acts, mut last) = (Vec::new(), None);
        for line in text(&file(row + 1, "log"))?.lines().filter(|line| !line.starts_with('=')) {
            let mut told = line.split_whitespace();
            let (Some(which), Some(when), Some(key)) = (told.next(), told.next(), told.next()) else { continue };
            let when = number(when)?;
            let event = which.parse::<usize>().ok().and_then(|which| after.get(which));
            last = event.map(|event| (when, event.0)).or(last);
            let act = match (key, event.map(|event| event.1.split_whitespace().collect::<Vec<_>>())) {
                ("mouse", Some(event)) => match event[..] {
                    ["mouse", x, y, "0"] if size.len() == 2 => Act::Point([number(x)? as i32, number(y)? as i32, size[0], size[1]]),
                    ["shot", _] => continue,
                    _ => return Err(odd(&format!("row {}: {line}", row + 1))),
                },
                ("-" | "look", _) => continue,
                (key, _) => Act::Type(typed(&words, key)?),
            };
            acts.push((when, act));
        }
        let (when, tick) = last.ok_or_else(|| odd(&format!("row {} has no key at a known time", row + 1)))?;
        let end = Some(when + ms(number(stop)?.saturating_sub(tick)));
        let leaves = Some((save.to_string(), read(&file(row + 1, "save"))?));
        plays.push(Play { name: format!("{name} {}", row + 1), changed, script, acts, end, leaves, ..Play::default() });
    }
    Ok(plays)
}
