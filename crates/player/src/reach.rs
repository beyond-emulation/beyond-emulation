mod eyes;
mod input;
mod manual;

use crate::{read, valid, write, Result};
use game::{Game, Line};
use input::{screen, shape, Run};
use serde::{Deserialize, Serialize};
use session::{Picture, Session, FRAME_MS};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Serialize, Deserialize, PartialEq, Clone)]
struct Step {
    play: String,
    at: u64,
    digest: String,
}

#[derive(Serialize, Deserialize)]
struct Play {
    game: String,
    name: String,
    scene: String,
    core: String,
    disk: String,
    start: u64,
    ms: u64,
    screens: usize,
    terminal: String,
    reached: bool,
    evidence: String,
    steps: Vec<Step>,
}

#[derive(Default)]
struct Counts {
    calls: u32,
    accepted: u32,
    first: u32,
    tries: u32,
}

fn path(game: &Game, name: &str) -> PathBuf {
    game.path(&format!("play/{name}.reach.toml"))
}

pub fn recorded(game: &Game, name: &str) -> bool {
    valid(name).is_ok() && path(game, name).is_file()
}

fn matches(wanted: &Step, got: &Step) -> Result<()> {
    if wanted != got {
        return Err(format!(
            "replay differed in {} ending at {} ms",
            wanted.play, wanted.at
        ));
    }
    Ok(())
}

fn plant() -> Result<()> {
    let original = Step {
        play: "".into(),
        at: 0,
        digest: "a".into(),
    };
    for changed in [
        Step {
            digest: "b".into(),
            ..original.clone()
        },
        Step {
            at: FRAME_MS,
            ..original.clone()
        },
    ] {
        if matches(&original, &changed).is_ok() {
            return Err("missed planted clock or frame difference".into());
        }
    }
    Ok(())
}

fn restore(game: &Game, steps: &[Step], core: Option<PathBuf>) -> Result<Run> {
    let mut run = Run::boot(game, core)?;
    for step in steps {
        matches(step, &run.perform(&step.play, false)?)?;
    }
    Ok(run)
}

fn cold(game: &Game, play: &Play) -> Result<Run> {
    if play.core.len() != 64 || !play.core.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid core digest".into());
    }
    let folder = std::env::var_os("PORTKIT_CORES")
        .map(PathBuf::from)
        .unwrap_or_else(|| game::store().join("core"));
    let archive = folder.join(format!("{}.wbx", play.core));
    let core = if archive.is_file() {
        if machine::sha256::hex(&game::read(&archive)?) != play.core {
            return Err("archived core digest differs".into());
        }
        Some(archive)
    } else {
        None
    };
    let run = restore(game, &play.steps, core)?;
    if run.s.origin().core != play.core
        || run.s.origin().disk != play.disk
        || run.start != play.start
        || run.s.clock() - run.start != play.ms
        || run.screens.len() != play.screens
        || run.terminal() != play.terminal
    {
        return Err("cold origin, length, screen count or final memory/disk differs".into());
    }
    Ok(run)
}

fn load(game: &Game, name: &str) -> Result<Play> {
    valid(name)?;
    let play: Play = read(&path(game, name))?;
    if play.game != game.name
        || play.name != name
        || play.steps.is_empty()
        || play.ms > 30_000 * 500
    {
        return Err("invalid play identity or length".into());
    }
    Ok(play)
}

pub fn replay(game: &Game, name: &str, args: &[String]) -> Result<bool> {
    let n = match args {
        [] => 2,
        [arg] if arg == "twice" => 2,
        [arg] if arg == "off" => 1,
        _ => return Err("use replay NAME twice or replay NAME off".into()),
    };
    let play = load(game, name)?;
    plant()?;
    for trial in 1..=n {
        let run = cold(game, &play)?;
        let base = game.out.join("player").join(name);
        game::keep_picture(&base.join(format!("cold-{trial}.png")), &screen(&run.s))?;
        if trial == n {
            game.keep(name, &run.s.save()?)?;
        }
        println!(
            "cold {trial}/{n} equal, untouched, {} ms, {} screens, {}: {}",
            play.ms,
            play.screens,
            if play.reached { "claimed" } else { "stopped" },
            play.evidence
        );
    }
    Ok(true)
}

fn decide(
    game: &Game,
    name: &str,
    scene: &str,
    limit: u32,
    folder: &Path,
    count: &mut Counts,
) -> Result<Play> {
    let mut run = Run::cold(game)?;
    let mut history = Vec::new();
    let mut steps = Vec::new();
    let mut reached = false;
    let mut evidence = "decision limit".to_string();
    let docs = eyes::documents(game)?;
    let catalog = eyes::index(&docs);
    let mut document = None;
    let manual = manual::find(game)?;
    let mut pages = vec![];
    if let Some(file) = &manual {
        println!("manual {}", file.display());
        game::write(
            &folder.join("manual.txt"),
            file.to_string_lossy().as_bytes(),
        )?;
    }
    let mut first = true;
    let mut sheet = None;
    while count.calls < limit {
        let turn = count.calls + 1;
        let pic = folder.join(format!("{turn:03}.png"));
        game::keep_picture(&pic, &screen(&run.s))?;
        count.calls += 1;
        let answer = eyes::ask(
            folder,
            turn,
            &game.title,
            scene,
            &history,
            document.take().unwrap_or(&catalog),
            sheet.as_deref(),
            &pic,
            shape(&run.s),
            manual.as_deref(),
            &pages,
        )?;
        pages.clear();
        let msg = format!(
            "{turn} @{} ms, depth {}: {answer}",
            run.s.clock(),
            steps.len()
        );
        println!("{msg}");
        history.push(msg);
        let (cmd, note) = answer.split_once('|').unwrap_or((&answer, ""));
        let cmd = cmd.trim();
        let note = note.trim();
        let mut done = false;
        let mut invalid = None;
        if answer.lines().count() != 1 || answer.len() > 1200 || note.is_empty() {
            invalid = Some("one line with | and a short note required".into());
        } else if let Some(number) = cmd.strip_prefix("DOC ") {
            document = number
                .parse::<usize>()
                .ok()
                .and_then(|v| v.checked_sub(1))
                .and_then(|n| docs.get(n))
                .map(String::as_str);
            if document.is_none() {
                invalid = Some("unknown document number".into());
            }
        } else if let Some(indices) = cmd.strip_prefix("PAGES ") {
            if let Some(file) = &manual {
                pages = manual::render(file, folder, indices)?;
                sheet = None;
                if pages.is_empty() {
                    invalid = Some("those pages are outside the PDF".into());
                }
            } else {
                invalid = Some("no PDF available".into());
            }
        } else if let Some(words) = cmd.strip_prefix("PLAY ") {
            if let Err(e) = input::parse(words, shape(&run.s)) {
                invalid = Some(e);
            } else {
                steps.push(run.perform(words, true)?);
                sheet = if run.pictures.is_empty() {
                    None
                } else {
                    let path = folder.join(format!("{turn:03}-during.png"));
                    game::keep_picture(
                        &path,
                        &input::grid(&run.pictures, run.pictures.len().min(3)),
                    )?;
                    Some(path)
                };
            }
        } else if let Some(n) = cmd
            .strip_prefix("BACK ")
            .and_then(|w| w.parse::<usize>().ok())
            .filter(|n| *n > 0 && *n <= steps.len())
        {
            steps.truncate(steps.len() - n);
            count.tries += 1;
            drop(run);
            run = restore(game, &steps, None)?;
            sheet = None;
        } else if cmd == "STOP" || cmd == "DONE" && !steps.is_empty() {
            reached = cmd == "DONE";
            evidence = note.into();
            done = true;
        } else {
            invalid = Some("bad decision or impossible undo".into());
        }
        if let Some(e) = invalid {
            first = false;
            history.push(format!(
                "Ignored, no time elapsed: {e}. Correct the format."
            ));
        } else {
            count.accepted += 1;
            count.first += u32::from(first);
            first = true;
        }
        game::write(&folder.join("log.txt"), history.join("\n").as_bytes())?;
        if done {
            break;
        }
    }
    if !reached && evidence == "decision limit" {
        evidence = format!(
            "decision limit, last observation before action: {}",
            history.last().cloned().unwrap_or_default()
        );
    }
    let play = Play {
        game: game.name.clone(),
        name: name.into(),
        scene: scene.into(),
        core: run.s.origin().core.clone(),
        disk: run.s.origin().disk.clone(),
        start: run.start,
        ms: run.s.clock() - run.start,
        screens: run.screens.len(),
        terminal: run.terminal(),
        reached,
        evidence,
        steps,
    };
    game::keep_picture(&folder.join("end.png"), &screen(&run.s))?;
    game::write(&folder.join("end.moment"), &run.s.save()?.to_bytes())?;
    write(&folder.join("attempt.toml"), &play)?;
    drop(run);
    if !play.steps.is_empty() {
        let dest = path(game, name);
        if dest.exists() {
            return Err(format!(
                "recording exists, candidate kept at {}",
                folder.display()
            ));
        }
        write(&dest, &play)?;
        if let Ok(keys) = input::script(&play.steps) {
            game::write(&game.path(&format!("play/{name}.play")), keys.as_bytes())?;
        }
        if reached {
            replay(game, name, &[])?;
        }
    }
    Ok(play)
}

pub fn seek(game: &Game, scene: &str, args: &[String]) -> Result<bool> {
    let mut name = scene
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    name.truncate(80);
    if name.is_empty() {
        name = "scene".into();
    }
    let mut calls = 60;
    for pair in args.chunks(2) {
        match pair {
            [flag, value] if flag == "--name" => name = value.clone(),
            [flag, value] if flag == "--calls" => {
                calls = value
                    .parse::<u32>()
                    .ok()
                    .filter(|v| (1..=500).contains(v))
                    .ok_or("expected 1..500 calls")?
            }
            _ => return Err("reach SCENE [--calls N] [--name NAME]".into()),
        }
    }
    valid(&name)?;
    if path(game, &name).exists()
        || game.path(&format!("play/{name}.play")).exists()
        || game.moment_file(&name).exists()
    {
        return Err(format!(
            "name {name} already in use, use --name with a fresh name"
        ));
    }
    plant()?;
    let start = Instant::now();
    let folder = std::path::absolute(
        game.out
            .join("player")
            .join(&name)
            .join(format!("run-{}", std::process::id())),
    )
    .map_err(|e| e.to_string())?;
    let mut count = Counts {
        tries: 1,
        ..Default::default()
    };
    println!("{}: {scene}, {}", game.name, folder.display());
    let result = decide(game, &name, scene, calls, &folder, &mut count);
    let minutes = start.elapsed().as_secs_f64() / 60.;
    let passed = result.as_ref().is_ok_and(|p| p.reached);
    let end = match &result {
        Ok(p) => format!("ms={} screens={} {}", p.ms, p.screens, p.evidence),
        Err(e) => e.clone(),
    };
    let note = format!(
        "tries={} calls={} accepted={} first={} minutes={minutes:.4} {end}",
        count.tries, count.calls, count.accepted, count.first
    );
    println!("{name} {passed} {note}");
    game::write(&folder.join("result.txt"), note.as_bytes())?;
    game::book(&Line {
        game: &game.name,
        work: "play",
        name: &name,
        minutes,
        passed,
        note: &note,
    })?;
    result.map(|p| p.reached)
}

pub fn compare(game: &Game, name: &str, args: &[String]) -> Result<bool> {
    let play = load(game, name)?;
    let (record, snapshot) = match args {
        [] => (false, None),
        [k, v] if k == "--kinds" && v == "run" => (true, None),
        [k, v, f, t] if k == "--kinds" && v == "run" && f == "--snapshot" => {
            let at = t
                .parse::<u64>()
                .ok()
                .filter(|t| {
                    *t > play.start
                        && *t - play.start <= play.ms
                        && (*t - play.start) % FRAME_MS == 0
                })
                .ok_or("snapshot must be a frame on the play clock")?;
            (true, Some((at, game.out.join(format!("{name}-{at}")))))
        }
        _ => return Err("compare NAME [--kinds run [--snapshot MS]]".into()),
    };
    let folder = game.out.join("player").join(name).join("random");
    let mut pics = vec![];
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let what = tape::What {
        kinds: "run".parse()?,
        ..Default::default()
    };
    let mut all = HashSet::new();
    let mut counts = vec![];
    let mut rows = String::from("play\tms\tscreens\tend\n");
    for i in 0..=20 {
        if i == 0 && !record {
            rows.push_str(&format!(
                "{name}\t{}\t{}\t{}\n",
                play.ms, play.screens, play.evidence
            ));
            continue;
        }
        let mut run = Run::cold(game)?;
        if run.s.origin().disk != play.disk || run.start != play.start {
            return Err("starting disk or clock changed".into());
        }
        let label = if i == 0 {
            name.to_string()
        } else {
            format!("random-{i:02}")
        };
        let taking = if record {
            Some(tape::Taking::start(
                &mut run.s,
                &folder.join(format!("{label}.tape")),
                &what,
            )?)
        } else {
            None
        };
        if i == 0 {
            run.snapshot = snapshot.clone();
            for step in &play.steps {
                matches(step, &run.perform(&step.play, false)?)?;
            }
            if run.screens.len() != play.screens || run.terminal() != play.terminal {
                return Err("recorded play diverged from vision run".into());
            }
            println!("compared core {} to {}", run.s.origin().core, play.core);
        } else {
            let plan = input::random(i, play.ms)?;
            run.apply(&plan, false)?;
        }
        if run.s.clock() - run.start != play.ms {
            return Err("control length differs".into());
        }
        if let Some(taking) = taking {
            let tape = taking.end(&mut run.s)?;
            let ran = tape.ran();
            let n = ran.len();
            all.extend(ran.into_iter().map(|r| r.place));
            counts.push((label.clone(), n));
            println!("{label} {n} instruction places");
        }
        let pic = screen(&run.s);
        let file = format!("{label}.png");
        game::keep_picture(&folder.join(&file), &pic)?;
        rows.push_str(&format!(
            "{label}\t{}\t{}\t{file}\n",
            run.s.clock() - run.start,
            run.screens.len()
        ));
        game::write(&folder.join("plays.tsv"), rows.as_bytes())?;
        if i != 0 {
            pics.push(pic);
        }
    }
    if record {
        let mut table = String::from("play\tplaces\tobserved_union\tpercent\n");
        for (label, n) in counts {
            let pct = if all.is_empty() {
                "unknown".into()
            } else {
                format!("{:.3}", 100.0 * n as f64 / all.len() as f64)
            };
            table.push_str(&format!("{label}\t{n}\t{}\t{pct}\n", all.len()));
        }
        game::write(&folder.join("places.tsv"), table.as_bytes())?;
    }
    game::keep_picture(&folder.join("ends.png"), &input::grid(&pics, 4))?;
    print!("{rows}");
    Ok(true)
}
