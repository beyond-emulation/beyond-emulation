use crate::examiner::{self, Mode, Tally};
use crate::law::Theory;
use crate::plays;
use crate::record::{Maker, Record};
use game::{Args, Game, With};
use machine::{ESP, SS};
use session::{Place, Session};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::path::PathBuf;

const IDLE: u64 = 40;
const LONGEST: u64 = 600;
const SAMPLES: usize = 160;
const LONGEST_REST: u64 = 5000;

struct Rest {
    place: Place,
    stack: u32,
    share: usize,
}

fn stack(session: &Session) -> u32 {
    let regs = session.registers();
    regs[SS] * 16 + (regs[ESP] & 0xFFFF)
}

fn find_rest(session: &mut Session, args: &Args) -> Result<Option<Rest>, String> {
    if args.has("frames") {
        return Ok(None);
    }
    let mut seen: BTreeMap<(String, u32), usize> = BTreeMap::new();
    for _ in 0..SAMPLES {
        session.advance()?;
        if let Some(place) = session.here() {
            *seen.entry((place.to_string(), stack(session))).or_default() += 1;
        }
    }
    let Some(((place, stack), share)) = seen.into_iter().max_by_key(|one| one.1) else { return Ok(None) };
    let rest = Rest { place: place.parse()?, stack, share };
    come_to_rest(session, Some(&rest))?;
    Ok(Some(rest))
}

fn come_to_rest(session: &mut Session, rest: Option<&Rest>) -> Result<(), String> {
    let Some(rest) = rest else { return Ok(()) };
    let end = session.clock() + LONGEST_REST;
    while session.clock() < end && session.run_to(&rest.place, LONGEST_REST)? {
        if stack(session) == rest.stack {
            return Ok(());
        }
    }
    Err(format!("the game did not come back to its resting place {} in {LONGEST_REST} ms", rest.place))
}

pub fn record_file(game: &Game, name: &str) -> PathBuf {
    if name.contains(['/', '\\']) || name.ends_with(".rec") {
        PathBuf::from(name)
    } else {
        game.out.join("exam").join("records").join(format!("{name}.rec"))
    }
}

fn stretch(game: &Game, args: &Args) -> Result<plays::Play, String> {
    let name = args.after("play").unwrap_or("ending");
    let which = args.number("stretch")?.unwrap_or(1) as usize;
    let kept = plays::kept_folder(game, name, args.after("kept"));
    plays::chain(game, name, &kept, |stretch| stretch == which)?.pop().ok_or_else(|| format!("{name} has no stretch {which}"))
}

pub fn reach(game: &Game, args: &Args) -> Result<(), String> {
    let name = args.need(1, "the name of the moment")?;
    let play = if args.has("points") { plays::points(game, args.number("ms")?)? } else { stretch(game, args)? };
    let mut session = play.open(game)?;
    play.drive(&mut session, |_, _| Ok(()))?;
    if let Some(then) = args.after("then") {
        let mut script = session::Script::new(&then.replace(';', "\n"))?;
        session.play(&mut script, None, Some(120_000))?;
    }
    game.keep(&format!("exam-{name}"), &session.save()?)?;
    println!("{} played to its end at {} ms, save {}; kept as the moment exam-{name}", play.name, session.clock(), play.reached(&session).map_or("-", |equal| if equal { "equal" } else { "apart" }));
    Ok(())
}

fn settle(session: &mut Session, ms: Option<u64>) -> Result<(), String> {
    if let Some(ms) = ms {
        return session.run_for(ms);
    }
    for _ in 0..LONGEST {
        let before = session.looks();
        session.advance()?;
        if session.looks() - before >= IDLE {
            return Ok(());
        }
    }
    Err("the game did not come to rest: give --ms".into())
}

fn press(session: &mut Session, key: &str, hold: Option<u64>) -> Result<(), String> {
    if key == "-" {
        return Ok(());
    }
    if let Some(ms) = hold {
        return if session.press(key, ms) { Ok(()) } else { Err(format!("the key {key} cannot be held")) };
    }
    let word = machine::typed_key(key).ok_or_else(|| format!("{key} cannot be typed"))?;
    if !session.type_key(word) {
        return Err(format!("the key {key} was refused"));
    }
    Ok(())
}

fn open(game: &Game, args: &Args) -> Result<Session, String> {
    let from = args.after("from").ok_or("--from MOMENT is missing")?;
    game.load_with(&game.moment(from)?, &With { bare: true, ..With::default() })
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % sides
    }
}

pub fn walk(game: &Game, args: &Args) -> Result<(), String> {
    let name = args.need(1, "the name of the record")?;
    let keys: Vec<&str> = args.after("keys").ok_or("--keys A,B,.. is missing")?.split(',').collect();
    let steps = args.number("steps")?.unwrap_or(300);
    let ms = args.number("ms")?;
    let mut dice = Dice(args.number("seed")?.unwrap_or(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let hold = if args.has("hold") { Some(ms.ok_or("--hold needs --ms: the key is held that long")?) } else { None };
    let mut session = open(game, args)?;
    settle(&mut session, ms)?;
    let rest = find_rest(&mut session, args)?;
    let mut maker = Maker::begin(&mut session, name, 0)?;
    let (mut key, mut left) = ("-", 0);
    for _ in 0..steps {
        if left == 0 {
            key = if dice.roll(10) == 0 { "-" } else { keys[dice.roll(keys.len() as u64) as usize] };
            left = [1, 1, 2, 3, 5, 8][dice.roll(6) as usize];
        }
        left -= 1;
        press(&mut session, key, hold)?;
        settle(&mut session, ms)?;
        come_to_rest(&mut session, rest.as_ref())?;
        maker.cut(&session, key);
    }
    let (record, _) = maker.end(&mut session)?;
    let file = record_file(game, name);
    record.write(&file)?;
    match &rest {
        Some(rest) => println!("every step ends where the game rests: {} with the stack at {:05X} ({} of {SAMPLES} frame ends were there)", rest.place, rest.stack, rest.share),
        None => println!("every step ends at a frame's end"),
    }
    println!("{} steps at {} ms, {} bytes carried, parts {:?}", record.steps.len(), session.clock(), record.carried.len(), record.parts.iter().map(|part| format!("{}@{:05X}-{:05X}", part.0, part.1, part.2)).collect::<Vec<_>>());
    println!("record written: {}", file.display());
    Ok(())
}

pub fn tried(game: &Game, args: &Args) -> Result<(), String> {
    let moment = game.moment(args.after("from").ok_or("--from MOMENT is missing")?)?;
    let mut session = game.load_with(&moment, &With { bare: true, ..With::default() })?;
    let key = args.after("key").unwrap_or("-");
    let ms = args.number("ms")?;
    let parse = |told: &str| -> Result<(Place, String), String> {
        let (place, value) = told.split_once('=').ok_or_else(|| format!("{told}: PLACE=VALUE is wanted"))?;
        Ok((place.parse()?, value.to_string()))
    };
    let sets: Vec<(Place, String)> = args.every("set").map(parse).collect::<Result<_, _>>()?;
    let sweep = args.after("sweep").map(parse).transpose()?;
    let scan = match args.after("scan") {
        None => None,
        Some(told) => {
            let odd = || format!("--scan {told}: PLACE/COUNT=VALUE is wanted");
            let (where_, value) = told.split_once('=').ok_or_else(odd)?;
            let (place, count) = where_.split_once('/').ok_or_else(odd)?;
            let place: Place = place.parse()?;
            Some((place, count.parse::<u64>().map_err(|_| odd())?, value.to_string()))
        }
    };
    if scan.is_some() && sweep.is_some() {
        return Err("--scan and --sweep do not go together".into());
    }
    let range: Range<u64> = match &sweep {
        None if scan.is_some() => 0..scan.as_ref().map_or(0, |scan| scan.1),
        None => 0..1,
        Some((_, told)) => {
            let (from, to) = told.split_once("..").ok_or("--sweep PLACE=FROM..TO is wanted")?;
            from.parse().map_err(|_| "--sweep: FROM is no number")?..to.parse().map_err(|_| "--sweep: TO is no number")?
        }
    };
    let reads: Vec<(String, Place, u32)> = args
        .every("read")
        .map(|told| {
            let (place, bytes) = told.split_once('/').unwrap_or((told, "1"));
            let (name, place) = place.split_once('=').unwrap_or((place, place));
            Ok((name.to_string(), place.parse()?, bytes.parse().map_err(|_| format!("{told}: the bytes are no number"))?))
        })
        .collect::<Result<_, String>>()?;
    let value = |session: &mut Session, place: &Place, bytes: u32| -> Result<u64, String> {
        let world = session.world();
        let at = world.find(place).ok_or_else(|| format!("{place} is not loaded"))?;
        Ok((0..bytes as usize).map(|byte| (world.byte(at + byte) as u64) << (8 * byte)).sum())
    };
    let mut answers: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    settle(&mut session, ms)?;
    let rest = find_rest(&mut session, args)?;
    for swept in range {
        session.load(&moment)?;
        settle(&mut session, ms)?;
        come_to_rest(&mut session, rest.as_ref())?;
        let mut all = sets.clone();
        if let Some((place, _)) = &sweep {
            all.push((place.clone(), swept.to_string()));
        }
        if let Some((place, _, value)) = &scan {
            all.push((Place::new(&place.part, place.at + swept as u32), value.clone()));
        }
        for (place, told) in &all {
            let number: u64 = match told.strip_prefix("0x") {
                Some(hex) => u64::from_str_radix(hex, 16).map_err(|_| format!("{told} is no number"))?,
                None => told.parse().map_err(|_| format!("{told} is no number"))?,
            };
            let bytes = if number > 0xFFFF { 4 } else if number > 0xFF { 2 } else { 1 };
            let mut world = session.world();
            let at = world.find(place).ok_or_else(|| format!("{place} is not loaded"))?;
            world.put(at, &number.to_le_bytes()[..bytes]);
        }
        let mut before = Vec::new();
        for (_, place, bytes) in &reads {
            before.push(value(&mut session, place, *bytes)?);
        }
        let maker = match args.after("record") {
            Some(name) => Some((Maker::begin(&mut session, &format!("{name}-{swept}"), 0)?, name)),
            None => None,
        };
        let mut rested = true;
        for one in key.split(',') {
            press(&mut session, one, None)?;
            settle(&mut session, ms)?;
            rested &= come_to_rest(&mut session, rest.as_ref()).is_ok();
        }
        let mut after = Vec::new();
        for (_, place, bytes) in &reads {
            after.push(value(&mut session, place, *bytes)?);
        }
        if let Some((mut maker, name)) = maker {
            maker.cut(&session, key);
            let (record, _) = maker.end(&mut session)?;
            record.write(&record_file(game, &format!("{name}-{swept}")))?;
        }
        let told: Vec<String> = reads.iter().zip(before.iter().zip(&after)).map(|(read, (before, after))| format!("{} {before}->{after}", read.0)).collect();
        answers.entry(format!("{}{}", told.join(", "), if rested { "" } else { " (the game left its resting place)" })).or_default().push(swept);
    }
    println!("key {key}, {} tries in a twin; the answers and the {} that gave them:", answers.values().map(Vec::len).sum::<usize>(), if scan.is_some() { "offsets from the scanned place" } else { "values" });
    for (answer, values) in &answers {
        let mut spans: Vec<String> = Vec::new();
        let mut at = 0;
        while at < values.len() {
            let mut end = at;
            while end + 1 < values.len() && values[end + 1] == values[end] + 1 {
                end += 1;
            }
            spans.push(if end == at { values[at].to_string() } else { format!("{}-{}", values[at], values[end]) });
            at = end + 1;
        }
        println!("  {answer}: {} values: {}", values.len(), if sweep.is_some() || scan.is_some() { spans.join(",") } else { "as set".into() });
    }
    Ok(())
}

fn steps_of(told: Option<&str>, all: usize) -> Result<Range<usize>, String> {
    let Some(told) = told else { return Ok(0..all) };
    if told == "none" {
        return Ok(0..0);
    }
    let (from, to) = told.split_once('-').ok_or_else(|| format!("{told}: FROM-TO is wanted"))?;
    let number = |text: &str| text.parse::<usize>().map_err(|_| format!("{told}: FROM-TO is wanted"));
    Ok(number(from)?.saturating_sub(1)..number(to)?.min(all))
}

fn records(game: &Game, args: &Args) -> Result<Vec<PathBuf>, String> {
    let mut all: Vec<PathBuf> = args.every("record").map(|name| record_file(game, name)).collect();
    for prefix in args.every("records") {
        let folder = game.out.join("exam").join("records");
        let mut found: Vec<PathBuf> = std::fs::read_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))?.filter_map(|entry| Some(entry.ok()?.path())).filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(prefix) && name.to_string_lossy().ends_with(".rec"))).collect();
        found.sort();
        all.extend(found);
    }
    if all.is_empty() {
        return Err("--record NAME or --records PREFIX is missing".into());
    }
    Ok(all)
}

fn false_clock(theory: &Theory, record: &Record) -> Result<Option<String>, String> {
    let bound = match theory.bind(record) {
        Ok(bound) => bound,
        Err(_) => return Ok(None),
    };
    for (name, &(at, bytes, clock)) in &bound.names {
        if !clock {
            continue;
        }
        let Some(own) = &record.own else {
            return Ok(Some(format!("the clock {name}: this record does not say which bytes the world writes, so a law over it gets none of the original's bytes")));
        };
        if let Some(byte) = (at..at + bytes).find(|byte| own.contains(byte)) {
            return Ok(Some(format!("the clock {name}: {} is written by the game itself, outside every interrupt; it is the game's state and no clock", record.place(byte))));
        }
    }
    Ok(None)
}

pub fn laws(game: &Game, args: &Args) -> Result<i32, String> {
    let files = args.from(1);
    if files.is_empty() {
        return Err("a law file is missing".into());
    }
    let mode = if args.has("leak") { Mode::Leaking } else { Mode::Free };
    let paths = records(game, args)?;
    let learn_on: Vec<PathBuf> = args.every("learn-on").map(|name| record_file(game, name)).collect();
    let mut worst = 0;
    let mut lawed: Vec<String> = Vec::new();
    for file in files {
        let path = if file.contains(['/', '\\']) { PathBuf::from(file) } else { game.path(&format!("exam/{file}")) };
        let text = String::from_utf8(game::read(&path)?).map_err(|e| e.to_string())?;
        let mut theory = match Theory::parse(&text) {
            Ok(theory) => theory,
            Err(why) => {
                println!("{file}: refused: {why}");
                worst = 1;
                continue;
            }
        };
        let mut total = Tally::default();
        let mut refused = false;
        for path in &learn_on {
            let record = Record::read(path)?;
            if let Some(why) = false_clock(&theory, &record)? {
                println!("{file} on {}: refused: {why}", record.name);
                refused = true;
                break;
            }
            let steps = steps_of(args.after("learn"), record.steps.len())?;
            examiner::run(&mut theory, &record, steps, 0..0, mode, &mut Tally::default())?;
        }
        if refused {
            worst = 1;
            continue;
        }
        for path in &paths {
            let record = Record::read(path)?;
            let all = record.steps.len();
            let learn = if !learn_on.is_empty() { 0..0 } else { steps_of(args.after("learn").or(Some("none")), all)? };
            if let Some(why) = false_clock(&theory, &record)? {
                println!("{file} on {}: refused: {why}", record.name);
                worst = 1;
                continue;
            }
            let mut tally = Tally::default();
            match examiner::run(&mut theory, &record, learn, steps_of(args.after("examine"), all)?, mode, &mut tally) {
                Ok(()) => {}
                Err(why) if why.contains("is not loaded in") => {
                    if paths.len() == 1 {
                        println!("{file} on {}: {why}", record.name);
                    }
                    continue;
                }
                Err(why) => return Err(why),
            }
            if paths.len() <= 4 {
                println!("{file} on {}: {}", record.name, tally.told());
            }
            total.steps += tally.steps;
            total.carried += tally.carried;
            total.predicted += tally.predicted;
            total.leaning += tally.leaning;
            total.stays += tally.stays;
            total.unexplained += tally.unexplained;
            total.wrong += tally.wrong;
            total.missed += tally.missed;
            total.questions += tally.questions;
            total.clock += tally.clock;
            for (place, counts) in tally.per {
                let sum = total.per.entry(place).or_default();
                for which in 0..3 {
                    sum[which] += counts[which];
                }
            }
            for (why, count) in tally.asked {
                *total.asked.entry(why).or_default() += count;
            }
            total.examples.extend(tally.examples.into_iter().take(12usize.saturating_sub(total.examples.len())));
            let good: Vec<String> = tally.claimed.difference(&tally.failed).map(|at| format!("{at:X}")).collect();
            lawed.extend(good);
        }
        println!("{file} over {} records: {}", paths.len(), total.told());
        let tables: Vec<String> = theory.tables.iter().map(|(name, table)| format!("{name} {} shown, {} not fixed", table.values().filter(|value| value.is_some()).count(), table.values().filter(|value| value.is_none()).count())).collect();
        if !tables.is_empty() {
            println!("  learned: {}", tables.join("; "));
        }
        let mut regions: BTreeMap<String, [u64; 3]> = BTreeMap::new();
        for (place, counts) in &total.per {
            let region = match place.split_once('+') {
                Some((part, _)) => part.to_string(),
                None => format!("{}xxx", &place[..place.len().saturating_sub(3)]),
            };
            let sum = regions.entry(region).or_default();
            for which in 0..3 {
                sum[which] += counts[which];
            }
        }
        let told: Vec<String> = regions.iter().map(|(region, counts)| format!("{region} {}/{}/{}", counts[0], counts[1], counts[2])).collect();
        println!("  by region, predicted/unexplained/wrong: {}", told.join(", "));
        for (label, which) in [("predicted most", 0), ("unexplained most", 1), ("wrong most", 2)] {
            let most: Vec<String> = total.most(which, if args.has("long") { 60 } else { 10 }).iter().map(|one| format!("{} {}", one.0, one.1)).collect();
            if !most.is_empty() {
                println!("  {label}: {}", most.join(", "));
            }
        }
        let mut asked: Vec<(&String, &u64)> = total.asked.iter().collect();
        asked.sort_by_key(|one| std::cmp::Reverse(*one.1));
        for (why, count) in asked.iter().take(8) {
            println!("  question {count} times: {why}");
        }
        for example in &total.examples {
            println!("  WRONG {example}");
        }
        if total.wrong > 0 {
            worst = 1;
        }
    }
    if let Some(out) = args.after("lawed") {
        lawed.sort();
        lawed.dedup();
        game::write(&PathBuf::from(out), lawed.join("\n").as_bytes())?;
    }
    Ok(worst)
}

pub fn table(game: &Game, args: &Args) -> Result<(), String> {
    let record = Record::read(&record_file(game, args.need(1, "the record")?))?;
    let mut columns: Vec<(String, u32, u32)> = Vec::new();
    for told in args.from(2) {
        let (place, bytes) = told.split_once('/').unwrap_or((told, "1"));
        let (name, place) = place.split_once('=').unwrap_or((place, place));
        let at = match place.strip_prefix('@') {
            Some(hex) => u32::from_str_radix(hex, 16).map_err(|_| format!("{place} is no address"))?,
            None => record.address(&place.parse()?).ok_or_else(|| format!("{place} is not loaded"))?,
        };
        columns.push((name.to_string(), at, bytes.parse().map_err(|_| format!("{told}: the bytes are no number"))?));
    }
    let steps = steps_of(args.after("examine"), record.steps.len())?;
    let read = |image: &[u8], at: u32, bytes: u32| (0..bytes).map(|byte| (image[(at + byte) as usize] as u64) << (8 * byte)).sum::<u64>();
    let mut image = record.first.clone();
    println!("step key {}", columns.iter().map(|column| column.0.clone()).collect::<Vec<_>>().join(" "));
    let mut last: Vec<u64> = columns.iter().map(|column| read(&image, column.1, column.2)).collect();
    println!("0 - {}", last.iter().map(u64::to_string).collect::<Vec<_>>().join(" "));
    for (number, step) in record.steps.iter().enumerate() {
        for (at, value) in &step.changes {
            image[*at as usize] = *value;
        }
        let now: Vec<u64> = columns.iter().map(|column| read(&image, column.1, column.2)).collect();
        if steps.contains(&number) && (!args.has("changed") || now != last) {
            println!("{} {} {}", number + 1, step.key, now.iter().map(u64::to_string).collect::<Vec<_>>().join(" "));
        }
        last = now;
    }
    Ok(())
}

pub fn changes(game: &Game, args: &Args) -> Result<(), String> {
    let record = Record::read(&record_file(game, args.need(1, "the record")?))?;
    let steps = steps_of(args.after("examine"), record.steps.len())?;
    let mut counts: BTreeMap<u32, (u64, Vec<u8>)> = BTreeMap::new();
    for (_, step) in record.steps.iter().enumerate().filter(|(number, _)| steps.contains(number)) {
        for (at, value) in &step.changes {
            if record.carried.contains(at) {
                let entry = counts.entry(*at).or_default();
                entry.0 += 1;
                if !entry.1.contains(value) && entry.1.len() < 12 {
                    entry.1.push(*value);
                }
            }
        }
    }
    let total: u64 = counts.values().map(|one| one.0).sum();
    println!("{}: {} steps, {} bytes carried, {} of them change at a step, {} changes", record.name, record.steps.len(), record.carried.len(), counts.len(), total);
    let mut runs: Vec<(u32, u32, u64)> = Vec::new();
    for (&at, (count, _)) in &counts {
        match runs.last_mut() {
            Some(run) if at <= run.1 + 2 => {
                run.1 = at;
                run.2 += count;
            }
            _ => runs.push((at, at, *count)),
        }
    }
    let most = args.number("top")?.unwrap_or(60) as usize;
    let mut shown = runs.clone();
    shown.sort_by_key(|run| std::cmp::Reverse(run.2));
    shown.truncate(most);
    shown.sort();
    for (first, last, count) in shown {
        let values = if first == last { format!(" values {:?}", counts[&first].1) } else { String::new() };
        let world = if record.own.as_ref().is_some_and(|own| (first..=last).all(|at| !own.contains(&at))) { ", only the world writes it" } else { "" };
        println!("  {} @{first:05X} {} bytes, {count} changes{values}{world}", record.place(first), last - first + 1);
    }
    Ok(())
}

pub fn search(game: &Game, args: &Args) -> Result<(), String> {
    let record = Record::read(&record_file(game, args.need(1, "the record")?))?;
    let wanted = session::hex_bytes(&args.from(2).join(" "))?;
    if wanted.is_empty() {
        return Err("the bytes to look for are missing".into());
    }
    let upto = args.number("step")?.unwrap_or(0) as usize;
    let mut image = record.first.clone();
    for step in record.steps.iter().take(upto) {
        for (at, value) in &step.changes {
            image[*at as usize] = *value;
        }
    }
    let found: Vec<usize> = image.windows(wanted.len()).enumerate().filter(|(_, window)| *window == wanted.as_slice()).map(|(at, _)| at).collect();
    println!("{} places at step {upto}", found.len());
    for at in found.iter().take(40) {
        println!("  {} @{at:05X}{}", record.place(*at as u32), if record.carried.contains(&(*at as u32)) { " carried" } else { "" });
    }
    Ok(())
}

pub fn check(game: &Game, args: &Args) -> Result<i32, String> {
    let ms = args.number("ms")?.unwrap_or(1500);
    let mut session = open(game, args)?;
    let mut maker = Maker::begin(&mut session, "check", 0)?;
    let planted = match args.after("plant") {
        None => None,
        Some(told) => {
            let at = u32::from_str_radix(told, 16).map_err(|_| format!("--plant {told}: a hex address is wanted"))?;
            maker.plant(crate::ledger::Plant::Forget(at));
            Some(at)
        }
    };
    session.guard(Some(&crate::listened()))?;
    session.run_for(ms)?;
    let events = session.guarded()?;
    session.guard(None)?;
    let (_, tracker) = maker.end(&mut session)?;
    let ledger: BTreeSet<u32> = tracker.borrow().ledgers[1].carried(0).map(|(at, _)| at as u32).collect();
    let mut written: HashMap<u32, (u64, bool)> = HashMap::new();
    let mut counted: BTreeSet<u32> = BTreeSet::new();
    for event in &events {
        if event.area != session::Area::Memory || (0xA0000..0xC0000).contains(&event.at) {
            continue;
        }
        for at in event.at..event.at + event.bytes {
            match event.kind {
                session::Kind::Write => {
                    written.insert(at, (event.step, true));
                }
                session::Kind::Read => {
                    if let Some(last) = written.get_mut(&at) {
                        if last.1 && last.0 < event.step {
                            last.1 = false;
                            counted.insert(at);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let missing: Vec<u32> = counted.difference(&ledger).copied().collect();
    let extra: Vec<u32> = ledger.difference(&counted).copied().collect();
    println!("{} ms, {} events: the ledger has {} remembered bytes (cut at every look for a key), the second count over the same events has {}", ms, events.len(), ledger.len(), counted.len());
    if let Some(at) = planted {
        println!("planted: the ledger was made to forget @{at:05X}");
    }
    if missing.is_empty() && extra.is_empty() {
        println!("equal: no byte is missing from the ledger and none is too many");
        return Ok(0);
    }
    let told = |all: &[u32]| all.iter().take(8).map(|at| format!("@{at:05X}")).collect::<Vec<_>>().join(" ");
    println!("NOT EQUAL: {} bytes missing from the ledger ({}), {} too many ({})", missing.len(), told(&missing), extra.len(), told(&extra));
    Ok(1)
}
