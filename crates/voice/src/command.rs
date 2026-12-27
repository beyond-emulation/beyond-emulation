use crate::listen::{hear_reel, reel_wanted, write_reel};
use crate::plant::{Fault, Plant, Planner, FAULTS};
use crate::plays::{beside, chain, scripted, Play};
use crate::request::REGISTERS;
use crate::shadow::{cut, shadow, Trace};
use crate::stated::{statements, Statement};
use crate::whole::{player_after, whole, How, Seen};
use game::{Args, Game};
use session::Span;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

const VALUED: [&str; 19] = ["pace", "chain", "kept", "stretch", "keys", "ms", "from", "leave", "saves", "watch", "until", "only", "every", "into", "judged", "part", "reel", "turns", "shots"];
const WATCHED: usize = 12;
const HOW: &str = "write: port voice GAME statements|cut --every MS --into NAME|shadow|check|faults|live|times [--chain NAME --kept FOLDER [--stretch 2,5-9]] [--keys FILE [--ms N] [--from MOMENT] [--leave MOMENT]] [--saves FRAMES] [--watch PLACE/BYTES] [--until MS] [--clocks] [--only plain|rubbish] [--judged FOLDER] [--part 1/2] [--off] [--against] [--twice] [--turns FRAMES] [--pace SWITCH] [--shots FOLDER]";

fn numbers(text: &str) -> Result<Vec<usize>, String> {
    let number = |text: &str| text.trim().parse::<usize>().map_err(|_| format!("{text} is no number"));
    let mut all = Vec::new();
    for part in text.split(',') {
        match part.split_once('-') {
            Some((from, to)) => all.extend(number(from)?..=number(to)?),
            None => all.push(number(part)?),
        }
    }
    Ok(all)
}

fn plays(game: &Game, args: &Args) -> Result<Vec<Play>, String> {
    let mut plays = Vec::new();
    if let Some(name) = args.after("chain") {
        plays = chain(game, name, Path::new(args.after("kept").ok_or("--chain needs --kept FOLDER, the folder of the kept saves")?))?;
        if let Some(only) = args.after("stretch") {
            let only = numbers(only)?;
            plays = plays.into_iter().enumerate().filter(|(which, _)| only.contains(&(which + 1))).map(|(_, play)| play).collect();
        }
    }
    if let Some(path) = args.after("keys") {
        let play = scripted(path, Path::new(path), args.number("ms")?, args.after("from").map(PathBuf::from))?;
        plays.push(Play { leave: args.after("leave").map(PathBuf::from), ..play });
    }
    if let Some(until) = args.number("until")? {
        plays.iter_mut().for_each(|play| (play.end, play.leaves) = (Some(play.end.map_or(until, |end| end.min(until))), None));
    }
    if plays.is_empty() { Err(HOW.to_string()) } else { Ok(plays) }
}

fn list<K: std::fmt::Display>(counts: &BTreeMap<K, u64>, most: usize) -> String {
    let mut all: Vec<(&K, &u64)> = counts.iter().collect();
    all.sort_by(|a, b| b.1.cmp(a.1));
    let more = if all.len() > most { format!(" and {} more", all.len() - most) } else { String::new() };
    all.iter().take(most).map(|(what, many)| format!("{what} x{many}")).collect::<Vec<_>>().join(", ") + &more
}

fn tell(play: &Play, trace: &Trace, statements: &[Statement], seconds: f64) {
    let reached = match trace.reached {
        Some(true) => ", its save is the kept one",
        Some(false) => ", its save is NOT the kept one",
        None => "",
    };
    println!("{}: {} s of play, {} frames, {} calls, {} stops, {:.1} s{reached}", play.name, (trace.end - trace.from) / 1000, trace.frames.len(), trace.calls.len(), trace.stops, seconds);
    if !trace.missed.is_empty() {
        println!("  missed by the recorder: {}", list(&trace.missed, 20));
    }
    for (statement, tally) in statements.iter().zip(&trace.tally).filter(|one| one.1.calls + one.1.inner > 0) {
        println!("  {} {}: {} calls, {} inside another, {} equal, {} unlike, {} lost", statement.place, statement.name, tally.calls, tally.inner, tally.equal, tally.wrong, tally.lost);
        let left: BTreeMap<&str, u64> = tally.left.iter().map(|(which, many)| (REGISTERS[*which as usize], *many)).collect();
        for (what, told) in [("unseen", list(&tally.unseen, 5)), ("registers not set", list(&left, 14)), ("scratch", list(&tally.loose, 12)), ("of the machine", list(&tally.odd, 6)), ("beside", list(&tally.extra, 8))] {
            if !told.is_empty() {
                println!("    {what}: {told}");
            }
        }
        for (many, first) in tally.faults.values() {
            println!("    fault x{many}, first {first}");
        }
    }
    println!("  stopped most at: {}", list(&trace.busy, 8));
    tell_pointer(trace);
    if !trace.outside.is_empty() {
        println!("  ports written outside a statement: {}", list(&trace.outside, 12));
    }
}

fn tell_pointer(trace: &Trace) {
    if !trace.pointer.is_empty() {
        println!("  mouse pointer drawn by its driver, left out: {}", list(&trace.pointer, 6));
    }
    for (who, shaded) in &trace.shaded {
        println!("  the original read its own mouse pointer as part of the picture, ours is drawn without it: {who}: {} dots in {} calls, {} of them under the pointer, {}", shaded.dots, shaded.calls, shaded.under, shaded.first);
    }
}

fn tell_met(trace: &Trace, statements: &[Statement]) {
    let met = |tally: &crate::shadow::Tally| tally.calls + tally.inner > 0;
    for (statement, tally) in statements.iter().zip(&trace.tally).filter(|one| met(one.1)) {
        println!("  met {}: {} calls, {} inside another, {} equal, {} unlike, {} lost, {} handed back", statement.place, tally.calls, tally.inner, tally.equal, tally.wrong, tally.lost, tally.unseen.values().sum::<u64>());
        tally.unseen.iter().for_each(|(why, many)| println!("    handed back x{many}: {why}"));
        tally.faults.values().for_each(|(many, first)| println!("    fault x{many}, first {first}"));
    }
}

fn tell_whole(name: &str, seen: &Seen, seconds: f64) {
    let verdict = if seen.good() { "EQUAL" } else { "UNLIKE" };
    println!("  {name}: {verdict}, {} frames, {} calls, {} stops, {} saves, {} of them inside a statement, {:.1} s, silent frames {}", seen.frames, seen.calls, seen.stops, seen.saved, seen.saved_inside, seconds, seen.quiet);
    seen.parted.iter().for_each(|why| println!("    parted: {why}"));
    seen.faults.iter().for_each(|(kind, (many, first))| println!("    fault {kind} x{many}: {first}"));
    if seen.ticks > 0 {
        println!("    the machine's own tick once a second, set to the recorded run's: x{}", seen.ticks);
    }
    if seen.silent > 0 {
        println!("    writes to the sound chip's timers, which make no sound, taken from the recorded run: x{}", seen.silent);
    }
    println!("    times handed over to the player besides the writes: beginnings of milliseconds at another cycle than usual x{} (searched in {} frames), looks at the speaker's port x{}, moments a register of the sound chip was named x{}, frames equal in sound but not inside the speaker x{}", seen.begun, seen.searched, seen.looks, seen.named, seen.unsettled);
    if seen.player_alone.0 > 0 {
        println!("    the player on the original's own writes: {} frames unlike, {}", seen.player_alone.0, seen.player_alone.1);
    }
    if !seen.pointer.is_empty() {
        println!("    mouse pointer drawn by its driver, left out: {}", list(&seen.pointer, 6));
    }
    seen.touches.iter().for_each(|(what, many)| println!("    touch of the old hardware by the game x{many} {what}"));
    seen.strays.iter().for_each(|(what, stray)| println!("    leftover read x{}, first at {} ms: {what}, left by {}", stray.many, stray.first, list(&stray.by, 3)));
    for (what, told) in [("late by cycles", list(&seen.late, 12)), ("handed back", list(&seen.handed, 6)), ("touches by the machine", list(&seen.others, 14)), ("excused", list(&seen.excused, 4))] {
        if !told.is_empty() {
            println!("    {what}: {told}");
        }
    }
}

fn tell_watched(theirs: &[(u64, String)], ours: &[(u64, String)], before: u64) {
    if let Ok(folder) = std::env::var("VOICE_DUMP") {
        for (name, all) in [("a", theirs), ("b", ours)] {
            let text: String = all.iter().map(|(time, told)| format!("{time} {told}\n")).collect();
            let _ = std::fs::write(format!("{folder}/{name}.txt"), text);
        }
    }
    let same = theirs.iter().zip(ours).take_while(|(one, two)| one == two).count();
    println!("    touches there: {} in run A, {} in run B, the first {same} the same in time and value", theirs.len(), ours.len());
    for (whose, all) in [("run A", theirs), ("run B", ours)] {
        let until = all.partition_point(|one| one.0 <= before);
        for (what, from, to) in [("around the first difference", same.saturating_sub(WATCHED / 2), same + WATCHED / 2), ("the last ones before the first unlike byte", until.saturating_sub(WATCHED), until)] {
            println!("    {whose}, {what}:");
            all[from.min(all.len())..to.min(all.len())].iter().for_each(|(time, told)| println!("      {time} {told}"));
        }
    }
}

struct Wanted {
    saves: Option<u64>,
    watch: Option<Span>,
    clocks: bool,
    only: Option<bool>,
}

fn leave(game: &Game, play: &Play, trace: &Trace) -> Result<(), String> {
    if let (Some(path), Some((moment, pointer, under))) = (&play.leave, &trace.left) {
        game.keep(&path.to_string_lossy(), moment)?;
        beside(path, pointer, under, &player_after(play, trace)?)?;
    }
    Ok(())
}

fn check(game: &Game, play: &Play, statements: &Rc<Vec<Statement>>, wanted: &Wanted) -> Result<bool, String> {
    let Wanted { saves, watch, clocks, only } = wanted;
    let watch = watch.as_ref();
    let clock = Instant::now();
    let mut trace = shadow(game, play, statements, watch, None)?;
    let equal = trace.tally.iter().all(|tally| tally.wrong == 0);
    println!("{}: run A {} s of play, {} to {} ms, {} calls, {} stops, {}, {:.1} s", play.name, (trace.end - trace.from) / 1000, trace.from, trace.end, trace.calls.len(), trace.stops, if equal { "equal" } else { "UNLIKE" }, clock.elapsed().as_secs_f64());
    match trace.reached {
        Some(true) => println!("  its end is the recorded one"),
        Some(false) => println!("  its end is NOT the recorded one"),
        None => {}
    }
    tell_met(&trace, statements);
    tell_pointer(&trace);
    if !trace.missed.is_empty() {
        println!("  missed by the recorder: {}", list(&trace.missed, 20));
    }
    leave(game, play, &trace)?;
    let calls = Rc::new(std::mem::take(&mut trace.calls));
    let mut good = equal;
    for (name, how) in [("run B", How { saves: *saves, watch: watch.cloned(), ..How::default() }), ("run B with rubbish", How { rubbish: true, saves: saves.filter(|_| *only == Some(true)), watch: watch.cloned(), ..How::default() })] {
        if only.is_some_and(|only| only != how.rubbish) {
            continue;
        }
        let clock = Instant::now();
        let seen = whole(game, play, statements, &trace, &calls, how)?;
        tell_whole(name, &seen, clock.elapsed().as_secs_f64());
        if *clocks {
            seen.origins.iter().for_each(|one| println!("    out of step: {one}"));
            seen.edges.iter().for_each(|one| println!("    out of step: {one}"));
        }
        if watch.is_some() {
            tell_watched(&trace.watched, &seen.watched, seen.unlike_at.unwrap_or(u64::MAX));
        }
        good &= seen.good();
    }
    Ok(good)
}

fn says(statement: &Statement, fault: Fault) -> bool {
    let words: &[&str] = match fault {
        Fault::Dot | Fault::Colour | Fault::Place => &["m.fill", "m.image", "m.mask", "m.copy", "m.recolour", "m.line", "m.text", "m.layer"],
        Fault::Palette => &["m.palette", "m.inks", "m.inkPage"],
        Fault::Byte => &["m.w8", "m.w16"],
        Fault::Sound => &crate::live::SOUNDS,
        Fault::Missing => return says(statement, Fault::Sound) || says(statement, Fault::Palette),
        Fault::Register => &["m."],
    };
    words.iter().any(|word| statement.text.contains(word))
}

fn first_fault(seen: &Seen) -> Option<String> {
    seen.parted.as_ref().map(|why| format!("parted, {}", why.lines().next().unwrap_or_default())).or_else(|| seen.faults.iter().next().map(|(kind, (_, first))| format!("{kind}, {first}")))
}

fn judged_before(folder: &Path, statements: &[Statement]) -> Result<HashSet<(usize, Fault)>, String> {
    let mut passed = HashSet::new();
    for one in std::fs::read_dir(folder).map_err(|e| format!("cannot read {}: {e}", folder.display()))?.flatten() {
        let text = std::fs::read_to_string(one.path()).unwrap_or_default();
        for line in text.lines().filter(|line| line.contains("| CAUGHT by call and by play")) {
            let mut parts = line.split(" | ");
            let (who, what) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
            let which = statements.iter().position(|one| who == format!("{} {}", one.place, one.name));
            let fault = FAULTS.into_iter().find(|fault| fault.told() == what);
            passed.extend(which.zip(fault));
        }
    }
    Ok(passed)
}

fn parted(text: &str) -> Result<(usize, usize), String> {
    let (one, of) = text.split_once('/').ok_or("--part is written 1/2")?;
    let number = |text: &str| text.parse::<usize>().map_err(|_| format!("{text} is no number"));
    let (one, of) = (number(one)?, number(of)?);
    if one == 0 || one > of { Err("--part is written 1/2".to_string()) } else { Ok((one - 1, of)) }
}

fn faults(game: &Game, plays: &[Play], statements: &Rc<Vec<Statement>>, passed: HashSet<(usize, Fault)>, (mine, of): (usize, usize)) -> Result<bool, String> {
    let others = (0..statements.len()).filter(|which| which % of != mine).flat_map(|which| FAULTS.map(|fault| (which, fault)));
    let passed: HashSet<(usize, Fault)> = passed.into_iter().chain(others).collect();
    let silent = (0..statements.len()).flat_map(|which| FAULTS.map(|fault| (which, fault))).filter(|&(which, fault)| !says(&statements[which], fault));
    let mut planner = Planner::default();
    planner.passed = passed.iter().copied().chain(silent).collect();
    let mut noticed: BTreeMap<(usize, Fault), String> = BTreeMap::new();
    let mut tried: BTreeMap<(usize, Fault), u32> = BTreeMap::new();
    for (which, play) in plays.iter().enumerate() {
        planner.play = which;
        shadow(game, play, statements, None, Some(&mut planner))?;
        let mut trace = shadow(game, play, statements, None, None)?;
        let calls = Rc::new(std::mem::take(&mut trace.calls));
        for (&key, one) in &planner.tried {
            for (_, call, plant, _) in one.caught.iter().filter(|one| one.0 == which) {
                let skips = if key.1 == Fault::Register { 0..4 } else { plant.skip..plant.skip + 1 };
                for skip in skips {
                    if noticed.contains_key(&key) {
                        break;
                    }
                    let how = How { plant: Some((*call, Plant::new(key.1, skip))), ..How::default() };
                    let seen = whole(game, play, statements, &trace, &calls, how)?;
                    if !seen.planted.as_ref().is_some_and(|plant| plant.done) {
                        continue;
                    }
                    *tried.entry(key).or_default() += 1;
                    if let Some(text) = first_fault(&seen) {
                        eprintln!("{} {} | {} | CAUGHT by call and by play, {} tried", statements[key.0].place, statements[key.0].name, key.1.told(), tried[&key]);
                        noticed.insert(key, format!("{} call {call}: {text}", play.name));
                    }
                }
            }
        }
    }
    let mut good = true;
    for (which, statement) in statements.iter().enumerate() {
        for fault in FAULTS.into_iter().filter(|&fault| !passed.contains(&(which, fault))) {
            let key = (which, fault);
            let one = planner.tried.get(&key);
            let caught = one.map_or(0, |one| one.caught.len());
            let verdict = match (one, noticed.get(&key)) {
                _ if !says(statement, fault) => "NONE it says nothing of the kind".to_string(),
                (None, _) => "UNMET no call left for it in these plays".to_string(),
                (Some(one), _) if one.planted == 0 => format!("UNMET {} calls, none of them says anything of the kind", one.looked),
                (Some(one), None) if caught == 0 => format!("NO TRACE planted {} times, each time gone or the same at the end of the call", one.planted),
                (Some(_), Some(text)) => format!("CAUGHT by call and by play, {} tried: {text}", tried.get(&key).copied().unwrap_or(0)),
                (Some(one), None) if fault != Fault::Register => format!("CAUGHT by call only ({}); {} whole plays did not notice", one.caught[0].3, tried.get(&key).copied().unwrap_or(0)),
                (Some(_), None) => format!("MISSED {} whole plays did not notice", tried.get(&key).copied().unwrap_or(0)),
            };
            good &= !verdict.starts_with("MISSED") && !verdict.starts_with("NO TRACE");
            println!("{} {} | {} | {}", statement.place, statement.name, fault.told(), verdict.chars().take(260).collect::<String>());
        }
    }
    Ok(good)
}

fn run(args: &[String]) -> Result<bool, String> {
    let args = Args::read(args.get(1..).unwrap_or_default(), &VALUED, &["clocks", "off", "against", "twice", "sharp"])?;
    if let Some(from) = args.after("reel") {
        hear_reel(Path::new(from), args.number("ms")?.unwrap_or(4) as usize)?;
        return Ok(true);
    }
    let game = Game::open(args.need(0, HOW)?)?;
    let statements = statements(&game)?;
    if args.after("chain").or(args.after("keys")).is_none() && args.need(1, HOW)? == "statements" {
        for one in &statements {
            println!("{} {}: {}\n    leaves out: {}", one.place, one.name, one.means, one.leaves_out);
        }
        println!("{} statements", statements.len());
        return Ok(true);
    }
    let plays = plays(&game, &args)?;
    match args.need(1, HOW)? {
        "shadow" => {
            let mut good = true;
            for play in &plays {
                let clock = Instant::now();
                let trace = shadow(&game, play, &statements, None, None)?;
                tell(play, &trace, &statements, clock.elapsed().as_secs_f64());
                leave(&game, play, &trace)?;
                if let Some(to) = reel_wanted() {
                    write_reel(&trace, &to)?;
                }
                good &= trace.tally.iter().all(|tally| tally.wrong == 0);
            }
            Ok(good)
        }
        "times" => crate::times::fit(&game, &plays, &statements, args.has("against")),
        "live" => crate::live::check::run(&game, &plays, &Rc::new(statements), &args),
        "faults" => {
            let passed = args.after("judged").map_or(Ok(HashSet::new()), |folder| judged_before(Path::new(folder), &statements))?;
            faults(&game, &plays, &Rc::new(statements), passed, args.after("part").map_or(Ok((0, 1)), parted)?)
        }
        "cut" => {
            for play in &plays {
                let cuts = cut(&game, play, &statements, args.number("every")?.ok_or(HOW)?, args.after("into").ok_or(HOW)?)?;
                println!("{}: cut at {}", play.name, cuts.iter().map(|at| at.to_string()).collect::<Vec<_>>().join(" "));
            }
            Ok(true)
        }
        "check" => {
            let statements = Rc::new(statements);
            let only = match args.after("only") {
                None => None,
                Some("plain") => Some(false),
                Some("rubbish") => Some(true),
                Some(_) => return Err(HOW.to_string()),
            };
            let wanted = Wanted { saves: args.number("saves")?, watch: args.after("watch").map(str::parse).transpose()?, clocks: args.has("clocks"), only };
            let mut good = true;
            for play in &plays {
                good &= check(&game, play, &statements, &wanted)?;
            }
            Ok(good)
        }
        _ => Err(HOW.to_string()),
    }
}

pub fn command(args: &[String]) -> i32 {
    match if args.get(2).is_some_and(|what| what == "sharp") { crate::sharp::show::show(args) } else { run(args) } {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(why) => {
            eprintln!("port: {why}");
            2
        }
    }
}
