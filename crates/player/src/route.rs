use crate::observe::{Reader, View};
use crate::Result;
use game::{Game, With};
use serde::{Deserialize, Serialize};
use session::{Ask, Script, Session, FRAME_MS};
use std::fmt::Write;

#[derive(Serialize, Deserialize)]
pub struct Action {
    keys: String,
    frames: String,
    cut: bool,
    end: View,
}

#[derive(Serialize, Deserialize)]
pub struct Stretch {
    pub name: String,
    pub goal: String,
    pub tries: u32,
    pub minutes: f64,
    pub actions: Vec<Action>,
    pub end: View,
}

#[derive(Serialize, Deserialize)]
pub struct Route {
    pub game: String,
    pub how: String,
    pub on: bool,
    core: String,
    disk: String,
    first: View,
    pub stops: Vec<Stretch>,
}

pub fn cold(game: &Game, how: &str, on: bool, changed: Vec<(String, Vec<u8>)>) -> Result<Session> {
    let mut s = game.start_with(&With {
        how,
        changed,
        ..With::default()
    })?;
    for (name, _) in s.switches() {
        s.switch(&name, on)?;
    }
    s.run_up(60_000)?;
    Ok(s)
}

fn handle(s: &mut Session) -> Result<()> {
    for ask in s.asked() {
        match ask {
            Ask::Speed(_) => {}
            Ask::Cycles(n) if s.machine.set_cycles(n) => {}
            Ask::Cycles(n) => return Err(format!("cannot set cycles to {n}")),
            Ask::Save(_) | Ask::Load(_) => return Err("use mark/back for saved moments".into()),
            Ask::Quit => return Err("quit requested".into()),
        }
    }
    Ok(())
}

pub fn keys(args: &[String]) -> Result<String> {
    let parse = |s: &str| s.parse::<u64>().map_err(|_| format!("expected milliseconds, got {s}"));
    match args {
        [wait, ms] if wait == "wait" => Ok(format!("+{} mark wait", parse(ms)?)),
        [one, ..] if one.starts_with(['~', '+']) || one.contains([' ', ';', '\n']) => {
            Ok(args.join(" ").replace(';', "\n"))
        }
        [key, rest @ ..] if rest.len() <= 2 => {
            let hold = rest.first().map_or(Ok(100), |t| parse(t))?;
            let delay = rest.get(1).map_or(Ok(0), |t| parse(t))?;
            let total = hold.checked_add(delay).ok_or("time too large")?;
            Ok(format!("+0 press {key} {hold}\n+{total} mark end"))
        }
        _ => Err("press KEY [HELD_MS [AFTER_MS]] or press \"+MS press KEY; ...\"".into()),
    }
}

fn parse(keys: &str) -> Result<Script> {
    for line in keys
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let words = line.split_whitespace().collect::<Vec<_>>();
        match words.as_slice() {
            [_, "press", _, ..] if words.len() <= 4 => (),
            [_, "down" | "up" | "type" | "mark", _] => (),
            [from, to, _] if from.parse::<u64>().is_ok() && to.parse::<u64>().is_ok() => (),
            _ => return Err(format!("use timed keys and marks only: {line}")),
        }
    }
    let script = Script::new(keys)?;
    if script.is_empty() {
        return Err("empty input".into());
    }
    Ok(script)
}

pub fn drive(
    reader: &Reader,
    s: &mut Session,
    keys: String,
    goal: &str,
    truncate: Option<usize>,
) -> Result<Action> {
    let mut script = parse(&keys)?;
    let mut frames = String::new();
    let start = s.clock();
    let cut = loop {
        if truncate == Some(frames.len()) || (!goal.is_empty() && reader.matches(s, goal)) {
            break true;
        }
        while script.step(s)?.is_some() {}
        handle(s)?;
        if script.done(s) {
            break false;
        }
        if s.clock() - start >= 1_800_000 {
            return Err("timed keys exceeded 30 game minutes".into());
        }
        s.advance()?;
        handle(s)?;
        write!(&mut frames, "{:016x}", reader.fingerprint(s)).unwrap();
    };
    for key in s.held() {
        s.key(key, false, false);
    }
    if cut {
        s.blur();
    }
    handle(s)?;
    Ok(Action {
        keys,
        frames,
        cut,
        end: reader.view(s),
    })
}

impl Route {
    pub fn new(s: &mut Session, how: String, on: bool, reader: &Reader) -> Self {
        let origin = s.origin();
        Self {
            game: origin.game.clone(),
            how,
            on,
            core: origin.core.clone(),
            disk: origin.disk.clone(),
            first: reader.view(s),
            stops: vec![],
        }
    }

    pub fn tip(&self) -> &str {
        self.stops.last().map_or("start", |stop| &stop.name)
    }

    pub fn replay(&self, game: &Game, reader: &Reader, on: bool) -> Result<bool> {
        let mut s = cold(game, &self.how, on, vec![])?;
        let mode = if on { "on" } else { "off" };
        println!(
            "changes {mode}, cold {}: {} switches, {} stops",
            game.name,
            s.switches().len(),
            self.stops.len()
        );
        if self.game != game.name || self.core != s.origin().core || self.disk != s.origin().disk {
            return Err("route game, core or starting disk differs".into());
        }
        let mut first = None;
        let start = reader.view(&mut s);
        if self.first != start {
            first = Some(format!("start: {}", self.first.diff(&start)));
        }
        for stop in &self.stops {
            for (i, action) in stop.actions.iter().enumerate() {
                let before = s.clock();
                let replay = drive(
                    reader,
                    &mut s,
                    action.keys.clone(),
                    "",
                    action.cut.then_some(action.frames.len()),
                )
                .map_err(|e| format!("{} action {} at {before} ms: {e}", stop.name, i + 1))?;
                if first.is_none() && (action.frames != replay.frames || action.end != replay.end) {
                    let common = action
                        .frames
                        .bytes()
                        .zip(replay.frames.bytes())
                        .take_while(|(a, b)| a == b)
                        .count()
                        / 16;
                    let when = if action.frames == replay.frames {
                        s.clock()
                    } else {
                        before + (common as u64 + 1) * FRAME_MS
                    };
                    first = Some(format!(
                        "{} action {} at {when} ms, end {}",
                        stop.name,
                        i + 1,
                        action.end.diff(&replay.end)
                    ));
                }
            }
            let scene = reader.view(&mut s);
            if first.is_none() && stop.end != scene {
                first = Some(format!("{}: {}", stop.name, stop.end.diff(&scene)));
            }
            if !stop.goal.is_empty() {
                reader.validate(&stop.goal)?;
                let passed = reader.matches(&mut s, &stop.goal);
                println!(
                    "{} at {} ms, {} {}",
                    stop.name,
                    s.clock(),
                    stop.goal,
                    if passed { "met" } else { "missed" }
                );
                if !passed && first.is_none() {
                    first = Some(format!("{} missed {}", stop.name, stop.goal));
                }
            }
        }
        if let Some(diff) = first {
            println!("changes {mode} first difference {diff}");
            Ok(false)
        } else {
            println!("changes {mode} equal through {} at {} ms", self.tip(), s.clock());
            Ok(true)
        }
    }
}
