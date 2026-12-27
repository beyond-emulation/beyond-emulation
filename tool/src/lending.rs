use crate::args::Args;
use crate::plays;
use crate::spot::hex;
use game::{faults, lend, read, Fault, Game, With, LEND_FILE};
use machine::VIDEO;
use session::{hex_bytes, Change, Halt, Lend, Moment, Picture, Place, Script, Session};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use toml::{Table, Value};

const JOB: &str = "job";
const AT_ONCE: usize = 8;
const UP_WITHIN: u64 = 60_000;
const ABOVE: std::ops::Range<usize> = 0xA_0000..0x10_0000;
pub const CARD: [&str; 13] = ["wish", "lend", "from", "start", "boot", "disk", "begin", "look", "picture", "memory", "clock", "silent", "case"];
pub const CASE: [&str; 11] = ["name", "set", "ms", "passes", "play", "after", "change", "off", "clock", "ends", "keys"];

pub type Said = Result<String, String>;

pub struct Card {
    pub name: String,
    pub lend: String,
    from: String,
    pub told: Table,
    cases: Vec<Case>,
}

pub struct Case {
    pub name: String,
    pub told: Table,
}

pub fn words(told: &Table, key: &str, known: &[&str]) -> Result<Vec<String>, String> {
    if let Some(unknown) = told.keys().find(|key| !known.contains(&key.as_str())) {
        return Err(format!("{unknown} is not known; known are {}", known.join(", ")));
    }
    let Some(all) = told.get(key) else { return Ok(Vec::new()) };
    let all = all.as_array().ok_or(format!("{key} is no list"))?;
    all.iter().map(|one| one.as_str().map(str::to_string).ok_or(format!("{key} holds something that is no text"))).collect()
}

pub fn text<'a>(told: &'a Table, key: &str) -> Option<&'a str> {
    told.get(key).and_then(Value::as_str)
}

pub fn writes(told: &Table, key: &str, known: &[&str]) -> Result<Vec<(Place, Vec<u8>)>, String> {
    let one = |line: String| {
        let (place, bytes) = line.split_once('=').ok_or(format!("{line}: write PLACE=HEXBYTES"))?;
        Ok((place.parse()?, hex_bytes(bytes)?))
    };
    words(told, key, known)?.into_iter().map(one).collect()
}

pub fn put(session: &mut Session, writes: &[(Place, Vec<u8>)]) -> Result<(), String> {
    let mut world = session.world();
    for (place, bytes) in writes {
        let at = world.find(place).ok_or(format!("{place} is not in memory"))?;
        world.put(at, bytes);
    }
    Ok(())
}

pub fn is_card(args: &[String]) -> bool {
    let [_, game, card, ..] = args else { return false };
    let told = Game::open(game).and_then(|game| game.data(&format!("cards/{card}.toml")));
    told.is_ok_and(|told| told.is_some_and(|told| told.contains_key("lend")))
}

impl Card {
    fn open(game: &Game, name: &str) -> Result<Card, String> {
        let file = format!("cards/{name}.toml");
        let told = game.data(&file)?.ok_or(format!("{} has no card {name}", game.name))?;
        words(&told, "", &CARD)?;
        let cases = told.get("case").and_then(Value::as_array).ok_or(format!("{file}: no case"))?;
        let case = |case: &Value| {
            let told = case.as_table().ok_or(format!("{file}: a case is no table"))?.clone();
            words(&told, "", &CASE)?;
            Ok::<Case, String>(Case { name: text(&told, "name").ok_or(format!("{file}: a case without a name"))?.to_string(), told })
        };
        let cases = cases.iter().map(case).collect::<Result<_, _>>()?;
        let from = text(&told, "from").map_or(LEND_FILE.to_string(), |from| format!("cards/{from}"));
        Ok(Card { from, name: name.to_string(), lend: text(&told, "lend").ok_or(format!("{file}: lend is no text"))?.to_string(), cases, told })
    }

    pub fn change(&self, game: &Game, fault: Option<&Fault>) -> Result<Lend, String> {
        lend(game, &self.from, &self.lend, fault)
    }

    fn faults(&self, game: &Game) -> Result<Vec<Fault>, String> {
        faults(game, &self.from, &self.lend)
    }

    fn changed(&self, game: &Game) -> Result<Vec<(String, Vec<u8>)>, String> {
        let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for (Place { part: file, at }, bytes) in writes(&self.told, "disk", &CARD)? {
            if !files.contains_key(&file) {
                files.insert(file.clone(), read(&game.files.join(&file))?);
            }
            let whole = files.get_mut(&file).and_then(|data| data.get_mut(at as usize..at as usize + bytes.len()));
            whole.ok_or(format!("{file} is shorter than {at:X}"))?.copy_from_slice(&bytes);
        }
        Ok(files.into_iter().collect())
    }

    pub fn with<'a>(&'a self, game: &Game, disk: Option<Vec<u8>>) -> Result<With<'a>, String> {
        Ok(With { how: text(&self.told, "start").unwrap_or_default(), changed: self.changed(game)?, disk, bare: true, ..With::default() })
    }

    pub fn kept(&self, game: &Game, what: &str) -> PathBuf {
        let plain: String = what.chars().map(|letter| if letter.is_ascii_alphanumeric() || letter == '.' { letter } else { '-' }).collect();
        game.out.join("lend").join(format!("{}-{plain}", self.name))
    }

    fn moment(&self, game: &Game) -> Result<Moment, String> {
        let mut session = game.start_with(&self.with(game, None)?)?;
        session.run_up(UP_WITHIN)?;
        let mut boot = Script::new(text(&self.told, "boot").unwrap_or_default())?;
        while session.play(&mut boot, None, None)? != Halt::End {}
        session.save()
    }
}

fn dots(session: &mut Session, writes: &[(Place, Vec<u8>)], ms: u64) -> Result<Picture, String> {
    put(session, writes)?;
    session.run_for(ms)?;
    Ok(session.dots())
}

fn over(lend: &Lend, last: bool) -> Vec<(Place, Vec<u8>)> {
    let entries = lend.tables().iter().filter(|table| !table.is_text()).flat_map(|table| {
        let first = if last { table.old - table.lent.len().min(table.old) } else { 0 };
        table.lent.iter().take(table.old).enumerate().map(move |(entry, bytes)| (table.first.after(((first + entry) * table.bytes) as u32), bytes.clone()))
    });
    entries.collect()
}

fn apart(one: &Picture, other: &Picture) -> usize {
    if (one.width, one.height) != (other.width, other.height) {
        return usize::MAX;
    }
    one.pixels.iter().zip(&other.pixels).filter(|dots| dots.0 != dots.1).count()
}

struct Seen {
    bare: Picture,
    expected: Picture,
}

fn yardstick(game: &Game, start: &Moment, lend: &Lend, set: &[(Place, Vec<u8>)], ms: u64) -> Result<Seen, String> {
    let arm = |more: Vec<(Place, Vec<u8>)>| dots(&mut game.load_with(start, &With { bare: true, ..With::default() })?, &[set.to_vec(), more].concat(), ms);
    let (bare, first, last) = (arm(Vec::new())?, arm(over(lend, false))?, arm(over(lend, true))?);
    let pixels = bare.pixels.iter().zip(first.pixels.iter().zip(&last.pixels)).map(|(own, (one, other))| if one == other { *one } else { *own }).collect();
    Ok(Seen { expected: Picture { pixels, ..bare.clone() }, bare })
}

fn lent(game: &Game, start: &Moment, card: &Card, fault: Option<&Fault>, on: bool) -> Result<Session, String> {
    let mut session = game.load_with(start, &With { bare: true, ..With::default() })?;
    session.add(Box::new(card.change(game, fault)?), on)?;
    Ok(session)
}

fn where_lent(session: &Session, lend: &Lend) -> Vec<u8> {
    let ram = session.machine.memory(machine::RAM);
    let beds = lend.rooms().into_iter().filter(|bed| !bed.saved).filter_map(|bed| Some((session.parts().linear(&bed.place)? as usize, bed.bytes)));
    let beds = beds.filter_map(|(at, bytes)| ram.get(at..at + bytes));
    beds.chain(ram.get(ABOVE)).flatten().copied().collect()
}

fn picture_case(game: &Game, card: &Card, case: &Case, fault: Option<&Fault>) -> Result<Said, String> {
    let start = Moment::from_bytes(&read(&card.kept(game, "start.moment"))?)?;
    let (set, passes) = (writes(&case.told, "set", &CASE)?, words(&case.told, "passes", &CASE)?);
    let passes: Vec<Place> = passes.iter().map(|place| place.parse()).collect::<Result<_, _>>()?;
    let ms = case.told.get("ms").and_then(Value::as_integer).ok_or("ms is missing")? as u64;
    let whole = card.change(game, None)?;
    let Seen { bare, expected } = yardstick(game, &start, &whole, &set, ms)?;
    let more = apart(&bare, &expected);
    if more == 0 {
        return Err("no lent entry shows in this case: choose another one".to_string());
    }
    let mut session = lent(game, &start, card, fault, true)?;
    session.watch(&passes)?;
    let seen = dots(&mut session, &set, ms)?;
    let wrong = apart(&seen, &expected);
    if wrong != 0 {
        return Ok(Err(format!("{wrong} dots differ from the original with the lent entries in its own table")));
    }
    if let Some((place, _)) = session.passed().iter().find(|passed| passed.1 == 0) {
        return Ok(Err(format!("the game no longer comes to {place}")));
    }
    if fault.is_some() {
        return Ok(Ok(String::new()));
    }
    session.switch(&card.lend, false)?;
    session.run_for(ms)?;
    let off = session.dots();
    let old = whole.numbers().iter().all(|number| {
        let at = session.parts().linear(&number.place).unwrap_or_default() as usize;
        session.machine.memory(machine::RAM).get(at..at + number.old.len()) == Some(&number.old[..])
    });
    let left = where_lent(&session, &whole);
    drop(session);
    let mut untouched = game.load_with(&start, &With { bare: true, ..With::default() })?;
    let after = apart(&off, &dots(&mut untouched, &set, 2 * ms)?);
    let left = left.iter().zip(where_lent(&untouched, &whole)).filter(|(ours, theirs)| **ours != *theirs).count();
    drop(untouched);
    if after != 0 || !old || left != 0 {
        return Ok(Err(format!("switched off again: {after} dots differ from the original, numbers {}, {left} bytes left where the lent entries lay", if old { "as they were" } else { "still changed" })));
    }
    let mut halves = 0;
    for back in whole.tables().iter().flat_map(|table| &table.rules).filter_map(|rule| rule.back.as_ref()) {
        let mut session = lent(game, &start, card, None, true)?;
        put(&mut session, &set)?;
        let end = session.clock() + ms;
        if session.run_to(back, ms)? {
            let half = session.save()?;
            drop(session);
            session = lent(game, &start, card, None, true)?;
            session.load(&half)?;
            while session.mid_frame() || session.clock() < end {
                session.next()?;
            }
            let wrong = apart(&session.dots(), &expected);
            if wrong != 0 {
                return Ok(Err(format!("a moment kept before {back} goes on differently: {wrong} dots at {} ms, {}", session.now(), session.told().join("; "))));
            }
            halves += 1;
        }
    }
    Ok(Ok(format!("{more} dots more than the original, no other differs; switched off again 0 differ, nor any byte where the lent entries lay; {halves} moments kept half way go on equal")))
}

fn job(game: &Game, card: &Card, case: usize, arm: &str) -> Result<Said, String> {
    let planted = card.faults(game)?;
    let fault = arm.parse::<usize>().ok().and_then(|which| planted.get(which));
    let case = card.cases.get(case).ok_or("the card has no such case")?;
    if text(&case.told, "play").is_some() { plays::case(game, card, case, fault) } else { picture_case(game, card, case, fault) }
}

struct Job {
    case: usize,
    arm: String,
    child: Child,
}

fn spawn(game: &Game, card: &Card, case: usize, arm: String) -> Result<Job, String> {
    let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    command.args(["twin", &game.folder.to_string_lossy(), &card.name, "--job", &case.to_string(), &arm]);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    Ok(Job { case, arm, child })
}

fn all(game: &Game, card: &Card, jobs: Vec<(usize, String)>) -> Result<Vec<(usize, String, Said)>, String> {
    let mut done = Vec::new();
    for some in jobs.chunks(AT_ONCE) {
        let running: Vec<Job> = some.iter().map(|(case, arm)| spawn(game, card, *case, arm.clone())).collect::<Result<_, _>>()?;
        for Job { case, arm, child } in running {
            let output = child.wait_with_output().map_err(|e| e.to_string())?;
            let said = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let said = match output.status.code() {
                Some(0) => Ok(said),
                Some(1) => Err(said),
                _ => return Err(format!("the check itself broke, {}, {arm}: {}", card.cases[case].name, String::from_utf8_lossy(&output.stderr).trim().trim_start_matches("port: "))),
            };
            done.push((case, arm, said));
        }
    }
    Ok(done)
}

struct Noticed {
    fault: usize,
    case: usize,
    why: String,
}

fn plant(game: &Game, card: &Card, planted: usize) -> Result<Vec<Noticed>, String> {
    let mut noticed: Vec<Noticed> = Vec::new();
    for case in (0..card.cases.len()).filter(|&case| !card.cases[case].told.contains_key("off")) {
        let left = (0..planted).filter(|fault| noticed.iter().all(|noticed| noticed.fault != *fault));
        let jobs = left.map(|fault| (case, fault.to_string())).collect();
        for (case, arm, said) in all(game, card, jobs)? {
            if let Err(why) = said {
                noticed.push(Noticed { fault: arm.parse().map_err(|_| "no fault")?, case, why });
            }
        }
    }
    Ok(noticed)
}

pub fn twin(args: &[String]) -> Result<bool, String> {
    if let [_, game, card, flag, case, arm] = args {
        if flag.strip_prefix("--") == Some(JOB) {
            let game = Game::open(game)?;
            let said = job(&game, &Card::open(&game, card)?, case.parse().map_err(|_| "no case")?, arm)?;
            println!("{}", said.as_ref().unwrap_or_else(|why| why));
            return Ok(said.is_ok());
        }
    }
    let args = Args::read(args, &[], &["whole", "record"])?;
    let game = Game::open(args.need(1, "the game")?)?;
    let card = Card::open(&game, args.need(2, "the card")?)?;
    println!("{}: {}", card.name, text(&card.told, "wish").unwrap_or_default());
    if args.has("record") {
        for case in &card.cases {
            if let Some(said) = plays::record(&game, &card, case)? {
                println!("RECORDED {}: {said}", case.name);
            }
        }
        return Ok(true);
    }
    if card.told.contains_key("boot") {
        game::write(&card.kept(&game, "start.moment"), &card.moment(&game)?.to_bytes())?;
    }
    let mut good = true;
    let mut waves: Vec<Vec<(usize, String)>> = vec![Vec::new(), Vec::new()];
    for (which, case) in card.cases.iter().enumerate() {
        waves[case.told.contains_key("after") as usize].push((which, "whole".to_string()));
    }
    for wave in waves {
        for (case, _, said) in all(&game, &card, wave)? {
            good &= said.is_ok();
            let name = &card.cases[case].name;
            println!("{}", said.map_or_else(|why| format!("FAIL {name}: {why}"), |said| format!("PASS {name}: {said}")));
        }
    }
    if !good {
        println!("FAIL {}: the faults are not planted, the whole thing does not pass", card.name);
        return Ok(false);
    }
    if args.has("whole") {
        println!("PASS {}: {} cases; no fault planted, as asked", card.name, card.cases.len());
        return Ok(true);
    }
    let silent = words(&card.told, "silent", &CARD)?;
    let planted = card.faults(&game)?;
    let noticed = plant(&game, &card, planted.len())?;
    for (which, fault) in planted.iter().enumerate() {
        let by = noticed.iter().find(|noticed| noticed.fault == which);
        let known = silent.iter().any(|silent| fault.told.contains(silent.as_str()));
        good &= known || by.is_some();
        let shown = match (by, known) {
            (Some(by), _) => format!("NOTICED {}: {}: {}{}", fault.told, card.cases[by.case].name, by.why, if known { "; the card calls it silent" } else { "" }),
            (None, true) => format!("SILENT {}: no case notices it, as the card says", fault.told),
            (None, false) => format!("MISSED {}", fault.told),
        };
        println!("{shown}");
    }
    println!("{} {}: {} cases, {} of {} planted faults noticed", if good { "PASS" } else { "FAIL" }, card.name, card.cases.len(), noticed.len(), planted.len());
    Ok(good)
}

pub fn video(session: &Session, told: &str) -> Result<(), String> {
    let (from, bytes) = told.split_once('/').unwrap_or((told, "16"));
    let from = usize::from_str_radix(from, 16).map_err(|_| format!("{from} is no hex number"))?;
    let bytes: usize = bytes.parse().map_err(|_| format!("{bytes} is no number of bytes"))?;
    let there = session.machine.memory(VIDEO).get(from..from + bytes).ok_or("that lies outside the picture memory")?;
    there.chunks(16).enumerate().for_each(|(line, bytes)| println!("picture@{:05X}    {}", from + line * 16, hex(bytes)));
    Ok(())
}
