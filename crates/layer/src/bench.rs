use crate::config::{Action, Config};
use crate::controls::Control;
use crate::fields::{Fields, Test};
use crate::paint;
use game::{read, write, Game, With};
use machine::{DISK, RAM, VIDEO};
use serde::Deserialize;
use session::{Ask, Change, Picture, Put, Session, Take, World, FRAME_MS};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::rc::Rc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Format {
    file: String,
    mode: String,
    columns: Vec<String>,
    pages: BTreeMap<String, String>,
    groups: BTreeMap<String, Vec<String>>,
    valid: Vec<Test>,
    peek: String,
    dump: usize,
    scale: [usize; 2],
    limit: u64,
}

fn hex(s: &str) -> Result<u16, String> {
    u16::from_str_radix(s, 16).map_err(|e| format!("bad word {s}: {e}"))
}

fn reach(game: &Game, fmt: &Format, list: &str, screen: &str) -> Result<Session, String> {
    let data = read(Path::new(list))?;
    let text = String::from_utf8_lossy(&data);
    let parts = text
        .lines()
        .map(|line| line.split('|').map(str::trim).collect::<Vec<_>>())
        .find(|p| p.len() >= 4 && p[0] == screen)
        .ok_or_else(|| format!("no screen {screen}"))?;
    let mut with = With { bare: true, ..With::default() };
    if !parts[2].is_empty() {
        let mut bytes = read(&game.files.join(&fmt.file))?;
        for word in parts[2].split(',').map(str::trim) {
            let (at, value) = word.split_once('=').ok_or_else(|| format!("bad assignment {word}"))?;
            let i = usize::from_str_radix(at, 16).map_err(|e| e.to_string())?;
            bytes
                .get_mut(i..i.saturating_add(2))
                .ok_or_else(|| format!("outside {} at {at}", fmt.file))?
                .copy_from_slice(&hex(value)?.to_le_bytes());
        }
        with.changed.push((fmt.file.clone(), bytes));
    }
    let mut s = game.start_with(&with)?;
    s.run_up(fmt.limit)?;
    let limit = s.clock() + fmt.limit;
    for event in parts[3].split(';').map(str::trim).filter(|e| !e.is_empty()) {
        let mut words = event.split_whitespace();
        let time = words.next().ok_or("missing time")?;
        let polls = time.starts_with('~');
        let n: u64 =
            time.trim_start_matches(['~', '+']).trim_end_matches("ms").parse().map_err(|_| format!("bad time {time}"))?;
        let count = |s: &Session| if polls { s.looks() } else { s.clock() };
        let start = count(&s);
        while count(&s) - start < n {
            if s.clock() >= limit {
                return Err(format!("timeout in {screen}, {event}"));
            }
            s.advance()?;
        }
        match words.next() {
            Some("key") if s.world().type_name(words.next().ok_or("missing key")?) => {}
            Some("shot") => {}
            _ => return Err(format!("bad event {event}")),
        }
    }
    s.find_parts()?;
    for (change, on) in crate::changes(game)? {
        s.add(change, on)?;
    }
    Ok(s)
}

struct Fallback(Rc<Cell<bool>>);

impl Change for Fallback {
    fn name(&self) -> &str {
        "bench-fallback"
    }
    fn keep(&self, _: &mut Put) {}
    fn restore(&mut self, _: &mut Take) -> Result<(), String> {
        Ok(())
    }
    fn key(&mut self, _: &mut World, _: &str, down: bool, _: bool) -> bool {
        self.0.set(down);
        true
    }
}

fn row(s: &mut Session, cfg: &Config, fmt: &Format, fields: &Fields, ms: u64, probe: bool) {
    let controls: Vec<_> = s
        .switches()
        .into_iter()
        .filter(|(_, on)| *on)
        .filter_map(|(name, _)| {
            let c = s.change::<Control>(&name)?;
            let spec = cfg.change.iter().find(|spec| spec.name == name)?;
            c.inside().then_some((spec, c.held()))
        })
        .collect();
    let w = s.world();
    let value = |key: &str| fields.get(&w, key).unwrap_or(0);
    let mode = value(&fmt.mode).to_string();
    let mut key = String::new();
    let mut holdkey = "-".to_string();
    let mut held = false;
    if fields.matches(&w, &fmt.valid) {
        key = mode.clone();
        if let Some(page) = fmt.pages.get(&mode) {
            key += &format!(".{}", value(page));
        }
        if fmt.groups.get(&mode).is_some_and(|group| controls.iter().any(|(c, _)| group.contains(&c.name))) {
            key.push('+');
        }
        for (spec, holding) in controls {
            if let Action::Hold { key, .. } = &spec.action {
                if fields.matches(&w, &spec.when) {
                    holdkey = key.0.to_uppercase();
                    held |= holding;
                }
            }
        }
    }
    if probe {
        println!("{ms} probe key:{key} hold:{} holdkey:{holdkey}", held as u8);
        return;
    }
    let mut line = format!("{ms} {mode}");
    for col in &fmt.columns {
        line += &format!(" {}", value(col));
    }
    line += &format!(" {} key:{key} hold:{}", w.keys_waiting(), held as u8);
    for wish in std::env::var(&fmt.peek).unwrap_or_default().split(',').filter(|s| !s.is_empty()) {
        let (part, offset) = wish.split_once(':').unwrap_or((w.up, wish));
        if let (Some(base), Ok(at)) = (w.base(part), hex(offset)) {
            line += &format!(" {wish}={:04X}", w.word(base + at as usize));
        }
    }
    println!("{line}");
}

fn shot(s: &mut Session, fmt: &Format, file: &str) -> Result<(), String> {
    let mut picture = Picture::default();
    s.picture((fmt.scale[0], fmt.scale[1]), &mut picture);
    paint::save(&picture, Path::new(file))?;
    let layout = s.layout();
    let mut count = 0;
    for (name, on) in s.switches() {
        if !on {
            continue;
        }
        if let Some(art) = s.change::<Control>(&name).and_then(|c| c.art.as_ref()) {
            count += art.hits.get();
        }
    }
    println!("shot {file} {}x{} game {:?} right {} swaps {count}", picture.width, picture.height, layout.game, layout.right);
    Ok(())
}

#[derive(Default)]
struct Trail {
    hash: DefaultHasher,
    frames: u64,
}

impl Trail {
    fn frame(&mut self, s: &Session) {
        self.frames += 1;
        let (w, h, p) = s.machine.picture();
        (w, h).hash(&mut self.hash);
        p.hash(&mut self.hash);
        s.sound().hash(&mut self.hash);
        if self.frames * FRAME_MS % 1000 == 0 {
            for name in [RAM, VIDEO] {
                s.machine.memory(name).hash(&mut self.hash);
            }
        }
    }

    fn finish(mut self, s: &Session) {
        for name in [RAM, VIDEO, DISK] {
            s.machine.memory(name).hash(&mut self.hash);
        }
        for (name, on) in s.switches() {
            if let Some(c) = s.change::<Control>(&name) {
                let mut p = Put::default();
                c.keep(&mut p);
                (name, on, p.into_bytes()).hash(&mut self.hash);
            }
        }
        println!("trail {} frames {:016x}", self.frames, self.hash.finish());
    }
}

pub fn run(game: &Game, args: &[String], cfg: Config) -> Result<(), String> {
    let fmt = cfg.bench.as_ref().ok_or("missing [bench]")?;
    let fields = Fields::load(game, &cfg.fields)?;
    let arg = |key: &str| args.iter().position(|s| s == key).and_then(|i| args.get(i + 1)).map(String::as_str);
    let trail = args.iter().any(|s| s == "--trail");
    let mut print = Trail::default();
    let script = if let Some(path) = arg("--script") {
        String::from_utf8(read(Path::new(path))?).map_err(|e| e.to_string())?
    } else {
        arg("--events").ok_or("supply --script or --events")?.replace(';', "\n")
    };
    let mut s = if let Some(slot) = arg("--from") {
        game.load(&game.moment(slot)?)?
    } else {
        let list =
            arg("--screens").map(String::from).or_else(|| std::env::var("PORTKIT_SCREENS").ok()).ok_or("supply --screens")?;
        reach(game, fmt, &list, arg("--screen").ok_or("supply --screen")?)?
    };
    if let Some(keys) = arg("--keys") {
        for (mode, group) in &fmt.groups {
            if !keys.split(',').any(|k| k == mode) {
                for name in group {
                    s.switch(name, false)?;
                }
            }
        }
    }
    let switches = s.switches();
    let passed = Rc::new(Cell::new(false));
    s.add(Box::new(Fallback(passed.clone())), true)?;
    let mut modules = String::from("modules:");
    for loaded in s.parts().loaded() {
        modules += &format!(" {}={:04X}", s.parts().name(loaded), loaded.base / 16);
    }
    println!("{modules}");
    let mut steps = 0u64;
    for line in script.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let mut words = line.split_whitespace();
        let at: u64 = words.next().and_then(|n| n.parse().ok()).ok_or_else(|| format!("bad time {line}"))?;
        while steps * FRAME_MS < at {
            let ms = steps * FRAME_MS;
            s.advance()?;
            if trail {
                print.frame(&s);
            }
            steps += 1;
            if steps % 10 == 0 {
                row(&mut s, &cfg, fmt, &fields, ms, false);
            }
        }
        let ms = steps * FRAME_MS;
        match words.collect::<Vec<_>>().as_slice() {
            ["down", code, rest @ ..] => {
                passed.set(false);
                s.key(code, true, false);
                if passed.get() {
                    if let Some(word) = rest.first() {
                        s.type_key(hex(word)?);
                    } else {
                        println!("{ms}  {code} not taken by the controls");
                    }
                }
            }
            ["up", code] => {
                s.key(code, false, false);
            }
            ["word", word] => {
                s.type_key(hex(word)?);
            }
            ["mod", setting] => {
                for (name, on) in &switches {
                    s.switch(name, *setting == "on" && *on)?;
                }
            }
            ["dump", file] => write(Path::new(file), s.machine.memory(RAM).get(..fmt.dump).ok_or("dump exceeds RAM")?)?,
            ["probe"] => row(&mut s, &cfg, fmt, &fields, ms, true),
            ["shot", file] => shot(&mut s, fmt, file)?,
            ["end"] => break,
            _ => return Err(format!("unknown event {line}")),
        }
        for request in s.asked() {
            match request {
                Ask::Save(slot) => {
                    game.keep(&slot, &s.save()?)?;
                    println!("saved {slot} at {ms}");
                    print = Trail::default();
                }
                Ask::Load(slot) => s.load(&game.moment(&slot)?)?,
                Ask::Cycles(n) => {
                    s.machine.set_cycles(n);
                }
                Ask::Speed(rate) => println!("speed {rate}"),
                Ask::Quit => break,
            }
        }
    }
    if trail {
        print.finish(&s);
    }
    Ok(())
}
