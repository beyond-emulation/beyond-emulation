use crate::lending::{put, text, words, writes, Card, Case, Said, CARD, CASE};
use crate::spot::{hex, spot};
use game::{keep_picture, read, Fault, Game};
use machine::{disk, sha256, typed_key, DISK, RAM, VIDEO};
use session::{hex_bytes, Bed, Lend, Place, Register, Session, Spot, Step};
use std::ops::Range;
use std::path::{Path, PathBuf};
use toml::{Table, Value};

const STUCK: u64 = 300_000;
const CLOCK: [&str; 2] = ["places", "answer"];
const PATTERN: u8 = 0xA5;
const PRINT: usize = 16;
const PATIENCE: u64 = 60_000;

#[derive(Clone, Copy, PartialEq)]
enum When {
    Look(u64),
    Read,
}

impl When {
    fn has_come(self, now: When) -> bool {
        match (self, now) {
            (When::Look(wanted), When::Look(look)) => look >= wanted,
            _ => self == now,
        }
    }
}

enum Event {
    See(String),
    Memory(String),
    Key(u16),
}

struct Clock {
    places: Vec<Place>,
    answer: Register,
}

struct Play {
    events: Vec<(When, Event)>,
    begin: Option<Place>,
    look: Option<Place>,
    picture: Range<usize>,
    memory: Vec<(String, usize)>,
    set: Vec<(Place, Vec<u8>)>,
    clock: Option<Clock>,
    passes: Vec<Place>,
    ends: Vec<(String, Vec<u8>)>,
}

#[derive(Default)]
struct Played {
    seen: usize,
    numbers: usize,
    looks: u64,
    answers: u32,
    prints: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Eye {
    Pictures,
    Memory,
    Rooms,
}

fn events(text: &str) -> Result<Vec<(When, Event)>, String> {
    let line = |line: &str| {
        let [when, what, value] = line.split_whitespace().collect::<Vec<_>>()[..] else { return Err(format!("{line}: write LOOK or read, see, mem or key, value")) };
        let when = if when == "read" { When::Read } else { When::Look(when.parse().map_err(|_| format!("{line}: no number"))?) };
        let event = match what {
            "see" => Event::See(value.to_string()),
            "mem" => Event::Memory(value.to_string()),
            "key" => Event::Key(u16::from_str_radix(value, 16).map_err(|_| format!("{line}: no BIOS word"))?),
            _ => return Err(format!("{line}: see, mem or key")),
        };
        Ok((when, event))
    };
    text.lines().filter(|text| !text.trim().is_empty() && !text.starts_with('#')).map(line).collect()
}

fn keys(text: &str) -> Result<Vec<(u64, Option<u16>)>, String> {
    let line = |line: &str| {
        let wrong = || format!("{line}: write +MS type KEY or +MS mark WORD");
        let [ms, act, word] = line.split_whitespace().collect::<Vec<_>>()[..] else { return Err(wrong()) };
        let ms = ms.strip_prefix('+').and_then(|ms| ms.parse().ok()).ok_or_else(wrong)?;
        match act {
            "type" => Ok((ms, Some(typed_key(word).ok_or(format!("{line}: {word} is no key"))?))),
            "mark" => Ok((ms, None)),
            _ => Err(wrong()),
        }
    };
    text.split(['\n', ';']).map(str::trim).filter(|text| !text.is_empty()).map(line).collect()
}

fn places(told: &Table, key: &str, known: &[&str]) -> Result<Vec<Place>, String> {
    words(told, key, known)?.iter().map(|place| place.parse()).collect()
}

fn address(session: &Session, told: &str) -> Result<usize, String> {
    if told.contains('[') { Ok(told.parse::<Spot>()?.linear(&session.registers(), session.machine.memory(RAM))) } else { spot(session, told) }
}

fn rooms(session: &Session, lend: &Lend) -> Result<Vec<(Range<usize>, bool)>, String> {
    let room = |Bed { place, bytes, saved }: Bed| {
        let at = session.parts().linear(&place).ok_or(format!("the room {place} is not in memory"))? as usize;
        Ok((at..at + bytes, saved))
    };
    lend.rooms().into_iter().map(room).collect()
}

impl Play {
    fn open(game: &Game, card: &Card, case: &Case) -> Result<Play, String> {
        let play = read(&file(game, case))?;
        Ok(Play { events: events(&String::from_utf8_lossy(&play))?, ..Play::told(card, case)? })
    }

    fn told(card: &Card, case: &Case) -> Result<Play, String> {
        let place = |key: &str| text(&card.told, key).map(|told| told.parse::<Place>()).transpose();
        let picture = words(&card.told, "picture", &CARD)?.iter().map(|number| usize::from_str_radix(number, 16).map_err(|e| e.to_string())).collect::<Result<Vec<_>, _>>()?;
        let [from, bytes] = picture[..] else { return Err("picture is [START, BYTES] in the picture memory, hex".to_string()) };
        let clock = match (case.told.contains_key("clock"), card.told.get("clock").and_then(Value::as_table)) {
            (true, Some(told)) => Some(Clock { places: places(told, "places", &CLOCK)?, answer: text(told, "answer").ok_or("clock: answer is missing")?.parse()? }),
            (true, None) => return Err("the case has the clock counted, the card does not say where the game asks it".to_string()),
            _ => None,
        };
        let region = |line: String| {
            let (at, bytes) = line.rsplit_once('/').ok_or(format!("{line}: write WHERE/BYTES"))?;
            Ok::<_, String>((at.to_string(), bytes.parse().map_err(|_| format!("{line}: {bytes} is no number of bytes"))?))
        };
        let end = |line: String| {
            let (at, bytes) = line.split_once('=').ok_or(format!("{line}: write WHERE=HEXBYTES"))?;
            Ok::<_, String>((at.to_string(), hex_bytes(bytes)?))
        };
        Ok(Play {
            events: Vec::new(),
            begin: place("begin")?,
            look: place("look")?,
            picture: from..from + bytes,
            memory: words(&card.told, "memory", &CARD)?.into_iter().map(region).collect::<Result<_, _>>()?,
            set: writes(&case.told, "set", &CASE)?,
            clock,
            passes: places(&case.told, "passes", &CASE)?,
            ends: words(&case.told, "ends", &CASE)?.into_iter().map(end).collect::<Result<_, _>>()?,
        })
    }

    fn pictures(&self) -> usize {
        self.events.iter().filter(|event| matches!(event.1, Event::See(_))).count()
    }

    fn numbers(&self, session: &Session) -> Result<String, String> {
        let mut all = Vec::new();
        for (at, bytes) in &self.memory {
            let from = address(session, at)?;
            all.extend_from_slice(session.machine.memory(RAM).get(from..from + bytes).ok_or(format!("{at} lies outside the memory"))?);
        }
        Ok(sha256::hex(&all))
    }

    fn listen(&self, session: &mut Session) -> Result<(), String> {
        let asked = self.clock.as_ref().map(|clock| clock.places.clone()).unwrap_or_default();
        if self.begin.is_none() && !self.set.is_empty() {
            return Err("set needs begin: the place at which it is put in".to_string());
        }
        let own: Vec<Place> = [&self.begin, &self.look].into_iter().flatten().cloned().collect();
        session.probe(&[own, asked].concat())?;
        session.watch(&self.passes)
    }

    fn moment(&self, session: &mut Session, played: &mut Played) -> Result<Option<When>, String> {
        Ok(match session.next()? {
            Step::Before(place) if Some(&place) == self.begin.as_ref() => {
                put(session, &self.set)?;
                None
            }
            Step::Before(place) if Some(&place) == self.look.as_ref() => {
                played.looks += 1;
                Some(When::Look(played.looks))
            }
            Step::Before(_) => {
                if let Some(clock) = &self.clock {
                    let mut regs = session.registers();
                    played.answers += 1;
                    clock.answer.set(&mut regs, played.answers);
                    session.set_registers(&regs)?;
                }
                None
            }
            Step::Frame if session.waits_for_a_key() => Some(When::Read),
            Step::Frame if self.look.is_none() && session.looks() > played.looks => {
                played.looks = session.looks();
                Some(When::Look(played.looks))
            }
            _ => None,
        })
    }

    fn record(&self, session: &mut Session, keys: &[(u64, Option<u16>)], shown: &Path) -> Result<String, String> {
        self.listen(session)?;
        let (mut played, mut told, mut last) = (Played::default(), String::new(), session.clock());
        for (which, (ms, key)) in keys.iter().enumerate() {
            let when = loop {
                match self.moment(session, &mut played)? {
                    Some(When::Read) => break "read".to_string(),
                    Some(When::Look(look)) if session.clock() >= last + ms => break look.to_string(),
                    _ if session.clock() > last + ms + PATIENCE => return Err(format!("stuck before key {} of {}, look {}", which + 1, keys.len(), played.looks)),
                    _ => {}
                }
            };
            keep_picture(&shown.join(format!("{:02}.png", which + 1)), &session.dots())?;
            let picture = sha256::hex(&session.machine.memory(VIDEO)[self.picture.clone()]);
            told += &format!("{when} see {}\n{when} mem {}\n", &picture[..PRINT], &self.numbers(session)?[..PRINT]);
            if let Some(key) = key {
                session.type_key(*key);
                told += &format!("{when} key {key:04X}\n");
            }
            last = session.clock();
        }
        while session.mid_frame() {
            session.next()?;
        }
        Ok(told)
    }

    fn run(&self, session: &mut Session, eye: Eye, lend: &Lend) -> Result<Result<Played, String>, String> {
        self.listen(session)?;
        let (mut played, mut next, mut last) = (Played::default(), 0, session.clock());
        while next < self.events.len() {
            let Some(when) = self.moment(session, &mut played)? else {
                if session.clock() > last + STUCK {
                    return Ok(Err(format!("stuck after {} pictures, look {}: {next} of {} events came", played.seen, played.looks, self.events.len())));
                }
                continue;
            };
            let first = next;
            while let Some((_, event)) = self.events.get(next).filter(|event| event.0.has_come(when)) {
                match event {
                    Event::See(wanted) => {
                        if sha256::hex(&session.machine.memory(VIDEO)[self.picture.clone()])[..wanted.len()] != *wanted {
                            if let Some(path) = std::env::var_os("PORTKIT_SEEN") {
                                keep_picture(Path::new(&path), &session.dots())?;
                            }
                            return Ok(Err(format!("picture {} of {} differs, at look {}, {} ms", played.seen + 1, self.pictures(), played.looks, session.now())));
                        }
                        played.seen += 1;
                    }
                    Event::Memory(_) if eye == Eye::Rooms || self.memory.is_empty() => {}
                    Event::Memory(wanted) => {
                        if !self.numbers(session)?.starts_with(wanted.as_str()) {
                            return Ok(Err(format!("the game's numbers differ at picture {} of {}, look {}, {} ms", played.seen, self.pictures(), played.looks, session.now())));
                        }
                        played.numbers += 1;
                    }
                    Event::Key(word) => {
                        session.type_key(*word);
                    }
                }
                (next, last) = (next + 1, session.clock());
            }
            if next > first && eye != Eye::Pictures {
                if let Some(why) = self.compare(session, eye, lend, &mut played)? {
                    return Ok(Err(why));
                }
            }
        }
        for (at, wanted) in self.ends.iter().filter(|_| eye != Eye::Rooms) {
            let from = address(session, at)?;
            let there = session.machine.memory(RAM).get(from..from + wanted.len()).unwrap_or_default();
            if there != wanted {
                return Ok(Err(format!("at the end {at} holds {}, not {}", hex(there), hex(wanted))));
            }
        }
        if let Some((place, _)) = session.passed().iter().find(|passed| passed.1 == 0) {
            return Ok(Err(format!("the game never comes to {place}")));
        }
        while session.mid_frame() {
            session.next()?;
        }
        Ok(Ok(played))
    }

    fn compare(&self, session: &mut Session, eye: Eye, lend: &Lend, played: &mut Played) -> Result<Option<String>, String> {
        let mut ram = session.machine.memory(RAM).to_vec();
        if eye == Eye::Rooms {
            for (room, saved) in rooms(session, lend)? {
                if !saved && !played.prints.is_empty() && ram[room.clone()].iter().any(|byte| *byte != PATTERN) {
                    return Ok(Some(format!("the game itself writes into the room at @{:05X}, look {}", room.start, played.looks)));
                }
                session.machine.ram()[room.clone()].fill(PATTERN);
                ram[room].fill(0);
            }
        }
        let clock = session.now();
        played.prints.push(format!("{} {} {clock}", sha256::hex(&ram), sha256::hex(session.machine.memory(VIDEO))));
        Ok(None)
    }
}

fn first_apart(one: &Played, other: &Played) -> Option<usize> {
    (0..one.prints.len().max(other.prints.len())).find(|&at| one.prints.get(at) != other.prints.get(at))
}

fn switched_off(game: &Game, card: &Card, play: &Play, disk: Option<Vec<u8>>) -> Result<Said, String> {
    let told = card.change(game, None)?;
    let mut untouched = game.start_with(&card.with(game, disk.clone())?)?;
    let bare = match play.run(&mut untouched, Eye::Memory, &told)? {
        Ok(played) => played,
        Err(why) => return Err(format!("the untouched game does not go through its own play: {why}")),
    };
    let disk_after = sha256::hex(untouched.machine.memory(DISK));
    drop(untouched);
    let mut session = game.start_with(&card.with(game, disk.clone())?)?;
    session.add(Box::new(card.change(game, None)?), false)?;
    let off = match play.run(&mut session, Eye::Memory, &told)? {
        Ok(played) => played,
        Err(why) => return Ok(Err(format!("switched off: {why}"))),
    };
    if let Some(at) = first_apart(&bare, &off) {
        return Ok(Err(format!("switched off: memory, picture memory or time differ from the untouched game at stop {} of {}", at + 1, bare.prints.len())));
    }
    if sha256::hex(session.machine.memory(DISK)) != disk_after {
        return Ok(Err("switched off: the disk at the end differs from the untouched game's".to_string()));
    }
    let ms = session.now();
    drop(session);
    if !told.rooms().is_empty() {
        let mut session = game.start_with(&card.with(game, disk)?)?;
        if let Err(why) = play.run(&mut session, Eye::Rooms, &told)? {
            return Ok(Err(why));
        }
    }
    let (saved, own): (Vec<Bed>, Vec<Bed>) = told.rooms().into_iter().partition(|bed| bed.saved);
    let own = if own.is_empty() { String::new() } else { format!("; {} lent rooms never written by the game itself", own.len()) };
    let saved = if saved.is_empty() { String::new() } else { format!("; {} rooms the game saves itself: every picture the same whatever lies there", saved.len()) };
    Ok(Ok(format!(
        "switched off: {} stops, {} pictures, {} looks for a key, {} s of machine time: memory, picture memory, time and disk equal to the untouched game{own}{saved}",
        bare.prints.len(),
        off.seen,
        off.looks,
        ms / 1000
    )))
}

fn file(game: &Game, case: &Case) -> PathBuf {
    game.path(&format!("cards/{}", text(&case.told, "play").unwrap_or_default()))
}

fn disk_before(game: &Game, card: &Card, case: &Case) -> Result<Option<Vec<u8>>, String> {
    let mut disk = text(&case.told, "after").map(|other| read(&card.kept(game, &format!("{other}.disk")))).transpose()?;
    for (Place { part: file, at }, bytes) in writes(&case.told, "change", &CASE)? {
        disk::write_into(disk.as_mut().ok_or("change needs the disk of another case: after is missing")?, &file, at as usize, &bytes)?;
    }
    Ok(disk)
}

pub fn record(game: &Game, card: &Card, case: &Case) -> Result<Option<String>, String> {
    let Some(told) = text(&case.told, "keys") else { return Ok(None) };
    let (play, keys, off) = (Play::told(card, case)?, keys(told)?, case.told.contains_key("off"));
    let mut session = game.start_with(&card.with(game, disk_before(game, card, case)?)?)?;
    if !off {
        session.add(Box::new(card.change(game, None)?), true)?;
    }
    let shown = card.kept(game, &case.name);
    let told = play.record(&mut session, &keys, &shown)?;
    game::write(&file(game, case), told.as_bytes())?;
    if !off {
        game::write(&card.kept(game, &format!("{}.disk", case.name)), session.machine.memory(DISK))?;
    }
    let by = if off { "the untouched game" } else { "the game with the change" };
    Ok(Some(format!("{} keys and marks, {} s of machine time, played by {by}; a picture of each step in {}", keys.len(), session.now() / 1000, shown.display())))
}

pub fn case(game: &Game, card: &Card, case: &Case, fault: Option<&Fault>) -> Result<Said, String> {
    let play = Play::open(game, card, case)?;
    let disk = disk_before(game, card, case)?;
    if case.told.contains_key("off") {
        return switched_off(game, card, &play, disk);
    }
    let lent = card.change(game, fault)?;
    let mut session = game.start_with(&card.with(game, disk)?)?;
    session.add(Box::new(lent), true)?;
    let Played { seen, numbers, looks, answers, .. } = match play.run(&mut session, Eye::Pictures, &card.change(game, None)?)? {
        Ok(played) => played,
        Err(why) => return Ok(Err(why)),
    };
    if fault.is_none() {
        game::write(&card.kept(game, &format!("{}.disk", case.name)), session.machine.memory(DISK))?;
    }
    let clock = if play.clock.is_some() { format!("the clock counted, {answers} answers") } else { "the clock left alone".to_string() };
    let facts = if play.ends.is_empty() { String::new() } else { format!(", {} facts at the end hold", play.ends.len()) };
    Ok(Ok(format!("{seen} pictures and {numbers} times the game's numbers equal over {looks} looks for a key{facts}, {} s of machine time, {clock}; {}", session.now() / 1000, session.told().join("; "))))
}
