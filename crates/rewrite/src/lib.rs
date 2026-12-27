mod accept;
mod alter;
mod body;
mod called;
mod calls;
mod capture;
mod cpu;
mod half;
mod judge;
mod live;
mod meter;
mod mill;
mod oncore;
mod plant;
mod plays;
mod prepare;
mod read;
mod sheet;
mod tree;
mod whole;

use game::{Game, Offered};
use plays::Told;
use session::Place;
use whole::How;
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const AT_ONCE: usize = 10;
const A_FEW: usize = 8;
const UNDER: &str = "PORT_REWRITE_UNDER";
const LIVE: &str = "live";
const CALLED: &str = "called";

const HELP: &str = "port rewrite GAME PLACE.. [--play LIST | --how H --from M --keys F --press K --ms N --file NAME=FILE] [--anew]
  the first time: plays, keeps the calls of each place, freezes the judge, writes a sheet and a skeleton
  with the routine written: judges it, plants faults in it, accepts or refuses it
port rewrite GAME live [PLACE..] [--play LIST | --route FILE --saves FOLDER] [--stretch NAME] [--planted | --saved | --off]
  puts the accepted routines in the original's place and compares the whole play with the untouched game's, frame by frame;
  --planted: with one fault in each, which has to be noticed;
  --route: every stretch of a recorded archive (FILE.toml, FILE.ticks) from its own save, summed up;
  --off: never switched on, not one byte may differ; one byte written while off has to be noticed;
  --saved: --off, and beside it the moment is saved and loaded and the routines are switched off and on, over and over
port rewrite GAME called [SEED] --play LIST [--stretch NAME]
  the routines a play calls, and one of them drawn
port rewrite GAME
  what is written and accepted";

pub fn command(args: &[String]) -> i32 {
    match rewrite(args) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(why) => {
            eprintln!("port rewrite: {why}");
            2
        }
    }
}

fn list(game: &Game) -> Result<bool, String> {
    for (place, path, text) in accept::files(game)? {
        let told = accept::told(&path)?;
        let fits = told.as_ref().and_then(|told| told.get("text")?.as_str()).is_some_and(|print| print == accept::text_print(&text));
        let state = match (told, fits) {
            (Some(_), true) => "accepted",
            (Some(_), false) => "changed after it was accepted: judge it again",
            _ => "not accepted",
        };
        println!("{place}  {}  {state}", path.file_name().map_or(String::new(), |name| name.to_string_lossy().to_string()));
    }
    Ok(true)
}

fn in_place(game: &Game, args: &[String], told: &Told) -> Result<bool, String> {
    let [planted, saved, off, lines] = ["planted", "saved", "off", "lines"].map(|flag| told.plain.iter().any(|word| word == flag));
    let how = match (planted, saved, off) {
        (true, ..) => How::Planted,
        (_, true, _) => How::Saved,
        (.., true) => How::Off,
        _ => How::Plain,
    };
    let (many, under) = (told.plays.len() > A_FEW, std::env::var_os(UNDER).is_some());
    let places = told.words[3..].iter().map(|word| word.parse()).collect::<Result<Vec<Place>, String>>()?;
    let mut works: Vec<Vec<String>> = Vec::new();
    for play in told.plays.iter().filter(|_| told.plays.len() > 1) {
        works.push(args.iter().cloned().chain(["--stretch".to_string(), play.name.clone()]).chain(many.then(|| "--lines".to_string())).collect());
    }
    if saved && !under {
        if works.is_empty() {
            works.push(args.to_vec());
        }
        let never_on = |work: &Vec<String>| work.iter().map(|word| if word == "--saved" { "--off".to_string() } else { word.clone() }).collect();
        works = works.iter().flat_map(|work| [never_on(work), work.clone()]).collect();
    }
    if works.is_empty() && planted && places.is_empty() {
        for (live, ..) in live::accepted(game)? {
            works.push(args[..3].iter().cloned().chain([live.place.to_string()]).chain(args[3..].iter().cloned()).collect());
        }
    }
    match works.is_empty() {
        true => whole::live(game, &places, &told.plays[0], how, lines),
        false if many => summed_up(&works),
        false => at_once(&works),
    }
}

fn side_by_side(args: &[String], places: &[String]) -> Result<bool, String> {
    let own = |place: &String| args.iter().filter(|word| *word == place || !places.contains(word)).cloned().collect();
    at_once(&places.iter().map(own).collect::<Vec<Vec<String>>>())
}

fn all_done(works: &[Vec<String>]) -> Result<Vec<(String, bool)>, String> {
    if std::env::var_os(UNDER).is_some() {
        return Err("a check that was started by another one starts none itself".to_string());
    }
    let tool = std::env::current_exe().map_err(|e| e.to_string())?;
    let (next, done) = (AtomicUsize::new(0), Mutex::new(BTreeMap::new()));
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(works.len()) {
            scope.spawn(|| {
                while let Some((which, own)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|which| Some((which, works.get(which)?))) {
                    let said = match Command::new(&tool).args(own).env(UNDER, "1").output() {
                        Ok(done) => (format!("{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr)), done.status.success()),
                        Err(why) => (format!("{why}\n"), false),
                    };
                    done.lock().unwrap().insert(which, said);
                }
            });
        }
    });
    Ok(done.into_inner().map_err(|e| e.to_string())?.into_values().collect())
}

fn at_once(works: &[Vec<String>]) -> Result<bool, String> {
    let all = all_done(works)?;
    all.iter().for_each(|(said, _)| print!("{said}"));
    Ok(all.iter().all(|(_, good)| *good))
}

fn summed_up(works: &[Vec<String>]) -> Result<bool, String> {
    let all = all_done(works)?;
    let mut sums: BTreeMap<String, [u64; 6]> = BTreeMap::new();
    let mut silent: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut places: BTreeMap<(&str, String), u64> = BTreeMap::new();
    let mut proofs: BTreeMap<&str, [u64; 3]> = BTreeMap::new();
    let (mut seconds, mut good, mut proven) = (0, 0, Vec::new());
    for (said, equal) in &all {
        good += *equal as usize;
        if !equal {
            print!("{said}");
        }
        let numbers = |line: &str| line.split_whitespace().filter_map(|word| word.parse::<u64>().ok()).collect::<Vec<_>>();
        seconds += said.lines().find(|line| line.contains(" s of play")).and_then(|line| numbers(line).first().copied()).unwrap_or(0);
        for (name, counts) in said.lines().filter(|line| line.contains(" calls held")).filter_map(|line| line.split_once(": ")) {
            let sum = sums.entry(name.trim().to_string()).or_default();
            sum[0] += 1;
            sum[1..].iter_mut().zip(numbers(counts)).for_each(|(sum, one)| *sum += one);
        }
        for kind in half::KINDS {
            for told in said.lines().filter_map(|line| line.strip_prefix(half::HALF_WAY)?.strip_prefix(kind)?.strip_prefix(": ")) {
                *places.entry((kind, told.split(' ').next().unwrap_or_default().to_string())).or_default() += numbers(told).first().copied().unwrap_or(0);
            }
            for told in said.lines().filter_map(|line| line.strip_prefix(half::PROOF)?.strip_prefix(kind)) {
                let proof = proofs.entry(kind).or_default();
                proof[if told.contains(half::NONE) { 2 } else { !told.contains(half::NOTICED) as usize }] += 1;
                if !told.contains(half::NOTICED) || kind == half::KINDS[half::PUT_BACK] {
                    proven.push(format!("{}{kind}{told}", half::PROOF));
                }
            }
        }
        for (place, lines) in said.lines().filter_map(|line| line.strip_prefix(whole::SILENT)?.split_once(':')) {
            let here: BTreeSet<String> = lines.split_whitespace().map(str::to_string).collect();
            match silent.get_mut(place) {
                Some(before) => before.retain(|line| here.contains(line)),
                None => drop(silent.insert(place.to_string(), here)),
            }
        }
    }
    println!("{good} of {} stretches equal to the end, {seconds} s of play", all.len());
    for kind in half::KINDS {
        let here: Vec<(&String, &u64)> = places.iter().filter(|one| one.0 .0 == kind).map(|((_, place), times)| (place, times)).collect();
        let [noticed, missed, none] = proofs.get(kind).copied().unwrap_or_default();
        println!("  a frame ended half way, on a byte {kind}: {} times at {} places; planted there: {} noticed in that very frame, {missed} not, {none} times nothing to plant", here.iter().map(|one| one.1).sum::<u64>(), here.len(), noticed);
        if kind != half::KINDS[0] {
            here.iter().for_each(|(place, times)| println!("    {place} {times} times"));
        }
    }
    proven.iter().for_each(|line| println!("{line}"));
    for (name, [plays, calls, stretches, steps, unlike, left]) in &sums {
        println!("  {name}: {calls} calls held in {plays} stretches of the route, {stretches} pieces, {steps} steps, {unlike} unlike the original, {left} left to it");
        if let Some(lines) = name.split_whitespace().next().and_then(|place| silent.get(place)).filter(|lines| !lines.is_empty()) {
            let mut lines: Vec<u32> = lines.iter().filter_map(|line| line.parse().ok()).collect();
            lines.sort_unstable();
            println!("    lines that never ran in any of them: {}", lines.iter().map(u32::to_string).collect::<Vec<_>>().join(" "));
        }
    }
    Ok(good == all.len())
}

fn rewrite(args: &[String]) -> Result<bool, String> {
    let told = plays::told(args, &["anew", "planted", "saved", "off", "lines"]).map_err(|why| format!("{why}\n{HELP}"))?;
    let game = Game::open(told.words.get(1).ok_or(HELP)?)?;
    if told.words.get(2).is_some_and(|word| word == LIVE) {
        return in_place(&game, args, &told);
    }
    if told.words.get(2).is_some_and(|word| word == CALLED) {
        let seed = told.words.get(3).map_or(Ok(1), |word| word.parse()).map_err(|_| "the seed is a number")?;
        return called::called(&game, &told.plays[0], seed);
    }
    let places = told.words[2..].iter().map(|word| word.parse()).collect::<Result<Vec<Place>, String>>()?;
    if places.is_empty() {
        return list(&game);
    }
    if places.len() > 1 {
        return side_by_side(args, &told.words[2..]);
    }
    let anew = told.plain.iter().any(|word| word == "anew");
    let written = accept::files(&game)?;
    for place in places {
        let written = written.iter().find(|written| written.0 == place);
        let mut ready = if anew { None } else { prepare::ready(&game, &place)? };
        if ready.is_none() {
            if !prepare::prepare(&game, &place, &told.plays)? {
                return Ok(false);
            }
            ready = prepare::ready(&game, &place)?;
        }
        return match (ready, written) {
            (Some(mut ready), Some((_, path, text))) => accept::accept(&game, &mut ready, path, text),
            _ => {
                println!("{place}: not written yet; its sheet is {}", prepare::file(&game, &place, "sheet.md").display());
                Ok(false)
            }
        };
    }
    Ok(true)
}

pub fn changes(game: &Game) -> Result<Offered, String> {
    live::with_observers(game, BTreeMap::new())
}

pub use live::with_observers;
