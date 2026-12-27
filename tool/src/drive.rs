use crate::args::Args;
use crate::lending::video;
use crate::spot::{hex, named, registers, show, spot};
use game::{keep_picture, read as read_file, Game, With};
use session::{hex_bytes, Halt, Moment, Place, Register, Script, Session, REG_NAMES};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const NOW: &str = "now";
const UP_WITHIN: u64 = 60_000;
const A_RUN: u64 = 1000;
const A_READ: usize = 16;
const TRACE_LINES: u64 = 40;
const MOMENT: &str = "moment";

pub struct Desk {
    pub game: Game,
    clock: Instant,
}

impl Desk {
    pub fn open(args: &Args) -> Result<Desk, String> {
        Ok(Desk { game: Game::open(args.need(1, "the game")?)?, clock: Instant::now() })
    }

    fn now(&self) -> Result<Moment, String> {
        if !self.game.moment_file(NOW).is_file() {
            return Err(format!("{} is not started: port start {}", self.game.title, self.game.name));
        }
        self.game.moment(NOW)
    }

    pub fn session(&self) -> Result<Session, String> {
        self.game.load(&self.now()?)
    }

    fn moments(&self) -> Vec<String> {
        let files = std::fs::read_dir(&self.game.out).into_iter().flatten().flatten().map(|entry| entry.path());
        let moments = files.filter(|path| path.extension().is_some_and(|end| end == MOMENT));
        let mut names: Vec<String> = moments.filter_map(|path| Some(path.file_stem()?.to_string_lossy().into_owned())).filter(|name| name != NOW).collect();
        names.sort();
        names
    }

    fn name<'a>(&self, args: &'a Args) -> Result<&'a str, String> {
        match args.word(2) {
            Some(NOW) => Err(format!("{NOW} is the running game itself: take another name")),
            Some(name) => Ok(name),
            None => Err(format!("the name of the moment is missing; kept are: {}", self.moments().join(", "))),
        }
    }

    pub fn put_back(&self, session: &mut Session) -> Result<(), String> {
        let held = session.held();
        if !held.is_empty() {
            println!("let go at the end of the command: {}", held.join(" "));
            session.blur();
        }
        self.game.keep(NOW, &session.save()?)
    }

    pub fn tell(&self, session: &mut Session) {
        let found: Vec<String> = session.parts().loaded().iter().map(|part| format!("{} {:05X}", session.parts().name(part), part.base)).collect();
        let place = match session.mid_frame() {
            true => {
                let script = session.script_here().map_or(String::new(), |place| format!(", the script at {place}"));
                format!("waits at {}{script}", session.here().map_or("no place of a part".to_string(), |place| place.to_string()))
            }
            false => "between two frames".to_string(),
        };
        let (width, height) = session.layout().game;
        println!("now {} ms, {place}, picture {width}x{height}, {} looks for a key{}", session.now(), session.looks(), if session.waits_for_a_key() { ", waits in a read" } else { "" });
        if let Some(pieces) = session.parts().pieces() {
            let lying: Vec<String> = pieces.lying().iter().filter_map(|lying| Some(format!("{} {:05X}", session.parts().place_of(lying.at)?, lying.at))).collect();
            println!("pieces: {}", if lying.is_empty() { "none".to_string() } else { lying.join(", ") });
        }
        println!("{} {}; parts: {}", self.game.up, if session.is_up() { "is up" } else { "is NOT up" }, if found.is_empty() { "none".to_string() } else { found.join(", ") });
        session.told().iter().for_each(|change| println!("change {change}"));
        println!("took {:.1} s", self.clock.elapsed().as_secs_f64());
    }

    pub fn script(&self, args: &Args) -> Result<Script, String> {
        let mut text = match args.after("keys") {
            Some(file) => String::from_utf8_lossy(&read_file(&self.beside(file))?).into_owned(),
            None => String::new(),
        };
        if let Some(lines) = args.after("press") {
            text = format!("{text}\n{}", lines.replace(';', "\n"));
        }
        Script::new(&text)
    }

    fn beside(&self, file: &str) -> PathBuf {
        let given = Path::new(file);
        if given.is_file() { given.to_path_buf() } else { self.game.path(file) }
    }

    pub fn play(&self, session: &mut Session, script: &mut Script, to: &[Place], end: Option<u64>) -> Result<Halt, String> {
        loop {
            let left = end.map(|end| end.saturating_sub(session.clock()));
            match session.play_to(script, to, left)? {
                Halt::Mark(word) => {
                    self.game.keep(&word, &session.save()?)?;
                    println!("mark {word}: moment kept at {} ms", session.now());
                }
                halt => return Ok(halt),
            }
        }
    }

    fn end(&self, session: &Session, args: &Args, script: &Script) -> Result<Option<u64>, String> {
        let usual = script.is_empty().then_some(A_RUN);
        Ok(args.number("ms")?.or(usual).map(|ms| session.clock() + ms))
    }

    pub fn picture(&self, session: &mut Session, args: &Args) -> Result<(), String> {
        let Some(file) = args.after("picture") else { return Ok(()) };
        let path = PathBuf::from(file);
        keep_picture(&path, &session.dots())?;
        println!("picture in {}", path.display());
        Ok(())
    }
}

pub fn start(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["within", "picture", "keys", "press", "ms", "file"], &["bare"])?;
    let desk = Desk::open(&args)?;
    let how = args.word(2).unwrap_or_default();
    let mut changed = Vec::new();
    for given in args.every("file") {
        let (name, path) = given.split_once('=').ok_or(format!("--file {given}: write NAME=FILE"))?;
        changed.push((name.to_string(), read_file(&desk.beside(path))?));
    }
    let mut session = desk.game.start_with(&With { how, changed, bare: args.has("bare"), ..With::default() })?;
    let up = session.run_up(args.number("within")?.unwrap_or(UP_WITHIN));
    match &up {
        Ok(()) => println!("{} is up at {} ms", desk.game.title, session.now()),
        Err(why) => println!("NOT UP: {why}"),
    }
    if up.is_ok() && (args.after("ms").is_some() || args.after("keys").is_some() || args.after("press").is_some()) {
        let mut script = desk.script(&args)?;
        let end = desk.end(&session, &args, &script)?;
        desk.play(&mut session, &mut script, &[], end)?;
    }
    desk.picture(&mut session, &args)?;
    desk.put_back(&mut session)?;
    desk.tell(&mut session);
    Ok(up.is_ok())
}

pub fn run(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["ms", "keys", "press", "picture", "from", "record-points", "tape"], &["points"])?;
    let desk = Desk::open(&args)?;
    if let Some(times) = args.after("record-points") {
        return crate::points::record(&desk.game, desk.script(&args)?, times);
    }
    if args.has("points") {
        return crate::points::run(&desk.game, args.after("from"), args.after("tape").map(Path::new));
    }
    let mut session = desk.session()?;
    let mut script = desk.script(&args)?;
    let end = desk.end(&session, &args, &script)?;
    desk.play(&mut session, &mut script, &[], end)?;
    desk.picture(&mut session, &args)?;
    desk.put_back(&mut session)?;
    desk.tell(&mut session);
    Ok(true)
}

pub fn save(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &[], &[])?;
    let desk = Desk::open(&args)?;
    let name = desk.name(&args)?;
    let moment = desk.now()?;
    desk.game.keep(name, &moment)?;
    println!("moment {name} kept in {}", desk.game.moment_file(name).display());
    Ok(true)
}

pub fn load(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["picture"], &[])?;
    let desk = Desk::open(&args)?;
    let moment = desk.game.moment(desk.name(&args)?)?;
    let mut session = desk.game.load(&moment)?;
    desk.put_back(&mut session)?;
    desk.picture(&mut session, &args)?;
    desk.tell(&mut session);
    Ok(true)
}

fn places(args: &Args, desk: &Desk) -> Result<Vec<Place>, String> {
    let mut places: Vec<Place> = args.from(2).iter().map(|text| text.parse()).collect::<Result<_, _>>()?;
    if let Some(file) = args.after("places") {
        let text = String::from_utf8_lossy(&read_file(&desk.beside(file))?).into_owned();
        let lines = text.lines().filter_map(|line| line.split('#').next()?.split_whitespace().next());
        places.extend(lines.map(str::parse).collect::<Result<Vec<Place>, _>>()?);
    }
    if places.is_empty() { Err("the place is missing: PART:SEG:OFF or PART+OFFSET, in hex".to_string()) } else { Ok(places) }
}

fn known(session: &Session, places: &[Place]) -> Result<(), String> {
    let mut names: Vec<&str> = session.parts().known().iter().map(|part| part.name.as_str()).collect();
    names.extend(session.parts().pieces().map(|pieces| pieces.told().file.as_str()));
    match places.iter().find(|place| !names.contains(&place.part.as_str())) {
        Some(place) => Err(format!("{} is no program file of this game; there are: {}", place.part, names.join(", "))),
        None => Ok(()),
    }
}

pub fn stop(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["within", "pass", "places", "keys", "press", "picture"], &[])?;
    let desk = Desk::open(&args)?;
    let places = places(&args, &desk)?;
    let mut session = desk.session()?;
    known(&session, &places)?;
    let mut script = desk.script(&args)?;
    let (limit, pass) = (args.number("within")?.unwrap_or(UP_WITHIN), args.number("pass")?.unwrap_or(1));
    let end = session.clock() + limit;
    let mut passes = 0;
    while passes < pass && desk.play(&mut session, &mut script, &places, Some(end))? == Halt::Place {
        passes += 1;
    }
    desk.picture(&mut session, &args)?;
    if passes < pass {
        println!("NOT STOPPED: {passes} of {pass} passes in {limit} ms; the game is left as it was before");
        return Ok(false);
    }
    desk.put_back(&mut session)?;
    println!("{}", registers(&session.registers()));
    desk.tell(&mut session);
    Ok(true)
}

pub fn read(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["fingerprint"], &[])?;
    let desk = Desk::open(&args)?;
    if let Some(file) = args.after("fingerprint") {
        let s = desk.game.load(&desk.game.moment(file)?)?;
        println!("time {} clock {} registers {:x?}", s.now(), s.clock(), s.registers());
        for (area, size) in s.machine.areas() {
            println!("{area} {size} {}", machine::sha256::hex(s.machine.memory(&area)));
        }
        let (w, h, pixels) = s.machine.picture();
        let bytes = pixels.iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<_>>();
        println!("picture {w}x{h} {}", machine::sha256::hex(&bytes));
        return Ok(true);
    }
    let mut session = desk.session()?;
    for what in args.from(2) {
        if let Some(told) = what.strip_prefix("picture@") {
            video(&session, told)?;
            continue;
        }
        if let Ok(register) = what.parse::<Register>() {
            println!("{}={:X}", what.to_uppercase(), register.get(&session.registers()));
            continue;
        }
        let (text, count) = match what.rsplit_once('/') {
            Some((text, count)) => (text, count.parse().map_err(|_| format!("{what}: {count} is no number of bytes"))?),
            None => (what.as_str(), A_READ),
        };
        let at = spot(&session, text)?;
        let there = at.checked_add(count).and_then(|end| session.machine.memory(machine::RAM).get(at..end)).ok_or(format!("{what} lies outside the memory"))?;
        show(&session, at, there);
    }
    if args.from(2).is_empty() {
        println!("{}", registers(&session.registers()));
        desk.tell(&mut session);
    }
    Ok(true)
}

pub fn write(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &[], &[])?;
    let desk = Desk::open(&args)?;
    let mut session = desk.session()?;
    if args.from(2).is_empty() {
        return Err(format!("nothing to write: PLACE=HEXBYTES, or REGISTER=HEX at a stop ({} and their halves)", REG_NAMES.join(" ")));
    }
    for what in args.from(2) {
        let (to, value) = what.split_once('=').ok_or(format!("{what}: write WHERE=HEX"))?;
        if let Ok(register) = to.parse::<Register>() {
            let value = u32::from_str_radix(value, 16).ok().filter(|value| *value <= register.largest()).ok_or(format!("{value} does not fit into {to}"))?;
            let mut regs = session.registers();
            let old = register.get(&regs);
            register.set(&mut regs, value);
            session.set_registers(&regs)?;
            println!("{} {old:X} -> {value:X}", to.to_uppercase());
            continue;
        }
        let (at, new) = (spot(&session, to)?, hex_bytes(value)?);
        let there = session.machine.ram().get_mut(at..at + new.len()).ok_or(format!("{to} lies outside the memory"))?;
        let old = there.to_vec();
        there.copy_from_slice(&new);
        println!("{} {} -> {}", named(&session, at), hex(&old), hex(&new));
    }
    desk.put_back(&mut session)?;
    Ok(true)
}

pub fn trace(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["ms", "places", "keys", "press", "picture", "lines"], &[])?;
    let desk = Desk::open(&args)?;
    let places = places(&args, &desk)?;
    let mut session = desk.session()?;
    known(&session, &places)?;
    let mut script = desk.script(&args)?;
    let end = desk.end(&session, &args, &script)?;
    let most = args.number("lines")?.unwrap_or(TRACE_LINES);
    let mut passed: Vec<(u64, u64)> = vec![(0, 0); places.len()];
    let mut all = 0;
    session.probe(&places)?;
    while desk.play(&mut session, &mut script, &places, end)? == Halt::Place {
        let Some(which) = session.here().and_then(|here| places.iter().position(|place| *place == here)) else { continue };
        let (count, first) = &mut passed[which];
        if *count == 0 {
            *first = session.now();
        }
        *count += 1;
        all += 1;
        if all <= most {
            println!("{} ms  {} pass {count}  {}", session.now(), places[which], registers(&session.registers()));
        }
    }
    if all > most {
        println!("... {} more passes, not shown (--lines N shows more)", all - most);
    }
    desk.picture(&mut session, &args)?;
    for (place, (count, first)) in places.iter().zip(&passed).filter(|passed| passed.1 .0 > 0) {
        println!("{place}  {count} passes, first at {first} ms");
    }
    let never: Vec<String> = places.iter().zip(&passed).filter(|passed| passed.1 .0 == 0).map(|passed| passed.0.to_string()).collect();
    println!("passed {} of {} places; never: {}", places.len() - never.len(), places.len(), if never.is_empty() { "none".to_string() } else { never.join(" ") });
    println!("looked at up to {} ms; the game is left as it was before", session.now());
    Ok(true)
}
