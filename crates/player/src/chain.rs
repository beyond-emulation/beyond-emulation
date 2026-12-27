use crate::{
    now,
    observe::Reader,
    read,
    route::cold,
    transfer::{read_save, Clock},
    valid, Result,
};
use game::{Game, Line};
use machine::DISK;
use serde::Deserialize;
use session::{Halt, Script, Session};
use std::{fmt::Write, fs, path::Path};

#[derive(Deserialize)]
struct Spec {
    save: String,
    initial: String,
    count: usize,
    last: String,
    clock: Clock,
    #[serde(default)]
    how: String,
}

struct Player<'a> {
    session: Session,
    clock: &'a Clock,
    reader: &'a Reader,
    buttons: u8,
    log: String,
    watch: &'a str,
    prefix: &'a Path,
    steps: usize,
    study: bool,
    rules: &'a str,
}

fn num(t: &str) -> Result<usize> {
    t.parse().map_err(|_| format!("expected number, got {t}"))
}

fn source(game: &Game, name: &str, ext: &str) -> Result<String> {
    String::from_utf8(game::read(&game.path(&format!("play/{name}.{ext}")))?)
        .map_err(|e| e.to_string())
}

impl Player<'_> {
    fn wait(&mut self, time: &str) -> Result<()> {
        if time == "+0" {
            return Ok(());
        }
        let mut timer = Script::new(&format!("{time} mark due"))?;
        if !matches!(
            self.session.play(&mut timer, None, Some(1_800_000))?,
            Halt::Mark(_)
        ) {
            return Err(format!("timed out awaiting {time}"));
        }
        Ok(())
    }

    fn look(&mut self, index: &str, key: &str) {
        self.steps += 1;
        if self.watch.is_empty() {
            return;
        }
        write!(self.log, "{index} {} {key}", self.session.clock()).unwrap();
        for field in self.watch.split_whitespace() {
            if let Some(n) = self.reader.number(&self.session, field) {
                write!(self.log, " {n}").unwrap();
            } else {
                self.log.push_str(" -");
            }
        }
        self.log.push('\n');
    }

    fn press(&mut self, key: &str) -> Result<()> {
        if !self.session.type_key(self.clock.word(key)?) {
            return Err(format!("no room for {key}"));
        }
        Ok(())
    }

    fn custom(&mut self, token: &str) -> Result<()> {
        if token.starts_with('!') && !token.contains('/') {
            return self.rule(token);
        }
        let (action, repeat) = match token.rsplit_once('*') {
            Some((a, n)) if !a.is_empty() => (a, num(n)?),
            _ => (token, 1),
        };
        let (key, ms) = action.split_once('/').unwrap_or((action, "350"));
        for _ in 0..repeat {
            if self.steps > 100000 {
                return Err("input limit".into());
            }
            self.look("+", key);
            match key {
                "-" => (),
                "look" => game::keep_picture(
                    &self.prefix.with_extension(format!("{}.png", self.steps)),
                    &self.reader.picture(&mut self.session),
                )?,
                _ => self.press(key)?,
            }
            self.wait(&format!("+{}", num(ms)?))?;
        }
        Ok(())
    }

    fn play(&mut self, events: &str, end: u64, script: &str, goal: &str) -> Result<bool> {
        let mut origin = None;
        let mut keys = vec![];
        let mut tokens = script.split_whitespace().peekable();
        for event in events.split(';') {
            let (at, what) = event.split_once(' ').ok_or("missing event")?;
            if let Some(t) = at.strip_prefix('@') {
                let tick = num(t)? as u64;
                let start = *origin.get_or_insert(tick);
                let time = self
                    .clock
                    .delay(tick.checked_sub(start).ok_or("early event")?)?;
                keys.push((time, what));
            } else {
                let wait = if let Some(t) = at.strip_prefix('+').and_then(|v| v.strip_suffix("ms"))
                {
                    format!(
                        "+{}",
                        tokens
                            .next_if(|x| x.starts_with("boot="))
                            .map_or(t, |x| &x[5..])
                    )
                } else {
                    at.to_owned()
                };
                self.wait(&wait)?;
                if let Some(key) = what.strip_prefix("key ") {
                    self.press(key)?
                } else if !what.starts_with("shot ") {
                    return Err(format!("bad prelude {event}"));
                }
            }
        }
        let stop = self.clock.delay(
            end.checked_sub(origin.ok_or("no anchor")?)
                .ok_or("early stop")?,
        )?;
        let last = keys.len().checked_sub(1).ok_or("empty events")?;
        keys.push((stop, "end"));
        if !matches!(keys.first(),Some((0,what)) if what.starts_with("mouse ")) || last == 0 {
            return Err("expected a pointer anchor and a save event".into());
        }
        let mut hit = false;
        let mut i = 0;
        while i <= last {
            if i == last {
                for token in tokens.by_ref() {
                    self.custom(token)?
                }
                hit = self.reader.matches(&mut self.session, goal);
                if !hit || self.study {
                    self.reader.look(
                        &mut self.session,
                        &self.prefix.with_extension("view"),
                        Some(&self.prefix.with_extension("png")),
                    )?;
                } else {
                    crate::write(
                        &self.prefix.with_extension("view"),
                        &self.reader.view(&mut self.session),
                    )?;
                    game::keep_picture(
                        &self.prefix.with_extension("png"),
                        &self.reader.picture(&mut self.session),
                    )?;
                }
                if !hit {
                    return Ok(false);
                }
            }
            if i > 0 && i < last && !script.is_empty() {
                let Some(token) = tokens.next() else {
                    i = last;
                    continue;
                };
                let Some((a, b)) = token.split_once(':') else {
                    self.custom(token)?;
                    continue;
                };
                i = num(a)?;
                let to = if b.is_empty() { last } else { num(b)? };
                if i == 0 || i >= to || to > last {
                    return Err(format!("invalid range {token}, save at {last}"));
                }
                for j in i..to {
                    self.event(&keys, j)?
                }
                i = to.min(last - 1);
                continue;
            }
            self.event(&keys, i)?;
            i += 1;
        }
        Ok(hit)
    }

    fn event(&mut self, keys: &[(u64, &str)], i: usize) -> Result<()> {
        let (time, what) = keys[i];
        self.look(&i.to_string(), what.strip_prefix("key ").unwrap_or("mouse"));
        match what.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["key", key] => self.press(key)?,
            ["mouse", x, y, b] => {
                self.clock
                    .point(&mut self.session, x, y, b, &mut self.buttons)?
            }
            ["shot", _] => (),
            _ => return Err(format!("unknown event {what}")),
        }
        self.wait(&format!(
            "+{}",
            keys[i + 1]
                .0
                .checked_sub(time)
                .ok_or("events out of order")?
        ))
    }
}

pub fn run(
    game: &Game,
    reader: &Reader,
    name: &str,
    range: Option<&[String]>,
    selection: &str,
) -> Result<bool> {
    valid(name)?;
    let spec: Spec = read(&game.path(&format!("play/{name}.toml")))?;
    let ticks = source(game, name, "ticks")?;
    let data = source(game, name, "chain")?;
    let rules = source(game, name, "rules")?;
    let mut lines = data.lines();
    let header = lines.next().ok_or("missing watched fields")?;
    let (watch, after) = header.split_once(" | ").unwrap_or((header, ""));
    if !after.is_empty() {
        reader.validate(after)?
    }
    let goals = lines.collect::<Vec<_>>();
    let rows = ticks.lines().collect::<Vec<_>>();
    if goals.len() != spec.count
        || rows.len() != spec.count
        || rows.last().and_then(|r| r.split_whitespace().next()) != Some(&spec.last)
    {
        return Err("wrong chain length or last stretch".into());
    }
    let start = game::read(&game.files.join(&spec.save))?;
    if machine::sha256::hex(&start) != spec.initial {
        return Err("initial disk differs".into());
    }
    let study = range.is_some();
    let first = range.map_or(Ok(1), |r| num(&r[0]))?;
    let through = range
        .and_then(|r| r.get(1))
        .map_or(Ok(spec.count), |n| num(n))?;
    if first == 0 || first > through || through > spec.count {
        return Err("bad range".into());
    }
    let modes = match selection {
        "both" => vec![false, true],
        "off" => vec![false],
        "on" => vec![true],
        _ => return Err("expected both, off or on".into()),
    };
    let mut baseline = vec![];
    let mut same = true;
    for on in modes {
        let side = if study {
            "marks"
        } else if on {
            "on"
        } else {
            "off"
        };
        let out = game.out.join("player").join("chain").join(name).join(side);
        fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let mut previous = if first > 1 {
            game::read(&out.join(format!("{}.save", first - 1)))?
        } else {
            start.clone()
        };
        let mut kept = 0;
        for n in first..=through {
            let row = rows[n - 1].splitn(4, ' ').collect::<Vec<_>>();
            let [leg, tick, _, events] = row.as_slice() else {
                return Err(format!("bad row {n}"));
            };
            let (label, rest) = goals[n - 1].split_once(' ').ok_or("missing goal")?;
            if label != *leg {
                return Err(format!("expected {leg} at {n}"));
            }
            let (goal, script) = rest.split_once(" | ").unwrap_or((rest, ""));
            reader.validate(goal)?;
            let prefix = out.join(n.to_string());
            let timer = prefix.with_extension("tries");
            let mut tries = 1;
            let mut since = now();
            if study {
                if timer.exists() {
                    let pending = fs::read_to_string(&timer).map_err(|e| e.to_string())?;
                    let (a, b) = pending.split_once(' ').ok_or("bad timer")?;
                    tries += num(a)?;
                    since = b.parse().map_err(|_| "bad start")?;
                }
                game::write(&timer, format!("{tries} {since}").as_bytes())?;
            }
            let changed = if n == 1 {
                vec![]
            } else {
                vec![(spec.save.clone(), previous.clone())]
            };
            let session =
                cold(game, &spec.how, on, changed).map_err(|e| format!("{side} {n} {leg}: {e}"))?;
            if n == first {
                println!(
                    "changes {side}, {} switches {:?}",
                    session.switches().len(),
                    session.switches()
                )
            }
            let mut p = Player {
                session,
                reader,
                clock: &spec.clock,
                log: String::new(),
                watch,
                buttons: 0,
                prefix: &prefix,
                steps: 0,
                study,
                rules: &rules,
            };
            let result = p.play(events, num(tick)? as u64, script, goal);
            game::write(&prefix.with_extension("log"), p.log.as_bytes())?;
            let hit = result.map_err(|e| format!("{side} {n} {leg} event {}: {e}", p.steps))?;
            let save = read_save(p.session.machine.memory(DISK), &spec.save)?;
            let closed = hit && (after.is_empty() || reader.matches(&mut p.session, after));
            if !closed || save == previous {
                println!("first difference {side} {n} {leg}, goal {goal}: {hit}, after save {after}: {closed}, disk changed {}",save!=previous);
                return Ok(false);
            }
            let view = reader.view(&mut p.session);
            if selection == "both" {
                if !on {
                    baseline.push(view)
                } else if same && baseline[n - 1] != view {
                    println!(
                        "first difference in post-save view {side} {n} {leg}: {}",
                        baseline[n - 1].diff(&view)
                    );
                    same = false;
                }
            }
            previous = save;
            game::write(&prefix.with_extension("save"), &previous)?;
            if study {
                let minutes = (now() - since) / 60.;
                game::book(&Line {
                    game: &game.name,
                    work: "play",
                    name: leg,
                    minutes,
                    passed: true,
                    note: &format!(
                        "tries={tries} stretch={n} recorded={} seconds={:.3} goal={goal}",
                        script.is_empty(),
                        minutes * 60.
                    ),
                })?;
            }
            kept += usize::from(script.is_empty());
            println!(
                "{side} {n}/{} {leg} tries={tries} events={} {} ms {goal}",
                spec.count,
                p.steps,
                p.session.clock()
            );
        }
        println!(
            "{side} {through} reached, {kept} recorded, {} played anew",
            through + 1 - first - kept
        );
    }
    if selection == "both" {
        println!("both cold goal chains complete, equal post-save views: {same}")
    }
    Ok(same)
}

impl Player<'_> {
    fn rule(&mut self, call: &str) -> Result<()> {
        let mut args = call[1..].split(',');
        let name = args.next().unwrap();
        let mut stack = args
            .map(|s| {
                s.parse::<i64>()
                    .map_err(|_| format!("invalid argument {s}"))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut vars = std::collections::HashMap::new();
        let mut calls = vec![];
        let tokens = self.rules.split_whitespace().collect::<Vec<_>>();
        let labels = tokens
            .iter()
            .enumerate()
            .filter_map(|(i, t)| Some((t.strip_prefix(':')?, i + 1)))
            .collect::<std::collections::HashMap<_, _>>();
        let jump = |label: &str| {
            labels
                .get(label)
                .copied()
                .ok_or_else(|| format!("unknown label {label}"))
        };
        let mut grid = Grid::default();
        let mut pc = jump(name)?;
        for _ in 0..50000000 {
            let op = *tokens.get(pc).ok_or("missing return")?;
            pc += 1;
            let mut pop = || {
                stack
                    .pop()
                    .ok_or_else(|| format!("{call} stack underflow at {op}"))
            };
            match op {
                "return" => match calls.pop() {
                    Some(back) => pc = back,
                    None => return Ok(()),
                },
                "assert" => {
                    if pop()? == 0 {
                        return Err(format!("{call} failed at {} ms", self.session.clock()));
                    }
                }
                "ms" => stack.push(self.session.clock() as i64),
                "clear" => grid = Grid::default(),
                "reset" => {
                    grid.avoid.clear();
                    grid.targets.clear()
                }
                "tile" => {
                    let edges = pop()?;
                    let y = pop()?;
                    grid.map.insert((pop()?, y), edges);
                }
                "goal" => {
                    let id = pop()?;
                    let y = pop()?;
                    grid.targets.insert((pop()?, y), id);
                }
                "avoid" => {
                    let y = pop()?;
                    grid.avoid.insert((pop()?, y));
                }
                "path" => {
                    let y = pop()?;
                    let x = pop()?;
                    stack.extend(grid.path((x, y)));
                }
                "log" => {
                    let value = pop()?;
                    if !self.watch.is_empty() {
                        writeln!(self.log, "= {value}").unwrap();
                    }
                }
                t if t.starts_with("read.") || t.starts_with("far.") => {
                    let indirect = t.starts_with("far.");
                    let offset = pop()?;
                    let field = t.split_once('.').unwrap().1;
                    stack.push(
                        self.reader
                            .indexed(&self.session, field, offset as usize, indirect)
                            .ok_or_else(|| format!("{t} at {offset}"))?,
                    );
                }
                "abs" => {
                    let a = pop()?;
                    stack.push(a.abs())
                }
                "sgn" => {
                    let a = pop()?;
                    stack.push(a.signum())
                }
                "+" | "-" | "*" | "/" | "%" | "&" | "|" | "min" | "max" | "==" | "!=" | "<"
                | ">" | "<=" | ">=" => {
                    let b = pop()?;
                    let a = pop()?;
                    stack.push(match op {
                        "+" => a.wrapping_add(b),
                        "-" => a.wrapping_sub(b),
                        "*" => a.wrapping_mul(b),
                        "/" => a.checked_div(b).ok_or("invalid division")?,
                        "%" => a.checked_rem_euclid(b).ok_or("invalid remainder")?,
                        "&" => a & b,
                        "|" => a | b,
                        "min" => a.min(b),
                        "max" => a.max(b),
                        "==" => (a == b) as i64,
                        "!=" => (a != b) as i64,
                        "<" => (a < b) as i64,
                        ">" => (a > b) as i64,
                        "<=" => (a <= b) as i64,
                        _ => (a >= b) as i64,
                    });
                }
                t if t.starts_with(':') => (),
                t if t.starts_with('=') => {
                    vars.insert(&t[1..], pop()?);
                }
                t if t.starts_with('@') => pc = jump(&t[1..])?,
                t if t.starts_with('?') => {
                    if pop()? != 0 {
                        pc = jump(&t[1..])?
                    }
                }
                t if t.starts_with('!') => {
                    calls.push(pc);
                    pc = jump(&t[1..])?
                }
                t if t.starts_with('[') => {
                    let i = pop()?;
                    let item = t[1..]
                        .trim_end_matches(']')
                        .split(',')
                        .nth(i as usize)
                        .ok_or_else(|| format!("{call}: index {i} outside {t}"))?;
                    if let Ok(v) = item.parse::<i64>() {
                        stack.push(v)
                    } else {
                        self.custom(item)?
                    }
                }
                t if t.ends_with("/~") => {
                    self.custom(&format!("{}/{}", t.trim_end_matches("/~"), pop()?))?
                }
                t if t.contains('/') => self.custom(t)?,
                t => stack.push(
                    t.parse::<i64>()
                        .ok()
                        .or_else(|| vars.get(t).copied())
                        .or_else(|| self.reader.number(&self.session, t))
                        .ok_or_else(|| format!("{call} unknown value {t}"))?,
                ),
            }
            if self.steps > 100000 || stack.len() > 1024 || calls.len() > 128 {
                break;
            }
        }
        Err(format!("{call}: rule limit"))
    }
}

type Point = (i64, i64);
#[derive(Default)]
struct Grid {
    map: std::collections::HashMap<Point, i64>,
    targets: std::collections::HashMap<Point, i64>,
    avoid: std::collections::HashSet<Point>,
}

impl Grid {
    fn path(&self, start: Point) -> [i64; 3] {
        let mut todo = std::collections::VecDeque::from([(start, 0, -1)]);
        let mut seen = std::collections::HashSet::from([start]);
        while let Some(((x, y), distance, first)) = todo.pop_front() {
            if let Some(&id) = self.targets.get(&(x, y)) {
                return [distance, first, id];
            }
            let Some(&walls) = self.map.get(&(x, y)) else {
                continue;
            };
            for (direction, (dx, dy)) in [(0, -1), (1, 0), (0, 1), (-1, 0)].into_iter().enumerate()
            {
                let next = (x + dx, y + dy);
                let Some(&other) = self.map.get(&next) else {
                    continue;
                };
                if walls & (1 << direction) != 0
                    || other & (1 << ((direction + 2) % 4)) != 0
                    || self.avoid.contains(&next)
                    || !seen.insert(next)
                {
                    continue;
                }
                let dir = if first < 0 { direction as i64 } else { first };
                todo.push_back((next, distance + 1, dir));
            }
        }
        [-1, -1, -1]
    }
}
