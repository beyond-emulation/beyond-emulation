use crate::alter::{Finder, Rolls};
use crate::body::{comes_back, Line};
use crate::calls::{Bank, Call};
use crate::cpu::{Border, Code, KEPT};
use crate::judge::{spoken, Bench};
use crate::mill::Program;
use crate::oncore;
use crate::plant::{faults, Fault, KINDS};
use crate::prepare::{keep, now, print, untested, Ready};
use crate::read;
use game::{book, write, Game};
use machine::sha256;
use session::{Place, REG_NAMES};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use toml::{Table, Value};

const EACH_KIND: usize = 3;
const HUNT: f64 = 4.0;
const HUNT_REST: f64 = 0.5;
const SHOWN: usize = 6;

pub fn told(path: &Path) -> Result<Option<Table>, String> {
    let path = path.with_extension("toml");
    if !path.is_file() {
        return Ok(None);
    }
    String::from_utf8(game::read(&path)?).map_err(|e| e.to_string())?.parse().map(Some).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn files(game: &Game) -> Result<Vec<(Place, PathBuf, String)>, String> {
    let mut all = Vec::new();
    let Ok(folder) = std::fs::read_dir(game.path("rewrite")) else { return Ok(all) };
    for path in folder.flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|end| end == "rw")) {
        let text = String::from_utf8(game::read(&path)?).map_err(|e| format!("{}: {e}", path.display()))?;
        match read::head(&text) {
            Ok((_, place)) => all.push((place, path, text)),
            Err(why) => eprintln!("{} is left out: {why}", path.display()),
        }
    }
    all.sort();
    Ok(all)
}

pub fn text_print(text: &str) -> String {
    sha256::hex(text.replace('\r', "").as_bytes())[..16].to_string()
}

pub fn lines(program: &Program, seen: &[bool]) -> BTreeSet<usize> {
    program.lines.iter().zip(seen).filter(|(_, seen)| **seen).map(|(line, _)| *line as usize).collect()
}

fn misses(bench: &mut Bench, ready: &Ready, calls: &[usize], fault: &Fault) -> bool {
    let program = Program::new(fault.routine.clone());
    let bank = &ready.bank;
    let all = |which: usize| bank.captured.get(which).unwrap_or_else(|| &bank.altered[which - bank.captured.len()]);
    !calls.iter().any(|&which| bench.judge(bank, &program, all(which), None).is_err())
}

fn altered(bank: &Bank, name: &str) -> Option<String> {
    let call = bank.altered.iter().find(|call| call.from == name)?;
    let root = bank.captured.iter().find(|root| Some(root.from.as_str()) == name.split(", altered").next())?;
    let mut all: Vec<String> = KEPT.into_iter().filter(|&which| call.regs[which] != root.regs[which]).map(|which| format!("{}={:04X}", REG_NAMES[which].trim_start_matches('e'), call.regs[which] & 0xFFFF)).collect();
    all.extend(call.patches.iter().map(|&(at, value)| format!("{}={value:02X}", spoken(at, &call.regs))));
    let answers = call.replies.iter().zip(&root.replies).filter(|(ours, theirs)| ours.regs != theirs.regs || ours.flags != theirs.flags || ours.memory != theirs.memory).count();
    if answers > 0 {
        all.push(format!("{answers} answers of services"));
    }
    all.truncate(12);
    Some(all.join(" "))
}

fn borders(bank: &Bank, finder: &Finder) -> Vec<String> {
    let Some(body) = &finder.body else { return Vec::new() };
    let one = |(&at, line): (&u32, &Line)| {
        let back = match line.border? {
            Border::Return | Border::Away => None,
            _ => comes_back(&bank.sites, at, &line.ins),
        };
        let flags = bank.flags.get(&at).copied().unwrap_or(0);
        Some(format!("{at:04X} {} {flags:03X}", back.map_or("-".to_string(), |back| format!("{back:04X}"))))
    };
    body.lines.iter().filter_map(one).collect()
}

pub fn accept(game: &Game, ready: &mut Ready, path: &Path, text: &str) -> Result<bool, String> {
    if ready.bank.judge != print() {
        return Err(format!("the judge is not the one these calls were frozen with ({} now, {} then): start over with --anew", print(), ready.bank.judge));
    }
    let routine = read::routine(text).map_err(|why| format!("{}: {why}", path.display()))?;
    let mut code = Finder::new(&ready.bank, Code::new(Vec::new()), 7);
    code.settle(&mut ready.bank);
    let known = |at: u32| code.body.as_ref().and_then(|body| body.lines.get(&at)?.border);
    for (name, at) in routine.services.iter().map(|service| (&service.name, service.site)).chain(routine.exits.iter().map(|exit| (&exit.0, exit.1))) {
        if known(at).is_none_or(|border| border == Border::Return) {
            return Err(format!("{}: {name}: at {at:04X} the original asks for nothing", path.display()));
        }
    }
    let program = Program::new(routine.clone());
    let bench = &mut Bench::new();
    let mut seen = vec![false; program.steps.len()];
    let count = |ready: &Ready| ready.bank.captured.len() + ready.bank.altered.len();
    let mut wrong = Vec::new();
    let mut reached: Vec<BTreeSet<usize>> = Vec::new();
    for call in ready.bank.captured.iter().chain(&ready.bank.altered) {
        let mut here = vec![false; program.steps.len()];
        if let Err(difference) = bench.judge(&ready.bank, &program, call, Some(&mut here)) {
            wrong.push(difference);
        }
        seen.iter_mut().zip(&here).for_each(|(seen, here)| *seen |= here);
        reached.push(lines(&program, &here));
    }
    if !wrong.is_empty() {
        println!("{}: {} of {} calls differ", ready.bank.place, wrong.len(), count(ready));
        let mut shown = BTreeSet::new();
        for one in wrong.iter().filter(|one| shown.insert((one.line, one.what.split(':').next().unwrap_or_default().to_string()))).take(SHOWN) {
            println!("  line {}, stretch {}, call {}: {}", one.line, one.leg + 1, one.call, one.what);
            if let Some(what) = altered(&ready.bank, &one.call) {
                println!("    altered in this call: {what}");
            }
        }
        return Ok(false);
    }
    bench.limit = (bench.spent * 20).max(200_000);
    let ran = lines(&program, &seen);
    let every: BTreeSet<usize> = program.lines.iter().map(|&line| line as usize).filter(|&line| line > 0).collect();
    let silent: Vec<String> = every.difference(&ran).map(usize::to_string).collect();
    let all: Vec<Fault> = faults(&routine).into_iter().filter(|fault| ran.contains(&fault.line)).collect();
    let near = |ready: &Ready, reached: &[BTreeSet<usize>], fault: &Fault| -> Vec<usize> { (0..count(ready)).filter(|&which| reached.get(which).is_none_or(|lines| lines.contains(&fault.line))).collect() };
    let words: Vec<String> = text.lines().map(|line| line.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    let word = |fault: &Fault| words.get(fault.line.wrapping_sub(1)).map_or("", |line| line.as_str());
    let said = |fault: &Fault| format!("{}\n{}", word(fault), fault.what);
    let mut rolls = Rolls::new(ready.bank.started ^ u64::from_str_radix(&text_print(text), 16).unwrap_or(0));
    let mut sample: Vec<usize> = Vec::new();
    for (kind, _) in KINDS {
        let mut these: Vec<usize> = (0..all.len()).filter(|&which| all[which].kind == kind).collect();
        for _ in 0..EACH_KIND.min(these.len()) {
            sample.push(these.swap_remove(rolls.below(these.len())));
        }
    }
    let replaced = ready.bank.owed.iter().any(|one| !words.iter().any(|line| Some(line.as_str()) == one.split('\n').next()));
    let owes = |fault: &Fault| ready.bank.owed.contains(&said(fault)) || replaced && !ready.bank.refused.iter().any(|line| line == word(fault));
    sample.extend((0..all.len()).filter(|&which| owes(&all[which])));
    sample.sort_unstable();
    sample.dedup();
    let mut missed: Vec<usize> = (0..all.len()).filter(|&which| misses(bench, ready, &near(ready, &reached, &all[which]), &all[which])).collect();
    let first = missed.len();
    if !missed.is_empty() {
        let mut finder = Finder::new(&ready.bank, Code::new(Vec::new()), ready.bank.started ^ 0x5EED);
        finder.settle(&mut ready.bank);
        finder.open(&ready.bank);
        let mut found: Vec<Call> = Vec::new();
        for &which in &missed {
            let program = Program::new(all[which].routine.clone());
            let mut other = Bench::new();
            other.limit = bench.limit;
            if found.iter().any(|call| other.judge(&ready.bank, &program, call, None).is_err()) {
                continue;
            }
            let names: BTreeSet<String> = near(ready, &reached, &all[which]).into_iter().filter_map(|which| ready.bank.captured.iter().chain(&ready.bank.altered).nth(which)).map(|call| call.from.clone()).collect();
            let seconds = if sample.contains(&which) { HUNT } else { HUNT_REST };
            found.extend(finder.hunt(&ready.bank, seconds, &|call, _| names.contains(&call.from), &mut |bank, call| other.judge(bank, &program, call, None).is_err()));
        }
        if !found.is_empty() {
            let mut session = game.load(&ready.start)?;
            let (good, _) = oncore::confirm(&mut session, &ready.start, &ready.bank, found)?;
            drop(session);
            for call in good {
                if let Err(difference) = bench.judge(&ready.bank, &program, &call, None) {
                    println!("{}: a new altered call, sought to catch a planted fault, differs: line {}: {}", ready.bank.place, difference.line, difference.what);
                    ready.bank.altered.push(call);
                    keep(game, &ready.bank)?;
                    return Ok(false);
                }
                ready.bank.altered.push(call);
            }
            keep(game, &ready.bank)?;
            missed.retain(|&which| misses(bench, ready, &near(ready, &reached, &all[which]), &all[which]));
        }
    }
    let bank = &ready.bank;
    let through: Vec<&usize> = missed.iter().filter(|which| sample.contains(which)).collect();
    println!("{}: {} is equal on {} calls of the play and {} altered ones", bank.place, routine.name, bank.captured.len(), bank.altered.len());
    for (kind, name) in KINDS {
        let count = |list: &[usize]| list.iter().filter(|&&which| all[which].kind == kind).count();
        let whole = all.iter().filter(|fault| fault.kind == kind).count();
        println!("  planted, {name}: drawn {} caught {}; all {whole} caught {}", count(&sample), count(&sample) - through.iter().filter(|&&&which| all[which].kind == kind).count(), whole - count(&missed));
    }
    println!("  {first} faults were first missed, {} are still missed", missed.len());
    missed.iter().take(SHOWN * 3).for_each(|&which| println!("    {}line {}: {}", if sample.contains(&which) { "DRAWN " } else { "" }, all[which].line, all[which].what));
    let borrowed: Vec<&crate::calls::Site> = bank.sites.values().filter(|site| site.border != Border::Return && site.asked > 0).collect();
    let lost = untested(bank, &code);
    println!("  borrowed: {} places still ask the original, {} answers in the play; untested: {} services never asked", borrowed.len(), borrowed.iter().map(|site| site.asked).sum::<u64>(), lost.len());
    if !silent.is_empty() {
        println!("  lines that never ran: {}", silent.join(" "));
    }
    let before = told(path)?.filter(|before| before.get("text").and_then(|print| print.as_str()) == Some(&text_print(text)));
    let minutes = before.and_then(|before| before.get("minutes")?.as_float()).unwrap_or((now().saturating_sub(bank.started)) as f64 / 60.0);
    let passed = through.is_empty();
    let refusal = "not accepted: a planted fault that was drawn is not caught; it stays drawn while its line stands, and every line put in its place is drawn whole";
    println!("  {}, {minutes:.1} minutes from the first command to the first acceptance", if passed { "ACCEPTED" } else { refusal });
    let entry = Table::from_iter([
        ("place".to_string(), Value::from(bank.place.to_string())),
        ("name".to_string(), Value::from(routine.name.clone())),
        ("text".to_string(), Value::from(text_print(text))),
        ("judge".to_string(), Value::from(bank.judge.clone())),
        ("calls_in_play".to_string(), Value::from(bank.seen as i64)),
        ("calls_judged".to_string(), Value::from(bank.captured.len() as i64)),
        ("altered_judged".to_string(), Value::from(bank.altered.len() as i64)),
        ("seed".to_string(), Value::from(bank.started as i64)),
        ("faults_drawn".to_string(), Value::from(sample.len() as i64)),
        ("faults_drawn_caught".to_string(), Value::from((sample.len() - through.len()) as i64)),
        ("faults".to_string(), Value::from(all.len() as i64)),
        ("faults_caught".to_string(), Value::from((all.len() - missed.len()) as i64)),
        ("borrowed_places".to_string(), Value::from(borrowed.len() as i64)),
        ("borrowed_answers".to_string(), Value::from(borrowed.iter().map(|site| site.asked).sum::<u64>() as i64)),
        ("untested_services".to_string(), Value::from(lost.iter().map(|at| Value::from(format!("{at:04X}"))).collect::<Vec<_>>())),
        ("lines_never_run".to_string(), Value::from(silent.len() as i64)),
        ("minutes".to_string(), Value::from((minutes * 10.0).round() / 10.0)),
        ("borders".to_string(), Value::from(borders(bank, &code).into_iter().map(Value::from).collect::<Vec<_>>())),
        ("on".to_string(), Value::from(false)),
    ]);
    if passed {
        write(&path.with_extension("toml"), toml::to_string_pretty(&entry).map_err(|e| e.to_string())?.as_bytes())?;
    }
    let note = format!("{} calls and {} altered equal, {} of {} planted faults caught, {} borrowed, {} untested", bank.captured.len(), bank.altered.len(), all.len() - missed.len(), all.len(), borrowed.len(), lost.len());
    book(&game::Line { game: &game.name, work: "rewrite", name: &bank.place.to_string(), minutes, passed, note: &note })?;
    if !passed {
        let owed: Vec<String> = through.iter().map(|&&which| said(&all[which])).collect();
        let bank = &mut ready.bank;
        bank.owed.extend(owed);
        bank.owed.sort();
        bank.owed.dedup();
        bank.refused.extend(words.iter().cloned());
        bank.refused.sort();
        bank.refused.dedup();
        keep(game, bank)?;
    }
    Ok(passed)
}
