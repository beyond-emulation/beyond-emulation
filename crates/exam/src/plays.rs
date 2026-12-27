use game::{Game, With};
use machine::{disk, DISK};
use session::{Script, Session};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use toml::Table;

pub struct Play {
    pub name: String,
    pub number: u32,
    how: String,
    changed: Vec<(String, Vec<u8>)>,
    lead: String,
    acts: Vec<(u64, Act, String)>,
    rest: u64,
    keys: String,
    ms: u64,
    leaves: Option<(String, Vec<u8>)>,
}

#[derive(Clone)]
pub enum Act {
    Type(u16),
    Point(usize, usize, usize, usize),
    Nothing,
}

fn text(path: &Path) -> Result<String, String> {
    String::from_utf8(game::read(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

fn number(text: &str) -> Result<u64, String> {
    text.parse().map_err(|_| format!("{text} is no number"))
}

fn table<'a>(of: &'a Table, name: &str) -> Result<&'a Table, String> {
    of.get(name).and_then(|one| one.as_table()).ok_or_else(|| format!("{name} is missing"))
}

fn word<'a>(of: &'a Table, name: &str) -> Result<&'a str, String> {
    of.get(name).and_then(|one| one.as_str()).ok_or_else(|| format!("{name} is missing"))
}

pub fn points(game: &Game, ms: Option<u64>) -> Result<Play, String> {
    let told = table(&game.told, "points")?;
    let load = |key: &str| -> Result<String, String> {
        let path = word(told, key)?;
        text(&path.strip_prefix("game:").map_or_else(|| game::store().join(path), |name| game.path(name)))
    };
    let expected = load("expected")?;
    let last = expected.split_whitespace().collect::<Vec<_>>().chunks_exact(3).last().map(|point| point[0].to_string()).ok_or("the points have no last point")?;
    let whole = number(&last)? * 1000;
    Ok(Play {
        name: "points".into(),
        number: 0,
        how: word(told, "start")?.to_string(),
        changed: Vec::new(),
        lead: String::new(),
        acts: Vec::new(),
        rest: 0,
        keys: load("keys")?,
        ms: ms.map_or(whole, |ms| ms.min(whole)),
        leaves: None,
    })
}

pub fn kept_folder(game: &Game, name: &str, told: Option<&str>) -> PathBuf {
    told.map_or_else(|| game.out.join("player/chain").join(name).join("off"), PathBuf::from)
}

pub fn chain(game: &Game, name: &str, kept: &Path, only: impl Fn(usize) -> bool) -> Result<Vec<Play>, String> {
    let told: Table = text(&game.path(&format!("play/{name}.toml")))?.parse().map_err(|e| format!("{name}: {e}"))?;
    let clock = table(&told, "clock")?;
    let save = word(&told, "save")?;
    let how = told.get("how").and_then(|how| how.as_str()).unwrap_or_default();
    let a_second = clock.get("ticks_per_second").and_then(|ticks| ticks.as_integer()).ok_or("ticks_per_second is missing")? as u64;
    let size: Vec<usize> = clock.get("mouse").and_then(|size| size.as_array()).map(|size| size.iter().filter_map(|one| Some(one.as_integer()? as usize)).collect()).unwrap_or_default();
    let words: BTreeMap<String, u16> = clock.get("words").and_then(|words| words.as_table()).map(|words| words.iter().filter_map(|(key, word)| Some((key.clone(), word.as_integer()? as u16))).collect()).unwrap_or_default();
    let typed = |key: &str| words.get(key).copied().or_else(|| key.strip_prefix("0x").and_then(|digits| u16::from_str_radix(digits, 16).ok())).or_else(|| machine::typed_key(key)).ok_or_else(|| format!("{key} cannot be typed"));
    let mut plays = Vec::new();
    for (row, line) in text(&game.path(&format!("play/{name}.ticks")))?.lines().enumerate() {
        let which = row + 1;
        if !only(which) {
            continue;
        }
        let odd = |what: &str| format!("{name} {which}: {what}");
        let [_, stop, _, events] = line.splitn(4, ' ').collect::<Vec<_>>()[..] else { return Err(odd("the row is cut short")) };
        let (lead, timed) = events.split_once('@').ok_or_else(|| odd("no timed events"))?;
        let mut script = String::new();
        for event in lead.split(';').filter(|event| !event.is_empty()) {
            let (wait, what) = event.split_once(' ').ok_or_else(|| odd(event))?;
            match what.strip_prefix("key ") {
                Some(key) => script += &format!("{} type {key}\n", wait.trim_end_matches("ms")),
                None if what.starts_with("shot ") => {}
                None => return Err(odd(event)),
            }
        }
        let pointer: Vec<&str> = timed.split(';').next().unwrap_or_default().split_whitespace().collect();
        let [_, "mouse", x, y, "0"] = pointer[..] else { return Err(odd("no pointer at the beginning")) };
        let point = Act::Point(number(x)? as usize, number(y)? as usize, size.first().copied().unwrap_or(1).max(1), size.get(1).copied().unwrap_or(1).max(1));
        let file = |which: usize, ending: &str| kept.join(format!("{which}.{ending}"));
        let changed = if row == 0 { Vec::new() } else { vec![(save.to_string(), game::read(&file(row, "save"))?)] };
        let mut acts = Vec::new();
        for line in text(&file(which, "log"))?.lines().filter(|line| !line.starts_with('=')) {
            let mut told = line.split_whitespace();
            let (Some(_), Some(when), Some(key)) = (told.next(), told.next(), told.next()) else { continue };
            let act = match key {
                "-" | "look" => Act::Nothing,
                "mouse" => point.clone(),
                key => Act::Type(typed(key)?),
            };
            acts.push((number(when)?, act, key.to_string()));
        }
        let end = timed.rsplit(';').next().and_then(|last| last.trim_start_matches('@').split_whitespace().next()).ok_or_else(|| odd("no last event"))?;
        let rest = number(stop)?.checked_sub(number(end)?).ok_or_else(|| odd("the save comes after the end"))? * 1000 / a_second;
        if acts.is_empty() {
            return Err(odd("no key at a known time"));
        }
        plays.push(Play {
            name: format!("{name}-{which}"),
            number: which as u32,
            how: how.to_string(),
            changed,
            lead: script,
            acts,
            rest,
            keys: String::new(),
            ms: 0,
            leaves: Some((save.to_string(), game::read(&file(which, "save"))?)),
        });
    }
    Ok(plays)
}

impl Play {
    pub fn open(&self, game: &Game) -> Result<Session, String> {
        let mut session = game.start_with(&With { how: &self.how, changed: self.changed.clone(), core: Some(game::recording_core()), bare: true, ..With::default() })?;
        session.run_up(60_000)?;
        Ok(session)
    }

    pub fn drive(&self, session: &mut Session, mut each: impl FnMut(&mut Session, Option<&str>) -> Result<(), String>) -> Result<(), String> {
        if self.acts.is_empty() {
            let mut keys = Script::new(&self.keys)?;
            while session.now() < self.ms {
                keys.step(session)?;
                session.advance()?;
                each(session, None)?;
            }
            return Ok(());
        }
        let mut lead = Script::new(&self.lead)?;
        while !lead.done(session) {
            if lead.step(session)?.is_none() && !lead.done(session) {
                session.advance()?;
                each(session, None)?;
            }
        }
        let (across, down) = session.layout().game;
        let mut last = 0;
        for (when, act, key) in &self.acts {
            while session.clock() < *when {
                session.advance()?;
                each(session, None)?;
            }
            if session.clock() != *when {
                return Err(format!("{}: at {} ms instead of {when}", self.name, session.clock()));
            }
            each(session, Some(key))?;
            match act {
                Act::Nothing => {}
                Act::Point(x, y, wide, high) => session.mouse((x * across / wide) as i32, (y * down / high) as i32, 0, 0),
                Act::Type(key) => {
                    if !session.type_key(*key) {
                        return Err(format!("{}: a key was refused at {when} ms", self.name));
                    }
                }
            }
            last = *when;
        }
        while session.clock() < last + self.rest {
            session.advance()?;
            each(session, None)?;
        }
        Ok(())
    }

    pub fn reached(&self, session: &Session) -> Option<bool> {
        let (name, wanted) = self.leaves.as_ref()?;
        let image = session.machine.memory(DISK);
        let there: Vec<u8> = disk::spans_of(image, name)?.into_iter().flat_map(|span| image[span].iter().copied()).collect();
        Some(there == *wanted)
    }
}
