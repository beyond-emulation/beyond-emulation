use super::*;
use session::{At, Script};
use std::{cell::RefCell, rc::Rc};
use tape::{Area, Kind, What};

#[derive(Default)]
struct Carried {
    write: Vec<u64>,
    seen: Vec<bool>,
    accesses: u64,
}

impl Carried {
    fn touch(&mut self, start: usize, bytes: usize, step: u64, write: bool) {
        self.accesses += 1;
        for i in start..start + bytes {
            if i >= self.write.len() {
                self.write.resize(i + 1, 0);
                self.seen.resize(i + 1, false);
            }
            if write {
                self.write[i] = step + 1;
            } else if self.write[i] != 0 && self.write[i] <= step {
                self.seen[i] = true;
            }
        }
    }
}

fn plant() -> Result<()> {
    let mut c = Carried::default();
    c.touch(1, 3, 0, true);
    c.touch(1, 1, 0, false);
    c.touch(2, 1, 1, true);
    c.touch(2, 3, 1, false);
    if c.seen != [false, false, false, true, false] {
        return Err("failed to separate same-step, overwritten, carried and unwritten bytes".into());
    }
    Ok(())
}

#[derive(Default)]
struct Score {
    seen: Vec<bool>,
    named: Vec<bool>,
    ranges: Vec<(Place, usize)>,
}

impl Score {
    fn add(&mut self, q: &Table) -> Result<()> {
        let place = text(q, "place")?.parse()?;
        let width = q
            .get("width")
            .and_then(Value::as_integer)
            .ok_or("missing field width")?;
        self.ranges
            .push((place, usize::try_from(width).map_err(|_| "bad width")?));
        Ok(())
    }

    fn collect(&mut self, s: &Session, c: &Carried) -> Result<()> {
        let n = self.seen.len().max(c.seen.len());
        self.seen.resize(n, false);
        self.named.resize(n, false);
        for (i, &v) in c.seen.iter().enumerate() {
            self.seen[i] |= v
        }
        for (p, width) in &self.ranges {
            if let Some(start) = s.parts().linear(p) {
                for i in start as usize..start as usize + width {
                    if c.seen.get(i) == Some(&true) {
                        self.named[i] = true
                    }
                }
            }
        }
        Ok(())
    }

    fn summary(&self) -> String {
        let count = |v: &Vec<bool>| v.iter().filter(|&&b| b).count();
        let total = count(&self.seen);
        let named = count(&self.named);
        format!(
            "{named}/{total} distinct carried RAM bytes named ({:.5}%)",
            100.0 * named as f64 / total.max(1) as f64
        )
    }

    fn measure(
        &mut self,
        s: &mut Session,
        name: &str,
        play: impl FnOnce(&mut Session) -> Result<()>,
    ) -> Result<()> {
        let track = Rc::new(RefCell::new(Carried::default()));
        let sink = track.clone();
        let mut at = At::default();
        let what = What {
            kinds: [Kind::Read, Kind::Write].into_iter().collect(),
            only: vec![],
        };
        let id = s.listen(
            &what,
            Box::new(move |batch| {
                let mut c = sink.borrow_mut();
                batch.walk(&mut at, |at, raw| {
                    if session::area_of(raw) == Area::Memory {
                        let e = at.event(raw);
                        c.touch(
                            e.at as usize,
                            e.bytes as usize,
                            e.step,
                            e.kind == Kind::Write,
                        );
                    }
                });
                Ok(())
            }),
        )?;
        let begin = s.looks();
        play(s)?;
        s.guarded()?;
        s.unlisten(id)?;
        let c = track.borrow();
        self.collect(s, &c)?;
        println!(
            "{name} {} ms {} steps {} accesses, union {}",
            s.clock(),
            s.looks() - begin,
            c.accesses,
            self.summary()
        );
        Ok(())
    }
}

fn points(game: &Game, score: &mut Score) -> Result<()> {
    let q = section(&game.told, "points")?;
    let load = |key: &str| -> Result<String> {
        let p = text(q, key)?;
        let file = p
            .strip_prefix("game:")
            .map_or_else(|| game::store().join(p), |name| game.path(name));
        String::from_utf8(game::read(&file)?).map_err(|e| e.to_string())
    };
    let end = load("expected")?
        .split_whitespace()
        .collect::<Vec<_>>()
        .chunks_exact(3)
        .last()
        .ok_or("no last point")?[0]
        .parse::<u64>()
        .map_err(|e| e.to_string())?
        * 1000;
    let mut keys = Script::new(&load("keys")?)?;
    let mut s = game.start_with(&game::With {
        how: text(q, "start")?,
        ..bare()
    })?;
    score.measure(&mut s, "points", |s| {
        while s.now() < end {
            keys.step(s)?;
            s.advance()?;
        }
        Ok(())
    })
}

#[derive(Deserialize)]
struct Play {
    count: usize,
    save: String,
    #[serde(default)]
    how: String,
    clock: Clock,
}

#[derive(Deserialize)]
struct Clock {
    ticks_per_second: u64,
    mouse: [usize; 2],
    #[serde(default)]
    words: BTreeMap<String, u16>,
}

fn number(s: &str) -> Result<u64> {
    s.parse().map_err(|_| format!("invalid clock {s}"))
}

fn play_log(s: &mut Session, clock: &Clock, ticks: &str, log: &str) -> Result<()> {
    let mut parts = ticks.splitn(4, ' ');
    let stop = number(parts.nth(1).ok_or("no end")?)?;
    let script = parts.nth(1).ok_or("no script")?;
    let (lead, events) = script.split_once('@').ok_or("missing timed events")?;
    let mut setup = String::new();
    for event in lead.split(';').filter(|e| !e.is_empty()) {
        let (wait, what) = event.split_once(' ').ok_or("no start action")?;
        if let Some(key) = what.strip_prefix("key ") {
            setup.push_str(&format!("{} type {key}\n", wait.trim_end_matches("ms")));
        } else if !what.starts_with("shot ") {
            return Err(format!("unexpected action {event}"));
        }
    }
    let mut pre = Script::new(&setup)?;
    while !pre.done(s) {
        if pre.step(s)?.is_none() && !pre.done(s) {
            s.advance()?;
        }
    }
    let pointer = events
        .split(';')
        .next()
        .ok_or("no pointer")?
        .split_whitespace()
        .collect::<Vec<_>>();
    let [_, "mouse", x, y, "0"] = pointer[..] else {
        return Err("expected one pointer anchor".into());
    };
    let (w, h) = s.layout().game;
    let [sw, sh] = clock.mouse;
    let mut last = None;
    for line in log.lines().filter(|l| !l.starts_with('=')) {
        let mut words = line.split_whitespace();
        words.next();
        let when = number(words.next().ok_or("no input time")?)?;
        let key = words.next().ok_or("no input")?;
        while s.clock() < when {
            s.advance()?
        }
        if s.clock() != when {
            return Err(format!("{} ms instead of {when}", s.clock()));
        }
        match key {
            "-" | "look" => (),
            "mouse" => s.mouse(
                (number(x)? as usize * w / sw) as i32,
                (number(y)? as usize * h / sh) as i32,
                0,
                0,
            ),
            _ => {
                let code = clock
                    .words
                    .get(key)
                    .copied()
                    .or_else(|| {
                        key.strip_prefix("0x")
                            .and_then(|v| u16::from_str_radix(v, 16).ok())
                    })
                    .or_else(|| session::typed_key(key))
                    .ok_or_else(|| format!("unknown key {key}"))?;
                if !s.type_key(code) {
                    return Err(format!("key refused: {key}"));
                }
            }
        }
        last = Some(when);
    }
    let end = events
        .rsplit(';')
        .next()
        .and_then(|v| v.strip_prefix('@'))
        .and_then(|v| v.split_whitespace().next())
        .ok_or("no save time")?;
    let remaining = stop.checked_sub(number(end)?).ok_or("save too late")?;
    let finish = last.ok_or("no inputs")? + remaining * 1000 / clock.ticks_per_second;
    while s.clock() < finish {
        s.advance()?
    }
    Ok(())
}

fn chain(game: &Game, score: &mut Score, name: &str) -> Result<()> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err("invalid play".into());
    }
    let spec: Play = data(game, &format!("play/{name}.toml"))?
        .try_into()
        .map_err(|e| e.to_string())?;
    let ticks = String::from_utf8(game::read(&game.path(&format!("play/{name}.ticks")))?)
        .map_err(|e| e.to_string())?;
    if ticks.lines().count() != spec.count {
        return Err("wrong play count".into());
    }
    let folder = game.out.join("player/chain").join(name).join("off");
    for (i, row) in ticks.lines().enumerate() {
        let changed = if i == 0 {
            vec![]
        } else {
            vec![(
                spec.save.clone(),
                game::read(&folder.join(format!("{i}.save")))?,
            )]
        };
        let n = i + 1;
        let log = String::from_utf8(game::read(&folder.join(format!("{n}.log")))?)
            .map_err(|e| e.to_string())?;
        let mut s = game.start_with(&game::With {
            how: &spec.how,
            changed,
            ..bare()
        })?;
        s.run_up(60_000)?;
        score
            .measure(&mut s, &format!("{name} {n}/{}", spec.count), |s| {
                play_log(s, &spec.clock, row, &log)
            })
            .map_err(|e| format!("stretch {n}: {e}"))?;
    }
    Ok(())
}

pub fn run(game: &Game, plays: &[String]) -> Result<()> {
    plant()?;
    let mut score = Score::default();
    let schema = data(game, "names.toml")?;
    for field in section(&schema, "fields")?.values() {
        score.add(field.as_table().ok_or("bad field")?)?;
    }
    if let Some(lists) = schema.get("lists").and_then(Value::as_table) {
        for list in lists.values() {
            score.add(section(list.as_table().ok_or("bad list")?, "evidence")?)?;
        }
    }
    println!(
        "planted access cases passed, {} proved ranges",
        score.ranges.len()
    );
    points(game, &mut score)?;
    for play in plays {
        chain(game, &mut score, play)?
    }
    println!("total {}", score.summary());
    Ok(())
}
